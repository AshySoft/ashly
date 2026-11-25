use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::{iter, mem};

use crate::analyzer::items;
use crate::builtins::{Builtin, Comparison, Operator as Operation, Range, equal_atoms, truth};
use crate::change::computed;
use crate::code::{Access, Code, Env, Holder, Make, MethodCode, Op, Row, Tail, Update, Upvalue};
use crate::error::{Error, ErrorKind, PRELUDE, Position};
use crate::methods::{Clash, Method, Unfit};
use crate::modules::{self, CORE};
use crate::numbers::{exact_float, folded};
use crate::path::along;
use crate::printer::{Culprit, culprit};
use crate::record::Record;
use crate::sleep::{duration, sleep};
use crate::strings::write_text;
use crate::table::Table;
use crate::value::{Cons, Float, Function, Symbol, Value};
use crate::vector::literal;
use crate::walk::{self, PLACE, Place, advance, beside, generator, pair, start};
use crate::{Interpreter, Operator};

const OPERAND: &str = "the compiler counted the operands";
const BUILDING: &str = "a template is being filled";
const BINDING: &str = "arguments are being bound";
const MADE: &str = "a cell is made before it is used";

#[derive(Default)]
pub(crate) struct Machine {
    stack: Vec<Value>,
    cells: Vec<Option<Upvalue>>,
    current: Frame,
    waiting: Vec<Frame>,
    catches: Vec<Catch>,
    builders: Vec<Vec<Value>>,
    extras: Vec<Value>,
    windows: Vec<usize>,
}

#[derive(Default)]
struct Frame {
    code: Rc<Code>,
    env: Option<Rc<Env>>,
    pc: usize,
    base: usize,
    cells: usize,
    tail_called: Option<Position>,
}

struct Catch {
    tag: Rc<Symbol>,
    target: usize,
    waiting: usize,
    stack: usize,
    builders: usize,
    windows: usize,
}

enum Target {
    Code(Rc<Code>, Option<Rc<Env>>),
    Builtin(Builtin, Symbol),
    Methods(usize),
}

enum Quick {
    Code(Rc<Code>, Option<Rc<Env>>),
    Builtin(Builtin),
}

impl Frame {
    #[inline]
    fn suspend(&mut self, code: Rc<Code>, env: Option<Rc<Env>>, base: usize, cells: usize) -> Self {
        Self {
            code: mem::replace(&mut self.code, code),
            env: mem::replace(&mut self.env, env),
            pc: mem::replace(&mut self.pc, 0),
            base: mem::replace(&mut self.base, base),
            cells: mem::replace(&mut self.cells, cells),
            tail_called: self.tail_called.take(),
        }
    }

    #[inline]
    fn resume(&mut self, caller: Self) {
        let Self { code, env, pc, base, cells, tail_called } = caller;
        (self.code, self.env, self.pc) = (code, env, pc);
        (self.base, self.cells, self.tail_called) = (base, cells, tail_called);
    }

    fn at(&self) -> Position {
        self.code.positions[self.pc - 1]
    }

    fn captured(&self, index: usize) -> &Upvalue {
        &self.env.as_ref().expect("code that reads captures has them").upvalues[index]
    }
}

impl Upvalue {
    fn cell(&self) -> &Rc<RefCell<Value>> {
        match self {
            Self::Cell(cell) => cell,
            _ => unreachable!("a variable is captured as its cell"),
        }
    }

    fn group(&self) -> &Rc<Env> {
        match self {
            Self::Group(env) => env,
            _ => unreachable!("a local function is captured as its group"),
        }
    }

    fn tag(&self) -> &Rc<Symbol> {
        match self {
            Self::Tag(tag) => tag,
            _ => unreachable!("a block is captured as its tag"),
        }
    }
}

enum NextRow {
    Whole,
    Asks(usize),
    Ended,
}

impl Machine {
    #[inline]
    fn pop(&mut self) -> Value {
        self.stack.pop().expect(OPERAND)
    }

    #[inline]
    fn cut(&mut self, length: usize) {
        while self.stack.len() > length {
            self.pop().release();
        }
    }

    #[inline]
    fn extract(&mut self, at: usize) -> Value {
        let moved = &mut self.stack[at..];
        for index in 1..moved.len() {
            moved.swap(index - 1, index);
        }
        self.pop()
    }

    #[inline]
    fn top(&self) -> &Value {
        self.stack.last().expect(OPERAND)
    }

    fn cell(&self, cell: usize) -> &Upvalue {
        self.cells[self.current.cells + cell].as_ref().expect(MADE)
    }

    fn make(&mut self, cell: usize, upvalue: Upvalue) {
        let cell = self.current.cells + cell;
        self.cells[cell] = Some(upvalue);
    }

    fn building(&mut self) -> &mut Vec<Value> {
        self.builders.last_mut().expect(BUILDING)
    }

    fn binding(&self) -> &[Value] {
        &self.extras[*self.windows.last().expect(BINDING)..]
    }

    fn end_keys(&mut self) {
        self.extras.truncate(self.windows.pop().expect(BINDING));
    }

    fn matched(&mut self, value: &Value, required: usize, tail: Tail) -> bool {
        if let Value::Vector(vector) = value {
            return self.matched(&Value::list(&vector.values().collect::<Vec<_>>()), required, tail);
        }
        let start = self.stack.len();
        let mut rest = value;
        while let Value::Cons(cell) = rest
            && self.stack.len() - start < required
        {
            self.stack.push(cell.first.clone());
            rest = &cell.rest;
        }
        let fits = self.stack.len() - start == required
            && if tail == Tail::None { matches!(rest, Value::Empty) } else { rest.is_list() };
        match tail {
            _ if !fits => self.cut(start),
            Tail::None => {}
            Tail::Rest => self.stack.push(rest.clone()),
            Tail::Keys => {
                self.windows.push(self.extras.len());
                self.extras.extend(items(rest).cloned());
            }
        }
        fits
    }

    #[inline]
    fn arithmetic(&mut self, operator: Operation) -> bool {
        let Some([Value::Integer(left), Value::Integer(right)]) = self.stack.last_chunk_mut() else { return false };
        let Some(result) = operator.integers(*left, *right) else { return false };
        *left = result;
        mem::forget(self.stack.pop());
        true
    }

    #[inline]
    fn compare(&mut self, comparison: Comparison) -> bool {
        let Some([first, Value::Integer(right)]) = self.stack.last_chunk_mut() else { return false };
        let Value::Integer(left) = *first else { return false };
        let result = truth(comparison.integers(left, *right));
        mem::forget(mem::replace(first, result));
        mem::forget(self.stack.pop());
        true
    }

    #[inline]
    fn floats(&self) -> Option<(f64, f64)> {
        match self.stack.last_chunk()? {
            [Value::Float(left), Value::Float(right)] => Some((left.get(), right.get())),
            [left @ Value::Float(_), right] | [left, right @ Value::Float(_)] => {
                Some((exact_float(left)?, exact_float(right)?))
            }
            _ => None,
        }
    }

    #[inline]
    fn answer(&mut self, result: Value) {
        mem::forget(self.stack.pop());
        if let Some(first) = self.stack.last_mut() {
            mem::forget(mem::replace(first, result));
        }
    }

    #[inline]
    fn place(&mut self, slot: usize) -> &mut Place {
        self.stack[slot..].first_chunk_mut().expect("a loop keeps its places")
    }

    #[inline]
    fn next_row(&mut self, Row { slot, count, spread }: Row) -> NextRow {
        let start = slot + count * PLACE;
        let given = self.stack.len() - start;
        if given > 0 && self.ended(slot + (given - 1) * PLACE) {
            return NextRow::Ended;
        }
        for index in given..count {
            let place = slot + index * PLACE;
            match advance(self.place(place)) {
                Some(value) => self.stack.push(value),
                None if generator(self.place(place)).is_some() => return NextRow::Asks(place),
                None => return NextRow::Ended,
            }
        }
        if !spread {
            let row = Value::list(&self.stack[start..]);
            self.cut(start);
            self.stack.push(row);
        }
        NextRow::Whole
    }

    fn ended(&mut self, place: usize) -> bool {
        let [value, ..] = self.stack.last_chunk::<1>().expect("a generator gave a value");
        let value = value.clone();
        generator(self.place(place)).is_some_and(|(_, end)| matches!(&value, Value::Symbol(symbol) if symbol == end))
    }

    fn leave(&mut self, place: usize) {
        self.cut(place);
        self.stack.push(Value::Empty);
    }

    #[inline]
    fn part(&mut self, part: impl FnOnce(&Cons) -> &Value) -> bool {
        let Some(top) = self.stack.last_mut() else { return false };
        let Value::Cons(cell) = top else { return false };
        let value = part(cell).clone();
        *top = value;
        true
    }

    #[inline]
    fn cons(&mut self) -> bool {
        if !self.top().is_list() {
            return false;
        }
        let (rest, first) = (self.pop(), self.pop());
        self.stack.push(Value::cons(first, rest, None));
        true
    }

    #[inline]
    fn empty(&mut self) -> bool {
        let top = self.stack.last_mut().expect(OPERAND);
        let empty = matches!(top, Value::Empty);
        if !empty && !matches!(top, Value::Cons(_)) {
            return false;
        }
        mem::replace(top, truth(empty)).release();
        true
    }

    #[inline]
    fn not(&mut self) {
        let top = self.stack.last_mut().expect(OPERAND);
        let result = truth(matches!(top, Value::False));
        mem::replace(top, result).release();
    }

    #[inline]
    fn reuse(&mut self, code: Rc<Code>, env: Option<Rc<Env>>, count: usize) {
        let (to, from) = (self.current.base, self.stack.len() - count);
        for index in 0..count {
            self.stack.swap(to + index, from + index);
        }
        self.cut(to + count);
        if self.cells.len() > self.current.cells {
            self.cells.truncate(self.current.cells);
        }
        let at = self.current.at();
        if !at.in_prelude() {
            self.current.tail_called = Some(at);
        }
        (self.current.code, self.current.env, self.current.pc) = (code, env, 0);
    }

    fn upvalue(&self, access: Access) -> Upvalue {
        match access {
            Access::Cell(cell) => self.cell(cell).clone(),
            Access::Own => Upvalue::Group(Rc::clone(self.current.env.as_ref().expect("a local function has a group"))),
            Access::Captured(index) => self.current.captured(index).clone(),
        }
    }

    fn capture(&self, members: Option<Rc<[Rc<Code>]>>, captures: &[Access]) -> Rc<Env> {
        Rc::new(Env { members, upvalues: captures.iter().map(|&access| self.upvalue(access)).collect() })
    }

    fn closure(&self, function: usize) -> Rc<Function> {
        let nested = &self.current.code.functions[function];
        let env = (!nested.captures.is_empty()).then(|| self.capture(None, &nested.captures));
        Rc::new(Function { code: Rc::clone(&nested.code), env })
    }

    fn member(&self, group: Access, member: usize) -> (Rc<Code>, Rc<Env>) {
        let env = Rc::clone(self.upvalue(group).group());
        let members = env.members.as_ref().expect("a group has its members");
        (Rc::clone(&members[member]), env)
    }

    fn unwind(&mut self, catch: &Catch) {
        while self.waiting.len() > catch.waiting
            && let Some(caller) = self.waiting.pop()
        {
            self.current = caller;
        }
        self.stack.truncate(catch.stack);
        self.builders.truncate(catch.builders);
        while self.windows.len() > catch.windows {
            self.end_keys();
        }
        self.current.pc = catch.target;
        self.cells.truncate(self.current.cells + self.current.code.cells);
    }
}

impl Interpreter {
    pub(crate) fn run(&mut self, code: Rc<Code>) -> Result<Value, Error> {
        self.machine.cells.resize(code.cells, None);
        self.machine.current.code = code;
        let result = self.steps();
        let machine = &mut self.machine;
        machine.current = Frame::default();
        machine.waiting.clear();
        machine.stack.clear();
        machine.cells.clear();
        machine.catches.clear();
        machine.builders.clear();
        machine.extras.clear();
        machine.windows.clear();
        result
    }

    pub(crate) fn call(&mut self, function: &Rc<Function>, arguments: &[&Value], at: Position) -> Result<Value, Error> {
        let name = self.symbols.intern("call");
        self.run(Rc::new(Code::calling(function, arguments, name, at)))
    }

    fn fail(&self, kind: ErrorKind) -> Error {
        self.fail_at(kind, self.machine.current.at())
    }

    fn fail_binding(&self, kind: ErrorKind, called: bool) -> Error {
        let Machine { current, waiting, .. } = &self.machine;
        let call = current.tail_called.or_else(|| waiting.last().map(Frame::at)).filter(|_| called);
        self.fail_at(kind, call.unwrap_or_else(|| current.at()))
    }

    fn fail_at(&self, kind: ErrorKind, at: Position) -> Error {
        let mut shown = self.places(at);
        let first = shown.next().unwrap_or(at);
        shown.fold(kind.at(first), Error::called_from)
    }

    fn places(&self, at: Position) -> impl Iterator<Item = Position> {
        let callers = self.machine.waiting.iter().rev();
        let frames = iter::once(&self.machine.current).chain(callers.clone());
        let calls = frames.zip(callers).flat_map(|(frame, caller)| [frame.tail_called, Some(caller.at())]);
        iter::once(Some(at)).chain(calls).flatten().filter(|at| !at.in_prelude())
    }

    fn calling(&self) -> u32 {
        let at = self.machine.current.at();
        self.places(at).next().unwrap_or(at).source
    }

    fn caller(&self) -> Rc<str> {
        Rc::clone(&self.module(self.calling()).name)
    }

    fn named(&self, name: &str) -> Culprit {
        culprit(modules::shown_variable(name, &self.caller()))
    }

    fn called(&self, name: &str) -> Culprit {
        culprit(self.shown(name, &self.caller()))
    }

    fn undefined_function(&self, global: usize) -> Error {
        self.fail(ErrorKind::UndefinedFunction(self.called(self.operators.names[global].name())))
    }

    fn undefined_variable(&self, global: usize) -> Error {
        self.fail(ErrorKind::UndefinedVariable(self.named(self.globals.names[global].name())))
    }

    fn steps(&mut self) -> Result<Value, Error> {
        let stop = Arc::clone(&self.stop);
        loop {
            let code = Rc::clone(&self.machine.current.code);
            let (ops, base, mut pc) = (code.ops.as_slice(), self.machine.current.base, self.machine.current.pc);
            loop {
                let m = &mut self.machine;
                let op = &ops[pc];
                pc += 1;
                m.current.pc = pc;
                if stop.load(Ordering::Relaxed) {
                    stop.store(false, Ordering::Relaxed);
                    return Err(self.fail(ErrorKind::Stopped));
                }
                match *op {
                    Op::Constant(index) => m.stack.push(code.constants[index].clone()),
                    Op::Get(slot) => {
                        let value = m.stack[base + slot].clone();
                        m.stack.push(value);
                    }
                    Op::GetCell(cell) => {
                        let value = m.cell(cell).cell().borrow().clone();
                        m.stack.push(value);
                    }
                    Op::Take(slot) => {
                        let value = mem::replace(&mut m.stack[base + slot], Value::Empty);
                        m.stack.push(value);
                    }
                    Op::GetCaptured(index) => {
                        let value = m.current.captured(index).cell().borrow().clone();
                        m.stack.push(value);
                    }
                    Op::GetGlobal(global) => match &self.globals.values[global] {
                        Some(value) => m.stack.push(value.clone()),
                        None => return Err(self.undefined_variable(global)),
                    },
                    Op::Set(slot) => {
                        let value = m.top().clone();
                        mem::replace(&mut m.stack[base + slot], value).release();
                    }
                    Op::Pop => m.pop().release(),
                    Op::Jump(target) => pc = target,
                    Op::JumpIfFalse(target) => match m.pop() {
                        Value::False => pc = target,
                        value => value.release(),
                    },
                    Op::Next { slot, target } => {
                        if let Some(value) = advance(m.place(base + slot)) {
                            m.stack.push(value);
                            pc += 1;
                        } else if generator(m.place(base + slot)).is_some() {
                            self.ask(base + slot)?;
                            break;
                        } else {
                            m.leave(base + slot);
                            pc = target;
                        }
                    }
                    Op::NextPair { slot, target } => {
                        if let Some((key, value)) = pair(m.place(base + slot)) {
                            m.stack.extend([key, value]);
                            pc = target;
                        }
                    }
                    Op::NextRow { row, target } => {
                        let row = code.rows[row];
                        match m.next_row(Row { slot: base + row.slot, ..row }) {
                            NextRow::Whole => {}
                            NextRow::Asks(place) => {
                                m.current.pc = pc - 1;
                                self.ask(place)?;
                                break;
                            }
                            NextRow::Ended => {
                                m.leave(base + row.slot);
                                pc = target;
                            }
                        }
                    }
                    Op::Drop(values) => {
                        let length = m.stack.len() - values;
                        m.cut(length);
                    }
                    Op::Arithmetic { operator, builtin } => {
                        if !m.arithmetic(operator) {
                            self.arithmetic(operator, builtin)?;
                        }
                    }
                    Op::Fold { operator, builtin, count } => self.fold(operator, builtin, count)?,
                    Op::Compare { comparison, builtin } => {
                        if !m.compare(comparison) {
                            self.compare(comparison, builtin)?;
                        }
                    }
                    Op::First(builtin) => {
                        if !m.part(|cell| &cell.first) {
                            self.builtin(builtin, 1)?;
                        }
                    }
                    Op::Rest(builtin) => {
                        if !m.part(|cell| &cell.rest) {
                            self.builtin(builtin, 1)?;
                        }
                    }
                    Op::Cons(builtin) => {
                        if !m.cons() {
                            self.builtin(builtin, 2)?;
                        }
                    }
                    Op::Empty(builtin) => {
                        if !m.empty() {
                            self.builtin(builtin, 1)?;
                        }
                    }
                    Op::Not => m.not(),
                    Op::Builtin { builtin, count } => self.builtin(builtin, count)?,
                    Op::Global { global, count, tail } => {
                        let Some(Operator::Function(function)) = &self.operators.values[global] else {
                            self.enter_method(global, count, tail)?;
                            break;
                        };
                        let (code, env) = (Rc::clone(&function.code), function.env.clone());
                        self.enter(code, env, count, tail)?;
                        break;
                    }
                    Op::Local { callee, count, tail } => {
                        let (group, member) = code.callees[callee];
                        let (code, env) = m.member(group, member);
                        self.enter(code, Some(env), count, tail)?;
                        break;
                    }
                    Op::Return => {
                        let value = m.pop();
                        m.cut(base);
                        if code.cells > 0 {
                            m.cells.truncate(m.current.cells);
                        }
                        let Some(caller) = m.waiting.pop() else { return Ok(value) };
                        m.current.resume(caller);
                        m.stack.push(value);
                        break;
                    }
                    Op::Match { .. }
                    | Op::RestArgs(_)
                    | Op::Extras(_)
                    | Op::Keys { .. }
                    | Op::Key { .. }
                    | Op::EndKeys => {
                        self.bind(op, &code)?;
                        pc = self.machine.current.pc;
                    }
                    _ => {
                        self.other(op, &code)?;
                        break;
                    }
                }
            }
        }
    }

    fn other(&mut self, op: &Op, code: &Code) -> Result<(), Error> {
        let m = &mut self.machine;
        match *op {
            Op::SetCell(cell) => {
                let value = m.top().clone();
                self.hold(Holder::Cell(cell), value);
            }
            Op::SetCaptured(index) => {
                let value = m.top().clone();
                self.hold(Holder::Captured(index), value);
            }
            Op::Update(update) => self.update(code.updates[update])?,
            Op::SetGlobal(global) => match &mut self.globals.values[global] {
                Some(variable) => *variable = m.top().clone(),
                None => return Err(self.undefined_variable(global)),
            },
            Op::MakeCell { slot, cell } => {
                let slot = m.current.base + slot;
                let value = mem::replace(&mut m.stack[slot], Value::Empty);
                m.make(cell, Upvalue::Cell(Rc::new(RefCell::new(value))));
            }
            Op::Case(table) => {
                let key = m.pop();
                let mut values = code.cases[table].iter();
                let Some((_, target)) = values.find(|(value, _)| equal_atoms(value, &key)) else {
                    return Err(self.fail(ErrorKind::NoCase(culprit(&key))));
                };
                m.current.pc = *target;
            }
            Op::Ended { slot, target } => {
                let place = m.current.base + slot;
                if m.ended(place) {
                    m.leave(place);
                    m.current.pc = target;
                }
            }
            Op::Walk | Op::WalkBeside => {
                let walked = m.pop();
                let place = if matches!(op, Op::Walk) { start(walked) } else { beside(walked) };
                let place = place.map_err(|kind| self.fail(kind))?;
                self.machine.stack.extend(place);
            }
            Op::WalkRange(count) => {
                let start = m.stack.len() - count;
                let range = match &m.stack[start..] {
                    [first, last, options @ ..] => Range::of(first, last, options),
                    _ => Err(ErrorKind::ArgumentCount(culprit("range"))),
                };
                let place = range.map_err(|kind| self.fail(kind)).map(walk::count)?;
                let m = &mut self.machine;
                m.cut(start);
                m.stack.extend(place);
            }
            Op::Unwind { values, builders } => {
                let value = m.pop();
                m.cut(m.stack.len() - values);
                m.stack.push(value);
                m.builders.truncate(m.builders.len() - builders);
            }
            Op::Closure(function) => {
                let function = m.closure(function);
                m.stack.push(Value::Function(function));
            }
            Op::Group { group, cell } => {
                let group = &code.groups[group];
                let env = m.capture(Some(Rc::clone(&group.members)), &group.captures);
                m.make(cell, Upvalue::Group(env));
            }
            Op::DefineVar(global) => self.globals.values[global] = Some(m.pop()),
            Op::DefineFn { global, function } => {
                self.operators.values[global] = Some(Operator::Function(m.closure(function)));
            }
            Op::DefineMacro { global, function } => {
                self.operators.values[global] = Some(Operator::Macro(m.closure(function)));
            }
            Op::DefineMethod(method) => self.define_method(&code.methods[method])?,
            Op::Catch { block, target } => {
                let (name, cell) = &code.blocks[block];
                let tag = Rc::new(name.clone());
                m.make(*cell, Upvalue::Tag(Rc::clone(&tag)));
                m.catches.push(Catch {
                    tag,
                    target,
                    waiting: m.waiting.len(),
                    stack: m.stack.len(),
                    builders: m.builders.len(),
                    windows: m.windows.len(),
                });
            }
            Op::Uncatch => drop(m.catches.pop()),
            Op::Throw(access) => self.throw(access)?,
            Op::Dynamic { builtin, count, tail } => self.dispatch(&code.builtins[builtin], count, tail)?,
            Op::Spread(call) => self.spread(code.calls[call], code)?,
            Op::Sleep => {
                let seconds = m.pop();
                let duration = duration(&seconds).map_err(|kind| self.fail(kind))?;
                sleep(duration, &self.stop);
                self.machine.stack.push(Value::Empty);
            }
            Op::Print => {
                let (end, value) = (m.pop(), m.pop());
                let Value::String(end) = &end else { return Err(self.fail(ErrorKind::NotAString(culprit(&end)))) };
                if let Some(output) = &mut self.output {
                    let mut text = String::new();
                    write_text(&mut text, &value);
                    output(&(text + end));
                }
                self.machine.stack.push(value);
            }
            Op::ListStart => m.builders.push(Vec::new()),
            Op::ListPush => {
                let value = m.pop();
                m.building().push(value);
            }
            Op::ListSplice => {
                let value = m.pop();
                match &value {
                    Value::Cons(_) | Value::Empty => m.building().extend(items(&value).cloned()),
                    Value::Vector(vector) => m.building().extend(vector.values()),
                    _ => return Err(self.fail(ErrorKind::NotAListOrVector(culprit(&value)))),
                }
            }
            Op::ListEnd => {
                let parts = m.builders.pop().expect(BUILDING);
                m.stack.push(parts.into_iter().rfold(Value::Empty, |rest, first| Value::cons(first, rest, None)));
            }
            Op::CallEnd(source) => {
                let parts = m.builders.pop().expect(BUILDING);
                m.stack.push(written(parts, source));
            }
            Op::VectorEnd(source) => {
                let parts = m.builders.pop().expect(BUILDING);
                let made = match literal(&parts[1..]) {
                    Some(Ok(vector)) => Value::Vector(Rc::new(vector)),
                    Some(Err((_, kind))) => return Err(self.fail(kind)),
                    None => written(parts, source),
                };
                m.stack.push(made);
            }
            Op::TableEnd(keys) => {
                let values = m.builders.pop().expect(BUILDING);
                let mut table = Table::sized(values.len());
                for (key, value) in code.tables[keys].iter().zip(values) {
                    if let Err(kind) = table.insert(key.clone(), value) {
                        return Err(self.fail(kind));
                    }
                }
                m.stack.push(Value::Table(Rc::new(table)));
            }
            Op::Make { make, count, tail } => self.make(&code.makes[make], count, tail)?,
            Op::Path(path) => {
                let (key, base) = (m.pop(), m.pop());
                let (rest, places) = &code.paths[path];
                let keys: Vec<&Value> = iter::once(&key).chain(rest).collect();
                match along(&base, &keys) {
                    Ok(value) => m.stack.push(value),
                    Err((step, kind)) => return Err(self.fail_at(kind, places[step])),
                }
            }
            Op::Record { made_as, count } => {
                let given = m.stack.drain(m.stack.len() - count..);
                match Record::new(&code.types[made_as], given) {
                    Ok(record) => m.stack.push(Value::Record(Rc::new(record))),
                    Err(kind) => return Err(self.fail_binding(kind, true)),
                }
            }
            Op::Markers(splice) => {
                let operands = m.builders.pop().expect(BUILDING);
                m.building().extend(operands.into_iter().map(|operand| Value::marker(operand, splice)));
            }
            _ => self.bind(op, code)?,
        }
        Ok(())
    }

    fn bind(&mut self, op: &Op, code: &Code) -> Result<(), Error> {
        let m = &mut self.machine;
        match *op {
            Op::RestArgs(from) => {
                let extras = m.stack.drain(m.current.base + from..);
                let rest = extras.rfold(Value::Empty, |rest, first| Value::cons(first, rest, None));
                m.stack.push(rest);
            }
            Op::Extras(from) => {
                m.windows.push(m.extras.len());
                m.extras.extend(m.stack.drain(m.current.base + from..));
            }
            Op::Keys { keys, called } => {
                if let Err(kind) = check_keywords(m.binding(), &code.keys[keys]) {
                    return Err(self.fail_binding(kind, called));
                }
            }
            Op::Key { keyword, target } => {
                if let Some(value) = passed(m.binding(), &code.symbols[keyword]) {
                    m.stack.push(value);
                    m.current.pc = target;
                }
            }
            Op::Whole { whole, target } => {
                let given = code.wholes[whole].given(m.binding()).map_err(|kind| self.fail_binding(kind, true))?;
                if let Some(vector) = given {
                    self.machine.stack.push(vector);
                    self.machine.current.pc = target;
                }
            }
            Op::Fill(whole) => {
                let default = m.pop();
                let whole = &code.wholes[whole];
                let default = whole.default(&default).map_err(|kind| self.fail(kind))?;
                let filled = whole.filled(&default, self.machine.binding());
                let filled = filled.map_err(|kind| self.fail_binding(kind, true))?;
                self.machine.stack.push(filled);
            }
            Op::Missing(keyword) => {
                let keyword = Value::Keyword(code.symbols[keyword].clone());
                return Err(self.fail_binding(ErrorKind::NotGiven(culprit(keyword)), true));
            }
            Op::Match { required, tail, called } => {
                let value = m.pop();
                if !m.matched(&value, required, tail) {
                    return Err(self.fail_binding(ErrorKind::NoMatch(culprit(&value)), called));
                }
            }
            Op::EndKeys => m.end_keys(),
            _ => unreachable!("the loop and its other instructions run every other kind"),
        }
        Ok(())
    }

    fn throw(&mut self, access: Access) -> Result<(), Error> {
        let m = &mut self.machine;
        let value = m.pop();
        let tag = Rc::clone(m.upvalue(access).tag());
        let Some(index) = m.catches.iter().rposition(|catch| Rc::ptr_eq(&catch.tag, &tag)) else {
            return Err(self.fail(ErrorKind::BlockExited(culprit(tag.name()))));
        };
        let catch = m.catches.swap_remove(index);
        m.catches.truncate(index);
        m.unwind(&catch);
        m.stack.push(value);
        Ok(())
    }

    fn assign(&mut self, cell: &Rc<RefCell<Value>>, value: Value) {
        if matches!(
            value,
            Value::Cons(_)
                | Value::Comma(_)
                | Value::CommaAt(_)
                | Value::Function(_)
                | Value::Table(_)
                | Value::Record(_)
        ) {
            self.remember(cell);
        }
        *cell.borrow_mut() = value;
    }

    #[inline(never)]
    fn arithmetic(&mut self, operator: Operation, builtin: usize) -> Result<(), Error> {
        let result = self.machine.floats().map(|(left, right)| operator.floats(left, right));
        let Some(result) = result.filter(|result| result.is_finite()) else { return self.builtin(builtin, 2) };
        self.machine.answer(Value::Float(Float::new(result)));
        Ok(())
    }

    #[inline(never)]
    fn fold(&mut self, operator: Operation, builtin: usize, count: usize) -> Result<(), Error> {
        let m = &mut self.machine;
        let start = m.stack.len() - count;
        let Some(result) = folded(operator, &m.stack[start..]) else { return self.builtin(builtin, count) };
        m.cut(start);
        m.stack.push(result);
        Ok(())
    }

    #[inline(never)]
    fn compare(&mut self, comparison: Comparison, builtin: usize) -> Result<(), Error> {
        let Some((left, right)) = self.machine.floats() else { return self.builtin(builtin, 2) };
        self.machine.answer(truth(comparison.holds(left.total_cmp(&right))));
        Ok(())
    }

    fn builtin(&mut self, builtin: usize, count: usize) -> Result<(), Error> {
        let m = &mut self.machine;
        let start = m.stack.len() - count;
        let (builtin, name) = &m.current.code.builtins[builtin];
        match computed(*builtin, name, &mut m.stack[start..], &mut self.symbols) {
            Ok(value) => {
                m.cut(start);
                m.stack.push(value);
                Ok(())
            }
            Err(kind) => Err(self.fail(kind)),
        }
    }

    fn update(&mut self, Update { holder, builtin, count }: Update) -> Result<(), Error> {
        let start = self.machine.stack.len() - count;
        self.hold(holder, Value::Empty);
        let updated = self.builtin(builtin, count);
        self.hold(holder, self.machine.stack[start].clone());
        updated
    }

    fn hold(&mut self, holder: Holder, value: Value) {
        match holder {
            Holder::Cell(cell) => {
                let cell = Rc::clone(self.machine.cell(cell).cell());
                self.assign(&cell, value);
            }
            Holder::Captured(index) => {
                let cell = Rc::clone(self.machine.current.captured(index).cell());
                self.assign(&cell, value);
            }
            Holder::Global(global) => self.globals.values[global] = Some(value),
        }
    }

    fn make(&mut self, Make { global, plan, keywords }: &Make, count: usize, tail: bool) -> Result<(), Error> {
        let m = &mut self.machine;
        let start = m.stack.len() - count;
        let is_known = |function: &Function| {
            function.code.constructor.as_ref().is_some_and(|known| Rc::ptr_eq(known, &plan.constructor))
        };
        if matches!(&self.operators.values[*global], Some(Operator::Function(function)) if is_known(function)) {
            let made = plan.made(&m.stack[start..]).map_err(|kind| self.fail(kind))?;
            self.machine.cut(start);
            self.machine.stack.push(Value::Record(Rc::new(made)));
            return Ok(());
        }
        let values = m.stack.split_off(start);
        let pairs = keywords.iter().cloned().map(Value::Keyword).zip(values);
        m.stack.extend(pairs.flat_map(|(keyword, value)| [keyword, value]));
        match &self.operators.values[*global] {
            Some(Operator::Function(function)) => {
                let (code, env) = (Rc::clone(&function.code), function.env.clone());
                self.enter(code, env, 2 * count, tail)
            }
            _ => self.enter_method(*global, 2 * count, tail),
        }
    }

    fn enter_method(&mut self, global: usize, count: usize, tail: bool) -> Result<(), Error> {
        let Some(Operator::Methods(methods)) = &mut self.operators.values[global] else {
            return Err(self.undefined_function(global));
        };
        let start = self.machine.stack.len() - count;
        match methods.choose(&self.machine.stack[start..], &mut self.symbols) {
            Ok(function) => {
                let (code, env) = (Rc::clone(&function.code), function.env.clone());
                self.enter(code, env, count, tail)
            }
            Err(unfit) => {
                let name = self.called(self.operators.names[global].name());
                Err(self.fail(match unfit {
                    Unfit::Count => ErrorKind::ArgumentCount(name),
                    Unfit::None(types) => ErrorKind::NoMethod(name, types),
                    Unfit::Neither(clash) => ErrorKind::NeitherCloser(name, clash),
                }))
            }
        }
    }

    fn define_method(&mut self, code: &MethodCode) -> Result<(), Error> {
        let MethodCode { global, function, wanted, source } = code;
        let function = self.machine.closure(*function);
        let module = &self.modules[*source as usize];
        let name = &self.operators.names[*global];
        let loaded = module.methods.get(name).map_or(&[][..], Vec::as_slice);
        let method = Method { wanted: Rc::clone(wanted), module: Rc::clone(&module.name), function };
        let operator = &mut self.operators.values[*global];
        if !matches!(operator, Some(Operator::Methods(_))) {
            *operator = Some(Operator::Methods(Box::default()));
        }
        let Some(Operator::Methods(methods)) = operator else { unreachable!("methods were made") };
        match methods.add(method, loaded) {
            Ok(()) => Ok(()),
            Err(clash) => {
                let name = self.called(self.operators.names[*global].name());
                Err(self.fail(match clash {
                    Clash::Count(count) => ErrorKind::MethodCount(name, count),
                    Clash::Twice => ErrorKind::DefinedTwice(name),
                }))
            }
        }
    }

    fn enter_target(&mut self, target: Target, count: usize, tail: bool) -> Result<(), Error> {
        match target {
            Target::Code(code, env) => self.enter(code, env, count, tail),
            Target::Methods(global) => self.enter_method(global, count, tail),
            Target::Builtin(builtin, name) => {
                let start = self.machine.stack.len() - count;
                let arguments = &mut self.machine.stack[start..];
                let value = computed(builtin, &name, arguments, &mut self.symbols).map_err(|kind| self.fail(kind))?;
                self.machine.cut(start);
                self.machine.stack.push(value);
                Ok(())
            }
        }
    }

    #[inline]
    fn enter(&mut self, code: Rc<Code>, env: Option<Rc<Env>>, count: usize, tail: bool) -> Result<(), Error> {
        let m = &mut self.machine;
        let plain = code.cells == 0 && code.required == count;
        if !plain || m.waiting.len() >= self.depth_limit {
            return self.enter_fully(code, env, count, tail);
        }
        if tail {
            m.reuse(code, env, count);
        } else {
            let (base, cells) = (m.stack.len() - count, m.cells.len());
            m.waiting.push(m.current.suspend(code, env, base, cells));
        }
        Ok(())
    }

    fn enter_fully(&mut self, code: Rc<Code>, env: Option<Rc<Env>>, count: usize, tail: bool) -> Result<(), Error> {
        if !accepts(code.required, code.more, count) {
            return Err(self.fail(ErrorKind::ArgumentCount(self.called(code.called()))));
        }
        let cells = code.cells;
        let m = &mut self.machine;
        if tail {
            m.reuse(code, env, count);
        } else {
            if m.waiting.len() >= self.depth_limit {
                return Err(self.fail(ErrorKind::RecursionTooDeep(self.depth_limit)));
            }
            let base = m.stack.len() - count;
            m.waiting.push(m.current.suspend(code, env, base, m.cells.len()));
        }
        if cells > 0 {
            m.cells.resize(m.cells.len() + cells, None);
        }
        Ok(())
    }

    fn ask(&mut self, place: usize) -> Result<(), Error> {
        let m = &mut self.machine;
        let (function, end) = generator(m.place(place)).expect("only a generator is asked");
        let (code, env, end) = (Rc::clone(&function.code), function.env.clone(), end.clone());
        m.stack.push(Value::Symbol(end));
        self.enter(code, env, 1, false)
    }

    fn spread(&mut self, call: Op, code: &Code) -> Result<(), Error> {
        let m = &mut self.machine;
        let arguments = m.builders.pop().expect(BUILDING);
        let count = arguments.len();
        m.stack.extend(arguments);
        match call {
            Op::Global { global, tail, .. } => {
                let Some(Operator::Function(function)) = &self.operators.values[global] else {
                    return self.enter_method(global, count, tail);
                };
                let (code, env) = (Rc::clone(&function.code), function.env.clone());
                self.enter(code, env, count, tail)
            }
            Op::Local { callee, tail, .. } => {
                let (group, member) = code.callees[callee];
                let (code, env) = m.member(group, member);
                self.enter(code, Some(env), count, tail)
            }
            Op::Builtin { builtin, .. } => self.builtin(builtin, count),
            Op::Dynamic { builtin, tail, .. } => self.dispatch(&code.builtins[builtin], count, tail),
            _ => unreachable!("only a call spreads its arguments"),
        }
    }

    fn dispatch(&mut self, (builtin, name): &(Builtin, Symbol), count: usize, tail: bool) -> Result<(), Error> {
        let start = self.machine.stack.len() - count;
        if matches!(builtin, Builtin::Call)
            && let Some(quick) = self.quickly(start)
        {
            let function = self.machine.extract(start);
            return match (quick, function) {
                (Quick::Code(code, env), _) => self.enter(code, env, count - 1, tail),
                (Quick::Builtin(builtin), Value::Symbol(name)) => {
                    self.enter_target(Target::Builtin(builtin, name), count - 1, tail)
                }
                _ => unreachable!("only a name is of a built-in"),
            };
        }
        let (mut builtin, mut name) = (*builtin, name.clone());
        loop {
            if matches!(builtin, Builtin::Expand) {
                return self.expand(&name, start, tail);
            }
            if self.machine.stack.len() == start {
                return Err(self.fail(ErrorKind::ArgumentCount(culprit(name.name()))));
            }
            let function = self.machine.extract(start);
            match self.resolve(&function)? {
                Target::Builtin(next, next_name) if next.calls() => {
                    (builtin, name) = (next, next_name);
                }
                target => return self.enter_target(target, self.machine.stack.len() - start, tail),
            }
        }
    }

    fn quickly(&self, start: usize) -> Option<Quick> {
        let function = match self.machine.stack.get(start)? {
            Value::Function(function) => function,
            Value::Symbol(name) => match self.operators.get(name) {
                Some(Operator::Function(function)) => function,
                Some(_) => return None,
                None => return name.builtin().filter(|builtin| !builtin.calls()).map(Quick::Builtin),
            },
            _ => return None,
        };
        Some(Quick::Code(Rc::clone(&function.code), function.env.clone()))
    }

    fn expand(&mut self, name: &Symbol, start: usize, tail: bool) -> Result<(), Error> {
        let [form] = &self.machine.stack[start..] else {
            return Err(self.fail(ErrorKind::ArgumentCount(culprit(name.name()))));
        };
        let Value::Cons(cell) = form else { return Ok(()) };
        let Value::Symbol(operator) = &cell.first else { return Ok(()) };
        let (cell, operator) = (Rc::clone(cell), operator.clone());
        let written = cell.position.map(|at| at.source);
        let source = written.or(self.expanding).unwrap_or_else(|| self.calling());
        let Ok(operator) = self.operator_name(&operator, source) else { return Ok(()) };
        let Some(Operator::Macro(function)) = self.operators.get(&operator) else { return Ok(()) };
        let arguments: Vec<Value> = items(&cell.rest).cloned().collect();
        let (code, env, count) = (Rc::clone(&function.code), function.env.clone(), arguments.len());
        self.machine.stack.truncate(start);
        self.machine.stack.extend(arguments);
        self.enter(code, env, count, tail)
    }

    fn resolve(&mut self, function: &Value) -> Result<Target, Error> {
        let name = match function {
            Value::Function(function) => return Ok(Target::Code(Rc::clone(&function.code), function.env.clone())),
            Value::Symbol(name) => name,
            _ => return Err(self.fail(ErrorKind::NotAFunction(culprit(function)))),
        };
        if let Some(target) = self.global(name) {
            return Ok(target);
        }
        let core = self.operator_name(name, PRELUDE).map_err(|kind| self.fail(kind))?;
        self.global(&core).ok_or_else(|| {
            let own = modules::split(name.name()).is_some() || !self.symbols.holds(name);
            let name = if own { self.called(name.name()) } else { culprit(modules::full(CORE, name.name())) };
            self.fail(ErrorKind::UndefinedFunction(name))
        })
    }

    fn global(&self, name: &Symbol) -> Option<Target> {
        match self.operators.get(name) {
            Some(Operator::Function(function)) => {
                return Some(Target::Code(Rc::clone(&function.code), function.env.clone()));
            }
            Some(Operator::Methods(_)) => return self.operators.find(name).map(Target::Methods),
            _ => {}
        }
        name.builtin().map(|builtin| Target::Builtin(builtin, name.clone()))
    }
}

fn accepts(required: usize, more: bool, count: usize) -> bool {
    count == required || (more && count > required)
}

pub(crate) fn passed(arguments: &[Value], keyword: &Symbol) -> Option<Value> {
    arguments.as_chunks().0.iter().find_map(|[key, value]| match key {
        Value::Keyword(key) if key == keyword => Some(value.clone()),
        _ => None,
    })
}

fn check_keywords(extra: &[Value], keys: &[Symbol]) -> Result<(), ErrorKind> {
    let (pairs, odd) = extra.as_chunks();
    for (index, [argument, _]) in pairs.iter().enumerate() {
        let Value::Keyword(keyword) = argument else { return Err(ErrorKind::NotAKeyword(culprit(argument))) };
        if !keys.contains(keyword) {
            return Err(ErrorKind::UnknownKeyword(culprit(argument)));
        }
        if passed(pairs[..index].as_flattened(), keyword).is_some() {
            return Err(ErrorKind::GivenTwice(culprit(argument)));
        }
    }
    match odd {
        [keyword @ Value::Keyword(_)] => Err(ErrorKind::NoKeywordValue(culprit(keyword))),
        [other, ..] => Err(ErrorKind::NotAKeyword(culprit(other))),
        [] => Ok(()),
    }
}

fn written(parts: Vec<Value>, source: u32) -> Value {
    let mut parts = parts.into_iter();
    let first = parts.next().expect("a form is built with its operator");
    let rest = parts.rfold(Value::Empty, |rest, first| Value::cons(first, rest, None));
    Value::cons(first, rest, Some(Position::start(source)))
}
