use std::cell::RefCell;
use std::fmt::Write;
use std::rc::{Rc, Weak};
use std::sync::Arc;

use crate::builtins::{Builtin, Comparison, Operator};
use crate::error::{Position, located};
use crate::methods::{SITE_KINDS, Signature};
use crate::record::{Constructor, Plan, Type, Whole};
use crate::standard::StandardStream;
use crate::value::{Function, Pending, Symbol, Value, set_aside};

pub(crate) type Cell = RefCell<Value>;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Access {
    Cell(usize),
    Own,
    Captured(usize),
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Tail {
    None,
    Rest,
    Keys,
}

pub(crate) type Slot = u16;

#[derive(Clone, Copy)]
pub(crate) enum Op {
    Constant { into: Slot, index: u32 },
    Move { into: Slot, from: Slot },
    Take { into: Slot, from: Slot },
    Store { into: Slot, from: Slot },
    Put { into: Slot, from: Slot },
    GetCell { into: Slot, cell: u32 },
    GetCaptured { into: Slot, index: u32 },
    SetCell { from: Slot, taken: bool, cell: u32 },
    SetCaptured { from: Slot, taken: bool, index: u32 },
    Clear { from: Slot, count: Slot },
    Unwind { from: Slot, count: Slot },
    Jump(u32),
    JumpIfFalse { from: Slot, target: u32, taken: bool },
    JumpIfTrue { from: Slot, target: u32, taken: bool },
    Next { slot: Slot, target: u32 },
    NextPair { slot: Slot, target: u32 },
    Loop { slot: Slot, target: u32 },
    Arithmetic { operator: Operator, into: Slot, left: Slot, right: Slot },
    ArithmeticWith { operator: Operator, into: Slot, left: Slot, with: i16 },
    Fold { operator: Operator, count: u8, at: Slot },
    Compare { comparison: Comparison, into: Slot, left: Slot, right: Slot },
    CompareWith { comparison: Comparison, into: Slot, left: Slot, with: i16 },
    Unless { comparison: Comparison, left: Slot, right: Slot, target: u16 },
    UnlessWith { comparison: Comparison, left: Slot, with: i16, target: u16 },
    When { comparison: Comparison, left: Slot, right: Slot, target: u16 },
    WhenWith { comparison: Comparison, left: Slot, with: i16, target: u16 },
    First { into: Slot, from: Slot, taken: bool },
    Rest { into: Slot, from: Slot, taken: bool },
    Cons { into: Slot, first: Slot, rest: Slot, taken: u8 },
    GetKey { into: Slot, from: Slot, key: Slot, taken: bool },
    GetAt { into: Slot, from: Slot, key: Slot, taken: u8 },
    Empty { into: Slot, from: Slot, taken: bool },
    Not { into: Slot, from: Slot, taken: bool },
    Builtin { count: u8, at: Slot, builtin: u32 },
    Lend { count: u8, at: Slot, lent: u32 },
    Call { count: u8, at: Slot, tail: bool },
    Global { count: u8, at: Slot, global: u32 },
    TailGlobal { count: u8, at: Slot, global: u32 },
    Local { count: u8, at: Slot, callee: u32 },
    TailLocal { count: u8, at: Slot, callee: u32 },
    Return { from: Slot, count: Slot },
    Build(u32),
    Bind(u32),
    Cold(u32),
}

#[derive(Clone, Copy, Default)]
pub(crate) struct Side {
    pub(crate) builtin: u32,
    pub(crate) top: Slot,
    pub(crate) taken: u8,
}

const _: () = assert!(size_of::<Op>() == 8);

#[derive(Clone, Copy)]
pub(crate) enum Slow {
    Far { op: Op, target: usize },
    PutKey { into: Slot, from: Slot, value: Slot, key: usize, taken: u8 },
    Constant(usize),
    Lend { builtin: usize, count: usize, lent: usize },
    Get(usize),
    Take(usize),
    GetCell(usize),
    GetCaptured(usize),
    Set(usize),
    SetCell(usize),
    SetCaptured(usize),
    Update(usize),
    MakeCell { slot: usize, cell: usize },
    Pop,
    Jump(usize),
    Redo(usize),
    JumpIfFalse(usize),
    Case(usize),
    Walk,
    WalkBeside,
    WalkRange(usize),
    Next { slot: usize, target: usize },
    NextPair { slot: usize, target: usize },
    Ended { slot: usize, target: usize },
    Loop { slot: usize, target: usize },
    Again { slot: usize, target: usize },
    Ask,
    Asked,
    NextRow { row: usize, target: usize },
    NextRowAgain { row: usize, target: usize },
    Drop(usize),
    Unwind { values: usize, builders: usize },
    Closure(usize),
    Member(usize),
    Group { group: usize, cell: usize },
    DefineConst(usize),
    DefineFn { global: usize, function: usize },
    DefineMacro { global: usize, function: usize },
    DefineMethod(usize),
    Catch { block: usize, target: usize },
    Try(usize),
    Uncatch,
    Region(usize),
    Defer,
    Leave,
    NextDeferred(usize),
    Resume,
    Throw(Access),
    ListStart,
    ListPush,
    ListSplice,
    CallSplice,
    ListEnd,
    ShorthandEnd,
    VectorEnd,
    SetEnd,
    TableEnd(usize),
    Markers(bool),
    Record { made_as: usize, count: usize },
    Path(usize),
    Make { make: usize, count: usize, tail: bool },
    Arithmetic { operator: Operator, builtin: usize },
    Fold { operator: Operator, builtin: usize, count: usize },
    Compare { comparison: Comparison, builtin: usize },
    First(usize),
    Rest(usize),
    Cons(usize),
    Empty(usize),
    Not,
    Print(StandardStream),
    Sleep,
    Urandom,
    InModule,
    Builtin { builtin: usize, count: usize },
    Global { global: usize, count: usize, tail: bool },
    Local { callee: usize, count: usize, tail: bool },
    Dynamic { builtin: usize, count: usize, tail: bool },
    Spread(usize),
    Return,
    RestArgs(usize),
    Extras(usize),
    Keys { keys: usize, called: bool },
    Key { keyword: usize, target: usize },
    Missing(usize),
    Whole { whole: usize, target: usize },
    Fill(usize),
    Match { required: usize, tail: Tail, called: bool, vector: bool },
    MatchTable { keys: usize, count: usize, called: bool },
    EndKeys,
    Reach { sticker: usize, tail: bool },
    Stick,
    Unstick(usize),
}

#[derive(Default)]
pub(crate) struct Site {
    version: (u64, u64),
    kinds: [u64; SITE_KINDS],
    function: Option<Weak<Function>>,
}

#[derive(Clone)]
pub(crate) enum Within {
    Global(Symbol),
    Local(Symbol),
}

pub(crate) struct Variable {
    pub(crate) name: Symbol,
    pub(crate) storage: Storage,
    pub(crate) start: usize,
    pub(crate) end: usize,
}

#[derive(Clone, Copy)]
pub(crate) enum Storage {
    Slot(usize),
    Cell(usize),
}

#[derive(Default)]
pub(crate) struct Code {
    pub(crate) name: Option<Symbol>,
    pub(crate) within: Option<Within>,
    pub(crate) made_at: Option<Position>,
    pub(crate) written: Option<Value>,
    pub(crate) captured: Box<[Option<Symbol>]>,
    pub(crate) variables: Vec<Variable>,
    pub(crate) ops: Vec<Op>,
    pub(crate) cold: Vec<(Slow, Option<usize>)>,
    pub(crate) sides: Vec<Side>,
    pub(crate) positions: Vec<Position>,
    pub(crate) constants: Vec<Value>,
    pub(crate) symbols: Vec<Symbol>,
    pub(crate) functions: Vec<Nested>,
    pub(crate) groups: Vec<GroupCode>,
    pub(crate) blocks: Vec<(Symbol, usize)>,
    pub(crate) builtins: Vec<(Builtin, Symbol)>,
    pub(crate) callees: Vec<(Access, usize)>,
    pub(crate) calls: Vec<Slow>,
    pub(crate) keys: Vec<Box<[Symbol]>>,
    pub(crate) cases: Vec<Vec<(Value, usize)>>,
    pub(crate) tables: Vec<Box<[Value]>>,
    pub(crate) types: Vec<Rc<Type>>,
    pub(crate) wholes: Vec<Whole>,
    pub(crate) paths: Vec<Path>,
    pub(crate) makes: Vec<Make>,
    pub(crate) methods: Vec<MethodCode>,
    pub(crate) constructor: Option<Rc<Constructor>>,
    pub(crate) rows: Vec<Row>,
    pub(crate) updates: Vec<Update>,
    pub(crate) lent: Vec<Box<[(usize, usize)]>>,
    pub(crate) sites: Vec<RefCell<Site>>,
    pub(crate) cells: usize,
    pub(crate) deepest: usize,
    pub(crate) required: usize,
    pub(crate) more: bool,
    pub(crate) rest: bool,
    pub(crate) role: Role,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Role {
    #[default]
    Plain,
    CoreMacro,
    Deferred,
}

#[derive(Clone, Copy)]
pub(crate) struct Row {
    pub(crate) slot: usize,
    pub(crate) count: usize,
    pub(crate) spread: bool,
}

pub(crate) struct MethodCode {
    pub(crate) global: usize,
    pub(crate) function: usize,
    pub(crate) wanted: Signature,
    pub(crate) source: u32,
}

pub(crate) struct Make {
    pub(crate) global: usize,
    pub(crate) plan: Plan,
    pub(crate) keywords: Box<[Symbol]>,
}

pub(crate) type Path = (Box<[Value]>, Box<[Position]>);

#[derive(Clone, Copy)]
pub(crate) struct Update {
    pub(crate) holder: Holder,
    pub(crate) builtin: usize,
    pub(crate) count: usize,
}

#[derive(Clone, Copy)]
pub(crate) enum Holder {
    Cell(usize),
    Captured(usize),
}

pub(crate) struct Nested {
    pub(crate) code: Rc<Code>,
    pub(crate) captures: Box<[Access]>,
}

pub(crate) struct GroupCode {
    pub(crate) members: Rc<[Rc<Code>]>,
    pub(crate) captures: Box<[Access]>,
}

#[derive(Default)]
pub(crate) struct Env {
    pub(crate) members: Option<Rc<[Rc<Code>]>>,
    pub(crate) upvalues: Vec<Upvalue>,
}

#[derive(Clone)]
pub(crate) enum Upvalue {
    Cell(Rc<Cell>),
    Group(Rc<Env>),
    Tag(Rc<Symbol>),
}

pub(crate) struct Names<'a> {
    pub(crate) globals: &'a [Symbol],
    pub(crate) operators: &'a [Symbol],
    pub(crate) paths: &'a [Arc<str>],
}

impl Site {
    pub(crate) fn chosen(
        &self,
        version: (u64, u64),
        sits: impl FnOnce(&[u64; SITE_KINDS]) -> bool,
    ) -> Option<Rc<Function>> {
        if self.version != version || !sits(&self.kinds) {
            return None;
        }
        self.function.as_ref()?.upgrade()
    }

    pub(crate) fn note(&mut self, version: (u64, u64), kinds: [u64; SITE_KINDS], function: &Rc<Function>) {
        *self = Self { version, kinds, function: Some(Rc::downgrade(function)) };
    }
}

impl Code {
    pub(crate) fn release(&mut self, pending: &mut Vec<Pending>) {
        let tables = self.tables.drain(..).flat_map(Vec::from);
        let cases = self.cases.drain(..).flatten().map(|(value, _)| value);
        for value in self.constants.drain(..).chain(self.written.take()).chain(tables).chain(cases) {
            set_aside(value, pending);
        }
        pending.extend(self.functions.drain(..).map(|nested| Pending::Code(nested.code)));
    }

    pub(crate) fn in_core(&self) -> bool {
        self.positions.first().is_some_and(|at| at.in_core())
    }

    pub(crate) fn calling(values: Vec<Value>, call: Symbol, at: Position) -> Self {
        let mut code = Self::default();
        let count = values.len();
        code.constants = values;
        code.builtins.push((Builtin::Call, call));
        code.cold.extend((0..count).map(|index| (Slow::Constant(index), (index == 0).then_some(0))));
        code.cold.push((Slow::Dynamic { builtin: 0, count, tail: false }, None));
        let cold = |index: usize| Op::Cold(u32::try_from(index).expect("a call has fewer than 2^32 arguments"));
        code.ops.extend((0..=count).map(cold));
        code.ops.push(Op::Return { from: 0, count: 1 });
        code.sides = vec![Side::default(); code.ops.len()];
        (code.positions, code.deepest) = (vec![at; code.ops.len()], count + 1);
        code
    }

    pub(crate) fn called(&self) -> &str {
        self.name.as_ref().map_or("fn", Symbol::name)
    }

    pub(crate) fn disassemble(&self, kind: &str, names: &Names<'_>, out: &mut String) {
        out.push_str(kind);
        if let Some(name) = &self.name {
            let _ = write!(out, " {}", name);
        }
        if let Some(&at) = self.positions.last() {
            let _ = writeln!(out, " {}", located(at, names.paths));
        }
        for (index, (&op, at)) in self.ops.iter().zip(&self.positions).enumerate() {
            let _ = writeln!(out, "{index:>6}  {:<8}  {}", at.to_string(), self.describe(op, index, names));
        }
        for nested in &self.functions {
            out.push('\n');
            nested.code.disassemble("fn", names, out);
        }
        for member in self.groups.iter().flat_map(|group| group.members.iter()) {
            out.push('\n');
            member.disassemble("flet", names, out);
        }
    }

    fn describe(&self, op: Op, index: usize, names: &Names<'_>) -> String {
        let builtin = || &self.builtins[self.sides[index].builtin as usize].1;
        match op {
            Op::Constant { into, index } => format!("constant {} to {into}", self.constants[index as usize]),
            Op::Move { into, from } | Op::Store { into, from } => format!("get {from} to {into}"),
            Op::Take { into, from } | Op::Put { into, from } => format!("take {from} to {into}"),
            Op::GetCell { into, cell } => format!("get-cell {cell} to {into}"),
            Op::GetCaptured { into, index } => format!("get-captured {index} to {into}"),
            Op::SetCell { from, cell, .. } => format!("set-cell {cell} from {from}"),
            Op::SetCaptured { from, index, .. } => format!("set-captured {index} from {from}"),
            Op::Clear { from, count } => format!("clear {count} at {from}"),
            Op::Unwind { from, count } => format!("unwind {count} at {from}"),
            Op::Jump(target) => format!("jump {target}"),
            Op::JumpIfFalse { from, target, .. } => format!("jump-if-false {from} to {target}"),
            Op::JumpIfTrue { from, target, .. } => format!("jump-if-true {from} to {target}"),
            Op::Next { slot, target } => format!("next {slot} else {target}"),
            Op::NextPair { slot, target } => format!("next-pair {slot} to {target}"),
            Op::Loop { slot, target } => format!("loop {slot} to {target}"),
            Op::Arithmetic { into, left, right, .. } => format!("arithmetic {} {left} {right} to {into}", builtin()),
            Op::ArithmeticWith { into, left, with, .. } => {
                format!("arithmetic {} {left} with {with} to {into}", builtin())
            }
            Op::Fold { count, at, .. } => format!("arithmetic {} {count} at {at}", builtin()),
            Op::Compare { into, left, right, .. } => format!("compare {} {left} {right} to {into}", builtin()),
            Op::CompareWith { into, left, with, .. } => format!("compare {} {left} with {with} to {into}", builtin()),
            Op::Unless { left, right, target, .. } => format!("jump-unless {} {left} {right} to {target}", builtin()),
            Op::When { left, right, target, .. } => format!("jump-when {} {left} {right} to {target}", builtin()),
            Op::UnlessWith { left, with, target, .. } => {
                format!("jump-unless {} {left} with {with} to {target}", builtin())
            }
            Op::WhenWith { left, with, target, .. } => {
                format!("jump-when {} {left} with {with} to {target}", builtin())
            }
            Op::First { into, from, .. } => format!("first {from} to {into}"),
            Op::Rest { into, from, .. } => format!("rest {from} to {into}"),
            Op::Cons { into, first, rest, .. } => format!("cons {first} {rest} to {into}"),
            Op::GetAt { into, from, key, .. } => format!("get-at {from} {key} to {into}"),
            Op::GetKey { into, from, key, .. } => {
                format!("get-key {from} {} to {into}", self.constants[usize::from(key)])
            }
            Op::Empty { into, from, .. } => format!("empty? {from} to {into}"),
            Op::Not { into, from, .. } => format!("not {from} to {into}"),
            Op::Lend { count, at, lent } => {
                let homes: Vec<String> = self.lent[lent as usize].iter().map(|(_, home)| home.to_string()).collect();
                format!(
                    "builtin {} {count} at {at} lent {}",
                    self.builtins[self.sides[index].builtin as usize].1,
                    homes.join(" ")
                )
            }
            Op::Builtin { count, at, builtin } => {
                format!("builtin {} {count} at {at}", self.builtins[builtin as usize].1)
            }
            Op::Call { count, at, tail } => format!("{} {count} at {at}{}", builtin(), if tail { " tail" } else { "" }),
            Op::Global { count, at, global } => {
                format!("call {} {count} at {at}", names.operators[global as usize])
            }
            Op::TailGlobal { count, at, global } => {
                format!("call {} {count} at {at} tail", names.operators[global as usize])
            }
            Op::Local { count, at, callee } | Op::TailLocal { count, at, callee } => {
                let (group, member) = self.callees[callee as usize];
                let group = match group {
                    Access::Cell(cell) => format!("cell {cell}"),
                    Access::Own => "own".to_owned(),
                    Access::Captured(index) => format!("captured {index}"),
                };
                let tail = if matches!(op, Op::TailLocal { .. }) { " tail" } else { "" };
                format!("call-local {group} {member} {count} at {at}{tail}")
            }
            Op::Return { from, .. } => format!("return {from}"),
            Op::Build(cold) | Op::Bind(cold) => self.describe_slow(self.cold[cold as usize].0, names),
            Op::Cold(cold) => match self.cold[cold as usize].0 {
                Slow::Far { op, target } => {
                    let near = self.describe(op, index, names);
                    format!("{} to {target}", near.rsplit_once(" to ").map_or(near.as_str(), |(test, _)| test))
                }
                slow => self.describe_slow(slow, names),
            },
        }
    }

    fn describe_slow(&self, op: Slow, names: &Names<'_>) -> String {
        let tail = |tail: bool| if tail { " tail" } else { "" };
        let access = |access: Access| match access {
            Access::Cell(cell) => format!("cell {cell}"),
            Access::Own => "own".to_owned(),
            Access::Captured(index) => format!("captured {index}"),
        };
        match op {
            Slow::PutKey { into, from, value, key, .. } => {
                format!("put-key {from} {} {value} to {into}", self.constants[key])
            }
            Slow::Far { target, .. } => format!("far {target}"),
            Slow::Constant(index) => format!("constant {}", self.constants[index]),
            Slow::Get(slot) => format!("get {slot}"),
            Slow::Take(slot) => format!("take {slot}"),
            Slow::GetCell(slot) => format!("get-cell {slot}"),
            Slow::GetCaptured(index) => format!("get-captured {index}"),
            Slow::Set(slot) => format!("set {slot}"),
            Slow::SetCell(slot) => format!("set-cell {slot}"),
            Slow::SetCaptured(index) => format!("set-captured {index}"),
            Slow::Update(update) => {
                let Update { holder, builtin, .. } = self.updates[update];
                let holder = match holder {
                    Holder::Cell(cell) => format!("cell {cell}"),
                    Holder::Captured(index) => format!("captured {index}"),
                };
                format!("update {holder} {}", self.builtins[builtin].1)
            }
            Slow::MakeCell { slot, cell } => format!("make-cell {slot} in {cell}"),
            Slow::Pop => "pop".to_owned(),
            Slow::Jump(target) => format!("jump {target}"),
            Slow::Redo(target) => format!("redo {target}"),
            Slow::JumpIfFalse(target) => format!("jump-if-false {target}"),
            Slow::Case(table) => {
                let targets: Vec<String> =
                    self.cases[table].iter().map(|(value, target)| format!("{value} to {target}")).collect();
                format!("case {}", targets.join(", "))
            }
            Slow::Walk => "walk".to_owned(),
            Slow::WalkBeside => "walk-beside".to_owned(),
            Slow::WalkRange(count) => format!("walk-range {count}"),
            Slow::Next { slot, target } => format!("next {slot} else {target}"),
            Slow::NextPair { slot, target } => format!("next-pair {slot} to {target}"),
            Slow::Ended { slot, target } => format!("ended {slot} then {target}"),
            Slow::Loop { slot, target } => format!("loop {slot} to {target}"),
            Slow::Again { slot, target } => format!("again {slot} to {target}"),
            Slow::Ask => "ask".to_owned(),
            Slow::Asked => "asked".to_owned(),
            Slow::NextRowAgain { target, .. } => format!("next-row-again else {target}"),
            Slow::NextRow { row, target } => {
                let Row { slot, count, spread } = self.rows[row];
                format!("next-row {slot} {count}{} else {target}", if spread { " spread" } else { "" })
            }
            Slow::Drop(values) => format!("drop {values}"),
            Slow::Unwind { values, builders } => format!("unwind {values} {builders}"),
            Slow::Closure(function) => format!("closure {function}"),
            Slow::Member(callee) => {
                let (group, member) = self.callees[callee];
                format!("local {} {member}", access(group))
            }
            Slow::Group { group, cell } => format!("group {group} in {cell}"),
            Slow::DefineConst(global) => format!("define-const {}", names.globals[global]),
            Slow::DefineFn { global, .. } => format!("define-fn {}", names.operators[global]),
            Slow::DefineMacro { global, .. } => format!("define-macro {}", names.operators[global]),
            Slow::DefineMethod(method) => {
                format!("define-method {}", names.operators[self.methods[method].global])
            }
            Slow::Catch { block, target } => format!("catch {} else {target}", self.blocks[block].0),
            Slow::Try(target) => format!("try else {target}"),
            Slow::Uncatch => "uncatch".to_owned(),
            Slow::Region(target) => format!("region else {target}"),
            Slow::Defer => "defer".to_owned(),
            Slow::Leave => "leave".to_owned(),
            Slow::NextDeferred(target) => format!("next-deferred else {target}"),
            Slow::Resume => "resume".to_owned(),
            Slow::Throw(tag) => format!("throw {}", access(tag)),
            Slow::ListStart => "list-start".to_owned(),
            Slow::ListPush => "list-push".to_owned(),
            Slow::ListSplice => "list-splice".to_owned(),
            Slow::CallSplice => "call-splice".to_owned(),
            Slow::ListEnd => "list-end".to_owned(),
            Slow::ShorthandEnd => "shorthand-end".to_owned(),
            Slow::VectorEnd => "vector-end".to_owned(),
            Slow::SetEnd => "set-end".to_owned(),
            Slow::TableEnd(table) => {
                let keys: Vec<String> = self.tables[table].iter().map(ToString::to_string).collect();
                format!("table-end {}", keys.join(" "))
            }
            Slow::Markers(splice) => format!("markers{}", if splice { " splice" } else { "" }),
            Slow::Make { make, tail: is_tail, .. } => {
                let Make { global, keywords, .. } = &self.makes[make];
                let keywords: Vec<String> = keywords.iter().map(|keyword| format!(":{}", keyword.name())).collect();
                format!("make {} {}{}", names.operators[*global], keywords.join(" "), tail(is_tail))
            }
            Slow::Path(path) => {
                let keys: Vec<String> = self.paths[path].0.iter().map(ToString::to_string).collect();
                format!("path {}", keys.join(" "))
            }
            Slow::Record { made_as, count } => format!("record {} {count}", self.types[made_as].name),
            Slow::Arithmetic { builtin, .. } => format!("arithmetic {}", self.builtins[builtin].1),
            Slow::Fold { builtin, count, .. } => format!("arithmetic {} {count}", self.builtins[builtin].1),
            Slow::Compare { builtin, .. } => format!("compare {}", self.builtins[builtin].1),
            Slow::First(_) => "first".to_owned(),
            Slow::Rest(_) => "rest".to_owned(),
            Slow::Cons(_) => "cons".to_owned(),
            Slow::Empty(_) => "empty?".to_owned(),
            Slow::Not => "not".to_owned(),
            Slow::Print(StandardStream::Error) => "print-error".to_owned(),
            Slow::Print(_) => "print".to_owned(),
            Slow::Sleep => "sleep".to_owned(),
            Slow::Urandom => "urandom".to_owned(),
            Slow::InModule => "in-module".to_owned(),
            Slow::Builtin { builtin, count } => format!("builtin {} {count}", self.builtins[builtin].1),
            Slow::Lend { builtin, count, lent } => {
                let homes: Vec<String> = self.lent[lent].iter().map(|(_, home)| home.to_string()).collect();
                format!("builtin {} {count} lent {}", self.builtins[builtin].1, homes.join(" "))
            }
            Slow::Global { global, count, tail: is_tail } => {
                format!("call {} {count}{}", names.operators[global], tail(is_tail))
            }
            Slow::Local { callee, count, tail: is_tail } => {
                let (group, member) = self.callees[callee];
                format!("call-local {} {member} {count}{}", access(group), tail(is_tail))
            }
            Slow::Dynamic { builtin, count, tail: is_tail } => {
                format!("{} {count}{}", self.builtins[builtin].1, tail(is_tail))
            }
            Slow::Spread(call) => format!("spread {}", self.describe_slow(self.calls[call], names)),
            Slow::Return => "return".to_owned(),
            Slow::RestArgs(from) => format!("rest-args {from}"),
            Slow::Extras(from) => format!("extras {from}"),
            Slow::Keys { .. } => "keys".to_owned(),
            Slow::Key { keyword, target } => format!("key :{} to {target}", self.symbols[keyword].name()),
            Slow::Whole { whole, target } => format!("whole :{} to {target}", self.wholes[whole].name.name()),
            Slow::Fill(whole) => format!("fill :{}", self.wholes[whole].name.name()),
            Slow::Missing(keyword) => format!("missing :{}", self.symbols[keyword].name()),
            Slow::Match { required, tail, vector, .. } => {
                let tail = match tail {
                    Tail::None => "",
                    Tail::Rest => " rest",
                    Tail::Keys => " keys",
                };
                format!("match{} {required}{tail}", if vector { "-vector" } else { "" })
            }
            Slow::MatchTable { count, .. } => format!("match-table {count}"),
            Slow::EndKeys => "end-keys".to_owned(),
            Slow::Reach { sticker, tail: is_tail } => format!("reach {sticker}{}", tail(is_tail)),
            Slow::Stick => "stick".to_owned(),
            Slow::Unstick(count) => format!("unstick {count}"),
        }
    }
}
