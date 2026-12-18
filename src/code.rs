use std::fmt::Write;
use std::sync::Arc;

use crate::builtins::{Builtin, Comparison, Operator};
use crate::error::{Position, located};
use crate::layout::{Array, Counted, Heap, Kind, Maybe, Site};
use crate::methods::Signature;
use crate::record::{Constructor, Plan, Type, Whole};
use crate::standard::StandardStream;
use crate::value::{Pending, Symbol, Value, set_aside};
use crate::vm::function_named;

pub(crate) type Cell = std::cell::Cell<Value>;

impl Heap for Cell {
    const KIND: Kind = Kind::Cell;
    type Part = ();
}

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Access {
    Cell(usize),
    Own,
    Captured(usize),
}

#[derive(Clone, Copy, PartialEq)]
#[repr(u8)]
pub(crate) enum Tail {
    None,
    Rest,
    Keys,
}

pub(crate) type Slot = u16;

#[derive(Clone, Copy)]
#[repr(u8)]
pub(crate) enum Op {
    Constant { into: Slot, index: u32 },
    Move { into: Slot, from: Slot },
    Take { into: Slot, from: Slot },
    Store { into: Slot, from: Slot },
    Put { into: Slot, from: Slot },
    GetCell { into: Slot, cell: u32 },
    GetCaptured { into: Slot, index: u32 },
    SetCell { taken: bool, from: Slot, cell: u32 },
    SetCaptured { taken: bool, from: Slot, index: u32 },
    Clear { from: Slot, count: Slot },
    Unwind { from: Slot, count: Slot },
    Jump(u32),
    JumpIfFalse { taken: bool, from: Slot, target: u32 },
    JumpIfTrue { taken: bool, from: Slot, target: u32 },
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
    Cons { taken: u8, into: Slot, first: Slot, rest: Slot },
    GetKey { taken: bool, into: Slot, from: Slot, key: Slot },
    GetAt { taken: u8, into: Slot, from: Slot, key: Slot },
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
#[repr(C)]
pub(crate) struct Side {
    pub(crate) builtin: u32,
    pub(crate) top: Slot,
    pub(crate) taken: u8,
}

const _: () = assert!(size_of::<Op>() == 8);

#[derive(Clone, Copy)]
#[repr(u8)]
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
    Throw { tag: Access, checked: bool },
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
    Typed { slot: usize, typed: usize, called: bool },
    EndKeys,
    Reach { sticker: usize, tail: bool },
    Stick,
    Unstick(usize),
}

#[derive(Clone)]
#[repr(u8)]
pub(crate) enum Within {
    Global(Symbol),
    Local(Symbol),
}

#[repr(C)]
pub(crate) struct Variable {
    pub(crate) name: Symbol,
    pub(crate) storage: Storage,
    pub(crate) start: usize,
    pub(crate) end: usize,
}

#[derive(Clone, Copy)]
#[repr(u8)]
pub(crate) enum Storage {
    Slot(usize),
    Cell(usize),
}

#[derive(Default)]
#[repr(C)]
pub(crate) struct Code {
    pub(crate) name: Option<Symbol>,
    pub(crate) within: Maybe<Within>,
    pub(crate) made_at: Maybe<Position>,
    pub(crate) written: Maybe<Value>,
    pub(crate) captured: Array<Option<Symbol>>,
    pub(crate) variables: Array<Variable>,
    pub(crate) ops: Array<Op>,
    pub(crate) cold: Array<Cold>,
    pub(crate) sides: Array<Side>,
    pub(crate) positions: Array<Position>,
    pub(crate) constants: Array<Value>,
    pub(crate) symbols: Array<Symbol>,
    pub(crate) functions: Array<Nested>,
    pub(crate) groups: Array<GroupCode>,
    pub(crate) blocks: Array<Block>,
    pub(crate) builtins: Array<Called>,
    pub(crate) callees: Array<Local>,
    pub(crate) calls: Array<Slow>,
    pub(crate) keys: Array<Array<Symbol>>,
    pub(crate) cases: Array<Array<Case>>,
    pub(crate) tables: Array<Array<Value>>,
    pub(crate) types: Array<Counted<Type>>,
    pub(crate) wholes: Array<Whole>,
    pub(crate) typed: Array<Typed>,
    pub(crate) result: Maybe<usize>,
    pub(crate) paths: Array<Path>,
    pub(crate) makes: Array<Make>,
    pub(crate) methods: Array<MethodCode>,
    pub(crate) constructor: Option<Counted<Constructor>>,
    pub(crate) rows: Array<Row>,
    pub(crate) updates: Array<Update>,
    pub(crate) lent: Array<Array<Lend>>,
    pub(crate) sites: Array<std::cell::Cell<Site>>,
    pub(crate) cells: usize,
    pub(crate) deepest: usize,
    pub(crate) required: usize,
    pub(crate) more: bool,
    pub(crate) rest: bool,
    pub(crate) role: Role,
}

#[derive(Clone, Copy)]
#[repr(C)]
pub(crate) struct Cold {
    pub(crate) slow: Slow,
    pub(crate) depth: Maybe<usize>,
}

#[repr(C)]
pub(crate) struct Block {
    pub(crate) name: Symbol,
    pub(crate) cell: usize,
}

#[derive(Clone)]
#[repr(C)]
pub(crate) struct Called {
    pub(crate) builtin: Builtin,
    pub(crate) name: Symbol,
}

#[derive(Clone, Copy)]
#[repr(C)]
pub(crate) struct Local {
    pub(crate) group: Access,
    pub(crate) member: usize,
}

#[repr(C)]
pub(crate) struct Case {
    pub(crate) value: Value,
    pub(crate) target: usize,
}

#[repr(u8)]
pub(crate) enum Typed {
    Local { kind: Symbol, name: Symbol, typing: Typing },
    Result(Symbol),
}

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Typing {
    Parameter,
    Variable,
}

impl Typed {
    pub(crate) fn kind(&self) -> &Symbol {
        match self {
            Self::Local { kind, .. } | Self::Result(kind) => kind,
        }
    }
}

impl Typing {
    pub(crate) fn word(self) -> &'static str {
        match self {
            Self::Parameter => "parameter",
            Self::Variable => "variable",
        }
    }
}

#[repr(C)]
pub(crate) struct Path {
    pub(crate) keys: Array<Value>,
    pub(crate) places: Array<Position>,
}

#[derive(Clone, Copy)]
#[repr(C)]
pub(crate) struct Lend {
    pub(crate) argument: usize,
    pub(crate) home: usize,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Role {
    #[default]
    Plain,
    CoreMacro,
    Deferred,
}

#[derive(Clone, Copy)]
#[repr(C)]
pub(crate) struct Row {
    pub(crate) slot: usize,
    pub(crate) count: usize,
    pub(crate) spread: bool,
}

#[repr(C)]
pub(crate) struct MethodCode {
    pub(crate) global: usize,
    pub(crate) function: usize,
    pub(crate) wanted: Signature,
    pub(crate) source: u32,
}

#[repr(C)]
pub(crate) struct Make {
    pub(crate) global: usize,
    pub(crate) plan: Plan,
    pub(crate) keywords: Array<Symbol>,
}

#[derive(Clone, Copy)]
#[repr(C)]
pub(crate) struct Update {
    pub(crate) holder: Holder,
    pub(crate) builtin: usize,
    pub(crate) count: usize,
}

#[derive(Clone, Copy)]
#[repr(u8)]
pub(crate) enum Holder {
    Cell(usize),
    Captured(usize),
}

#[repr(C)]
pub(crate) struct Nested {
    pub(crate) code: Counted<Code>,
    pub(crate) captures: Array<Access>,
}

#[repr(C)]
pub(crate) struct GroupCode {
    pub(crate) members: Counted<Members>,
    pub(crate) captures: Array<Access>,
}

#[repr(C)]
pub(crate) struct Members;

#[repr(C)]
pub(crate) struct Env {
    pub(crate) members: Option<Counted<Members>>,
}

#[derive(Clone)]
#[repr(u8)]
pub(crate) enum Upvalue {
    Cell(Counted<Cell>),
    Group(Counted<Env>),
    Tag(Counted<Symbol>),
}

pub(crate) fn read_cell(cell: &Cell) -> Value {
    let value = cell.replace(Value::Empty);
    let read = value.clone();
    cell.set(value);
    read
}

impl Heap for Code {
    const KIND: Kind = Kind::Code;
    type Part = ();
}

impl Heap for Members {
    const KIND: Kind = Kind::Members;
    type Part = Counted<Code>;
}

impl Heap for Env {
    const KIND: Kind = Kind::Env;
    type Part = Upvalue;
}

impl Heap for Symbol {
    const KIND: Kind = Kind::Tag;
    type Part = ();
}

impl Default for Counted<Code> {
    fn default() -> Self {
        Self::new(Code::default())
    }
}

pub(crate) struct Names<'a> {
    pub(crate) globals: &'a [Symbol],
    pub(crate) operators: &'a [Symbol],
    pub(crate) paths: &'a [Arc<str>],
}

impl Code {
    pub(crate) fn release(&mut self, pending: &mut Vec<Pending>) {
        let tables = std::mem::take(&mut self.tables).into_iter().flatten();
        let cases = std::mem::take(&mut self.cases).into_iter().flatten().map(|case| case.value);
        let constants = std::mem::take(&mut self.constants).into_iter();
        for value in constants.chain(self.written.take()).chain(tables).chain(cases) {
            set_aside(value, pending);
        }
        pending.extend(std::mem::take(&mut self.functions).into_iter().map(|nested| Pending::Code(nested.code)));
    }

    pub(crate) fn in_core(&self) -> bool {
        self.positions.first().is_some_and(|at| at.in_core())
    }

    pub(crate) fn calling(values: Vec<Value>, call: Symbol, at: Position) -> Self {
        let mut code = Self::default();
        let count = values.len();
        code.constants = Array::from(values);
        code.builtins.push(Called { builtin: Builtin::Call, name: call });
        let constant = |index: usize| Cold { slow: Slow::Constant(index), depth: (index == 0).then_some(0).into() };
        code.cold.extend((0..count).map(constant));
        code.cold.push(Cold { slow: Slow::Dynamic { builtin: 0, count, tail: false }, depth: Maybe::Nothing });
        let cold = |index: usize| Op::Cold(u32::try_from(index).expect("a call has fewer than 2^32 arguments"));
        code.ops.extend((0..=count).map(cold));
        code.ops.push(Op::Return { from: 0, count: 1 });
        code.sides = Array::from(vec![Side::default(); code.ops.len()]);
        (code.positions, code.deepest) = (Array::from(vec![at; code.ops.len()]), count + 1);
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
        for member in self.groups.iter().flat_map(|group| Counted::parts(&group.members)) {
            out.push('\n');
            member.disassemble("flet", names, out);
        }
    }

    fn describe(&self, op: Op, index: usize, names: &Names<'_>) -> String {
        let builtin = || &self.builtins[self.sides[index].builtin as usize].name;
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
                let homes: Vec<String> = self.lent[lent as usize].iter().map(|lend| lend.home.to_string()).collect();
                format!(
                    "builtin {} {count} at {at} lent {}",
                    self.builtins[self.sides[index].builtin as usize].name,
                    homes.join(" ")
                )
            }
            Op::Builtin { count, at, builtin } => {
                format!("builtin {} {count} at {at}", self.builtins[builtin as usize].name)
            }
            Op::Call { count, at, tail } => format!("{} {count} at {at}{}", builtin(), if tail { " tail" } else { "" }),
            Op::Global { count, at, global } => {
                format!("call {} {count} at {at}", names.operators[global as usize])
            }
            Op::TailGlobal { count, at, global } => {
                format!("call {} {count} at {at} tail", names.operators[global as usize])
            }
            Op::Local { count, at, callee } | Op::TailLocal { count, at, callee } => {
                let Local { group, member } = self.callees[callee as usize];
                let group = match group {
                    Access::Cell(cell) => format!("cell {cell}"),
                    Access::Own => "own".to_owned(),
                    Access::Captured(index) => format!("captured {index}"),
                };
                let tail = if matches!(op, Op::TailLocal { .. }) { " tail" } else { "" };
                format!("call-local {group} {member} {count} at {at}{tail}")
            }
            Op::Return { from, .. } => format!("return {from}"),
            Op::Build(cold) | Op::Bind(cold) => self.describe_slow(self.cold[cold as usize].slow, names),
            Op::Cold(cold) => match self.cold[cold as usize].slow {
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
                format!("update {holder} {}", self.builtins[builtin].name)
            }
            Slow::MakeCell { slot, cell } => format!("make-cell {slot} in {cell}"),
            Slow::Pop => "pop".to_owned(),
            Slow::Jump(target) => format!("jump {target}"),
            Slow::Redo(target) => format!("redo {target}"),
            Slow::JumpIfFalse(target) => format!("jump-if-false {target}"),
            Slow::Case(table) => {
                let targets: Vec<String> =
                    self.cases[table].iter().map(|Case { value, target }| format!("{value} to {target}")).collect();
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
                let Local { group, member } = self.callees[callee];
                format!("local {} {member}", access(group))
            }
            Slow::Group { group, cell } => format!("group {group} in {cell}"),
            Slow::DefineConst(global) => format!("define-const {}", names.globals[global]),
            Slow::DefineFn { global, .. } => format!("define-fn {}", names.operators[global]),
            Slow::DefineMacro { global, .. } => format!("define-macro {}", names.operators[global]),
            Slow::DefineMethod(method) => {
                format!("define-method {}", names.operators[self.methods[method].global])
            }
            Slow::Catch { block, target } => format!("catch {} else {target}", self.blocks[block].name),
            Slow::Try(target) => format!("try else {target}"),
            Slow::Uncatch => "uncatch".to_owned(),
            Slow::Region(target) => format!("region else {target}"),
            Slow::Defer => "defer".to_owned(),
            Slow::Leave => "leave".to_owned(),
            Slow::NextDeferred(target) => format!("next-deferred else {target}"),
            Slow::Resume => "resume".to_owned(),
            Slow::Throw { tag, checked } => format!("throw {}{}", access(tag), if checked { " checked" } else { "" }),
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
                let keys: Vec<String> = self.paths[path].keys.iter().map(ToString::to_string).collect();
                format!("path {}", keys.join(" "))
            }
            Slow::Record { made_as, count } => format!("record {} {count}", self.types[made_as].name),
            Slow::Arithmetic { builtin, .. } => format!("arithmetic {}", self.builtins[builtin].name),
            Slow::Fold { builtin, count, .. } => format!("arithmetic {} {count}", self.builtins[builtin].name),
            Slow::Compare { builtin, .. } => format!("compare {}", self.builtins[builtin].name),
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
            Slow::Builtin { builtin, count } => format!("builtin {} {count}", self.builtins[builtin].name),
            Slow::Lend { builtin, count, lent } => {
                let homes: Vec<String> = self.lent[lent].iter().map(|lend| lend.home.to_string()).collect();
                format!("builtin {} {count} lent {}", self.builtins[builtin].name, homes.join(" "))
            }
            Slow::Global { global, count, tail: is_tail } => {
                format!("call {} {count}{}", names.operators[global], tail(is_tail))
            }
            Slow::Local { callee, count, tail: is_tail } => {
                let Local { group, member } = self.callees[callee];
                format!("call-local {} {member} {count}{}", access(group), tail(is_tail))
            }
            Slow::Dynamic { builtin, count, tail: is_tail } => {
                format!("{} {count}{}", self.builtins[builtin].name, tail(is_tail))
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
            Slow::Typed { slot, typed, .. } => match &self.typed[typed] {
                Typed::Local { name, .. } => format!("typed {slot} {name}"),
                Typed::Result(_) => format!("typed {slot} result of {}", function_named(self)),
            },
            Slow::EndKeys => "end-keys".to_owned(),
            Slow::Reach { sticker, tail: is_tail } => format!("reach {sticker}{}", tail(is_tail)),
            Slow::Stick => "stick".to_owned(),
            Slow::Unstick(count) => format!("unstick {count}"),
        }
    }
}
