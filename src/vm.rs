use std::cell::RefCell;
use std::mem;
use std::rc::Rc;
use std::sync::atomic::Ordering;

use crate::analyzer::elements;
use crate::builtins::{Builtin, compute, truth};
use crate::code::{Access, Code, Env, Op, Upvalue};
use crate::error::{Error, ErrorKind, Position};
use crate::printer::culprit;
use crate::value::{Function, Symbol, Value};
use crate::{Interpreter, Operator};

const RUNNING: &str = "a frame runs while the machine steps";
const OPERAND: &str = "the compiler counted the operands";
const BUILDING: &str = "a template is being filled";
const BINDING: &str = "arguments are being bound";
const MADE: &str = "a cell is made before it is used";

#[derive(Default)]
pub(crate) struct Machine {
    stack: Vec<Value>,
    cells: Vec<Option<Upvalue>>,
    frames: Vec<Frame>,
    catches: Vec<Catch>,
    builders: Vec<Vec<Value>>,
    arguments: Vec<Vec<Value>>,
}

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
    frames: usize,
    stack: usize,
    builders: usize,
    arguments: usize,
}

enum Target {
    Code(Rc<Code>, Option<Rc<Env>>),
    Builtin(Builtin, Symbol),
}

impl Frame {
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

impl Machine {
    fn frame(&self) -> &Frame {
        self.frames.last().expect(RUNNING)
    }

    fn frame_mut(&mut self) -> &mut Frame {
        self.frames.last_mut().expect(RUNNING)
    }

    fn pop(&mut self) -> Value {
        self.stack.pop().expect(OPERAND)
    }

    fn top(&self) -> &Value {
        self.stack.last().expect(OPERAND)
    }

    fn cell(&self, cell: usize) -> &Upvalue {
        self.cells[self.frame().cells + cell].as_ref().expect(MADE)
    }

    fn make(&mut self, cell: usize, upvalue: Upvalue) {
        let cell = self.frame().cells + cell;
        self.cells[cell] = Some(upvalue);
    }

    fn building(&mut self) -> &mut Vec<Value> {
        self.builders.last_mut().expect(BUILDING)
    }

    fn binding(&mut self) -> &mut Vec<Value> {
        self.arguments.last_mut().expect(BINDING)
    }

    fn integers(&self) -> Option<(i64, i64)> {
        match self.stack.last_chunk() {
            Some(&[Value::Integer(left), Value::Integer(right)]) => Some((left, right)),
            _ => None,
        }
    }

    fn replace_pair(&mut self, value: Value) {
        self.stack.pop();
        *self.stack.last_mut().expect(OPERAND) = value;
    }

    fn upvalue(&self, access: Access) -> Upvalue {
        match access {
            Access::Cell(cell) => self.cell(cell).clone(),
            Access::Own => Upvalue::Group(Rc::clone(self.frame().env.as_ref().expect("a local function has a group"))),
            Access::Captured(index) => self.frame().captured(index).clone(),
        }
    }

    fn capture(&self, members: Option<Rc<[Rc<Code>]>>, captures: &[Access]) -> Rc<Env> {
        Rc::new(Env { members, upvalues: captures.iter().map(|&access| self.upvalue(access)).collect() })
    }

    fn closure(&self, function: usize) -> Rc<Function> {
        let nested = &self.frame().code.functions[function];
        let env = (!nested.captures.is_empty()).then(|| self.capture(None, &nested.captures));
        Rc::new(Function { code: Rc::clone(&nested.code), env })
    }

    fn member(&self, group: Access, member: usize) -> Target {
        let env = Rc::clone(self.upvalue(group).group());
        let members = env.members.as_ref().expect("a group has its members");
        Target::Code(Rc::clone(&members[member]), Some(env))
    }

    fn unwind(&mut self, catch: &Catch) {
        self.frames.truncate(catch.frames);
        self.stack.truncate(catch.stack);
        self.builders.truncate(catch.builders);
        self.arguments.truncate(catch.arguments);
        let frame = self.frame_mut();
        frame.pc = catch.target;
        let cells = frame.cells + frame.code.cells;
        self.cells.truncate(cells);
    }
}

impl Interpreter {
    pub(crate) fn run(&mut self, code: Rc<Code>) -> Result<Value, Error> {
        let machine = &mut self.machine;
        machine.cells.resize(code.cells, None);
        machine.frames.push(Frame { code, env: None, pc: 0, base: 0, cells: 0, tail_called: None });
        let result = self.steps();
        let machine = &mut self.machine;
        machine.frames.clear();
        machine.stack.clear();
        machine.cells.clear();
        machine.catches.clear();
        machine.builders.clear();
        machine.arguments.clear();
        result
    }

    pub(crate) fn call(&mut self, function: &Rc<Function>, arguments: &[&Value], at: Position) -> Result<Value, Error> {
        let name = self.symbols.intern("call");
        self.run(Rc::new(Code::calling(function, arguments, name, at)))
    }

    fn fail(&self, kind: ErrorKind) -> Error {
        self.fail_at(kind, self.machine.frame().at())
    }

    fn fail_binding(&self, kind: ErrorKind) -> Error {
        let frames = &self.machine.frames;
        self.fail_at(kind, self.machine.frame().tail_called.unwrap_or_else(|| frames[frames.len() - 2].at()))
    }

    fn fail_at(&self, kind: ErrorKind, at: Position) -> Error {
        let frames = self.machine.frames.iter().rev();
        let callers = frames.clone().skip(1).map(|caller| Some(caller.at()));
        let calls = frames.zip(callers).flat_map(|(frame, caller)| [frame.tail_called, caller]);
        calls.flatten().fold(kind.at(at), Error::called_from)
    }

    fn undefined_variable(&self, global: usize) -> Error {
        self.fail(ErrorKind::UndefinedVariable(culprit(self.globals.names[global].name())))
    }

    fn steps(&mut self) -> Result<Value, Error> {
        loop {
            let m = &mut self.machine;
            let frame = m.frames.last_mut().expect(RUNNING);
            let (op, base) = (frame.code.ops[frame.pc], frame.base);
            frame.pc += 1;
            if self.stop.load(Ordering::Relaxed) {
                self.stop.store(false, Ordering::Relaxed);
                return Err(self.fail(ErrorKind::Stopped));
            }
            match op {
                Op::Constant(index) => {
                    let value = frame.code.constants[index].clone();
                    m.stack.push(value);
                }
                Op::Get(slot) => {
                    let value = m.stack[base + slot].clone();
                    m.stack.push(value);
                }
                Op::GetCell(cell) => {
                    let value = m.cell(cell).cell().borrow().clone();
                    m.stack.push(value);
                }
                Op::GetCaptured(index) => {
                    let value = frame.captured(index).cell().borrow().clone();
                    m.stack.push(value);
                }
                Op::GetGlobal(global) => match &self.globals.values[global] {
                    Some(value) => m.stack.push(value.clone()),
                    None => return Err(self.undefined_variable(global)),
                },
                Op::Set(slot) => m.stack[base + slot] = m.top().clone(),
                Op::SetCell(cell) => {
                    let cell = Rc::clone(m.cell(cell).cell());
                    self.assign(&cell);
                }
                Op::SetCaptured(index) => {
                    let cell = Rc::clone(frame.captured(index).cell());
                    self.assign(&cell);
                }
                Op::SetGlobal(global) => match &mut self.globals.values[global] {
                    Some(variable) => *variable = m.top().clone(),
                    None => return Err(self.undefined_variable(global)),
                },
                Op::MakeCell { slot, cell } => {
                    let value = mem::replace(&mut m.stack[base + slot], Value::Empty);
                    m.make(cell, Upvalue::Cell(Rc::new(RefCell::new(value))));
                }
                Op::Pop => drop(m.pop()),
                Op::Jump(target) => frame.pc = target,
                Op::JumpIfFalse(target) => {
                    if matches!(m.stack.pop().expect(OPERAND), Value::False) {
                        frame.pc = target;
                    }
                }
                Op::Unwind { values, builders } => {
                    let value = m.pop();
                    m.stack.truncate(m.stack.len() - values);
                    m.stack.push(value);
                    m.builders.truncate(m.builders.len() - builders);
                }
                Op::Closure(function) => {
                    let function = m.closure(function);
                    m.stack.push(Value::Function(function));
                }
                Op::Group { group, cell } => {
                    let code = Rc::clone(&frame.code);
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
                Op::Catch { block, target } => {
                    let (name, cell) = &frame.code.blocks[block];
                    let (tag, cell) = (Rc::new(name.clone()), *cell);
                    m.make(cell, Upvalue::Tag(Rc::clone(&tag)));
                    m.catches.push(Catch {
                        tag,
                        target,
                        frames: m.frames.len(),
                        stack: m.stack.len(),
                        builders: m.builders.len(),
                        arguments: m.arguments.len(),
                    });
                }
                Op::Uncatch => drop(m.catches.pop()),
                Op::Throw(access) => {
                    let value = m.pop();
                    let tag = Rc::clone(m.upvalue(access).tag());
                    let Some(index) = m.catches.iter().rposition(|catch| Rc::ptr_eq(&catch.tag, &tag)) else {
                        return Err(self.fail(ErrorKind::BlockExited(culprit(tag.name()))));
                    };
                    let catch = m.catches.swap_remove(index);
                    m.catches.truncate(index);
                    m.unwind(&catch);
                    m.stack.push(value);
                }
                Op::ListStart => m.builders.push(Vec::new()),
                Op::ListPush => {
                    let value = m.pop();
                    m.building().push(value);
                }
                Op::ListSplice => {
                    let list = m.pop();
                    let Some(spliced) = elements(&list) else {
                        return Err(self.fail(ErrorKind::NotAList(culprit(&list))));
                    };
                    m.building().extend(spliced.into_iter().cloned());
                }
                Op::ListEnd => {
                    let mut parts = m.builders.pop().expect(BUILDING);
                    let tail = parts.pop().expect("a template's last part gives one value");
                    m.stack.push(parts.into_iter().rfold(tail, |cdr, car| Value::cons(car, cdr, None)));
                }
                Op::Markers(splice) => {
                    let operands = m.builders.pop().expect(BUILDING);
                    m.building().extend(operands.into_iter().map(|operand| Value::marker(operand, splice)));
                }
                Op::Arithmetic { operator, builtin } => {
                    match m.integers().and_then(|(left, right)| operator.integers(left, right)) {
                        Some(result) => m.replace_pair(Value::Integer(result)),
                        None => self.builtin(builtin, 2)?,
                    }
                }
                Op::Compare { comparison, builtin } => match m.integers() {
                    Some((left, right)) => m.replace_pair(truth(comparison.integers(left, right))),
                    None => self.builtin(builtin, 2)?,
                },
                Op::Builtin { builtin, count } => self.builtin(builtin, count)?,
                Op::Global { global, count, tail } => {
                    let Some(Operator::Function(function)) = &self.operators.values[global] else {
                        let name = culprit(self.operators.names[global].name());
                        return Err(self.fail(ErrorKind::UndefinedFunction(name)));
                    };
                    let (code, env) = (Rc::clone(&function.code), function.env.clone());
                    self.enter(code, env, count, tail)?;
                }
                Op::Local { callee, count, tail } => {
                    let (group, member) = frame.code.callees[callee];
                    let target = m.member(group, member);
                    self.enter_target(target, count, tail)?;
                }
                Op::Dynamic { site, count, tail } => self.dispatch(site, count, tail)?,
                Op::Return => {
                    let value = m.pop();
                    let frame = m.frames.pop().expect(RUNNING);
                    m.stack.truncate(frame.base);
                    m.cells.truncate(frame.cells);
                    if m.frames.is_empty() {
                        return Ok(value);
                    }
                    m.stack.push(value);
                }
                Op::Arity { required, more } => {
                    if !accepts(required, more, m.binding().len()) {
                        let name = frame_name(self.machine.frame());
                        return Err(self.fail_binding(ErrorKind::ArgumentCount(culprit(name))));
                    }
                }
                Op::Arg(index) => {
                    let value = mem::replace(&mut m.binding()[index], Value::Empty);
                    m.stack.push(value);
                }
                Op::Rest(from) => {
                    let rest = Value::list(&m.binding()[from..]);
                    m.stack.push(rest);
                }
                Op::Keys { from, keys } => {
                    let code = Rc::clone(&frame.code);
                    m.binding().drain(..from);
                    if let Err(kind) = check_keywords(m.binding(), &code.keys[keys]) {
                        return Err(self.fail_binding(kind));
                    }
                }
                Op::Key { keyword, target } => {
                    let keyword = frame.code.symbols[keyword].clone();
                    if let Some(value) = passed(m.binding(), &keyword) {
                        m.stack.push(value);
                        m.frame_mut().pc = target;
                    }
                }
                Op::EnterList => {
                    let list = m.pop();
                    let Some(parts) = elements(&list) else {
                        return Err(self.fail_binding(ErrorKind::NotAList(culprit(&list))));
                    };
                    m.arguments.push(parts.into_iter().cloned().collect());
                }
                Op::LeaveList | Op::EndArgs => drop(m.arguments.pop()),
            }
        }
    }

    fn assign(&mut self, cell: &Rc<RefCell<Value>>) {
        let value = self.machine.top().clone();
        if matches!(value, Value::Cons(_) | Value::Comma(_) | Value::CommaAt(_) | Value::Function(_)) {
            self.remember(cell);
        }
        *cell.borrow_mut() = value;
    }

    fn builtin(&mut self, builtin: usize, count: usize) -> Result<(), Error> {
        let m = &mut self.machine;
        let start = m.stack.len() - count;
        let (builtin, name) = &m.frames.last().expect(RUNNING).code.builtins[builtin];
        match compute(*builtin, name, &m.stack[start..], &mut self.symbols) {
            Ok(value) => {
                m.stack.truncate(start);
                m.stack.push(value);
                Ok(())
            }
            Err(kind) => Err(self.fail(kind)),
        }
    }

    fn enter_target(&mut self, target: Target, count: usize, tail: bool) -> Result<(), Error> {
        match target {
            Target::Code(code, env) => self.enter(code, env, count, tail),
            Target::Builtin(builtin, name) => {
                let start = self.machine.stack.len() - count;
                let computed = compute(builtin, &name, &self.machine.stack[start..], &mut self.symbols);
                let value = computed.map_err(|kind| self.fail(kind))?;
                self.machine.stack.truncate(start);
                self.machine.stack.push(value);
                Ok(())
            }
        }
    }

    fn enter(&mut self, code: Rc<Code>, env: Option<Rc<Env>>, count: usize, tail: bool) -> Result<(), Error> {
        if !accepts(code.required, code.more, count) {
            let name = code.name.as_ref().map_or("lambda", Symbol::name);
            return Err(self.fail(ErrorKind::ArgumentCount(culprit(name))));
        }
        let (cells, direct) = (code.cells, code.direct);
        let m = &mut self.machine;
        let mut base = m.stack.len() - count;
        if tail {
            let frame = m.frames.last_mut().expect(RUNNING);
            m.stack.drain(frame.base..base);
            m.cells.truncate(frame.cells);
            base = frame.base;
            frame.tail_called = Some(frame.at());
            (frame.code, frame.env, frame.pc) = (code, env, 0);
        } else {
            if m.frames.len() > self.depth_limit {
                return Err(self.fail(ErrorKind::RecursionTooDeep(self.depth_limit)));
            }
            m.frames.push(Frame { code, env, pc: 0, base, cells: m.cells.len(), tail_called: None });
        }
        m.cells.resize(m.cells.len() + cells, None);
        if !direct {
            m.arguments.push(m.stack.split_off(base));
        }
        Ok(())
    }

    fn dispatch(&mut self, site: usize, count: usize, tail: bool) -> Result<(), Error> {
        let code = Rc::clone(&self.machine.frame().code);
        let site = &code.sites[site];
        let (mut builtin, mut name) = (site.builtin, site.name.clone());
        let start = self.machine.stack.len() - count;
        loop {
            let spreads = matches!(builtin, Builtin::Apply);
            if self.machine.stack.len() - start < 1 + usize::from(spreads) {
                return Err(self.fail(ErrorKind::ArgumentCount(culprit(name.name()))));
            }
            let function = self.machine.stack.remove(start);
            let target = self.resolve(&function, &site.locals)?;
            if spreads {
                let list = self.machine.pop();
                let Some(spread) = elements(&list) else {
                    return Err(self.fail(ErrorKind::NotAList(culprit(&list))));
                };
                self.machine.stack.extend(spread.into_iter().cloned());
            }
            match target {
                Target::Builtin(next @ (Builtin::Call | Builtin::Apply), next_name) => {
                    (builtin, name) = (next, next_name);
                }
                target => return self.enter_target(target, self.machine.stack.len() - start, tail),
            }
        }
    }

    fn resolve(&self, function: &Value, locals: &[(Symbol, Access, usize)]) -> Result<Target, Error> {
        let name = match function {
            Value::Function(function) => return Ok(Target::Code(Rc::clone(&function.code), function.env.clone())),
            Value::Symbol(name) => name,
            _ => return Err(self.fail(ErrorKind::NotAFunction(culprit(function)))),
        };
        if let Some(&(_, group, member)) = locals.iter().rev().find(|(local, ..)| local == name) {
            return Ok(self.machine.member(group, member));
        }
        if let Some(Operator::Function(function)) = self.operators.get(name) {
            return Ok(Target::Code(Rc::clone(&function.code), function.env.clone()));
        }
        match Builtin::named(name.name()) {
            Some(builtin) => Ok(Target::Builtin(builtin, name.clone())),
            None => Err(self.fail(ErrorKind::UndefinedFunction(culprit(name.name())))),
        }
    }
}

fn frame_name(frame: &Frame) -> &str {
    frame.code.name.as_ref().map_or("lambda", Symbol::name)
}

fn accepts(required: usize, more: bool, count: usize) -> bool {
    count == required || (more && count > required)
}

fn passed(arguments: &[Value], keyword: &Symbol) -> Option<Value> {
    arguments.as_chunks().0.iter().find_map(|[key, value]| match key {
        Value::Keyword(key) if key == keyword => Some(value.clone()),
        _ => None,
    })
}

fn check_keywords(extra: &[Value], keys: &[Symbol]) -> Result<(), ErrorKind> {
    let mut extra = extra.iter();
    while let Some(argument) = extra.next() {
        let kind = match (argument, extra.next()) {
            (Value::Keyword(keyword), Some(_)) if keys.contains(keyword) => continue,
            (Value::Keyword(_), Some(_)) => ErrorKind::UnknownKeyword,
            (Value::Keyword(_), None) => ErrorKind::NoKeywordValue,
            _ => ErrorKind::NotAKeyword,
        };
        return Err(kind(culprit(argument)));
    }
    Ok(())
}
