use std::borrow::Cow;
use std::fmt::Write as _;
use std::sync::atomic::{AtomicBool, Ordering};
use std::{iter, mem};

use crate::builtins::{
    self, Builtin, Comparison, Operator as Operation, Range, equal, equal_atoms, of_type, same_strings, truth,
};
use crate::change::computed;
use crate::code::{
    Access, Block, Called, Case, Cell, Code, Cold, Env, Holder, Lend, Local, Make, Members, MethodCode, Op, Path, Role,
    Row, Side, Slot, Slow, Tail, Typed, Update, Upvalue, Within, read_cell,
};
use crate::error::{self, Data, Error, ErrorKind, Fault, HOST_CALL, Position, TOP_LEVEL, framed, home, located};
use crate::layout::{Counted, List, Site, Words};
use crate::made::{self, Made, made};
use crate::mappings;
use crate::methods::{Clash, Method, Methods, Unfit};
use crate::modules;
use crate::numbers::{Precision, folded, is_integer, reckoned, step, widened};
use crate::path::{self, along};
use crate::printer::{Viewing, culprit, shown_print};
use crate::process;
use crate::reader::reads_as_symbol;
use crate::record::Record;
use crate::sets::filled;
use crate::sleep::{duration, sleep};
use crate::stack::{Raised, Stack, Window};
use crate::standard::StandardStream;
use crate::stepping;
use crate::strings::{Pieces, text_into};
use crate::table::Table;
use crate::tracing::{Closed, Open};
use crate::urandom;
use crate::value::{Cons, Float, Function, Global, Inside, Runs, Symbol, Symbols, Value};
use crate::vector::{Vector, element_at};
use crate::walk::{self, PLACE, Place, advance, beside, generator, pair, start};
use crate::{Interpreter, Printed};

const OPERAND: &str = "the compiler counted the operands";
const BUILDING: &str = "a template is being filled";
const BINDING: &str = "arguments are being bound";
const MADE: &str = "a cell is made before it is used";

#[derive(Default)]
pub(crate) struct Machine {
    pub(crate) stack: Stack,
    pub(crate) cells: Vec<Option<Upvalue>>,
    pub(crate) current: Frame,
    pub(crate) waiting: Vec<Frame>,
    pub(crate) catches: Vec<Catch>,
    pub(crate) builders: Vec<Vec<Value>>,
    extras: Vec<Value>,
    pub(crate) windows: Vec<usize>,
    pub(crate) kept: Vec<Kept>,
    pub(crate) kept_values: Vec<Value>,
    pub(crate) resume: Option<Resume>,
    pub(crate) watched: usize,
    pub(crate) profiling: bool,
    ticks: u32,
    pub(crate) opened: Vec<Open>,
    pub(crate) closed: Vec<Closed>,
}

#[derive(Default)]
pub(crate) struct Frame {
    pub(crate) code: Counted<Code>,
    pub(crate) env: Option<Counted<Env>>,
    pub(crate) pc: usize,
    pub(crate) base: usize,
    pub(crate) cells: usize,
    pub(crate) tail_called: Option<Position>,
    pub(crate) owed: Vec<(Counted<Code>, Position)>,
}

pub(crate) struct Catch {
    pub(crate) tag: Option<Counted<Symbol>>,
    pub(crate) region: Option<Box<Region>>,
    pub(crate) mark: Mark,
}

impl Catch {
    fn catches(&self, stopped: bool) -> bool {
        self.tag.is_none() && (!stopped || self.region.is_some())
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Mark {
    target: usize,
    pub(crate) waiting: usize,
    stack: usize,
    builders: usize,
    windows: usize,
    opened: usize,
}

#[derive(Default)]
pub(crate) struct Region {
    deferred: Vec<Value>,
    pub(crate) pending: Option<Pending>,
}

pub(crate) enum Pending {
    Value,
    Error(Error),
    Return(Counted<Symbol>, Value, Option<Position>),
    Leave(usize, Leaving),
}

pub(crate) enum Leaving {
    Return(Value),
    Retry(Option<Target>, Vec<Value>),
}

pub(crate) struct Kept {
    pub(crate) depth: usize,
    pub(crate) start: usize,
    pub(crate) count: Option<usize>,
    pub(crate) builders: usize,
    pub(crate) windows: usize,
}

pub(crate) enum Resume {
    Enter(Counted<Code>, Option<Counted<Env>>, usize, bool),
    At(usize),
    Call { global: usize, count: usize, tail: bool, sited: bool },
}

#[derive(Default)]
pub(crate) struct Carried {
    next: u64,
    pub(crate) held: Vec<(u64, Value)>,
    escaped: Option<u64>,
    pinned: Vec<u64>,
}

impl Carried {
    fn hold(&mut self, data: Value) -> u64 {
        let ticket = self.next;
        self.next += 1;
        self.held.push((ticket, data));
        ticket
    }

    fn data(&self, ticket: u64) -> Option<&Value> {
        self.held.iter().find(|(held, _)| *held == ticket).map(|(_, data)| data)
    }

    pub(crate) fn release(&mut self, ticket: Option<u64>) {
        if let Some(ticket) = ticket {
            self.held.retain(|(held, _)| *held != ticket);
        }
    }

    fn settle(&mut self, escaping: Option<&Error>) {
        if let Some(error) = escaping {
            self.escaped = error.held();
        }
        let (escaped, pinned) = (self.escaped, &self.pinned);
        self.held.retain(|(held, _)| Some(*held) == escaped || pinned.contains(held));
    }

    pub(crate) fn pin(&mut self, ticket: Option<u64>) {
        self.pinned.extend(ticket);
    }

    pub(crate) fn unpin(&mut self, ticket: Option<u64>) {
        if let Some(ticket) = ticket
            && let Some(at) = self.pinned.iter().rposition(|pinned| *pinned == ticket)
        {
            self.pinned.remove(at);
        }
    }
}

pub(crate) enum Target {
    Code(Counted<Code>, Option<Counted<Env>>),
    Builtin(Builtin, Symbol),
    Methods(usize),
}

enum Quick {
    Code(Counted<Code>, Option<Counted<Env>>),
    Builtin(Builtin),
    Walk(Counted<Function>),
}

impl Frame {
    #[inline]
    fn suspend(&mut self, code: Counted<Code>, env: Option<Counted<Env>>, base: usize, cells: usize) -> Self {
        Self {
            code: mem::replace(&mut self.code, code),
            env: mem::replace(&mut self.env, env),
            pc: mem::replace(&mut self.pc, 0),
            base: mem::replace(&mut self.base, base),
            cells: mem::replace(&mut self.cells, cells),
            tail_called: self.tail_called.take(),
            owed: mem::take(&mut self.owed),
        }
    }

    #[inline]
    pub(crate) fn resume(&mut self, caller: Self) {
        let Self { code, env, pc, base, cells, tail_called, owed } = caller;
        (self.code, self.env, self.pc) = (code, env, pc);
        (self.base, self.cells, self.tail_called, self.owed) = (base, cells, tail_called, owed);
    }

    pub(crate) fn at(&self) -> Position {
        self.code.positions[self.pc - 1]
    }

    #[cold]
    fn owe(&mut self, at: Position) {
        let kind = |code: &Code| code.result.get().map(|&typed| code.typed[typed].kind().clone());
        let owing = kind(&self.code);
        if let Some(paid) = self.owed.iter().position(|(code, _)| kind(code) == owing) {
            self.owed.remove(paid);
        }
        self.owed.push((Counted::clone(&self.code), at));
    }

    fn captured(&self, index: usize) -> &Upvalue {
        &Counted::parts(self.env.as_ref().expect("code that reads captures has them"))[index]
    }
}

impl Upvalue {
    fn cell(&self) -> &Counted<Cell> {
        match self {
            Self::Cell(cell) => cell,
            _ => unreachable!("a variable is captured as its cell"),
        }
    }

    fn group(&self) -> &Counted<Env> {
        match self {
            Self::Group(env) => env,
            _ => unreachable!("a local function is captured as its group"),
        }
    }

    fn tag(&self) -> &Counted<Symbol> {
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
        self.stack.pop()
    }

    #[inline]
    fn cut(&mut self, length: usize) {
        self.stack.truncate(length);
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

    pub(crate) fn end_keys(&mut self) {
        self.extras.truncate(self.windows.pop().expect(BINDING));
    }

    #[expect(clippy::disallowed_methods, reason = "a pattern takes as many elements as it names")]
    fn matched_vector(&mut self, value: &Value, required: usize, tail: Tail) -> bool {
        let Some(vector) = value.as_vector() else { return false };
        let length = vector.length();
        let fits = if tail == Tail::None { length == required } else { length >= required };
        if fits {
            self.stack.extend(vector.values().take(required));
            if tail == Tail::Rest {
                self.stack.push(Value::vector(vector.sliced(required, length)));
            }
        }
        fits
    }

    fn walked(&mut self, function: &Function) {
        let Runs::Walk(walk) = &function.runs else { unreachable!("only a walker walks") };
        let end = self.pop();
        let item = advance(&mut walk.borrow_mut());
        self.stack.push(item.unwrap_or(end));
    }

    fn matched_table(&mut self, value: &Value, keys: &[Value]) -> bool {
        let start = self.stack.len();
        for key in keys {
            let found = match value {
                Value::Table(stamp, table) => table.lookup(*stamp, key).ok().flatten(),
                Value::Record(record) => record.get(key).ok(),
                _ => None,
            };
            let Some(found) = found else {
                self.cut(start);
                return false;
            };
            self.stack.push(found);
        }
        true
    }

    fn matched(&mut self, value: &Value, required: usize, tail: Tail) -> Result<bool, Fault> {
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
                let extras = match stepping::items(rest).owned() {
                    Ok(extras) => extras,
                    Err(stopped) => {
                        self.cut(start);
                        return Err(stopped.into());
                    }
                };
                self.windows.push(self.extras.len());
                self.extras.extend(extras);
            }
        }
        Ok(fits)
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
        let [left, right] = self.stack.last_chunk()?;
        float_pair(left, right)
    }

    #[inline]
    fn reckoned(&self) -> Option<(f64, f64, Precision)> {
        let [left, right] = self.stack.last_chunk()?;
        reckoned(left, right)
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
    fn reuse(&mut self, code: Counted<Code>, env: Option<Counted<Env>>, count: usize) {
        let (to, from) = (self.current.base, self.stack.len() - count);
        for index in 0..count {
            self.stack.swap(to + index, from + index);
        }
        self.cut(to + count);
        if self.cells.len() > self.current.cells {
            self.cells.truncate(self.current.cells);
        }
        let at = self.current.at();
        if !at.in_core() {
            self.current.tail_called = Some(at);
        }
        if self.current.code.result.get().is_some() {
            self.current.owe(at);
        }
        (self.current.code, self.current.env, self.current.pc) = (code, env, 0);
    }

    fn upvalue(&self, access: Access) -> Upvalue {
        match access {
            Access::Cell(cell) => self.cell(cell).clone(),
            Access::Own => {
                Upvalue::Group(Counted::clone(self.current.env.as_ref().expect("a local function has a group")))
            }
            Access::Captured(index) => self.current.captured(index).clone(),
        }
    }

    fn capture(&self, members: Option<Counted<Members>>, captures: &[Access]) -> Counted<Env> {
        Counted::made(Env { members }, captures.iter().map(|&access| self.upvalue(access)), &[])
    }

    fn closed(&self, function: usize) -> (Counted<Code>, Option<Counted<Env>>) {
        let nested = &self.current.code.functions[function];
        let env = (!nested.captures.is_empty()).then(|| self.capture(None, &nested.captures));
        (Counted::clone(&nested.code), env)
    }

    fn closure(&self, function: usize) -> Counted<Function> {
        let (code, env) = self.closed(function);
        made(Made::Fn);
        Counted::new(Function { code, env, generator: false, runs: Runs::Code })
    }

    fn member(&self, group: Access, member: usize) -> (Counted<Code>, Counted<Env>) {
        let env = Counted::clone(self.upvalue(group).group());
        let members = env.members.as_ref().expect("a group has its members");
        (Counted::clone(&Counted::parts(members)[member]), env)
    }

    #[inline(never)]
    fn open(&mut self, tag: Option<Counted<Symbol>>, region: Option<Box<Region>>, target: usize) {
        let (waiting, stack, builders, windows) =
            (self.waiting.len(), self.stack.len(), self.builders.len(), self.windows.len());
        let mark = Mark { target, waiting, stack, builders, windows, opened: self.opened.len() };
        self.catches.push(Catch { tag, region, mark });
    }

    fn region(&mut self) -> &mut Region {
        let open = self.catches.iter_mut().rev().find_map(|catch| catch.region.as_deref_mut());
        open.expect("a body that defers is open")
    }

    pub(crate) fn deferring(&mut self, open: usize, pending: Pending) -> Option<Pending> {
        self.catches.truncate(open + 1);
        let mark = self.catches[open].mark;
        self.unwind(mark);
        self.stack.push(Value::Empty);
        let region = self.catches[open].region.as_deref_mut().expect("a region is open");
        let stopping = matches!(&region.pending, Some(Pending::Error(error)) if ends(error));
        let stops = matches!(&pending, Pending::Error(error) if error.kind() == ErrorKind::Stopped);
        if stops || !stopping { region.pending.replace(pending) } else { Some(pending) }
    }

    fn unwind(&mut self, catch: Mark) {
        let mut used = self.current.base + self.current.code.deepest;
        while self.waiting.len() > catch.waiting
            && let Some(caller) = self.waiting.pop()
        {
            self.current = caller;
            used = used.max(self.current.base + self.current.code.deepest);
        }
        self.stack.clear_above(catch.stack, used);
        self.builders.truncate(catch.builders);
        while self.windows.len() > catch.windows {
            self.end_keys();
        }
        self.current.pc = catch.target;
        self.cells.truncate(self.current.cells + self.current.code.cells);
        self.forget_kept();
        if self.opened.len() > catch.opened {
            self.close_above(catch.opened);
        }
    }

    #[inline]
    fn forget_kept(&mut self) {
        if self.watched > self.waiting.len() {
            self.forget(self.waiting.len() + 1, None);
        }
    }

    #[inline]
    fn returned(&mut self, value: &Value) {
        if self.watched > self.waiting.len() {
            self.forget(self.waiting.len() + 1, Some(value));
        }
    }

    #[cold]
    pub(crate) fn forget(&mut self, depth: usize, returned: Option<&Value>) {
        self.drop_kept(depth);
        self.close_open(depth, returned);
        self.rewatch();
    }

    #[cold]
    pub(crate) fn drop_kept(&mut self, depth: usize) {
        while let Some(kept) = self.kept.pop_if(|kept| kept.depth >= depth) {
            self.kept_values.truncate(kept.start);
        }
        self.rewatch();
    }

    pub(crate) fn rewatch(&mut self) {
        if self.profiling {
            self.watched = usize::MAX;
            return;
        }
        let kept = self.kept.last().map_or(0, |kept| kept.depth);
        self.watched = kept.max(self.opened.last().map_or(0, |open| open.depth));
    }

    fn keep(&mut self, code: &Code, count: usize, tail: bool) {
        let depth = self.waiting.len() + usize::from(!tail);
        self.drop_kept(depth);
        let start = self.kept_values.len();
        let keeps = !code.in_core();
        if keeps {
            let top = self.stack.len();
            self.kept_values.extend(self.stack[top - count..top].iter().cloned());
        }
        let (builders, windows) = (self.builders.len(), self.windows.len());
        self.kept.push(Kept { depth, start, count: keeps.then_some(count), builders, windows });
        self.rewatch();
    }

    pub(crate) fn above(&mut self) -> (Self, Raised) {
        let mut stack = mem::take(&mut self.stack);
        let raised = stack.raise(self.current.base + self.current.code.deepest);
        (Self { stack, ..Self::default() }, raised)
    }

    pub(crate) fn back(&mut self, above: Self, raised: Raised) {
        self.stack = above.stack;
        self.stack.lower(raised);
    }

    pub(crate) fn frame_at(&self, depth: usize) -> &Frame {
        if depth == self.waiting.len() { &self.current } else { &self.waiting[depth] }
    }
}

impl Interpreter {
    pub(crate) fn run(&mut self, code: Counted<Code>) -> Result<Value, Error> {
        let _watching = stepping::Watching::new(&self.stop);
        self.machine.cells.resize(code.cells, None);
        let ground = self.machine.stack.ground;
        self.machine.stack.ensure(ground, code.deepest);
        (self.machine.current.code, self.machine.current.base) = (code, ground);
        self.profile_begin();
        let raised = self.checkpoint().err().map(|fault| self.exhausted(1, fault, 0));
        self.machine.ticks = INTERVAL;
        let result = self.attempts(raised);
        self.profile_end();
        if !self.machine.opened.is_empty() || !self.machine.closed.is_empty() {
            self.trace_ended(result.as_ref().ok());
        }
        let machine = &mut self.machine;
        machine.current = Frame::default();
        machine.waiting.clear();
        machine.stack.clear();
        machine.cells.clear();
        machine.catches.clear();
        machine.builders.clear();
        machine.extras.clear();
        machine.windows.clear();
        machine.kept.clear();
        machine.kept_values.clear();
        machine.watched = 0;
        machine.profiling = false;
        machine.resume = None;
        self.carried.get_mut().settle(result.as_ref().err());
        result
    }

    fn attempts(&mut self, mut raised: Option<Error>) -> Result<Value, Error> {
        loop {
            let error = match raised.take() {
                Some(error) => error,
                None => match self.steps() {
                    Ok(value) => return Ok(value),
                    Err(error) => error,
                },
            };
            if self.machine.profiling {
                self.profile_frame();
            }
            let resume = self.machine.resume.take();
            let error = if self.stops(&error) {
                match self.stop_at(error, resume) {
                    Ok(()) => continue,
                    Err(error) if !error.debugged => {
                        raised = Some(error);
                        continue;
                    }
                    Err(error) => error,
                }
            } else {
                error
            };
            let stopped = ends(&error);
            let catches = &self.machine.catches;
            match catches.iter().rposition(|catch| catch.catches(stopped)) {
                Some(open) if catches[open].region.is_some() => {
                    if let Some(Pending::Error(dropped)) = self.machine.deferring(open, Pending::Error(error)) {
                        self.carried.get_mut().release(dropped.held());
                    }
                }
                Some(open) => self.caught(open, &error),
                None => return Err(error),
            }
        }
    }

    #[cold]
    fn caught(&mut self, open: usize, error: &Error) {
        let m = &mut self.machine;
        m.catches.truncate(open + 1);
        let catch = m.catches.pop().expect("a try is open");
        m.unwind(catch.mark);
        let (table, kind) = self.error_table(error);
        self.carried.get_mut().release(error.held());
        self.machine.stack.extend([table, kind]);
    }

    pub(crate) fn error_table(&mut self, error: &Error) -> (Value, Value) {
        let kind = Value::Keyword(self.symbols.keyword(error.kind().name()));
        let message = Value::string(error.message());
        let place = Value::string(located(error.position, &self.paths));
        let frames = Value::listed(error.frames.iter().map(|frame| self.frame_table(frame)).collect::<Vec<_>>());
        let [kind_key, message_key, place_key, frames_key, .., data_key, status_key] = &self.caught_keys;
        let data = match error.data() {
            Some(Data::Status(status)) => Some(keyed([(status_key, Value::Integer(status))])),
            Some(Data::Held(ticket)) => self.carried.get_mut().data(ticket).cloned(),
            None => None,
        };
        let table = match data {
            Some(data) => keyed([
                (kind_key, kind.clone()),
                (message_key, message),
                (data_key, data),
                (place_key, place),
                (frames_key, frames),
            ]),
            None => keyed([(kind_key, kind.clone()), (message_key, message), (place_key, place), (frames_key, frames)]),
        };
        (table, kind)
    }

    fn frame_table(&self, frame: &error::Frame) -> Value {
        let place = |at| Value::string(framed(at, &self.paths));
        let tail_called = frame.tail_called.map_or(Value::Empty, place);
        let times = Value::Integer(i64::try_from(frame.times).unwrap_or(i64::MAX));
        let function = Value::string(frame.function.clone());
        let [_, _, place_key, _, function_key, tail_key, times_key, ..] = &self.caught_keys;
        keyed([
            (function_key, function),
            (place_key, place(frame.position)),
            (tail_key, tail_called),
            (times_key, times),
        ])
    }

    pub(crate) fn expand_with(
        &mut self,
        function: &Counted<Function>,
        arguments: &[&Value],
        at: Position,
    ) -> Result<Value, Error> {
        let values = iter::once(Value::Function(Counted::clone(function))).chain(arguments.iter().copied().cloned());
        let name = self.symbols.core("call");
        self.run(Counted::new(Code::calling(values.collect(), name, at)))
    }

    pub(crate) fn fail(&self, kind: Fault) -> Error {
        self.fail_at(kind, self.machine.current.at())
    }

    fn fail_binding(&self, kind: Fault, called: bool) -> Error {
        let Machine { current, waiting, .. } = &self.machine;
        let call = current.tail_called.or_else(|| waiting.last().map(Frame::at)).filter(|_| called);
        let kind = if called { unfit(&current.code, kind) } else { kind };
        self.fail_in(kind, call.unwrap_or_else(|| current.at()), called)
    }

    fn fail_at(&self, kind: Fault, at: Position) -> Error {
        self.fail_in(kind, at, false)
    }

    fn fail_in(&self, mut kind: Fault, at: Position, called: bool) -> Error {
        if matches!(kind, Fault::Stopped) {
            self.stop.store(false, Ordering::Relaxed);
        }
        let carried = kind.carried();
        let shown = self.places(at).next().unwrap_or(at);
        let mut error = {
            let _viewing = Viewing::new(Some(self.view(shown.source)));
            kind.at(shown)
        };
        error.called = called;
        if !ends(&error) && self.dropped(false) {
            return error;
        }
        let error = error.with_frames(self.frames(at, called));
        match carried {
            Some(data) => error.holding(self.carried.borrow_mut().hold(data)),
            None => error,
        }
    }

    fn dropped(&self, stopped: bool) -> bool {
        let catches = &self.machine.catches;
        catches.iter().rposition(|catch| catch.catches(stopped)).is_some_and(|open| {
            let pending = catches[open].region.as_ref().and_then(|region| region.pending.as_ref());
            matches!(pending, Some(Pending::Error(error)) if ends(error))
        })
    }

    fn frames(&self, at: Position, called: bool) -> Vec<error::Frame> {
        let Machine { current, waiting, .. } = &self.machine;
        let mut frames = Vec::new();
        let all = iter::once(current).chain(waiting.iter().rev());
        for (index, frame) in all.enumerate().skip(usize::from(called)) {
            let place = if index == 0 { at } else { frame.at() };
            let entry = index == waiting.len() && frame.tail_called.is_none();
            if entry && place == HOST_CALL {
                continue;
            }
            let (place, tail_called) = match frame.tail_called {
                _ if self.core_frames || !place.in_core() => (place, frame.tail_called),
                Some(tail) => (tail, None),
                None => continue,
            };
            let function = if entry { Cow::Borrowed(TOP_LEVEL) } else { function_named(&frame.code) };
            error::add_frame(&mut frames, &function, place, tail_called);
        }
        frames
    }

    fn places(&self, at: Position) -> impl Iterator<Item = Position> {
        let callers = self.machine.waiting.iter().rev();
        let frames = iter::once(&self.machine.current).chain(callers.clone());
        let calls = frames.zip(callers).flat_map(|(frame, caller)| [frame.tail_called, Some(caller.at())]);
        iter::once(Some(at)).chain(calls).flatten().filter(|at| !at.in_core())
    }

    fn calling(&self) -> u32 {
        let at = self.machine.current.at();
        self.places(at).next().unwrap_or(at).source
    }

    fn undefined_function(&self, global: usize) -> Error {
        self.fail(Fault::UndefinedFunction(culprit(&self.operators.names[global])))
    }

    fn steps(&mut self) -> Result<Value, Error> {
        loop {
            if let Some(value) = self.finished.take() {
                return Ok(value);
            }
            let code = Counted::clone(&self.machine.current.code);
            let (ops, constants) = (&code.ops[..], &code.constants[..]);
            let (base, mut pc) = (self.machine.current.base, self.machine.current.pc);
            let mut frame = self.machine.stack.window(base);
            loop {
                let op = ops[pc];
                pc += 1;
                macro_rules! slow {
                    ($call:expr) => {{
                        self.machine.current.pc = pc;
                        let answer = $call?;
                        frame = self.machine.stack.window(base);
                        answer
                    }};
                }
                match op {
                    Op::Constant { into, index } => fill(frame, into, constants[index as usize].clone()),
                    Op::Move { into, from } => fill_from(frame, into, from, false),
                    Op::Store { into, from } => put_from(frame, into, from, false),
                    Op::Take { into, from } => fill_from(frame, into, from, true),
                    Op::Put { into, from } => put_from(frame, into, from, true),
                    Op::GetCell { into, cell } => {
                        let at = self.machine.current.cells + cell as usize;
                        let cell = self.machine.cells[at].as_ref().expect(MADE).cell();
                        read_cell(cell).fill(&mut frame[usize::from(into)]);
                    }
                    Op::GetCaptured { into, index } => {
                        let cell = self.machine.current.captured(index as usize).cell();
                        read_cell(cell).fill(&mut frame[usize::from(into)]);
                    }
                    Op::SetCell { from, taken, cell } => {
                        let value = carry(frame, from, taken);
                        self.hold(Holder::Cell(cell as usize), value);
                        frame = self.machine.stack.window(base);
                    }
                    Op::SetCaptured { from, taken, index } => {
                        let value = carry(frame, from, taken);
                        self.hold(Holder::Captured(index as usize), value);
                        frame = self.machine.stack.window(base);
                    }
                    Op::Clear { from, count } => clear(frame, from, count),
                    Op::Unwind { from, count } => {
                        let value = take(frame, from + count);
                        clear(frame, from, count);
                        fill(frame, from, value);
                    }
                    Op::Jump(target) => {
                        if (target as usize) < pc && due(&mut self.machine.ticks) {
                            self.turn(pc, target as usize)?;
                            frame = self.machine.stack.window(base);
                        }
                        pc = target as usize;
                    }
                    Op::JumpIfFalse { from, target, taken } => {
                        if !truthy(frame, from, taken) {
                            pc = target as usize;
                        }
                    }
                    Op::JumpIfTrue { from, target, taken } => {
                        if truthy(frame, from, taken) {
                            pc = target as usize;
                        }
                    }
                    Op::Next { slot, target } => {
                        let at = usize::from(slot);
                        let place = frame[at..].first_chunk_mut::<PLACE>().expect("a loop keeps its places");
                        if let Some(value) = advance(place) {
                            fill(frame, slot + PLACE as Slot, value);
                            pc += 1;
                        } else if generator(place).is_some() {
                            self.machine.current.pc = pc;
                            self.machine.stack.top = base + at + PLACE;
                            self.ask(base + at)?;
                            break;
                        } else {
                            clear(frame, slot, PLACE as Slot);
                            pc = target as usize;
                        }
                    }
                    Op::Loop { slot, target } => {
                        let at = usize::from(slot);
                        let place = frame[at..].first_chunk_mut::<PLACE>().expect("a loop keeps its places");
                        if let Some(value) = advance(place) {
                            put(frame, slot + PLACE as Slot, value);
                            if due(&mut self.machine.ticks) {
                                self.turn(pc, target as usize)?;
                                frame = self.machine.stack.window(base);
                            }
                            pc = target as usize;
                        } else if generator(place).is_some() {
                            mem::replace(&mut frame[at + PLACE], Value::Gone).release();
                            self.machine.current.pc = pc;
                            self.machine.stack.top = base + at + PLACE;
                            self.ask(base + at)?;
                            break;
                        } else {
                            clear(frame, slot, PLACE as Slot + 1);
                            pc += 1;
                        }
                    }
                    Op::NextPair { slot, target } => {
                        if let Some((key, value)) = pair(place(frame, slot)) {
                            fill(frame, slot + PLACE as Slot, key);
                            fill(frame, slot + PLACE as Slot + 1, value);
                            pc = target as usize;
                        }
                    }
                    Op::Arithmetic { operator, into, left, right } => {
                        let (left, right) = (&frame[usize::from(left)], &frame[usize::from(right)]);
                        if let (Value::Integer(left), Value::Integer(right)) = (left, right)
                            && let Some(result) = operator.integers(*left, *right)
                        {
                            put(frame, into, Value::Integer(result));
                        } else if let (Value::Float(left), Value::Float(right)) = (left, right)
                            && let result = operator.floats(left.get(), right.get())
                            && result.is_finite()
                        {
                            put(frame, into, Value::Float(Float::new(result)));
                        } else if let (Value::Float32(left), Value::Float32(right)) = (left, right)
                            && let result =
                                Precision::Single.round(operator.floats(left.get().into(), right.get().into()))
                            && result.is_finite()
                        {
                            put(frame, into, Precision::Single.value(result));
                        } else {
                            slow!(self.operate(op, base, code.sides[pc - 1]));
                        }
                    }
                    Op::ArithmeticWith { operator, into, left, with: by } => {
                        if let Value::Integer(left) = &frame[usize::from(left)]
                            && let Some(result) = operator.integers(*left, i64::from(by))
                        {
                            put(frame, into, Value::Integer(result));
                        } else {
                            slow!(self.operate(op, base, code.sides[pc - 1]));
                        }
                    }
                    Op::Fold { operator, count, at } => {
                        let operands = usize::from(at)..usize::from(at) + usize::from(count);
                        if let Some(result) = folded(operator, &frame[operands.clone()]) {
                            for value in &mut frame[operands.start + 1..operands.end] {
                                mem::replace(value, Value::Empty).release();
                            }
                            fill(frame, at, result);
                        } else {
                            slow!({
                                self.machine.stack.top = base + operands.end;
                                self.builtin(code.sides[pc - 1].builtin as usize, usize::from(count))
                            });
                        }
                    }
                    Op::Compare { comparison, into, left, right } => {
                        let (left, right) = (&frame[usize::from(left)], &frame[usize::from(right)]);
                        if let (Value::Integer(left), Value::Integer(right)) = (left, right) {
                            let result = truth(comparison.integers(*left, *right));
                            put(frame, into, result);
                        } else {
                            slow!(self.operate(op, base, code.sides[pc - 1]));
                        }
                    }
                    Op::CompareWith { comparison, into, left, with } => {
                        if let Value::Integer(left) = &frame[usize::from(left)] {
                            let result = truth(comparison.integers(*left, i64::from(with)));
                            put(frame, into, result);
                        } else {
                            slow!(self.operate(op, base, code.sides[pc - 1]));
                        }
                    }
                    Op::Unless { comparison, left, right, target } | Op::When { comparison, left, right, target } => {
                        let when = matches!(op, Op::When { .. });
                        let (left, right) = (&frame[usize::from(left)], &frame[usize::from(right)]);
                        if let (Value::Integer(left), Value::Integer(right)) = (left, right) {
                            if comparison.integers(*left, *right) == when {
                                pc = usize::from(target);
                            }
                        } else if let (Value::Float(left), Value::Float(right)) = (left, right) {
                            if comparison.holds(left.get().total_cmp(&right.get())) == when {
                                pc = usize::from(target);
                            }
                        } else {
                            self.machine.current.pc = pc;
                            let holds = self.tested(op, base, code.sides[pc - 1])?;
                            frame = self.machine.stack.window(base);
                            if holds == when {
                                pc = usize::from(target);
                            }
                        }
                    }
                    Op::UnlessWith { comparison, left, with, target }
                    | Op::WhenWith { comparison, left, with, target } => {
                        let when = matches!(op, Op::WhenWith { .. });
                        if let Value::Integer(left) = &frame[usize::from(left)] {
                            if comparison.integers(*left, i64::from(with)) == when {
                                pc = usize::from(target);
                            }
                        } else {
                            self.machine.current.pc = pc;
                            let holds = self.tested(op, base, code.sides[pc - 1])?;
                            frame = self.machine.stack.window(base);
                            if holds == when {
                                pc = usize::from(target);
                            }
                        }
                    }
                    Op::First { into, from, taken } => {
                        if !part(frame, into, from, taken, |cell| &cell.first) {
                            slow!(self.operate(op, base, code.sides[pc - 1]));
                        }
                    }
                    Op::Rest { into, from, taken } => {
                        if !part(frame, into, from, taken, |cell| &cell.rest) {
                            slow!(self.operate(op, base, code.sides[pc - 1]));
                        }
                    }
                    Op::Cons { into, first, rest, taken } => {
                        if frame[usize::from(rest)].is_list() {
                            let first = carry(frame, first, taken & 1 != 0);
                            let rest = carry(frame, rest, taken & 2 != 0);
                            put(frame, into, Value::cons(first, rest, None));
                        } else {
                            slow!(self.operate(op, base, code.sides[pc - 1]));
                        }
                    }
                    Op::GetKey { into, from, key, taken } => {
                        if !got_key(frame, into, from, &constants[usize::from(key)], taken) {
                            slow!(self.operate(op, base, code.sides[pc - 1]));
                        }
                    }
                    Op::GetAt { into, from, key, taken } => {
                        if !got_at(frame, into, [from, key], taken) {
                            slow!(self.operate(op, base, code.sides[pc - 1]));
                        }
                    }
                    Op::Empty { into, from, taken } => {
                        if !emptied(frame, into, from, taken) {
                            slow!(self.operate(op, base, code.sides[pc - 1]));
                        }
                    }
                    Op::Not { into, from, taken } => {
                        let result = truth(!truthy(frame, from, taken));
                        put(frame, into, result);
                    }
                    Op::Lend { count, at, lent } => slow!(self.lend_at(&code, pc, base, (count, at, lent))),
                    Op::Builtin { count, at, builtin } => slow!({
                        self.machine.stack.top = base + usize::from(at) + usize::from(count);
                        self.builtin(builtin as usize, usize::from(count))
                    }),
                    Op::Call { .. } => {
                        self.machine.current.pc = pc;
                        self.call_held(op, &code, base)?;
                        break;
                    }
                    Op::Global { count, at, global } | Op::TailGlobal { count, at, global } => {
                        self.machine.current.pc = pc;
                        self.machine.stack.top = base + usize::from(at) + usize::from(count);
                        self.call_global(global as usize, usize::from(count), matches!(op, Op::TailGlobal { .. }))?;
                        break;
                    }
                    Op::Local { count, at, callee } | Op::TailLocal { count, at, callee } => {
                        self.machine.current.pc = pc;
                        self.machine.stack.top = base + usize::from(at) + usize::from(count);
                        let tail = matches!(op, Op::TailLocal { .. });
                        self.call_local(code.callees[callee as usize], usize::from(count), tail)?;
                        break;
                    }
                    Op::Return { from, count } => {
                        if !self.machine.current.owed.is_empty() {
                            slow!(self.repay(base + usize::from(from)));
                        }
                        let value = take(frame, from);
                        clear(frame, 0, count);
                        let m = &mut self.machine;
                        if code.cells > 0 {
                            m.cells.truncate(m.current.cells);
                        }
                        let Some(caller) = m.waiting.pop() else { return Ok(value) };
                        self.come_back(caller, &value);
                        let m = &mut self.machine;
                        mem::forget(mem::replace(&mut m.stack.slots[base], value));
                        m.stack.top = base + 1;
                        break;
                    }
                    Op::Build(built) => slow!(self.build(built as usize, &code, base)),
                    Op::Bind(bound) => pc = slow!(self.bind(bound as usize, &code, base)),
                    Op::Cold(cold) => {
                        self.machine.current.pc = pc;
                        self.cold(cold as usize, &code, base)?;
                        let Some(resumed) = self.resumed(&code, base) else { break };
                        if resumed < pc
                            && !matches!(code.cold[cold as usize].slow, Slow::Redo(_))
                            && due(&mut self.machine.ticks)
                            && let Err(fault) = self.checkpoint()
                        {
                            return Err(self.exhausted(resumed + 1, fault, resumed));
                        }
                        pc = resumed;
                        frame = self.machine.stack.window(base);
                    }
                }
            }
        }
    }

    fn resumed(&self, code: &Counted<Code>, base: usize) -> Option<usize> {
        let current = &self.machine.current;
        let same = self.finished.is_none() && current.base == base && Counted::ptr_eq(&current.code, code);
        same.then_some(current.pc)
    }

    #[inline]
    fn call_global(&mut self, global: usize, count: usize, tail: bool) -> Result<(), Error> {
        self.call_operator(global, count, tail, true)
    }

    #[inline]
    pub(crate) fn call_operator(&mut self, global: usize, count: usize, tail: bool, sited: bool) -> Result<(), Error> {
        let Some(object) = &self.operators.values[global] else {
            return self.call_unread(global, count, tail, sited);
        };
        let inside = object.global().inside.borrow();
        if let Inside::Code(code, env) = &*inside {
            let (code, env) = (Counted::clone(code), env.clone());
            drop(inside);
            return self.enter(code, env, count, tail);
        }
        let methods = matches!(*inside, Inside::Methods(_));
        drop(inside);
        if methods {
            return self.enter_method(global, count, tail, sited);
        }
        match self.reached(global) {
            Some(target) => self.enter_target(target, count, tail),
            None => Err(self.undefined_call(Resume::Call { global, count, tail, sited })),
        }
    }

    #[cold]
    #[inline(never)]
    fn call_unread(&mut self, global: usize, count: usize, tail: bool, sited: bool) -> Result<(), Error> {
        let name = self.operators.names[global].clone();
        self.ready(&name);
        match self.reached(global) {
            Some(target) => self.enter_target(target, count, tail),
            None => Err(self.undefined_call(Resume::Call { global, count, tail, sited })),
        }
    }

    #[cold]
    fn undefined_call(&mut self, resume: Resume) -> Error {
        let Resume::Call { global, .. } = resume else { unreachable!("only a call is undefined") };
        if self.debugging.is_some() {
            self.machine.resume = Some(resume);
        }
        self.undefined_function(global)
    }

    #[inline]
    pub(crate) fn reached(&self, global: usize) -> Option<Target> {
        self.held(self.operators.values[global].as_ref()?.global())
    }

    #[inline]
    fn held(&self, global: &Global) -> Option<Target> {
        match &*global.inside.borrow() {
            Inside::Code(code, env) => Some(Target::Code(Counted::clone(code), env.clone())),
            Inside::Methods(_) => Some(Target::Methods(global.index)),
            Inside::Builtin(builtin) => Some(Target::Builtin(*builtin, self.operators.names[global.index].clone())),
            Inside::Nothing => None,
        }
    }

    fn target(&self, function: &Function) -> Result<Target, Error> {
        match &function.runs {
            Runs::Global(global) => self.held(global).ok_or_else(|| self.undefined_function(global.index)),
            Runs::Through(function) => self.target(function),
            Runs::Code | Runs::Walk(_) => Ok(Target::Code(Counted::clone(&function.code), function.env.clone())),
        }
    }

    #[inline]
    fn call_local(&mut self, Local { group, member }: Local, count: usize, tail: bool) -> Result<(), Error> {
        let (code, env) = self.machine.member(group, member);
        self.enter(code, Some(env), count, tail)
    }

    #[inline(always)]
    fn call_held(&mut self, op: Op, code: &Code, base: usize) -> Result<(), Error> {
        let Op::Call { count, at, tail } = op else { unreachable!("only a call calls a value") };
        let (start, count) = (base + usize::from(at), usize::from(count));
        self.machine.stack.top = start + count;
        let function = match &self.machine.stack.slots[start] {
            Value::Function(function) if matches!(function.runs, Runs::Code | Runs::Walk(_)) => function,
            _ => {
                let builtin = code.sides[self.machine.current.pc - 1].builtin as usize;
                return self.dispatch(&code.builtins[builtin], count, tail);
            }
        };
        if matches!(function.runs, Runs::Walk(_)) && count == 2 {
            let function = Counted::clone(function);
            self.ticked()?;
            drop(self.machine.extract(start));
            self.machine.walked(&function);
            return Ok(());
        }
        let (code, env) = (Counted::clone(&function.code), function.env.clone());
        drop(self.machine.extract(start));
        self.enter(code, env, count - 1, tail)
    }

    fn put_key(&mut self, put: Slow, base: usize) -> Result<(), Error> {
        let Slow::PutKey { into, from, value, key, taken } = put else { unreachable!("only a put puts") };
        let (slots, value) = (&mut self.machine.stack.slots, base + usize::from(value));
        let mut holder = carry_at(slots, base + usize::from(from), taken & 1 != 0);
        let key = &self.machine.current.code.constants[key];
        let put = path::put(&mut holder, key, &slots[value], &mut self.symbols);
        if taken & 2 != 0 {
            mem::replace(&mut slots[value], Value::Gone).release();
        }
        put.map_err(|kind| self.fail(kind))?;
        mem::replace(&mut self.machine.stack.slots[base + usize::from(into)], holder).release();
        Ok(())
    }

    #[inline(never)]
    fn operate(&mut self, op: Op, base: usize, side: Side) -> Result<(), Error> {
        let beside = side.top + 1;
        let (into, value) = match op {
            Op::Arithmetic { operator, into, left, right } => (into, self.reckon(operator, base, side, [left, right])?),
            Op::ArithmeticWith { operator, into, left, with } => {
                self.immediate(base, beside, with);
                (into, self.reckon(operator, base, side, [left, beside])?)
            }
            Op::Compare { comparison, into, left, right } => {
                (into, Some(truth(self.compared(comparison, base, side, [left, right])?)))
            }
            Op::CompareWith { comparison, into, left, with } => {
                self.immediate(base, beside, with);
                (into, Some(truth(self.compared(comparison, base, side, [left, beside])?)))
            }
            Op::First { into, from, .. } | Op::Rest { into, from, .. } | Op::Empty { into, from, .. } => {
                self.answered(base, side, [from])?;
                (into, None)
            }
            Op::Cons { into, first, rest, .. } | Op::GetAt { into, from: first, key: rest, .. } => {
                self.answered(base, side, [first, rest])?;
                (into, None)
            }
            Op::GetKey { into, from, key, .. } => {
                let value = self.machine.current.code.constants[usize::from(key)].clone();
                mem::replace(&mut self.machine.stack.slots[base + usize::from(beside)], value).release();
                self.answered(base, side, [from, beside])?;
                (into, None)
            }
            _ => unreachable!("only an operation runs slowly"),
        };
        let slots = &mut self.machine.stack.slots;
        let value = match value {
            Some(value) => value,
            None if into == side.top => return Ok(()),
            None => mem::replace(&mut slots[base + usize::from(side.top)], Value::Empty),
        };
        mem::replace(&mut slots[base + usize::from(into)], value).release();
        Ok(())
    }

    #[inline(never)]
    fn tested(&mut self, op: Op, base: usize, side: Side) -> Result<bool, Error> {
        match op {
            Op::Unless { comparison, left, right, .. } | Op::When { comparison, left, right, .. } => {
                self.compared(comparison, base, side, [left, right])
            }
            Op::UnlessWith { comparison, left, with, .. } | Op::WhenWith { comparison, left, with, .. } => {
                let beside = side.top + 1;
                self.immediate(base, beside, with);
                self.compared(comparison, base, side, [left, beside])
            }
            _ => unreachable!("only a comparison is tested"),
        }
    }

    fn immediate(&mut self, base: usize, at: Slot, value: i16) {
        let slot = &mut self.machine.stack.slots[base + usize::from(at)];
        mem::replace(slot, Value::Integer(i64::from(value))).release();
    }

    fn reckon(
        &mut self,
        operator: Operation,
        base: usize,
        side: Side,
        operands: [Slot; 2],
    ) -> Result<Option<Value>, Error> {
        let slots = &self.machine.stack.slots;
        let [left, right] = operands.map(|slot| &slots[base + usize::from(slot)]);
        if let Some((left, right, kind)) = reckoned(left, right)
            && let result = kind.round(operator.floats(left, right))
            && result.is_finite()
        {
            return Ok(Some(kind.value(result)));
        }
        if is_integer(left) && is_integer(right) {
            let name = &self.machine.current.code.builtins[side.builtin as usize].name;
            let value = step(operator, left, right, name).map_err(|kind| self.fail(kind))?;
            self.consume(base, side, &operands);
            return Ok(Some(value));
        }
        self.answered(base, side, operands)?;
        Ok(None)
    }

    fn compared(
        &mut self,
        comparison: Comparison,
        base: usize,
        side: Side,
        operands: [Slot; 2],
    ) -> Result<bool, Error> {
        let slots = &self.machine.stack.slots;
        let [left, right] = operands.map(|slot| &slots[base + usize::from(slot)]);
        if let Some((left, right)) = float_pair(left, right) {
            return Ok(comparison.holds(left.total_cmp(&right)));
        }
        if matches!(comparison, Comparison::Equal) {
            let holds = same_strings(left, right).map_or_else(|| equal(left, right), Ok);
            let holds = holds.map_err(|stopped| self.fail(stopped.into()))?;
            self.consume(base, side, &operands);
            return Ok(holds);
        }
        self.answered(base, side, operands)?;
        Ok(!matches!(self.machine.pop(), Value::False))
    }

    fn answered<const N: usize>(&mut self, base: usize, side: Side, operands: [Slot; N]) -> Result<(), Error> {
        let top = base + usize::from(side.top);
        self.gather(base, top, &operands, side.taken);
        self.builtin(side.builtin as usize, N)
    }

    fn consume(&mut self, base: usize, side: Side, operands: &[Slot]) {
        for (index, &from) in operands.iter().enumerate() {
            if from == side.top + index as Slot || side.taken >> index & 1 == 1 {
                mem::replace(&mut self.machine.stack.slots[base + usize::from(from)], Value::Gone).release();
            }
        }
    }

    #[inline]
    fn gather(&mut self, base: usize, top: usize, operands: &[Slot], taken: u8) {
        let stack = &mut self.machine.stack;
        for (index, &from) in operands.iter().enumerate() {
            let (from, to) = (base + usize::from(from), top + index);
            if from != to {
                let value = if taken >> index & 1 == 1 {
                    mem::replace(&mut stack.slots[from], Value::Gone)
                } else {
                    stack.slots[from].clone()
                };
                mem::replace(&mut stack.slots[to], value).release();
            }
        }
        stack.top = top + operands.len();
    }

    #[cold]
    #[inline(never)]
    fn checked(
        &mut self,
        code: &Counted<Code>,
        env: Option<&Counted<Env>>,
        count: usize,
        tail: bool,
    ) -> Result<(), Error> {
        let Err(fault) = self.checkpoint() else { return Ok(()) };
        if matches!(fault, Fault::Stopped) && self.debugging.is_some() {
            self.machine.resume = Some(Resume::Enter(Counted::clone(code), env.cloned(), count, tail));
        }
        Err(self.fail(fault))
    }

    #[cold]
    #[inline(never)]
    fn checkpoint(&mut self) -> Result<(), Fault> {
        if self.stop.swap(false, Ordering::Relaxed) {
            return Err(Fault::Stopped);
        }
        if self.machine.profiling {
            self.profile_sample();
        }
        Ok(())
    }

    #[inline]
    fn ticked(&mut self) -> Result<(), Error> {
        if due(&mut self.machine.ticks) {
            return self.checkpoint().map_err(|fault| self.fail(fault));
        }
        Ok(())
    }

    #[cold]
    #[inline(never)]
    fn turn(&mut self, pc: usize, target: usize) -> Result<(), Error> {
        self.checkpoint().map_err(|fault| self.exhausted(pc, fault, target))
    }

    #[inline(always)]
    fn come_back(&mut self, caller: Frame, value: &Value) {
        if self.machine.watched > self.machine.waiting.len() {
            self.returning(caller, value);
        } else {
            self.machine.current.resume(caller);
        }
    }

    #[cold]
    #[inline(never)]
    fn returning(&mut self, caller: Frame, value: &Value) {
        if self.machine.profiling {
            self.profile_returning(&caller);
        }
        let m = &mut self.machine;
        m.current.resume(caller);
        m.returned(value);
    }

    #[cold]
    #[inline(never)]
    fn exhausted(&mut self, pc: usize, fault: Fault, then: usize) -> Error {
        self.machine.current.pc = pc;
        if matches!(fault, Fault::Stopped) && self.debugging.is_some() {
            self.machine.resume = Some(Resume::At(then));
        }
        self.fail(fault)
    }

    fn cold(&mut self, cold: usize, code: &Code, base: usize) -> Result<(), Error> {
        let Cold { slow: op, depth } = code.cold[cold];
        if let Some(&top) = depth.get() {
            self.machine.stack.top = base + top;
        }
        let m = &mut self.machine;
        match op {
            Slow::PutKey { .. } => self.put_key(op, base)?,
            Slow::Far { op, target } => {
                let side = code.sides[m.current.pc - 1];
                if self.tested(op, base, side)? == matches!(op, Op::When { .. } | Op::WhenWith { .. }) {
                    self.machine.current.pc = target;
                }
            }
            Slow::Constant(index) => m.stack.push(code.constants[index].clone()),
            Slow::Get(slot) => {
                let value = m.stack[base + slot].clone();
                m.stack.push(value);
            }
            Slow::GetCell(cell) => {
                let value = read_cell(m.cell(cell).cell());
                m.stack.push(value);
            }
            Slow::Take(slot) => {
                let value = mem::replace(&mut m.stack[base + slot], Value::Gone);
                m.stack.push(value);
            }
            Slow::GetCaptured(index) => {
                let value = read_cell(m.current.captured(index).cell());
                m.stack.push(value);
            }
            Slow::Set(slot) => {
                let value = m.top().clone();
                mem::replace(&mut m.stack[base + slot], value).release();
            }
            Slow::Pop => m.pop().release(),
            Slow::Jump(target) | Slow::Redo(target) => self.machine.current.pc = target,
            Slow::JumpIfFalse(target) => match m.pop() {
                Value::False => self.machine.current.pc = target,
                value => value.release(),
            },
            Slow::Next { slot, target } => {
                if let Some(value) = advance(m.place(base + slot)) {
                    m.stack.push(value);
                    self.machine.current.pc += 1;
                } else if generator(m.place(base + slot)).is_some() {
                    self.ask(base + slot)?;
                    return Ok(());
                } else {
                    m.leave(base + slot);
                    self.machine.current.pc = target;
                }
            }
            Slow::Loop { slot, target } => {
                let var = base + slot + PLACE;
                mem::replace(&mut m.stack.slots[var], Value::Gone).release();
                if let Some(value) = advance(m.place(base + slot)) {
                    m.stack.push(value);
                    self.machine.current.pc = target;
                } else if generator(m.place(base + slot)).is_some() {
                    self.ask(base + slot)?;
                    return Ok(());
                } else {
                    m.leave(base + slot);
                    self.machine.current.pc += 1;
                }
            }
            Slow::Again { slot, target } => {
                let place = m.current.base + slot;
                if m.ended(place) {
                    m.leave(place);
                } else {
                    m.current.pc = target;
                }
            }
            Slow::NextPair { slot, target } => {
                if let Some((key, value)) = pair(m.place(base + slot)) {
                    m.stack.extend([key, value]);
                    self.machine.current.pc = target;
                }
            }
            Slow::NextRow { row, target } | Slow::NextRowAgain { row, target } => {
                let row = code.rows[row];
                match m.next_row(Row { slot: base + row.slot, ..row }) {
                    NextRow::Whole if matches!(op, Slow::NextRow { .. }) => m.current.pc += 1,
                    NextRow::Whole => {}
                    NextRow::Asks(place) => {
                        if matches!(op, Slow::NextRowAgain { .. }) {
                            m.current.pc -= 1;
                        }
                        self.ask(place)?;
                        return Ok(());
                    }
                    NextRow::Ended => {
                        m.leave(base + row.slot);
                        m.current.pc = target;
                    }
                }
            }
            Slow::Drop(values) => {
                let length = m.stack.len() - values;
                m.cut(length);
            }
            Slow::Arithmetic { operator, builtin } => {
                if !m.arithmetic(operator) {
                    self.arithmetic(operator, builtin)?;
                }
            }
            Slow::Fold { operator, builtin, count } => self.fold(operator, builtin, count)?,
            Slow::Compare { comparison, builtin } => {
                if !m.compare(comparison) {
                    self.compare(comparison, builtin)?;
                }
            }
            Slow::First(builtin) => {
                if !m.part(|cell| &cell.first) {
                    self.builtin(builtin, 1)?;
                }
            }
            Slow::Rest(builtin) => {
                if !m.part(|cell| &cell.rest) {
                    self.builtin(builtin, 1)?;
                }
            }
            Slow::Cons(builtin) => {
                if !m.cons() {
                    self.builtin(builtin, 2)?;
                }
            }
            Slow::Empty(builtin) => {
                if !m.empty() {
                    self.builtin(builtin, 1)?;
                }
            }
            Slow::Not => m.not(),
            Slow::Builtin { builtin, count } => self.builtin(builtin, count)?,
            Slow::Lend { builtin, count, lent } => self.lend(builtin, count, &code.lent[lent], base)?,
            Slow::Global { global, count, tail } => return self.call_operator(global, count, tail, false),
            Slow::Local { callee, count, tail } => return self.call_local(code.callees[callee], count, tail),
            Slow::Return => {
                if !m.current.owed.is_empty() {
                    self.repay(self.machine.stack.len() - 1)?;
                }
                let m = &mut self.machine;
                let value = m.pop();
                m.cut(base);
                if code.cells > 0 {
                    m.cells.truncate(m.current.cells);
                }
                let Some(caller) = m.waiting.pop() else {
                    self.finished = Some(value);
                    return Ok(());
                };
                self.come_back(caller, &value);
                self.machine.stack.push(value);
                return Ok(());
            }
            Slow::SetCell(cell) => {
                let value = m.top().clone();
                self.hold(Holder::Cell(cell), value);
            }
            Slow::SetCaptured(index) => {
                let value = m.top().clone();
                self.hold(Holder::Captured(index), value);
            }
            Slow::Update(update) => self.update(code.updates[update])?,
            Slow::MakeCell { slot, cell } => {
                let slot = m.current.base + slot;
                let value = mem::replace(&mut m.stack[slot], Value::Empty);
                m.make(cell, Upvalue::Cell(Counted::new(Cell::new(value))));
            }
            Slow::Case(table) => {
                let key = m.pop();
                let mut values = code.cases[table].iter();
                let Some(Case { target, .. }) = values.find(|case| equal_atoms(&case.value, &key)) else {
                    return Err(self.fail(Fault::NoCase(culprit(&key))));
                };
                m.current.pc = *target;
            }
            Slow::Ask => return self.ask_next(),
            Slow::Asked => self.asked_next()?,
            Slow::Ended { slot, target } => {
                let place = m.current.base + slot;
                if m.ended(place) {
                    m.leave(place);
                    m.current.pc = target;
                }
            }
            Slow::Walk | Slow::WalkBeside => {
                let walked = m.pop();
                let place = if matches!(op, Slow::Walk) { start(walked) } else { beside(walked) };
                let place = place.map_err(|kind| self.fail(kind))?;
                self.machine.stack.extend(place);
            }
            Slow::WalkRange(count) => {
                let start = m.stack.len() - count;
                let range = match &m.stack[start..] {
                    [first, last, options @ ..] => Range::of(first, last, options),
                    _ => Err(Fault::ArgumentCount(culprit("range"))),
                };
                let place = range.map_err(|kind| self.fail(kind)).map(walk::count)?;
                let m = &mut self.machine;
                m.cut(start);
                m.stack.extend(place);
            }
            Slow::Unwind { values, builders } => {
                let value = m.pop();
                m.cut(m.stack.len() - values);
                m.stack.push(value);
                m.builders.truncate(m.builders.len() - builders);
            }
            Slow::Closure(function) => {
                let function = m.closure(function);
                m.stack.push(Value::Function(function));
            }
            Slow::Member(callee) => {
                let Local { group, member } = code.callees[callee];
                let (code, env) = m.member(group, member);
                made(Made::Fn);
                m.stack.push(Value::Function(Counted::new(Function {
                    code,
                    env: Some(env),
                    generator: false,
                    runs: Runs::Code,
                })));
            }
            Slow::Group { group, cell } => {
                let group = &code.groups[group];
                let env = m.capture(Some(Counted::clone(&group.members)), &group.captures);
                m.make(cell, Upvalue::Group(env));
            }
            Slow::DefineConst(global) => self.globals.values[global] = Some(m.pop()),
            Slow::DefineFn { global, function } => {
                let (code, env) = m.closed(function);
                self.macros.remove(&self.operators.names[global]);
                self.object(global).global().inside.replace(Inside::Code(code, env));
            }
            Slow::DefineMacro { global, function } => {
                if let Some(object) = &self.operators.values[global] {
                    object.global().inside.replace(Inside::Nothing);
                }
                self.macros.insert(self.operators.names[global].clone(), m.closure(function));
            }
            Slow::DefineMethod(method) => self.define_method(&code.methods[method])?,
            Slow::Catch { block, target } => {
                let Block { name, cell } = &code.blocks[block];
                let tag = Counted::new(name.clone());
                m.make(*cell, Upvalue::Tag(Counted::clone(&tag)));
                m.open(Some(tag), None, target);
            }
            Slow::Try(target) => self.open_try(target)?,
            Slow::Uncatch => drop(m.catches.pop()),
            Slow::Reach { sticker, tail } => {
                let source = m.current.at().source;
                self.reach(sticker, tail, source)?;
            }
            Slow::Stick => m.stick(),
            Slow::Unstick(count) => m.unstick(count),
            Slow::Throw { tag, checked } => self.throw(tag, checked)?,
            Slow::Region(_) | Slow::Defer | Slow::Leave | Slow::NextDeferred(_) | Slow::Resume => self.deferral(op)?,
            Slow::Dynamic { builtin, count, tail } => self.dispatch(&code.builtins[builtin], count, tail)?,
            Slow::Spread(call) => self.spread(code.calls[call], code)?,
            Slow::Sleep => {
                let seconds = m.pop();
                let duration = duration(&seconds).map_err(|kind| self.fail(kind))?;
                sleep(duration, &self.stop).map_err(|kind| self.fail(kind))?;
                self.machine.stack.push(Value::Empty);
            }
            Slow::Urandom => self.urandom()?,
            Slow::InModule => self.in_module()?,
            Slow::Print(standard) => {
                let (end, value) = (m.pop(), m.pop());
                let Some(end) = end.as_text() else { return Err(self.fail(Fault::NotAString(culprit(&end)))) };
                let _viewing = Viewing::new(Some(self.view(self.calling())));
                let place = if standard == StandardStream::Error { &mut self.errors } else { &mut self.output };
                if let Err(kind) = printed(place, &mut self.left, &self.stop, &value, &end) {
                    return Err(self.fail(kind));
                }
                self.machine.stack.push(value);
            }
            Slow::Make { make, count, tail } => self.make(&code.makes[make], count, tail)?,
            Slow::Path(path) => {
                let (key, base) = (m.pop(), m.pop());
                let Path { keys: rest, places } = &code.paths[path];
                match along(&base, iter::once(&key).chain(rest)) {
                    Ok(value) => m.stack.push(value),
                    Err((step, kind)) => return Err(self.fail_at(kind, places[step])),
                }
            }
            Slow::Record { made_as, count } => {
                let given = m.stack.take_from(m.stack.len() - count);
                match Record::new(&code.types[made_as], given, &mut self.symbols) {
                    Ok(record) => {
                        made(Made::Record);
                        m.stack.push(Value::Record(record));
                    }
                    Err(kind) => return Err(self.fail_binding(kind, true)),
                }
            }
            _ => unreachable!("a list is built and a binding bound in places of their own"),
        }
        Ok(())
    }

    fn build(&mut self, built: usize, code: &Code, base: usize) -> Result<(), Error> {
        let Cold { slow: op, depth } = code.cold[built];
        if let Some(&top) = depth.get() {
            self.machine.stack.top = base + top;
        }
        let m = &mut self.machine;
        match op {
            Slow::ListStart => m.builders.push(Vec::new()),
            Slow::ListPush => {
                let value = m.pop();
                m.building().push(value);
            }
            Slow::ListSplice => {
                let value = m.pop();
                if !matches!(value, Value::Cons(_) | Value::Empty | Value::Vector(..)) {
                    return Err(self.fail(Fault::NotAListOrVector(culprit(&value))));
                }
                let spread = stepping::spread(&value).map_err(|fault| self.fail(fault))?;
                self.machine.building().extend(spread);
            }
            Slow::CallSplice => {
                let value = m.pop();
                let spread = stepping::spread(&value).map_err(|fault| self.fail(fault))?;
                self.machine.building().extend(spread);
            }
            Slow::ListEnd => {
                let parts = m.builders.pop().expect(BUILDING);
                m.stack.push(parts.into_iter().rfold(Value::Empty, |rest, first| Value::cons(first, rest, None)));
            }
            Slow::ShorthandEnd => {
                let parts = m.builders.pop().expect(BUILDING);
                m.stack.push(written(parts, true));
            }
            Slow::VectorEnd => {
                let parts = m.builders.pop().expect(BUILDING);
                m.stack.push(Value::vector(Vector::of_any(parts)));
            }
            Slow::SetEnd => {
                let parts = m.builders.pop().expect(BUILDING);
                match filled(parts) {
                    Ok(set) => m.stack.push(set),
                    Err(kind) => return Err(self.fail(kind)),
                }
            }
            Slow::TableEnd(keys) => {
                let values = m.builders.pop().expect(BUILDING);
                let mut table = Table::sized(values.len());
                for (key, value) in code.tables[keys].iter().zip(values) {
                    if let Err(kind) = table.insert(key.clone(), value) {
                        return Err(self.fail(kind));
                    }
                }
                m.stack.push(Value::table(table));
            }
            Slow::Markers(splice) => {
                let operands = m.builders.pop().expect(BUILDING);
                m.building().extend(operands.into_iter().map(|operand| Value::marker(operand, splice)));
            }
            _ => unreachable!("only a list is built"),
        }
        Ok(())
    }

    fn bind(&mut self, bound: usize, code: &Code, base: usize) -> Result<usize, Error> {
        let Cold { slow: op, depth } = code.cold[bound];
        if let Some(&top) = depth.get() {
            self.machine.stack.top = base + top;
        }
        let m = &mut self.machine;
        match op {
            Slow::RestArgs(from) => {
                let extras = m.stack.take_from(m.current.base + from);
                let rest = extras.rfold(Value::Empty, |rest, first| Value::cons(first, rest, None));
                m.stack.push(rest);
            }
            Slow::Extras(from) => {
                m.windows.push(m.extras.len());
                m.stack.move_into(m.current.base + from, &mut m.extras);
            }
            Slow::Keys { keys, called } => {
                if let Err(kind) = check_keywords(m.binding(), &code.keys[keys]) {
                    return Err(self.fail_binding(kind, called));
                }
            }
            Slow::Key { keyword, target } => {
                if let Some(value) = passed(m.binding(), &code.symbols[keyword]) {
                    m.stack.push(value);
                    m.current.pc = target;
                }
            }
            Slow::Whole { whole, target } => {
                let given = code.wholes[whole].given(m.binding()).map_err(|kind| self.fail_binding(kind, true))?;
                if let Some(vector) = given {
                    self.machine.stack.push(vector);
                    self.machine.current.pc = target;
                }
            }
            Slow::Fill(whole) => {
                let default = m.pop();
                let whole = &code.wholes[whole];
                let default = whole.default(&default).map_err(|kind| self.fail(kind))?;
                let filled = whole.filled(&default, self.machine.binding());
                let filled = filled.map_err(|kind| self.fail_binding(kind, true))?;
                self.machine.stack.push(filled);
            }
            Slow::Missing(keyword) => {
                let keyword = Value::Keyword(code.symbols[keyword].clone());
                return Err(self.fail_binding(Fault::NotGiven(culprit(keyword)), true));
            }
            Slow::MatchTable { keys, called, .. } => {
                let value = m.pop();
                if !m.matched_table(&value, &code.tables[keys]) {
                    return Err(self.fail_binding(Fault::NoMatch(culprit(&value)), called));
                }
            }
            Slow::Match { required, tail, called, vector } => {
                let value = m.pop();
                let fits = if vector {
                    Ok(m.matched_vector(&value, required, tail))
                } else {
                    m.matched(&value, required, tail)
                };
                if !fits.map_err(|fault| self.fail(fault))? {
                    return Err(self.fail_binding(Fault::NoMatch(culprit(&value)), called));
                }
            }
            Slow::Typed { slot, typed, called } => {
                if let Err(fault) = typed_as(&m.stack[base + slot], code, typed, &mut self.symbols) {
                    return Err(self.fail_binding(fault, called));
                }
            }
            Slow::EndKeys => m.end_keys(),
            _ => unreachable!("only a binding is bound"),
        }
        Ok(self.machine.current.pc)
    }

    #[cold]
    #[inline(never)]
    fn repay(&mut self, slot: usize) -> Result<(), Error> {
        let Self { machine, symbols, .. } = self;
        let returning = &machine.current.code;
        let own = returning.result.get().map(|&typed| returning.typed[typed].kind());
        let unpaid = machine.current.owed.iter().rev().find_map(|(code, at)| {
            let typed = *code.result.get().expect("a function owed a result declares it");
            if own == Some(code.typed[typed].kind()) {
                return None;
            }
            typed_as(&machine.stack.slots[slot], code, typed, symbols).err().map(|fault| (fault, *at))
        });
        match unpaid {
            Some((fault, at)) => Err(self.fail_at(fault, at)),
            None => Ok(()),
        }
    }

    fn throw(&mut self, access: Access, checked: bool) -> Result<(), Error> {
        let m = &mut self.machine;
        let value = m.pop();
        let tag = Counted::clone(m.upvalue(access).tag());
        let returned = checked.then(|| m.current.at());
        self.thrown(tag, value, returned)
    }

    fn thrown(&mut self, tag: Counted<Symbol>, value: Value, returned: Option<Position>) -> Result<(), Error> {
        if self.machine.profiling {
            self.profile_frame();
        }
        let m = &mut self.machine;
        let Some(index) =
            m.catches.iter().rposition(|catch| catch.tag.as_ref().is_some_and(|open| Counted::ptr_eq(open, &tag)))
        else {
            return Err(self.fail(Fault::BlockExited(culprit(&*tag))));
        };
        if let Some(open) = m.catches[index + 1..].iter().rposition(|catch| catch.region.is_some()) {
            let open = index + 1 + open;
            if m.catches[open].region.as_ref().is_some_and(|region| region.pending.is_some()) {
                return Err(self.fail(Fault::LeftDeferred(culprit(&*tag))));
            }
            m.deferring(open, Pending::Return(tag, value, returned));
            return Ok(());
        }
        let catch = m.catches.swap_remove(index);
        m.catches.truncate(index);
        m.unwind(catch.mark);
        let Some(at) = returned else {
            m.stack.push(value);
            return Ok(());
        };
        let code = Counted::clone(&m.current.code);
        let typed = *code.result.get().expect("a return checked lands in a function declaring its result");
        let checked = typed_as(&value, &code, typed, &mut self.symbols);
        self.machine.stack.push(value);
        checked.map_err(|fault| self.fail_at(fault, at))
    }

    fn deferral(&mut self, op: Slow) -> Result<(), Error> {
        let m = &mut self.machine;
        match op {
            Slow::Region(target) => m.open(None, Some(Box::default()), target),
            Slow::Defer => {
                let deferred = m.pop();
                m.region().deferred.push(deferred);
                m.stack.push(Value::Empty);
            }
            Slow::Leave => m.region().pending = Some(Pending::Value),
            Slow::NextDeferred(target) => match m.region().deferred.pop() {
                Some(deferred) => m.stack.push(deferred),
                None => m.current.pc = target,
            },
            _ => return self.resume(),
        }
        Ok(())
    }

    #[cold]
    fn resume(&mut self) -> Result<(), Error> {
        let m = &mut self.machine;
        let catch = m.catches.pop().expect("a body that defers is open");
        match catch.region.and_then(|region| region.pending) {
            Some(Pending::Error(error)) => Err(error),
            Some(Pending::Return(tag, value, returned)) => {
                m.pop();
                self.thrown(tag, value, returned)
            }
            Some(Pending::Leave(depth, leaving)) => {
                m.pop();
                self.leave_frames(depth, leaving)
            }
            Some(Pending::Value) | None => Ok(()),
        }
    }

    #[inline(never)]
    fn open_try(&mut self, target: usize) -> Result<(), Error> {
        let handler = self.machine.top().clone();
        let takes = match self.resolve(&handler)? {
            Target::Code(code, _) => code.required == 2 || code.required < 2 && code.rest,
            Target::Methods(global) => self.operators.values[global].as_ref().is_some_and(
                |object| matches!(&*object.global().inside.borrow(), Inside::Methods(methods) if methods.count() == 2),
            ),
            Target::Builtin(Builtin::Hosted(index), _) => self.outside.hosts.takes(index, 2),
            Target::Builtin(builtin, _) => builtin.takes(2),
        };
        if !takes {
            let named = match &handler {
                Value::Symbol(name) => culprit(name),
                function => culprit(function),
            };
            return Err(self.fail(Fault::NotTwoArguments(named)));
        }
        self.machine.open(None, None, target);
        Ok(())
    }

    #[inline(never)]
    fn in_module(&mut self) -> Result<(), Error> {
        let module = self.machine.pop();
        if !self.entering {
            return Err(self.fail(Fault::Misplaced("in-module")));
        }
        self.switch_by(&module).map_err(|kind| self.fail(kind))?;
        self.machine.stack.push(Value::True);
        Ok(())
    }

    fn urandom(&mut self) -> Result<(), Error> {
        let count = self.machine.pop();
        let name = self.symbols.intern(home(error::OS), "urandom");
        let drawn = urandom::bits(&count, &name).map_err(|kind| self.fail(kind))?;
        self.machine.stack.push(drawn);
        Ok(())
    }

    #[inline(never)]
    fn arithmetic(&mut self, operator: Operation, builtin: usize) -> Result<(), Error> {
        let result =
            self.machine.reckoned().map(|(left, right, kind)| (kind.round(operator.floats(left, right)), kind));
        let Some((result, kind)) = result.filter(|(result, _)| result.is_finite()) else {
            return self.builtin(builtin, 2);
        };
        self.machine.answer(kind.value(result));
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
        let Called { builtin, name } = &m.current.code.builtins[builtin];
        let builtin = *builtin;
        let name = name.clone();
        match self.computing(builtin, &name, start) {
            Ok(value) => {
                let m = &mut self.machine;
                m.cut(start);
                m.stack.push(value);
                Ok(())
            }
            Err(kind) => Err(self.fail(kind)),
        }
    }

    fn computing(&mut self, builtin: Builtin, name: &Symbol, start: usize) -> Result<Value, Fault> {
        if !self.machine.profiling {
            return self.compute(builtin, name, start);
        }
        self.profile_frame();
        let computed = self.compute(builtin, name, start);
        self.profile_builtin(name);
        computed
    }

    fn compute(&mut self, builtin: Builtin, name: &Symbol, start: usize) -> Result<Value, Fault> {
        if let Builtin::Clock = builtin
            && !self.is_loadable(modules::OS)
        {
            return Err(Fault::Missing(culprit(modules::OS)));
        }
        if let Builtin::Process(program) = builtin {
            let Self { machine, symbols, errors, left, stop, outside, .. } = self;
            let mut say = |text: &str| printed(errors, left, stop, &Value::string(text.to_owned()), "");
            let reach = &outside.reach;
            let value = process::compute(program, name, &machine.stack[start..], symbols, stop, reach, &mut say)?;
            return Ok(value);
        }
        let arguments = &mut self.machine.stack[start..];
        if !builtin.prints() {
            return computed(builtin, name, arguments, &mut self.symbols, &mut self.outside);
        }
        let calling = self.calling();
        let _viewing = Viewing::new(Some(self.view(calling)));
        match (builtin, &self.machine.stack[start..]) {
            (Builtin::Symbol, [Value::Symbol(given)]) => {
                Ok(Value::Symbol(modules::plain(&mut self.symbols, &self.modules, home(calling), given.name())))
            }
            (Builtin::Symbol, [given]) => {
                let read = builtins::name(given, reads_as_symbol)?;
                Ok(Value::Symbol(modules::plain(&mut self.symbols, &self.modules, home(calling), &read)))
            }
            _ => computed(builtin, name, &mut self.machine.stack[start..], &mut self.symbols, &mut self.outside),
        }
    }

    fn lend_at(
        &mut self,
        code: &Code,
        pc: usize,
        base: usize,
        (count, at, lent): (u8, Slot, u32),
    ) -> Result<(), Error> {
        self.machine.stack.top = base + usize::from(at) + usize::from(count);
        self.lend(code.sides[pc - 1].builtin as usize, usize::from(count), &code.lent[lent as usize], base)
    }

    fn lend(&mut self, builtin: usize, count: usize, lent: &[Lend], base: usize) -> Result<(), Error> {
        let start = self.machine.stack.len() - count;
        let Called { builtin, name } = self.machine.current.code.builtins[builtin].clone();
        let computed = self.computing(builtin, &name, start);
        let m = &mut self.machine;
        for &Lend { argument, home } in lent {
            m.stack.slots.swap(start + argument, base + home);
        }
        match computed {
            Ok(value) => {
                let m = &mut self.machine;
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

    fn hold(&self, holder: Holder, value: Value) {
        let cell = match holder {
            Holder::Cell(cell) => self.machine.cell(cell).cell(),
            Holder::Captured(index) => self.machine.current.captured(index).cell(),
        };
        if value.nests() {
            Counted::list(cell, List::Candidates);
        }
        cell.set(value);
    }

    fn make(&mut self, Make { global, plan, keywords }: &Make, count: usize, tail: bool) -> Result<(), Error> {
        let target = self.reached(*global);
        let start = self.machine.stack.len() - count;
        if let Some(Target::Code(code, _)) = &target
            && code.constructor.as_ref().is_some_and(|known| Counted::ptr_eq(known, &plan.constructor))
        {
            let made = plan.made(&self.machine.stack[start..], &mut self.symbols).map_err(|kind| self.fail(kind))?;
            self.machine.cut(start);
            made::made(Made::Record);
            self.machine.stack.push(Value::Record(made));
            return Ok(());
        }
        let m = &mut self.machine;
        let values: Vec<Value> = m.stack.take_from(start).collect();
        let pairs = keywords.iter().cloned().map(Value::Keyword).zip(values);
        m.stack.extend(pairs.flat_map(|(keyword, value)| [keyword, value]));
        match target {
            Some(target) => self.enter_target(target, 2 * count, tail),
            None => Err(self.undefined_function(*global)),
        }
    }

    fn enter_method(&mut self, global: usize, count: usize, tail: bool, sited: bool) -> Result<(), Error> {
        let object = self.operators.values[global].as_ref().expect("a function with methods is defined");
        let mut inside = object.global().inside.borrow_mut();
        let Inside::Methods(methods) = &mut *inside else { unreachable!("only a function with methods chooses one") };
        let methods = Counted::get_mut(methods).expect("one function holds its methods");
        let start = self.machine.stack.len() - count;
        let version = [self.symbols.groups.version, self.dispatch];
        let current = &self.machine.current;
        let site = sited.then(|| &current.code.sites[current.code.sides[current.pc - 1].builtin as usize]);
        let arguments = &self.machine.stack[start..];
        if let Some(function) = site.and_then(|site| site.get().chosen(version, |kinds| methods.sits(kinds, arguments)))
        {
            let (code, env) = (Counted::clone(&function.code), function.env.clone());
            drop((function, inside));
            return self.enter(code, env, count, tail);
        }
        match methods.choose(arguments, &mut self.symbols) {
            Ok((function, settled)) => {
                let (code, env) = (Counted::clone(&function.code), function.env.clone());
                if settled && let Some(site) = site {
                    let function = Counted::clone(function);
                    if let Some(kinds) = methods.kinds(arguments) {
                        site.set(Site::of(version, kinds, &function));
                    }
                }
                drop(inside);
                self.enter(code, env, count, tail)
            }
            Err(unfit) => {
                let name = culprit(&self.operators.names[global]);
                Err(self.fail(match unfit {
                    Unfit::Count => Fault::ArgumentCount(name),
                    Unfit::None(types) => Fault::NoMethod(name, types),
                    Unfit::Neither(clash) => Fault::NeitherCloser(name, clash),
                    Unfit::Stopped => Fault::Stopped,
                }))
            }
        }
    }

    fn define_method(&mut self, code: &MethodCode) -> Result<(), Error> {
        let MethodCode { global, function, wanted, source } = code;
        let function = self.machine.closure(*function);
        self.dispatch += 1;
        let object = Counted::clone(self.object(*global));
        let module = &self.modules[home(*source)];
        let name = &self.operators.names[*global];
        self.macros.remove(name);
        let loaded = module.methods.get(name).map_or(&[][..], Vec::as_slice);
        let method = Method { wanted: Counted::clone(wanted), module: Words::from(&*module.name), function };
        let mut inside = object.global().inside.borrow_mut();
        if !matches!(*inside, Inside::Methods(_)) {
            *inside = Inside::Methods(Counted::new(Methods::default()));
        }
        let Inside::Methods(methods) = &mut *inside else { unreachable!("methods were made") };
        let methods = Counted::get_mut(methods).expect("one function holds its methods");
        match methods.add(method, loaded) {
            Ok(()) => Ok(()),
            Err(clash) => {
                let name = culprit(&self.operators.names[*global]);
                Err(self.fail(match clash {
                    Clash::Count(count) => Fault::MethodCount(name, count),
                    Clash::Twice => Fault::DefinedTwice(name),
                }))
            }
        }
    }

    pub(crate) fn object(&mut self, global: usize) -> &Counted<Function> {
        let name = &self.operators.names[global];
        self.operators.values[global].get_or_insert_with(|| {
            made::made(Made::Fn);
            Counted::new(Function::object(name.clone(), global))
        })
    }

    pub(crate) fn enter_target(&mut self, target: Target, count: usize, tail: bool) -> Result<(), Error> {
        match target {
            Target::Code(code, env) => self.enter(code, env, count, tail),
            Target::Methods(global) => self.enter_method(global, count, tail, false),
            Target::Builtin(builtin, name) => {
                let start = self.machine.stack.len() - count;
                let value = self.computing(builtin, &name, start).map_err(|kind| self.fail(kind))?;
                self.machine.cut(start);
                self.machine.stack.push(value);
                Ok(())
            }
        }
    }

    #[inline]
    pub(crate) fn enter(
        &mut self,
        code: Counted<Code>,
        env: Option<Counted<Env>>,
        count: usize,
        tail: bool,
    ) -> Result<(), Error> {
        if due(&mut self.machine.ticks) && code.role != Role::Deferred {
            self.checked(&code, env.as_ref(), count, tail)?;
        }
        let m = &mut self.machine;
        let start = m.stack.top - count;
        m.stack.ensure(if tail { m.current.base } else { start }, code.deepest + count);
        let plain = code.cells == 0 && code.required == count;
        if !plain || m.waiting.len() >= self.fast_depth {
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

    fn enter_fully(
        &mut self,
        code: Counted<Code>,
        env: Option<Counted<Env>>,
        count: usize,
        tail: bool,
    ) -> Result<(), Error> {
        if !accepts(code.required, code.more, count) {
            let called = code.name.as_ref().map_or_else(|| culprit(code.called()), culprit);
            return Err(self.fail(unfit(&code, Fault::ArgumentCount(called))));
        }
        let cells = code.cells;
        if !tail && self.machine.waiting.len() >= self.depth_limit {
            return Err(self.fail(Fault::RecursionTooDeep(self.depth_limit)));
        }
        if self.fast_depth == 0 {
            self.watch(&code, count, tail);
        }
        let m = &mut self.machine;
        if tail {
            m.reuse(code, env, count);
        } else {
            let base = m.stack.len() - count;
            m.waiting.push(m.current.suspend(code, env, base, m.cells.len()));
        }
        if cells > 0 {
            m.cells.resize(m.cells.len() + cells, None);
        }
        Ok(())
    }

    #[inline(never)]
    fn watch(&mut self, code: &Counted<Code>, count: usize, tail: bool) {
        if self.machine.profiling {
            self.profile_frame();
        }
        self.trace_call(code, count, tail);
        if self.debugging.as_ref().is_some_and(|debugging| debugging.on()) {
            self.machine.keep(code, count, tail);
        }
    }

    #[inline(never)]
    fn ask_next(&mut self) -> Result<(), Error> {
        let function = match self.machine.top() {
            Value::Function(function) if function.generator => Counted::clone(function),
            other => return Err(self.fail(Fault::NotAGenerator(culprit(other)))),
        };
        if let Runs::Walk(walk) = &function.runs {
            self.ticked()?;
            let Some(item) = advance(&mut walk.borrow_mut()) else {
                return Err(self.fail(Fault::NoNext(culprit(Value::Function(function)))));
            };
            let m = &mut self.machine;
            mem::replace(m.stack.last_mut().expect(OPERAND), item).release();
            m.current.pc += 1;
            return Ok(());
        }
        self.machine.stack.push(Value::Symbol(self.end.clone()));
        if let Runs::Through(_) = function.runs {
            return self.enter_global(&function, 1, false);
        }
        self.enter(Counted::clone(&function.code), function.env.clone(), 1, false)
    }

    #[inline(never)]
    fn asked_next(&mut self) -> Result<(), Error> {
        let item = self.machine.pop();
        if matches!(&item, Value::Symbol(symbol) if *symbol == self.end) {
            return Err(self.fail(Fault::NoNext(culprit(self.machine.top()))));
        }
        mem::replace(self.machine.stack.last_mut().expect(OPERAND), item).release();
        Ok(())
    }

    fn ask(&mut self, place: usize) -> Result<(), Error> {
        let m = &mut self.machine;
        let (function, end) = generator(m.place(place)).expect("only a generator is asked");
        let (function, end) = (Counted::clone(function), end.clone());
        m.stack.push(Value::Symbol(end));
        match function.runs {
            Runs::Walk(_) => {
                self.ticked()?;
                self.machine.walked(&function);
                Ok(())
            }
            Runs::Global(_) | Runs::Through(_) => self.enter_global(&function, 1, false),
            Runs::Code => self.enter(Counted::clone(&function.code), function.env.clone(), 1, false),
        }
    }

    #[inline(never)]
    fn enter_global(&mut self, function: &Function, count: usize, tail: bool) -> Result<(), Error> {
        let target = self.target(function)?;
        self.enter_target(target, count, tail)
    }

    fn spread(&mut self, call: Slow, code: &Code) -> Result<(), Error> {
        let m = &mut self.machine;
        let arguments = m.builders.pop().expect(BUILDING);
        let count = arguments.len();
        m.stack.extend(arguments);
        match call {
            Slow::Global { global, tail, .. } => self.call_operator(global, count, tail, false),
            Slow::Local { callee, tail, .. } => self.call_local(code.callees[callee], count, tail),
            Slow::Builtin { builtin, .. } => self.builtin(builtin, count),
            Slow::Dynamic { builtin, tail, .. } => self.dispatch(&code.builtins[builtin], count, tail),
            _ => unreachable!("only a call spreads its arguments"),
        }
    }

    fn dispatch(&mut self, Called { builtin, name }: &Called, count: usize, tail: bool) -> Result<(), Error> {
        let start = self.machine.stack.len() - count;
        if matches!(builtin, Builtin::Call)
            && let Some(quick) = self.quickly(start)
        {
            let function = self.machine.extract(start);
            return match (quick, function) {
                (Quick::Code(code, env), _) => self.enter(code, env, count - 1, tail),
                (Quick::Walk(function), _) if count == 2 => {
                    self.machine.walked(&function);
                    Ok(())
                }
                (Quick::Walk(function), _) => self.enter(Counted::clone(&function.code), None, count - 1, tail),
                (Quick::Builtin(builtin), Value::Symbol(name)) => {
                    self.enter_target(Target::Builtin(builtin, name), count - 1, tail)
                }
                (Quick::Builtin(builtin), Value::Function(function)) => {
                    let name = self.operators.names[function.global().index].clone();
                    self.enter_target(Target::Builtin(builtin, name), count - 1, tail)
                }
                _ => unreachable!("only a name or a global function is of a built-in"),
            };
        }
        let (mut builtin, mut name) = (*builtin, name.clone());
        loop {
            if matches!(builtin, Builtin::Expand) {
                return self.expand(&name, start, tail);
            }
            if self.machine.stack.len() == start {
                return Err(self.fail(Fault::ArgumentCount(culprit(name))));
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
        let global = match self.machine.stack.get(start)? {
            Value::Function(function) => match &function.runs {
                Runs::Code => return Some(Quick::Code(Counted::clone(&function.code), function.env.clone())),
                Runs::Walk(_) => return Some(Quick::Walk(Counted::clone(function))),
                Runs::Global(global) => global,
                Runs::Through(function) => function.global(),
            },
            Value::Symbol(name) => match self.operators.get(name) {
                Some(object) => object.global(),
                None => return name.builtin().filter(|builtin| !builtin.calls()).map(Quick::Builtin),
            },
            _ => return None,
        };
        match &*global.inside.borrow() {
            Inside::Code(code, env) => Some(Quick::Code(Counted::clone(code), env.clone())),
            Inside::Builtin(builtin) if !builtin.calls() => Some(Quick::Builtin(*builtin)),
            Inside::Builtin(_) | Inside::Methods(_) | Inside::Nothing => None,
        }
    }

    fn expand(&mut self, name: &Symbol, start: usize, tail: bool) -> Result<(), Error> {
        let [form] = &self.machine.stack[start..] else {
            return Err(self.fail(Fault::ArgumentCount(culprit(name))));
        };
        let Value::Cons(cell) = form else { return Ok(()) };
        let Value::Symbol(operator) = &cell.first else { return Ok(()) };
        if cell.is_shorthand() {
            return Ok(());
        }
        if self.is_unread_macro(operator) {
            let operator = operator.clone();
            self.ready(&operator);
            return self.expand(name, start, tail);
        }
        let Some(function) = self.macros.get(operator) else { return Ok(()) };
        let arguments = stepping::items(&cell.rest).owned().map_err(|stopped| self.fail(stopped.into()))?;
        let (code, env, count) = (Counted::clone(&function.code), function.env.clone(), arguments.len());
        self.machine.stack.truncate(start);
        self.machine.stack.extend(arguments);
        self.enter(code, env, count, tail)
    }

    pub(crate) fn resolve(&mut self, function: &Value) -> Result<Target, Error> {
        let name = match function {
            Value::Function(function) => return self.target(function),
            Value::Symbol(name) => name,
            _ => return Err(self.fail(Fault::NotAFunction(culprit(function)))),
        };
        self.global(name).ok_or_else(|| self.fail(Fault::UndefinedFunction(culprit(name))))
    }

    fn global(&mut self, name: &Symbol) -> Option<Target> {
        self.ready(name);
        let defined = self.operators.find(name).and_then(|global| self.reached(global));
        defined.or_else(|| name.builtin().map(|builtin| Target::Builtin(builtin, name.clone())))
    }
}

fn ends(error: &Error) -> bool {
    error.kind() == ErrorKind::Stopped
}

const INTERVAL: u32 = 1_024;

#[inline(always)]
fn due(ticks: &mut u32) -> bool {
    let due = *ticks == 0;
    *ticks = if due { INTERVAL } else { *ticks - 1 };
    due
}

fn unfit(code: &Code, kind: Fault) -> Fault {
    match &code.name {
        Some(name) if code.role == Role::CoreMacro => Fault::Malformed(culprit(name)),
        _ => kind,
    }
}

pub(crate) fn accepts(required: usize, more: bool, count: usize) -> bool {
    count == required || (more && count > required)
}

pub(crate) fn passed(arguments: &[Value], keyword: &Symbol) -> Option<Value> {
    arguments.as_chunks().0.iter().find_map(|[key, value]| match key {
        Value::Keyword(key) if key == keyword => Some(value.clone()),
        _ => None,
    })
}

fn check_keywords(extra: &[Value], keys: &[Symbol]) -> Result<(), Fault> {
    let (pairs, odd) = extra.as_chunks();
    for (index, [argument, _]) in pairs.iter().enumerate() {
        let Value::Keyword(keyword) = argument else { return Err(Fault::NotAKeyword(culprit(argument))) };
        if !keys.contains(keyword) {
            return Err(Fault::UnknownKeyword(culprit(argument)));
        }
        if passed(pairs[..index].as_flattened(), keyword).is_some() {
            return Err(Fault::GivenTwice(culprit(argument)));
        }
    }
    match odd {
        [keyword @ Value::Keyword(_)] => Err(Fault::NoKeywordValue(culprit(keyword))),
        [other, ..] => Err(Fault::NotAKeyword(culprit(other))),
        [] => Ok(()),
    }
}

fn keyed<const N: usize>(pairs: [(&Value, Value); N]) -> Value {
    let mut table = Table::sized(N);
    for (key, value) in pairs {
        table.insert(key.clone(), value).expect("a keyword is a key");
    }
    Value::table(table)
}

fn typed_as(value: &Value, code: &Code, typed: usize, symbols: &mut Symbols) -> Result<(), Fault> {
    let typed = &code.typed[typed];
    of_type(value, typed.kind(), symbols).map_err(|fault| match typed {
        Typed::Local { name, typing, .. } => Fault::In(Box::new(fault), typing.word(), culprit(name)),
        Typed::Result(_) => Fault::In(Box::new(fault), "result of", culprit(&*function_named(code))),
    })
}

pub(crate) fn function_named(code: &Code) -> Cow<'_, str> {
    match (&code.name, code.within.get()) {
        (Some(name), _) => Cow::Borrowed(name.name()),
        (None, Some(Within::Global(name) | Within::Local(name))) => Cow::Owned(format!("fn in {}", name.name())),
        (None, None) => Cow::Borrowed("fn"),
    }
}

#[inline(always)]
fn take(frame: &mut Window, from: Slot) -> Value {
    mem::replace(&mut frame[usize::from(from)], Value::Gone)
}

#[inline(never)]
fn got(holder: &Value, key: &Value) -> Option<Value> {
    match holder {
        Value::Record(record) => record.get(key).ok(),
        Value::Vector(stamp, vector) => element_at(*stamp, vector, key).ok(),
        mapping => mappings::get(mapping, key).ok(),
    }
}

#[inline(always)]
fn got_key(frame: &mut Window, into: Slot, from: Slot, key: &Value, taken: bool) -> bool {
    let Some(value) = got(&frame[usize::from(from)], key) else { return false };
    if taken {
        take(frame, from).release();
    }
    put(frame, into, value);
    true
}

#[inline(never)]
fn got_at(frame: &mut Window, into: Slot, [from, key]: [Slot; 2], taken: u8) -> bool {
    let Some(value) = got(&frame[usize::from(from)], &frame[usize::from(key)]) else { return false };
    if taken & 1 != 0 {
        take(frame, from).release();
    }
    if taken & 2 != 0 {
        take(frame, key).release();
    }
    put(frame, into, value);
    true
}

#[inline(always)]
fn place(frame: &mut Window, slot: Slot) -> &mut Place {
    frame[usize::from(slot)..].first_chunk_mut().expect("a loop keeps its places")
}

#[inline(always)]
fn truthy(frame: &mut Window, from: Slot, taken: bool) -> bool {
    let value = &frame[usize::from(from)];
    let truthy = !matches!(value, Value::False);
    if taken && !value.is_plain() {
        take(frame, from).release();
    }
    truthy
}

#[inline(always)]
fn part(frame: &mut Window, into: Slot, from: Slot, taken: bool, part: impl Fn(&Cons) -> &Value) -> bool {
    let Value::Cons(cell) = &frame[usize::from(from)] else { return false };
    let value = part(cell).clone();
    if taken {
        take(frame, from).release();
    }
    put(frame, into, value);
    true
}

#[inline(always)]
fn emptied(frame: &mut Window, into: Slot, from: Slot, taken: bool) -> bool {
    let result = match &frame[usize::from(from)] {
        Value::Empty => Value::True,
        Value::Cons(_) => Value::False,
        _ => return false,
    };
    if taken {
        take(frame, from).release();
    }
    put(frame, into, result);
    true
}

#[inline(always)]
fn fill_from(frame: &mut Window, into: Slot, from: Slot, taken: bool) {
    if taken {
        let value = take(frame, from);
        fill(frame, into, value);
    } else if let Ok([from, into]) = frame.get_disjoint_mut([usize::from(from), usize::from(into)]) {
        from.clone_to(into);
    }
}

#[inline(always)]
fn put_from(frame: &mut Window, into: Slot, from: Slot, taken: bool) {
    let value = carry(frame, from, taken);
    put(frame, into, value);
}

#[inline(always)]
fn clear(frame: &mut Window, from: Slot, count: Slot) {
    for value in &mut frame[usize::from(from)..usize::from(from) + usize::from(count)] {
        mem::replace(value, Value::Gone).release();
    }
}

#[inline]
fn put(frame: &mut Window, into: Slot, value: Value) {
    mem::replace(&mut frame[usize::from(into)], value).release();
}

#[inline]
fn float_pair(left: &Value, right: &Value) -> Option<(f64, f64)> {
    match (left, right) {
        (Value::Float(left), Value::Float(right)) => Some((left.get(), right.get())),
        (Value::Float(_) | Value::Float32(_), _) | (_, Value::Float(_) | Value::Float32(_)) => {
            Some((widened(left)?, widened(right)?))
        }
        _ => None,
    }
}

fn carry_at(slots: &mut [Value], at: usize, taken: bool) -> Value {
    if taken { mem::replace(&mut slots[at], Value::Gone) } else { slots[at].clone() }
}

#[inline]
fn carry(frame: &mut Window, from: Slot, taken: bool) -> Value {
    if taken { mem::replace(&mut frame[usize::from(from)], Value::Gone) } else { frame[usize::from(from)].clone() }
}

#[inline]
fn fill(frame: &mut Window, into: Slot, value: Value) {
    value.fill(&mut frame[usize::from(into)]);
}

fn written(parts: Vec<Value>, shorthand: bool) -> Value {
    let mut parts = parts.into_iter();
    let first = parts.next().expect("a form is built with its operator");
    Value::placed(first, Value::listed(parts), None, shorthand)
}

fn printed(
    place: &mut Option<Printed>,
    left: &mut Option<usize>,
    stop: &AtomicBool,
    value: &Value,
    end: &str,
) -> Result<(), Fault> {
    match place {
        Some(Printed { into, screen: true }) => {
            if let Some(room) = *left {
                let (shown, rest) = shown_print(value, end, room);
                into(&shown);
                *left = rest;
            }
        }
        Some(Printed { into, screen: false }) => {
            let mut pieces = Pieces { text: String::new(), output: &mut **into, stop };
            let written = text_into(&mut pieces, value).and_then(|()| pieces.write_str(end));
            pieces.send();
            if written.is_err() {
                stop.store(false, Ordering::Relaxed);
                return Err(Fault::Stopped);
            }
        }
        None => {}
    }
    Ok(())
}
