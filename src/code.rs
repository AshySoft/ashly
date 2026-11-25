use std::cell::RefCell;
use std::fmt::Write;
use std::rc::Rc;
use std::sync::Arc;

use crate::builtins::{Builtin, Comparison, Operator};
use crate::error::{Position, located};
use crate::methods::Signature;
use crate::record::{Constructor, Plan, Type, Whole};
use crate::value::{Function, Symbol, Value};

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

#[derive(Clone, Copy)]
pub(crate) enum Op {
    Constant(usize),
    Get(usize),
    Take(usize),
    GetCell(usize),
    GetCaptured(usize),
    GetGlobal(usize),
    Set(usize),
    SetCell(usize),
    SetCaptured(usize),
    SetGlobal(usize),
    Update(usize),
    MakeCell { slot: usize, cell: usize },
    Pop,
    Jump(usize),
    JumpIfFalse(usize),
    Case(usize),
    Walk,
    WalkBeside,
    WalkRange(usize),
    Next { slot: usize, target: usize },
    NextPair { slot: usize, target: usize },
    Ended { slot: usize, target: usize },
    NextRow { row: usize, target: usize },
    Drop(usize),
    Unwind { values: usize, builders: usize },
    Closure(usize),
    Group { group: usize, cell: usize },
    DefineVar(usize),
    DefineFn { global: usize, function: usize },
    DefineMacro { global: usize, function: usize },
    DefineMethod(usize),
    Catch { block: usize, target: usize },
    Uncatch,
    Throw(Access),
    ListStart,
    ListPush,
    ListSplice,
    ListEnd,
    CallEnd(u32),
    VectorEnd(u32),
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
    Print,
    Sleep,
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
    Match { required: usize, tail: Tail, called: bool },
    EndKeys,
}

#[derive(Default)]
pub(crate) struct Code {
    pub(crate) name: Option<Symbol>,
    pub(crate) ops: Vec<Op>,
    pub(crate) positions: Vec<Position>,
    pub(crate) constants: Vec<Value>,
    pub(crate) symbols: Vec<Symbol>,
    pub(crate) functions: Vec<Nested>,
    pub(crate) groups: Vec<GroupCode>,
    pub(crate) blocks: Vec<(Symbol, usize)>,
    pub(crate) builtins: Vec<(Builtin, Symbol)>,
    pub(crate) callees: Vec<(Access, usize)>,
    pub(crate) calls: Vec<Op>,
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
    pub(crate) cells: usize,
    pub(crate) required: usize,
    pub(crate) more: bool,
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
    Global(usize),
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

impl Code {
    pub(crate) fn calling(function: &Rc<Function>, arguments: &[&Value], call: Symbol, at: Position) -> Self {
        let mut code = Self::default();
        code.constants.push(Value::Function(Rc::clone(function)));
        code.constants.extend(arguments.iter().copied().cloned());
        code.builtins.push((Builtin::Call, call));
        let count = code.constants.len();
        code.ops.extend((0..count).map(Op::Constant));
        code.ops.extend([Op::Dynamic { builtin: 0, count, tail: false }, Op::Return]);
        code.positions = vec![at; code.ops.len()];
        code
    }

    pub(crate) fn called(&self) -> &str {
        self.name.as_ref().map_or("fn", Symbol::name)
    }

    pub(crate) fn disassemble(&self, kind: &str, names: &Names<'_>, out: &mut String) {
        out.push_str(kind);
        if let Some(name) = &self.name {
            let _ = write!(out, " {}", name.name());
        }
        if let Some(&at) = self.positions.last() {
            let _ = writeln!(out, " {}", located(at, names.paths));
        }
        for (index, (&op, at)) in self.ops.iter().zip(&self.positions).enumerate() {
            let _ = writeln!(out, "{index:>6}  {:<8}  {}", at.to_string(), self.describe(op, names));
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

    fn describe(&self, op: Op, names: &Names<'_>) -> String {
        let tail = |tail: bool| if tail { " tail" } else { "" };
        let access = |access: Access| match access {
            Access::Cell(cell) => format!("cell {cell}"),
            Access::Own => "own".to_owned(),
            Access::Captured(index) => format!("captured {index}"),
        };
        match op {
            Op::Constant(index) => format!("constant {}", self.constants[index]),
            Op::Get(slot) => format!("get {slot}"),
            Op::Take(slot) => format!("take {slot}"),
            Op::GetCell(slot) => format!("get-cell {slot}"),
            Op::GetCaptured(index) => format!("get-captured {index}"),
            Op::GetGlobal(global) => format!("get-global {}", names.globals[global].name()),
            Op::Set(slot) => format!("set {slot}"),
            Op::SetCell(slot) => format!("set-cell {slot}"),
            Op::SetCaptured(index) => format!("set-captured {index}"),
            Op::SetGlobal(global) => format!("set-global {}", names.globals[global].name()),
            Op::Update(update) => {
                let Update { holder, builtin, .. } = self.updates[update];
                let holder = match holder {
                    Holder::Cell(cell) => format!("cell {cell}"),
                    Holder::Captured(index) => format!("captured {index}"),
                    Holder::Global(global) => names.globals[global].name().to_owned(),
                };
                format!("update {holder} {}", self.builtins[builtin].1.name())
            }
            Op::MakeCell { slot, cell } => format!("make-cell {slot} in {cell}"),
            Op::Pop => "pop".to_owned(),
            Op::Jump(target) => format!("jump {target}"),
            Op::JumpIfFalse(target) => format!("jump-if-false {target}"),
            Op::Case(table) => {
                let targets: Vec<String> =
                    self.cases[table].iter().map(|(value, target)| format!("{value} to {target}")).collect();
                format!("case {}", targets.join(", "))
            }
            Op::Walk => "walk".to_owned(),
            Op::WalkBeside => "walk-beside".to_owned(),
            Op::WalkRange(count) => format!("walk-range {count}"),
            Op::Next { slot, target } => format!("next {slot} else {target}"),
            Op::NextPair { slot, target } => format!("next-pair {slot} to {target}"),
            Op::Ended { slot, target } => format!("ended {slot} then {target}"),
            Op::NextRow { row, target } => {
                let Row { slot, count, spread } = self.rows[row];
                format!("next-row {slot} {count}{} else {target}", if spread { " spread" } else { "" })
            }
            Op::Drop(values) => format!("drop {values}"),
            Op::Unwind { values, builders } => format!("unwind {values} {builders}"),
            Op::Closure(function) => format!("closure {function}"),
            Op::Group { group, cell } => format!("group {group} in {cell}"),
            Op::DefineVar(global) => format!("define-var {}", names.globals[global].name()),
            Op::DefineFn { global, .. } => format!("define-fn {}", names.operators[global].name()),
            Op::DefineMacro { global, .. } => format!("define-macro {}", names.operators[global].name()),
            Op::DefineMethod(method) => {
                format!("define-method {}", names.operators[self.methods[method].global].name())
            }
            Op::Catch { block, target } => format!("catch {} else {target}", self.blocks[block].0.name()),
            Op::Uncatch => "uncatch".to_owned(),
            Op::Throw(tag) => format!("throw {}", access(tag)),
            Op::ListStart => "list-start".to_owned(),
            Op::ListPush => "list-push".to_owned(),
            Op::ListSplice => "list-splice".to_owned(),
            Op::ListEnd => "list-end".to_owned(),
            Op::CallEnd(_) => "call-end".to_owned(),
            Op::VectorEnd(_) => "vector-end".to_owned(),
            Op::TableEnd(table) => {
                let keys: Vec<String> = self.tables[table].iter().map(ToString::to_string).collect();
                format!("table-end {}", keys.join(" "))
            }
            Op::Markers(splice) => format!("markers{}", if splice { " splice" } else { "" }),
            Op::Make { make, tail: is_tail, .. } => {
                let Make { global, keywords, .. } = &self.makes[make];
                let keywords: Vec<String> = keywords.iter().map(|keyword| format!(":{}", keyword.name())).collect();
                format!("make {} {}{}", names.operators[*global].name(), keywords.join(" "), tail(is_tail))
            }
            Op::Path(path) => {
                let keys: Vec<String> = self.paths[path].0.iter().map(ToString::to_string).collect();
                format!("path {}", keys.join(" "))
            }
            Op::Record { made_as, count } => format!("record {} {count}", self.types[made_as].name.name()),
            Op::Arithmetic { builtin, .. } => format!("arithmetic {}", self.builtins[builtin].1.name()),
            Op::Fold { builtin, count, .. } => format!("arithmetic {} {count}", self.builtins[builtin].1.name()),
            Op::Compare { builtin, .. } => format!("compare {}", self.builtins[builtin].1.name()),
            Op::First(_) => "first".to_owned(),
            Op::Rest(_) => "rest".to_owned(),
            Op::Cons(_) => "cons".to_owned(),
            Op::Empty(_) => "empty?".to_owned(),
            Op::Not => "not".to_owned(),
            Op::Print => "print".to_owned(),
            Op::Sleep => "sleep".to_owned(),
            Op::Builtin { builtin, count } => format!("builtin {} {count}", self.builtins[builtin].1.name()),
            Op::Global { global, count, tail: is_tail } => {
                format!("call {} {count}{}", names.operators[global].name(), tail(is_tail))
            }
            Op::Local { callee, count, tail: is_tail } => {
                let (group, member) = self.callees[callee];
                format!("call-local {} {member} {count}{}", access(group), tail(is_tail))
            }
            Op::Dynamic { builtin, count, tail: is_tail } => {
                format!("{} {count}{}", self.builtins[builtin].1.name(), tail(is_tail))
            }
            Op::Spread(call) => format!("spread {}", self.describe(self.calls[call], names)),
            Op::Return => "return".to_owned(),
            Op::RestArgs(from) => format!("rest-args {from}"),
            Op::Extras(from) => format!("extras {from}"),
            Op::Keys { .. } => "keys".to_owned(),
            Op::Key { keyword, target } => format!("key :{} to {target}", self.symbols[keyword].name()),
            Op::Whole { whole, target } => format!("whole :{} to {target}", self.wholes[whole].name.name()),
            Op::Fill(whole) => format!("fill :{}", self.wholes[whole].name.name()),
            Op::Missing(keyword) => format!("missing :{}", self.symbols[keyword].name()),
            Op::Match { required, tail, .. } => {
                let tail = match tail {
                    Tail::None => "",
                    Tail::Rest => " rest",
                    Tail::Keys => " keys",
                };
                format!("match {required}{tail}")
            }
            Op::EndKeys => "end-keys".to_owned(),
        }
    }
}
