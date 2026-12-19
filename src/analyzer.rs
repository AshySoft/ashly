#![expect(clippy::disallowed_methods, reason = "analysis goes over code, which is bounded by its source")]

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::{iter, mem};

use crate::Interpreter;
use crate::builtins::{self, Builtin, compute};
use crate::code::Typing;
use crate::error::{Error, ErrorKind, Fault, Position, home, is_core};
use crate::files::wanted;
use crate::hash::{HashMap, HashSet};
use crate::host::Defined;
use crate::layout::Counted;
use crate::lint::{Lint, defines, leaves};
use crate::methods::{Signature, Wanted, Wants, alike};
use crate::modules;
use crate::numbers::is_negative;
use crate::printer::{culprit, marker, short_form};
use crate::reader::{DEPTH_LIMIT, DOTS, RECENT, is_symbol};
use crate::record::{BYTES_LIMIT, Constructor, Fallback, Field, Held, Plan, Type, gathered};
use crate::table::Table;
use crate::value::{CORE_HOME, Cons, Float, Inside, Symbol, Value};
use crate::vector::{Element, Item, Vector};
use crate::vm::accepts;

pub(crate) const RESERVED: [&str; 25] = [
    "quote",
    "backquote",
    "if",
    "begin",
    "set",
    "let",
    "flet",
    "block",
    "return",
    "try",
    "defer",
    "declare",
    "case",
    "for",
    "while",
    "require",
    "shadow",
    "export",
    "fn",
    "const",
    "macro",
    "record",
    "type-group",
    "method",
    "test",
];

pub(crate) const IGNORED: &str = "_";
const VECTOR_TYPE: &str = "vector";
const INNER: &str = "inner";
const DECLARE: &str = "declare";

pub(crate) struct Node {
    pub(crate) at: Position,
    pub(crate) kind: Kind,
}

pub(crate) enum Kind {
    Constant(Value),
    Local(Rc<Local>, Cell<bool>),
    Lambda(Rc<Lambda>),
    Member(Rc<Group>, usize),
    If(Box<[Node]>, Box<Dead>),
    Case(Box<Node>, Box<[Clause]>),
    Begin(Box<[Node]>),
    Set(Box<[(Rc<Local>, Box<Node>)]>),
    Let(Box<[Binding]>, Box<[Node]>),
    For(Box<Binding>, Box<[Node]>),
    While(Box<Node>, Box<[Node]>),
    Flet(Rc<Group>, Box<[Rc<Lambda>]>, Box<[Node]>),
    Block(Rc<Block>, Box<[Node]>),
    Return(Rc<Block>, Box<Node>),
    Try(Box<Node>, Box<Node>),
    Defer(Rc<Lambda>),
    Region(Box<[Node]>),
    Fn(Symbol, Rc<Lambda>),
    Macro(Symbol, Rc<Lambda>),
    Method(Box<Method>),
    Const(Symbol, Box<Node>),
    Call(Box<Callee>, Box<[Node]>),
    Spread(Box<Callee>, Box<[(Node, bool)]>),
    Template(Box<Template>),
    Table(Box<[Value]>, Box<[Node]>),
    Record(Counted<Type>, Box<[Node]>),
    Missing(Symbol),
    Path(Box<Path>),
    Make(Box<Make>),
    Sticker(usize, Box<Node>),
}

pub(crate) type Dead = RefCell<Vec<(Vec<Rc<Local>>, Vec<Rc<Local>>)>>;

pub(crate) struct Method {
    pub(crate) name: Symbol,
    pub(crate) wanted: Signature,
    pub(crate) lambda: Rc<Lambda>,
    pub(crate) source: u32,
}

pub(crate) struct Make {
    pub(crate) name: Symbol,
    pub(crate) plan: Plan,
    pub(crate) keywords: Box<[Symbol]>,
    pub(crate) values: Box<[Node]>,
}

pub(crate) struct Path {
    pub(crate) base: Node,
    pub(crate) key: Node,
    pub(crate) at: Position,
    pub(crate) rest: Vec<(Value, Position)>,
}

pub(crate) enum Callee {
    Local(Rc<Group>, usize),
    Builtin(Builtin, Symbol),
    Global(Symbol),
}

enum Variable {
    Local(Rc<Local>),
    Global(Symbol),
}

pub(crate) enum Template {
    Constant(Value),
    Unquote(Box<Node>),
    Splice(Box<Node>),
    List(Box<[Template]>, bool),
    Vector(Box<[Template]>),
    Set(Box<[Template]>),
    Table(Box<[Value]>, Box<[Template]>),
    Marker(Box<Template>, bool),
}

pub(crate) struct Local {
    pub(crate) name: Symbol,
    pub(crate) owner: usize,
    pub(crate) captured: Cell<bool>,
    pub(crate) slot: Cell<usize>,
    pub(crate) typed: Option<(Symbol, Typing)>,
    watched: Option<Rc<Watched>>,
}

struct Watched {
    name: Symbol,
    at: Position,
    used: Cell<bool>,
}

pub(crate) struct Group {
    pub(crate) owner: usize,
    pub(crate) slot: Cell<usize>,
}

pub(crate) struct Block {
    pub(crate) name: Symbol,
    pub(crate) owner: usize,
    pub(crate) nonlocal: Cell<bool>,
    pub(crate) slot: Cell<usize>,
}

pub(crate) type Clause = (Box<[Value]>, Box<[Node]>);

struct Body {
    function: usize,
    blocks: usize,
    deferred: bool,
    crossed: Vec<Rc<Block>>,
}

pub(crate) struct Binding {
    pub(crate) target: Target,
    pub(crate) value: Box<Node>,
    pub(crate) at: Position,
}

struct Declared {
    at: Position,
    parameters: HashSet<Symbol>,
    locals: Vec<(Symbol, Symbol, bool)>,
    result: Option<Symbol>,
    inline: Option<Position>,
}

struct Visible {
    name: Symbol,
    group: Rc<Group>,
    member: usize,
    watched: Option<Rc<Watched>>,
    arity: Option<(usize, bool)>,
}

pub(crate) struct Lambda {
    pub(crate) name: Option<Symbol>,
    pub(crate) id: usize,
    pub(crate) at: Position,
    pub(crate) group: Option<Rc<Group>>,
    pub(crate) constructor: Option<Counted<Constructor>>,
    pub(crate) written: Value,
    pub(crate) parameters: Parameters,
    pub(crate) block: Option<Rc<Block>>,
    pub(crate) body: Box<[Node]>,
    pub(crate) result: Option<Symbol>,
}

pub(crate) struct Parameters {
    pub(crate) required: Box<[Target]>,
    pub(crate) rest: Option<Rc<Local>>,
    pub(crate) keys: Box<[Key]>,
}

pub(crate) enum Target {
    Name(Rc<Local>),
    List(Box<Parameters>),
    Vector(Box<Parameters>),
    Table(Box<Keyed>),
}

pub(crate) struct Keyed {
    pub(crate) keys: Box<[Value]>,
    pub(crate) targets: Box<[Target]>,
}

pub(crate) struct Key {
    pub(crate) keyword: Symbol,
    pub(crate) local: Rc<Local>,
    pub(crate) default: Box<Node>,
    pub(crate) parts: Option<Parts>,
}

pub(crate) struct Parts {
    pub(crate) item: Item,
    pub(crate) names: Box<[Symbol]>,
    pub(crate) defaulted: bool,
    pub(crate) locals: Box<[(Rc<Local>, Node)]>,
}

impl Callee {
    pub(crate) fn is_error(&self) -> bool {
        matches!(self, Self::Builtin(Builtin::Error, _))
    }
}

impl Parameters {
    pub(crate) fn open(&self) -> bool {
        self.rest.is_some() || !self.keys.is_empty()
    }
}

impl Target {
    pub(crate) fn name(&self) -> Option<&Rc<Local>> {
        match self {
            Self::Name(local) => Some(local),
            Self::List(_) | Self::Vector(..) | Self::Table(..) => None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    TopLevel,
    LetBody,
    Inner,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Shape {
    Parameters,
    Pattern,
}

const SPREAD_LIMIT: usize = u32::BITS as usize;

type Analysis<T> = Result<T, Box<Error>>;
type Definition<'v> = (Symbol, Vec<&'v Value>, Position);

pub(crate) struct Analyzer<'a> {
    interpreter: &'a mut Interpreter,
    source: u32,
    home: usize,
    module: Rc<str>,
    locals: Vec<(Symbol, Rc<Local>)>,
    named: HashMap<Symbol, Vec<usize>>,
    blocks: Vec<Rc<Block>>,
    bodies: Vec<Body>,
    floor: usize,
    functions: Vec<Visible>,
    function: usize,
    made: usize,
    depth: usize,
    trusted: Vec<HashSet<*const ()>>,
    watched: Vec<Rc<Watched>>,
    writing: bool,
    marked: Option<usize>,
    declared: Vec<Declared>,
    reached: usize,
}

impl Shape {
    fn label(self) -> &'static str {
        match self {
            Self::Parameters => "parameter list",
            Self::Pattern => "pattern",
        }
    }
}

impl<'a> Analyzer<'a> {
    pub(crate) fn new(interpreter: &'a mut Interpreter, source: u32, depth: usize) -> Self {
        Self {
            module: Rc::clone(&interpreter.module(source).name),
            interpreter,
            source,
            home: home(source),
            locals: Vec::new(),
            named: HashMap::default(),
            blocks: Vec::new(),
            bodies: Vec::new(),
            floor: 0,
            functions: Vec::new(),
            function: 0,
            made: 0,
            depth,
            trusted: Vec::new(),
            watched: Vec::new(),
            writing: false,
            marked: None,
            declared: Vec::new(),
            reached: usize::MAX,
        }
    }

    pub(crate) fn top_level(&mut self, form: &Value, at: Position) -> Analysis<Value> {
        let at = self.place(form, at);
        let Value::Cons(cell) = form else { return self.run(form, at) };
        if let Some(expansion) = self.expand(cell, at)? {
            if self.marked.is_none() {
                self.marked = self.interpreter.sticker_at(form);
            }
            let value = self.top_level(&expansion, at)?;
            self.leave_expansion();
            return Ok(value);
        }
        let Value::Symbol(operator) = &cell.first else { return self.run(form, at) };
        let special = self.special_form(cell, operator);
        if matches!(special, Some("begin" | "require" | "shadow" | "export")) {
            self.marked = None;
        }
        match special {
            Some("begin") => self.forms(cell, at),
            Some("require") => self.require(cell, at),
            Some("shadow") => self.shadow(cell, at),
            Some("export") => self.export(cell, at),
            _ => self.run(form, at),
        }
    }

    fn export(&mut self, cell: &Cons, at: Position) -> Analysis<Value> {
        self.interpreter.unit.begun = true;
        let names: Vec<&Value> = items(&cell.rest).collect();
        if names.is_empty() {
            return malformed("export", at);
        }
        for written in names {
            let full = self.defined(name(written, at)?, at)?;
            let module = self.interpreter.module_mut(self.source);
            if !module.exported.insert(full.clone()) {
                return fail(Fault::ExportedTwice(culprit(&full)), at);
            }
            if !module.is_loading() {
                module.exports.insert(full.clone());
            }
            module.promised.push((full, at));
        }
        Ok(Value::True)
    }

    fn require(&mut self, cell: &Cons, at: Position) -> Analysis<Value> {
        let parts: Vec<&Value> = items(&cell.rest).collect();
        let written = self.trusts(std::ptr::from_ref(cell).cast());
        let (path, given) = match parts.as_slice() {
            [path] => (*path, None),
            [path, Value::Keyword(key), Value::Symbol(name)] if key.name() == "as" => (*path, Some(name.name())),
            _ => return malformed("require", at),
        };
        let Some((space, path)) = wanted(path) else { return malformed("require", at) };
        if self.interpreter.unit.begun {
            return fail(Fault::Late("require"), at);
        }
        let path = path.name();
        let (module, file) = placed(self.interpreter.find(space, path, self.source), at)?;
        let name = given.unwrap_or_else(|| path.rsplit('/').next().unwrap_or(path));
        self.give(name, at)?;
        self.descend(at)?;
        let loaded = self.interpreter.load_once(&module, file, at, self.depth)?;
        self.depth -= 1;
        self.interpreter.module_mut(self.source).shorts.give(name, home(loaded));
        self.interpreter.record_key(home(self.source), || format!("require {name}"));
        if written {
            self.interpreter.unit.required.push((name.to_owned(), at));
        }
        Ok(Value::True)
    }

    fn give(&mut self, name: &str, at: Position) -> Analysis<()> {
        if !modules::is_part(name) {
            return fail(Fault::NotAModule(culprit(name)), at);
        }
        if !self.interpreter.unit.names.insert(name.to_owned()) {
            let named = self
                .interpreter
                .module(self.source)
                .shorts
                .get(name)
                .map_or("", |module| &*self.interpreter.modules[module].name);
            return fail(Fault::NameGiven(culprit(name), modules::shown_module(named).to_owned()), at);
        }
        Ok(())
    }

    fn shadow(&mut self, cell: &Cons, at: Position) -> Analysis<Value> {
        let parts: Vec<&Value> = items(&cell.rest).collect();
        let [names, Value::Keyword(key), Value::Symbol(base)] = parts.as_slice() else {
            return malformed("shadow", at);
        };
        let Some(names) = elements(names).filter(|names| key.name() == "as" && !names.is_empty()) else {
            return malformed("shadow", at);
        };
        if self.interpreter.unit.begun {
            return fail(Fault::Late("shadow"), at);
        }
        if self.interpreter.unit.shadowed {
            return fail(Fault::ShadowTwice, at);
        }
        let mut shadowed = Vec::with_capacity(names.len());
        for written in names {
            let named = name(written, at)?;
            if !self.interpreter.core_exports(named.name()) {
                return fail(Fault::NotCores(culprit(&named)), at);
            }
            shadowed.push(named.name().to_owned());
        }
        self.give(base.name(), at)?;
        self.interpreter.unit.shadowed = true;
        self.interpreter.module_mut(self.source).shorts.shadow(shadowed, base.name());
        self.interpreter.record_key(home(self.source), || format!("shadow {}", base.name()));
        Ok(Value::True)
    }

    fn forms(&mut self, cell: &Cons, at: Position) -> Analysis<Value> {
        if !matches!(cell.rest, Value::Cons(_)) {
            return malformed("begin", at);
        }
        self.descend(at)?;
        let mut value = Value::Empty;
        for form in items(&cell.rest) {
            value = self.top_level(form, at)?;
        }
        self.depth -= 1;
        Ok(value)
    }

    fn run(&mut self, form: &Value, at: Position) -> Analysis<Value> {
        self.interpreter.unit.begun = true;
        let mut node = self.form(form, at, Place::TopLevel)?;
        if let Some(sticker) = self.marked.take()
            && let Some(sticking) = &mut self.interpreter.sticking
        {
            node = sticking.wrap(sticker, node);
        }
        self.interpreter.arm_wrapped();
        for watched in mem::take(&mut self.watched) {
            if !watched.used.get() {
                self.interpreter.warn_at(watched.at, &Lint::UnusedLocal(culprit(&watched.name)));
            }
        }
        if self.interpreter.lints && !is_core(self.source) && !defines(&node) {
            self.interpreter.compile(&node);
            return Ok(Value::Empty);
        }
        let code = self.interpreter.compile(&node);
        drop(node);
        Ok(self.interpreter.run(code)?)
    }

    #[cfg(test)]
    pub(crate) fn analysis(&mut self, form: &Value, at: Position) -> Analysis<Box<Node>> {
        self.form(form, at, Place::TopLevel)
    }

    fn form(&mut self, form: &Value, at: Position, place: Place) -> Analysis<Box<Node>> {
        let node = self.unmarked(form, at, place)?;
        Ok(self.stuck(form, node))
    }

    fn stuck(&mut self, form: &Value, node: Box<Node>) -> Box<Node> {
        let Some(sticker) = self.interpreter.sticker_at(form) else { return node };
        let sticking = self.interpreter.sticking.as_mut().expect("a marked form is read with stickers");
        sticking.wrap(sticker, node)
    }

    fn unmarked(&mut self, form: &Value, at: Position, place: Place) -> Analysis<Box<Node>> {
        let at = self.place(form, at);
        let cell = match form {
            Value::Cons(cell) => cell,
            Value::Table(stamp, table) => return self.table(&table.at(*stamp), at),
            _ => return self.atom(form, at),
        };
        if let Some(marked) = marker(cell) {
            return Ok(Box::new(Node { at, kind: Kind::Constant(self.marked(marked, at)?) }));
        }
        match self.expand(cell, at)? {
            Some(expansion) => self.expanded(&expansion, at, place),
            None => self.list(cell, at, place),
        }
    }

    fn table(&mut self, table: &Table, at: Position) -> Analysis<Box<Node>> {
        self.descend(at)?;
        let mut values = Vec::with_capacity(table.length());
        for value in table.values() {
            values.push(*self.form(value, at, Place::Inner)?);
        }
        self.depth -= 1;
        Ok(Box::new(Node { at, kind: table_kind(table.keys().cloned().collect(), values) }))
    }

    fn marked(&self, (prefix, number): (&str, &Value), at: Position) -> Analysis<Value> {
        let nth = if let Value::Integer(number) = number { usize::try_from(*number).ok() } else { None };
        let found = match nth {
            Some(nth) if prefix == RECENT => self.interpreter.recent(nth),
            Some(nth) => self.interpreter.historic(nth),
            None => None,
        };
        found.cloned().ok_or_else(|| Box::new(Fault::NotInHistory(culprit(number)).at(at)))
    }

    fn expanded(&mut self, expansion: &Value, at: Position, place: Place) -> Analysis<Box<Node>> {
        let node = self.form(expansion, at, place)?;
        self.leave_expansion();
        Ok(node)
    }

    fn atom(&mut self, form: &Value, at: Position) -> Analysis<Box<Node>> {
        let kind = match form {
            Value::Symbol(_) if form.is_dots() => return fail(Fault::Misplaced(DOTS), at),
            Value::Symbol(name) => match self.variable(name) {
                Variable::Local(local) => {
                    if let Some(watched) = &local.watched {
                        watched.used.set(true);
                    }
                    Kind::Local(local, Cell::new(false))
                }
                Variable::Global(name) => match self.interpreter.constant(&name) {
                    Some(value) => Kind::Constant(value),
                    None => return fail(self.interpreter.unbound(&name), at),
                },
            },
            _ => Kind::Constant(form.clone()),
        };
        Ok(Box::new(Node { at, kind }))
    }

    fn descend(&mut self, at: Position) -> Analysis<()> {
        if self.depth == DEPTH_LIMIT {
            return fail(Fault::TooDeep, at);
        }
        self.depth += 1;
        Ok(())
    }

    fn place(&self, form: &Value, at: Position) -> Position {
        match form {
            Value::Cons(cell) if self.trusts(Counted::as_ptr(cell).cast()) => cell.position().unwrap_or(at),
            Value::Table(stamp, table) | Value::Set(stamp, table) if self.trusts(Counted::as_ptr(table).cast()) => {
                table.at(*stamp).position.get().copied().unwrap_or(at)
            }
            Value::Vector(stamp, vector) if self.trusts(Counted::as_ptr(vector).cast()) => {
                vector.at(*stamp).position.get().copied().unwrap_or(at)
            }
            _ => at,
        }
    }

    fn trusts(&self, form: *const ()) -> bool {
        self.trusted.last().is_none_or(|trusted| trusted.contains(&form))
    }

    fn variable(&mut self, name: &Symbol) -> Variable {
        if let Some((_, local)) = self.named.get(name).and_then(|places| places.last()).map(|&at| &self.locals[at]) {
            if local.owner != self.function {
                local.captured.set(true);
                self.reached = self.reached.min(local.owner);
            }
            return Variable::Local(Rc::clone(local));
        }
        Variable::Global(name.clone())
    }

    fn local(&mut self, name: Symbol) -> Rc<Local> {
        self.watched_local(name, None, None)
    }

    fn watched_local(
        &mut self,
        name: Symbol,
        watched: Option<Rc<Watched>>,
        typed: Option<(Symbol, Typing)>,
    ) -> Rc<Local> {
        let typed = typed.or_else(|| {
            let (_, kind, bound) = self.declared.last_mut()?.locals.iter_mut().find(|(local, ..)| *local == name)?;
            *bound = true;
            Some((kind.clone(), Typing::Variable))
        });
        let (owner, captured, slot) = (self.function, Cell::new(false), Cell::new(0));
        let local = Rc::new(Local { name: name.clone(), owner, captured, slot, typed, watched });
        self.named.entry(name.clone()).or_default().push(self.locals.len());
        self.locals.push((name, Rc::clone(&local)));
        local
    }

    fn forget(&mut self, kept: usize) {
        while self.locals.len() > kept {
            let Some((name, _)) = self.locals.pop() else { break };
            if let Some(places) = self.named.get_mut(&name) {
                places.pop();
                if places.is_empty() {
                    self.named.remove(&name);
                }
            }
        }
    }

    fn bound(&mut self, name: Symbol, at: Position, typed: Option<(Symbol, Typing)>) -> Rc<Local> {
        let watched = self.watch(&name, at);
        if watched.is_some() && name.is_core() && self.interpreter.constant(&name).is_some() {
            self.interpreter.warn_at(at, &Lint::Hides(culprit(&name)));
        }
        self.watched_local(name, watched, typed)
    }

    fn watch(&mut self, name: &Symbol, at: Position) -> Option<Rc<Watched>> {
        if !self.writing || !self.warns() || name.name() == IGNORED {
            return None;
        }
        let watched = Rc::new(Watched { name: name.clone(), at, used: Cell::new(false) });
        self.watched.push(Rc::clone(&watched));
        Some(watched)
    }

    fn warns(&self) -> bool {
        self.interpreter.warned.is_some() && !is_core(self.source)
    }

    fn written(&self, form: &Value) -> bool {
        match form {
            Value::Cons(cell) => self.trusts(Counted::as_ptr(cell).cast()),
            Value::Table(_, table) => self.trusts(Counted::as_ptr(table).cast()),
            _ => self.trusted.is_empty(),
        }
    }

    fn expand(&mut self, cell: &Counted<Cons>, at: Position) -> Analysis<Option<Value>> {
        let Value::Symbol(name) = &cell.first else { return Ok(None) };
        if cell.is_shorthand() || self.functions.iter().any(|visible| visible.name == *name) {
            return Ok(None);
        }
        self.interpreter.ready_macro(name);
        let Some(function) = self.interpreter.macros.get(name) else { return Ok(None) };
        let function = Counted::clone(function);
        self.descend(at)?;
        let arguments: Vec<&Value> = items(&cell.rest).collect();
        let mut trusted = HashSet::default();
        reach(arguments.iter().copied(), &mut trusted);
        if let Some(outer) = self.trusted.last() {
            trusted.retain(|cell| outer.contains(cell));
        }
        let expansion = self.interpreter.expand_with(&function, &arguments, at)?;
        placed(checked(&expansion, &trusted), at)?;
        self.trusted.push(trusted);
        Ok(Some(expansion))
    }

    fn leave_expansion(&mut self) {
        self.trusted.pop();
        self.depth -= 1;
    }

    fn list(&mut self, cell: &Counted<Cons>, at: Position, place: Place) -> Analysis<Box<Node>> {
        self.descend(at)?;
        let operator = head(cell, at)?;
        let form = self.special_form(cell, operator).unwrap_or("call");
        misplaced(cell, form, at, place)?;
        let parts: Vec<&Value> = items(&cell.rest).collect();
        let written = self.trusts(Counted::as_ptr(cell).cast());
        let kind = match form {
            "call" => self.call(operator, &parts, at, written),
            _ => self.special(form, &parts, at, place),
        };
        self.depth -= 1;
        kind.map(|kind| self.joined(Box::new(Node { at, kind })))
    }

    fn joined(&self, node: Box<Node>) -> Box<Node> {
        match &node.kind {
            Kind::Call(callee, arguments) => match &**callee {
                Callee::Builtin(Builtin::Get, _) if arguments.len() > 1 => got(node),
                Callee::Global(name) => match self.interpreter.symbols.maker(name) {
                    Some(constructor) => constructed(node, &Counted::clone(constructor)),
                    None => node,
                },
                _ => node,
            },
            _ => node,
        }
    }

    fn special(&mut self, form: &'static str, parts: &[&Value], at: Position, place: Place) -> Analysis<Kind> {
        match form {
            "quote" => quote(parts, at),
            "backquote" => self.backquote(parts, at),
            "if" => self.branch(parts, at),
            "case" => self.case(parts, at),
            "begin" => self.begin(parts, at),
            "set" => self.set(parts, at),
            "let" => self.bind(parts, at, place),
            "for" => self.walk(parts, at),
            "while" => self.repeat(parts, at),
            "flet" => self.flet(parts, at, place),
            "block" => self.block(parts, at),
            "return" => self.return_from(parts, at),
            "try" => self.attempt(parts, at),
            "defer" => self.defer(parts, at),
            "fn" if unnamed(parts.first().copied()) => self.closure(parts, at),
            "fn" if parts.len() == 1 => self.reference(parts[0], at),
            "fn" | "macro" => self.define(parts, at, form),
            "method" => self.method(parts, at),
            "test" => self.test(parts, at),
            "const" => self.constant(parts, at),
            "record" => self.record(parts, at),
            "type-group" => self.type_group(parts, at),
            _ => unreachable!("a form is special or a call"),
        }
    }

    fn call(&mut self, operator: &Symbol, arguments: &[&Value], at: Position, written: bool) -> Analysis<Kind> {
        if let [Value::Symbol(name), arguments @ ..] = arguments
            && is_core(self.source)
            && operator.home().and_then(|home| u32::try_from(home).ok()).is_some_and(is_core)
            && operator.name() == INNER
        {
            let inner = Callee::Builtin(Builtin::inner(name.name()), name.clone());
            return self.call_to(|_| Ok(inner), arguments, at, false);
        }
        self.call_to(|analyzer| Ok(analyzer.callee(operator)), arguments, at, written)
    }

    fn call_to(
        &mut self,
        callee: impl FnOnce(&mut Self) -> Analysis<Callee>,
        arguments: &[&Value],
        at: Position,
        written: bool,
    ) -> Analysis<Kind> {
        if !arguments.iter().any(|argument| argument.is_dots()) {
            let arguments = self.body(arguments, at, Place::Inner)?;
            let callee = callee(self)?;
            if written && self.warns() {
                self.counted(&callee, arguments.len(), at);
                self.ahead(&callee, at);
            }
            let folded = self.folded(&callee, &arguments).map(Kind::Constant);
            return Ok(folded.unwrap_or_else(|| Kind::Call(Box::new(callee), arguments)));
        }
        let mut spread = Vec::with_capacity(arguments.len());
        let mut left = arguments.iter().peekable();
        while let Some(argument) = left.next() {
            let node = *self.form(argument, at, Place::Inner)?;
            spread.push((node, left.next_if(|next| next.is_dots()).is_some()));
        }
        let callee = callee(self)?;
        if written && self.warns() {
            self.ahead(&callee, at);
        }
        if let (Callee::Builtin(Builtin::Append, name), [(_, false), others @ ..]) = (&callee, spread.as_slice())
            && others.len() <= SPREAD_LIMIT
        {
            let mask = others.iter().rev().fold(0, |mask, &(_, spreads)| mask << 1 | u32::from(spreads));
            let whole = Callee::Builtin(Builtin::AppendAll(mask), name.clone());
            return Ok(Kind::Call(Box::new(whole), spread.into_iter().map(|(argument, _)| argument).collect()));
        }
        Ok(Kind::Spread(Box::new(callee), spread.into()))
    }

    fn folded(&mut self, callee: &Callee, arguments: &[Node]) -> Option<Value> {
        let Callee::Builtin(builtin, name) = callee else { return None };
        if !builtin.is_numeric() {
            return None;
        }
        let constant = |argument: &Node| match &argument.kind {
            Kind::Constant(
                value @ (Value::Integer(_) | Value::Big(_) | Value::Float(_) | Value::Float32(_) | Value::Keyword(_)),
            ) => Some(value.clone()),
            _ => None,
        };
        let arguments: Vec<Value> = arguments.iter().map(constant).collect::<Option<_>>()?;
        compute(*builtin, name, &arguments, &mut self.interpreter.symbols).ok()
    }

    fn counted(&mut self, callee: &Callee, count: usize, at: Position) {
        let (takes, name) = match callee {
            Callee::Builtin(builtin, name) if builtin.options() => {
                (builtin.arity().is_none_or(|(least, _)| count >= least), name.clone())
            }
            Callee::Builtin(builtin, name) => (builtin.takes(count), name.clone()),
            Callee::Global(name) => {
                self.interpreter.ready(name);
                (self.interpreter.takes(name, count), name.clone())
            }
            Callee::Local(group, member) => {
                let found = self
                    .functions
                    .iter()
                    .rev()
                    .find(|visible| Rc::ptr_eq(&visible.group, group) && visible.member == *member);
                let Some(visible) = found else { return };
                let takes = visible.arity.is_none_or(|(required, more)| accepts(required, more, count));
                (takes, visible.name.clone())
            }
        };
        if !takes {
            self.interpreter.warn_at(at, &Lint::Count(culprit(&name)));
        }
    }

    fn ahead(&mut self, callee: &Callee, at: Position) {
        let Callee::Global(name) = callee else { return };
        if name.home() == Some(self.home) && !self.interpreter.module(self.source).operators.contains_key(name) {
            self.interpreter.unit.called.entry(name.clone()).or_default().push(at);
        }
    }

    fn callee(&self, name: &Symbol) -> Callee {
        if let Some(visible) = self.functions.iter().rev().find(|visible| visible.name == *name) {
            if let Some(watched) = &visible.watched {
                watched.used.set(true);
            }
            return Callee::Local(Rc::clone(&visible.group), visible.member);
        }
        match name.builtin() {
            Some(builtin) => Callee::Builtin(builtin, name.clone()),
            None => Callee::Global(name.clone()),
        }
    }

    fn special_form(&self, cell: &Counted<Cons>, operator: &Symbol) -> Option<&'static str> {
        if !operator.is_core() {
            return None;
        }
        let form = RESERVED.into_iter().find(|&reserved| reserved == operator.name())?;
        let local = !cell.is_shorthand() && self.functions.iter().any(|visible| visible.name == *operator);
        (!local).then_some(form)
    }

    fn body(&mut self, forms: &[&Value], at: Position, place: Place) -> Analysis<Box<[Node]>> {
        let mut body = Vec::with_capacity(forms.len());
        for form in forms {
            body.push(*self.form(form, at, place)?);
        }
        Ok(body.into())
    }

    fn bodied(&mut self, forms: &[&Value], at: Position, place: Place) -> Analysis<Box<[Node]>> {
        self.declaring(forms, at, place, None)
    }

    fn declaring(
        &mut self,
        forms: &[&Value],
        at: Position,
        place: Place,
        definer: Option<&'static str>,
    ) -> Analysis<Box<[Node]>> {
        let opened = Body { function: self.function, blocks: self.blocks.len(), deferred: false, crossed: Vec::new() };
        self.bodies.push(opened);
        let body = self.opened(forms, at, place, definer);
        let opened = self.bodies.pop().expect("a body is open");
        let (body, declared) = body?;
        self.reached(&forms[declared..], &body);
        if !opened.deferred {
            return Ok(body);
        }
        for block in opened.crossed {
            block.nonlocal.set(true);
        }
        Ok(Box::new([Node { at, kind: Kind::Region(body) }]))
    }

    fn opened(
        &mut self,
        forms: &[&Value],
        at: Position,
        place: Place,
        definer: Option<&'static str>,
    ) -> Analysis<(Box<[Node]>, usize)> {
        let (Some(definer), Some((first, rest))) = (definer, forms.split_first()) else {
            return Ok((self.body(forms, at, place)?, 0));
        };
        match self.opening(first, at)? {
            Some(first) => Ok((iter::once(*first).chain(self.body(rest, at, place)?).collect(), 0)),
            None if rest.is_empty() => malformed(definer, at),
            None => Ok((self.body(rest, at, place)?, 1)),
        }
    }

    fn opening(&mut self, form: &Value, at: Position) -> Analysis<Option<Box<Node>>> {
        let Value::Cons(cell) = form else { return self.form(form, at, Place::Inner).map(Some) };
        let at = self.place(form, at);
        if matches!(&cell.first, Value::Symbol(operator) if self.special_form(cell, operator) == Some(DECLARE)) {
            self.declare(form, at)?;
            return Ok(None);
        }
        let expansion = if marker(cell).is_some() { None } else { self.expand(cell, at)? };
        let Some(expansion) = expansion else { return self.form(form, at, Place::Inner).map(Some) };
        let opened = self.opening(&expansion, at);
        self.leave_expansion();
        Ok(opened?.map(|node| self.stuck(form, node)))
    }

    fn declare(&mut self, form: &Value, at: Position) -> Analysis<()> {
        let parts: Vec<&Value> = items(form).skip(1).collect();
        let (groups, options) = parts.split_at(parts.iter().take_while(|part| matches!(part, Value::Cons(_))).count());
        let (options, []) = options.as_chunks() else { return malformed(DECLARE, at) };
        if parts.is_empty() {
            return malformed(DECLARE, at);
        }
        let mut locals: Vec<(Symbol, Symbol, bool)> = Vec::new();
        for group in groups {
            let parts = written(group).unwrap_or_default();
            let [names @ .., kind] = parts.as_slice() else { return malformed(DECLARE, at) };
            if names.is_empty() {
                return malformed(DECLARE, at);
            }
            let kind = self.declared_type(kind, at)?;
            for written in names {
                let named = name(written, at)?;
                if self.declared.last().is_some_and(|declared| declared.parameters.contains(&named)) {
                    return fail(Fault::TypedParameter(culprit(&named)), at);
                }
                if locals.iter().any(|(local, ..)| *local == named) {
                    return fail(Fault::NamedTwice(culprit(&named)), at);
                }
                locals.push((named, kind.clone(), false));
            }
        }
        let (mut result, mut inline, mut debug) = (None, None, false);
        for &[option, value] in options {
            let Value::Keyword(option) = option else { return malformed(DECLARE, at) };
            let flag = matches!(value, Value::True | Value::False);
            match option.name() {
                "result" if result.is_none() => result = Some(self.declared_type(value, at)?),
                "inline" if flag && inline.is_none() => inline = Some(matches!(value, Value::True)),
                "debug" if flag && !debug => debug = true,
                _ => return malformed(DECLARE, at),
            }
        }
        let inline = (inline == Some(true) && self.warns() && self.written(form)).then_some(at);
        let declared = self.declared.last_mut().expect("a body that declares is a function's");
        (declared.at, declared.locals, declared.result, declared.inline) = (at, locals, result, inline);
        Ok(())
    }

    fn reached(&mut self, forms: &[&Value], body: &[Node]) {
        if !self.warns() {
            return;
        }
        let Some(left) = body.iter().position(leaves).filter(|&left| left + 1 < body.len()) else { return };
        if self.written(forms[left]) && self.written(forms[left + 1]) {
            self.interpreter.warn_at(body[left + 1].at, &Lint::Unreachable(culprit(forms[left + 1])));
        }
    }

    fn defer(&mut self, parts: &[&Value], at: Position) -> Analysis<Kind> {
        if parts.is_empty() {
            return malformed("defer", at);
        }
        let function = self.function;
        let Some(body) = self.bodies.last_mut().filter(|body| body.function == function) else {
            return fail(Fault::DeferOutsideBody, at);
        };
        body.deferred = true;
        let floor = mem::replace(&mut self.floor, self.blocks.len());
        let lambda = self.lambda(None, None, &Value::Empty, parts, at, None);
        self.floor = floor;
        Ok(Kind::Defer(lambda?))
    }

    fn backquote(&mut self, parts: &[&Value], at: Position) -> Analysis<Kind> {
        let &[template] = parts else { return malformed("backquote", at) };
        Ok(Kind::Template(Box::new(self.template(template, at, 1, false)?)))
    }

    fn closure(&mut self, parts: &[&Value], at: Position) -> Analysis<Kind> {
        let &[parameters, ref body @ ..] = parts else { return malformed("fn", at) };
        if body.is_empty() {
            return malformed("fn", at);
        }
        Ok(Kind::Lambda(self.lambda(None, None, parameters, body, at, Some("fn"))?))
    }

    fn reference(&mut self, written: &Value, at: Position) -> Analysis<Kind> {
        let name = name(written, at)?;
        if let Callee::Local(group, member) = self.callee(&name) {
            return Ok(Kind::Member(group, member));
        }
        match self.interpreter.function(&name) {
            Some(function) => Ok(Kind::Constant(Value::Function(function))),
            None => fail(Fault::UndefinedFunction(culprit(&name)), at),
        }
    }

    fn branch(&mut self, parts: &[&Value], at: Position) -> Analysis<Kind> {
        if parts.len() < 3 || parts.len().is_multiple_of(2) {
            return malformed("if", at);
        }
        Ok(Kind::If(self.body(parts, at, Place::Inner)?, Box::default()))
    }

    fn case(&mut self, parts: &[&Value], at: Position) -> Analysis<Kind> {
        let &[key, ref clauses @ ..] = parts else { return malformed("case", at) };
        if clauses.is_empty() {
            return malformed("case", at);
        }
        let key = self.form(key, at, Place::Inner)?;
        let mut analyzed = Vec::with_capacity(clauses.len());
        for clause in clauses {
            analyzed.push(self.clause(clause, at)?);
        }
        Ok(Kind::Case(key, analyzed.into()))
    }

    fn clause(&mut self, clause: &Value, at: Position) -> Analysis<Clause> {
        let at = self.place(clause, at);
        let parts = written(clause).unwrap_or_default();
        let &[values, ref body @ ..] = parts.as_slice() else { return malformed("case", at) };
        let Some(values) = case_values(values).filter(|_| !body.is_empty()) else { return malformed("case", at) };
        let nodes = self.body(body, at, Place::Inner)?;
        self.reached(body, &nodes);
        Ok((values, nodes))
    }

    fn begin(&mut self, body: &[&Value], at: Position) -> Analysis<Kind> {
        if body.is_empty() {
            return malformed("begin", at);
        }
        Ok(Kind::Begin(self.bodied(body, at, Place::Inner)?))
    }

    fn set(&mut self, parts: &[&Value], at: Position) -> Analysis<Kind> {
        let (pairs @ [_, ..], []) = parts.as_chunks() else { return malformed("set", at) };
        let mut assignments = Vec::with_capacity(pairs.len());
        for &[variable, value] in pairs {
            let written = name(variable, at)?;
            let local = match self.variable(&written) {
                Variable::Local(local) => local,
                Variable::Global(full) if self.interpreter.constant(&full).is_some() => {
                    return fail(Fault::Constant(culprit(&full)), at);
                }
                Variable::Global(full) => return fail(self.interpreter.unbound(&full), at),
            };
            assignments.push((local, self.form(value, at, Place::Inner)?));
        }
        Ok(Kind::Set(assignments.into()))
    }

    fn bind(&mut self, parts: &[&Value], at: Position, place: Place) -> Analysis<Kind> {
        let &[bindings, ref body @ ..] = parts else { return malformed("let", at) };
        if body.is_empty() {
            return malformed("let", at);
        }
        let outer = self.locals.len();
        let bound = self.bindings(bindings, at)?;
        let place = if place == Place::Inner { Place::Inner } else { Place::LetBody };
        let body = self.bodied(body, at, place)?;
        self.forget(outer);
        Ok(Kind::Let(bound, body))
    }

    fn bindings(&mut self, bindings: &Value, at: Position) -> Analysis<Box<[Binding]>> {
        let list = self.place(bindings, at);
        let Some(bindings) = written(bindings) else { return malformed("let", list) };
        let mut bound = Vec::with_capacity(bindings.len());
        for binding in bindings {
            bound.push(self.binding(binding, self.place(binding, list), "let")?);
        }
        Ok(bound.into())
    }

    fn walk(&mut self, parts: &[&Value], at: Position) -> Analysis<Kind> {
        let &[binding, ref body @ ..] = parts else { return malformed("for", at) };
        if body.is_empty() {
            return malformed("for", at);
        }
        let outer = self.locals.len();
        let binding = Box::new(self.binding(binding, self.place(binding, at), "for")?);
        let body = self.bodied(body, at, Place::Inner)?;
        self.forget(outer);
        Ok(Kind::For(binding, body))
    }

    fn repeat(&mut self, parts: &[&Value], at: Position) -> Analysis<Kind> {
        let &[test, ref body @ ..] = parts else { return malformed("while", at) };
        if body.is_empty() {
            return malformed("while", at);
        }
        let test = self.form(test, at, Place::Inner)?;
        Ok(Kind::While(test, self.bodied(body, at, Place::Inner)?))
    }

    fn binding(&mut self, binding: &Value, at: Position, form: &'static str) -> Analysis<Binding> {
        let Some(&[target, value]) = written(binding).as_deref() else { return malformed(form, at) };
        let writing = self.written(binding);
        if matches!(target, Value::Cons(_) | Value::Table(..) | Value::Vector(..)) {
            let value = self.form(value, at, Place::Inner)?;
            let outer = mem::replace(&mut self.writing, writing);
            let target = self.target(target, at, &mut HashSet::default());
            self.writing = outer;
            return Ok(Binding { target: target?, value, at });
        }
        let name = name(target, at)?;
        let value = self.form(value, at, Place::Inner)?;
        let outer = mem::replace(&mut self.writing, writing);
        let local = self.bound(name, at, None);
        self.writing = outer;
        Ok(Binding { target: Target::Name(local), value, at })
    }

    fn flet(&mut self, parts: &[&Value], at: Position, place: Place) -> Analysis<Kind> {
        let &[functions, ref body @ ..] = parts else { return malformed("flet", at) };
        if body.is_empty() {
            return malformed("flet", at);
        }
        let outer = self.functions.len();
        let group = Rc::new(Group { owner: self.function, slot: Cell::new(0) });
        let members = self.members(&group, functions, at)?;
        let place = if place == Place::Inner { Place::Inner } else { Place::LetBody };
        let body = self.bodied(body, at, place)?;
        self.functions.truncate(outer);
        Ok(Kind::Flet(group, members, body))
    }

    fn members(&mut self, group: &Rc<Group>, functions: &Value, at: Position) -> Analysis<Box<[Rc<Lambda>]>> {
        let definitions = self.definitions(group, functions, at)?;
        let mut members = Vec::with_capacity(definitions.len());
        for (name, parts, at) in definitions {
            let name = Some((name.clone(), name));
            members.push(self.lambda(name, Some(Rc::clone(group)), parts[1], &parts[2..], at, Some("flet"))?);
        }
        Ok(members.into())
    }

    fn definitions<'v>(
        &mut self,
        group: &Rc<Group>,
        functions: &'v Value,
        at: Position,
    ) -> Analysis<Vec<Definition<'v>>> {
        let list = self.place(functions, at);
        let writing = self.written(functions);
        let Some(functions) = written(functions) else { return malformed("flet", list) };
        let mut names = HashSet::default();
        let mut definitions = Vec::with_capacity(functions.len());
        for (member, function) in functions.into_iter().enumerate() {
            let at = self.place(function, list);
            let Some(parts) = written(function).filter(|parts| parts.len() > 2) else {
                return malformed("flet", at);
            };
            let name = name(parts[0], at)?;
            if !names.insert(name.clone()) {
                return fail(Fault::NamedTwice(culprit(&name)), at);
            }
            let outer = mem::replace(&mut self.writing, writing);
            let watched = self.watch(&name, at);
            self.writing = outer;
            if watched.is_some() && name.is_core() && self.is_cores_operator(&name) {
                self.interpreter.warn_at(at, &Lint::Hides(culprit(&name)));
            }
            let (group, arity) = (Rc::clone(group), arity(parts[1]));
            self.functions.push(Visible { name: name.clone(), group, member, watched, arity });
            definitions.push((name, parts, at));
        }
        Ok(definitions)
    }

    fn is_cores_operator(&mut self, name: &Symbol) -> bool {
        RESERVED.contains(&name.name())
            || name.builtin().is_some()
            || self.interpreter.function(name).is_some()
            || self.interpreter.macros.contains_key(name)
    }

    fn block(&mut self, parts: &[&Value], at: Position) -> Analysis<Kind> {
        let &[block, ref body @ ..] = parts else { return malformed("block", at) };
        if body.is_empty() {
            return malformed("block", at);
        }
        let block = self.open_block(name(block, at)?);
        let body = self.bodied(body, at, Place::Inner)?;
        self.blocks.pop();
        Ok(Kind::Block(block, body))
    }

    fn open_block(&mut self, name: Symbol) -> Rc<Block> {
        let (nonlocal, slot) = (Cell::new(false), Cell::new(0));
        let block = Rc::new(Block { name, owner: self.function, nonlocal, slot });
        self.blocks.push(Rc::clone(&block));
        block
    }

    fn return_from(&mut self, parts: &[&Value], at: Position) -> Analysis<Kind> {
        let &[block, value] = parts else { return malformed("return", at) };
        let name = name(block, at)?;
        let Some(index) = self.blocks.iter().rposition(|block| block.name == name) else {
            return fail(Fault::NoBlock(culprit(&name)), at);
        };
        if index < self.floor {
            return fail(Fault::ReturnOutOfDefer(culprit(&name)), at);
        }
        let block = Rc::clone(&self.blocks[index]);
        for body in &mut self.bodies {
            if body.blocks > index {
                body.crossed.push(Rc::clone(&block));
            }
        }
        if block.owner != self.function {
            block.nonlocal.set(true);
        }
        Ok(Kind::Return(block, self.form(value, at, Place::Inner)?))
    }

    fn attempt(&mut self, parts: &[&Value], at: Position) -> Analysis<Kind> {
        let &[form, handler] = parts else { return malformed("try", at) };
        let form = self.form(form, at, Place::Inner)?;
        Ok(Kind::Try(form, self.form(handler, at, Place::Inner)?))
    }

    fn define(&mut self, parts: &[&Value], at: Position, definer: &'static str) -> Analysis<Kind> {
        let &[defined, parameters, ref body @ ..] = parts else { return malformed(definer, at) };
        if body.is_empty() {
            return malformed(definer, at);
        }
        if definer == "macro" && items(parameters).any(is_typed) {
            return malformed(Shape::Parameters.label(), self.place(parameters, at));
        }
        let (name, written) = self.operator(defined, at, definer)?;
        let shape = shape(&written, parameters.clone());
        self.interpreter.defined_at(&name, Defined::Operator, at, shape);
        let declares = (definer != "macro").then_some(definer);
        let lambda = self.lambda(Some((name.clone(), written)), None, parameters, body, at, declares)?;
        Ok(if definer == "macro" { Kind::Macro(name, lambda) } else { Kind::Fn(name, lambda) })
    }

    fn test(&mut self, parts: &[&Value], at: Position) -> Analysis<Kind> {
        let &[defined, ref body @ ..] = parts else { return malformed("test", at) };
        if body.is_empty() {
            return malformed("test", at);
        }
        let (name, written) = self.operator(defined, at, "fn")?;
        self.interpreter.defined_at(&name, Defined::Operator, at, shape(&written, Value::Empty));
        self.interpreter.mark_test(home(self.source), &name);
        let lambda = self.lambda(Some((name.clone(), written)), None, &Value::Empty, body, at, Some("test"))?;
        Ok(Kind::Fn(name, lambda))
    }

    fn operator(&mut self, defined: &Value, at: Position, definer: &'static str) -> Analysis<(Symbol, Symbol)> {
        let name = self.defined(name(defined, at)?, at)?;
        if self.interpreter.module_mut(self.source).operators.insert(name.clone(), definer).is_some() {
            return fail(Fault::DefinedTwice(culprit(&name)), at);
        }
        Ok((name.clone(), name))
    }

    fn method(&mut self, parts: &[&Value], at: Position) -> Analysis<Kind> {
        let &[defined, parameters, ref body @ ..] = parts else { return malformed("method", at) };
        if body.is_empty() {
            return malformed("method", at);
        }
        let (name, written) = self.method_name(defined, at)?;
        let shape = shape(&written, parameters.clone());
        let (wanted, parameters) = self.wanted(parameters, at)?;
        let methods = self.interpreter.module_mut(self.source).methods.entry(name.clone()).or_default();
        if methods.iter().any(|method| alike(method, &wanted)) {
            return fail(Fault::DefinedTwice(culprit(&name)), at);
        }
        methods.push(Counted::clone(&wanted));
        self.interpreter.defined_at(&name, Defined::Method(Counted::clone(&wanted)), at, shape);
        let lambda = self.lambda(Some((name.clone(), written)), None, &parameters, body, at, Some("method"))?;
        Ok(Kind::Method(Box::new(Method { name, wanted, lambda, source: self.source })))
    }

    fn method_name(&mut self, defined: &Value, at: Position) -> Analysis<(Symbol, Symbol)> {
        let written = name(defined, at)?;
        if self.is_others(&written) {
            let object = self.interpreter.operators.get(&written);
            if !object.is_some_and(|object| matches!(*object.global().inside.borrow(), Inside::Methods(_))) {
                return fail(Fault::NoMethods(culprit(&written)), at);
            }
            return Ok((written.clone(), written));
        }
        let full = self.defined(written, at)?;
        if self.interpreter.module(self.source).methods.contains_key(&full) {
            Ok((full.clone(), full))
        } else {
            self.operator(defined, at, "method")
        }
    }

    fn is_others(&self, name: &Symbol) -> bool {
        name.home().is_some_and(|home| home != self.home && home != CORE_HOME)
    }

    fn wanted(&mut self, parameters: &Value, at: Position) -> Analysis<(Signature, Value)> {
        let list = self.place(parameters, at);
        let Some(written) = written(parameters) else { return malformed(Shape::Parameters.label(), list) };
        let keywords = written.iter().position(|part| opens_keys(part)).unwrap_or(written.len());
        let (mut wanted, mut plain) = (Vec::new(), Vec::new());
        for &parameter in &written[..keywords] {
            let at = self.place(parameter, list);
            if is_typed(parameter) {
                return malformed("method", at);
            }
            let Some(vector) = parameter.as_vector() else {
                wanted.push(Wanted::Any);
                plain.push(parameter.clone());
                continue;
            };
            let Some(slots) = vector.slots() else { return malformed("method", at) };
            let parts: Vec<&Value> = slots.collect();
            let &[ref names @ .., last] = parts.as_slice() else { return malformed("method", at) };
            let want = self.want(last, at)?;
            if names.is_empty() || names.iter().any(|name| matches!(name, Value::Keyword(_))) {
                return malformed("method", at);
            }
            wanted.extend(names.iter().map(|_| want.clone()));
            plain.extend(names.iter().copied().cloned());
        }
        if plain.iter().any(Value::is_dots) {
            return fail(Fault::RestInMethod, list);
        }
        plain.extend(written[keywords..].iter().copied().cloned());
        let mut plain = plain.into_iter();
        let parameters =
            plain.next().map_or(Value::Empty, |first| Value::cons(first, Value::listed(plain), Some(list)));
        Ok((Counted::made(Wants, wanted, &[]), parameters))
    }

    fn want(&mut self, want: &Value, at: Position) -> Analysis<Wanted> {
        let cell = match want {
            Value::Cons(cell) if is_called(cell, "is") => cell,
            _ => return Ok(Wanted::Named(self.held_type(want, at)?)),
        };
        let parts: Vec<&Value> = items(&cell.rest).collect();
        match parts.as_slice() {
            [Value::Cons(quoted)] => match short_form(quoted) {
                Some(("'", value)) if value.is_key() => Ok(Wanted::Equal(value.clone())),
                _ => malformed("method", at),
            },
            [value] if value.is_key() && !matches!(value, Value::Symbol(_)) => Ok(Wanted::Equal((*value).clone())),
            _ => malformed("method", at),
        }
    }

    fn defined(&self, name: Symbol, at: Position) -> Analysis<Symbol> {
        match name.home() {
            Some(home) if home == self.home => Ok(name),
            Some(CORE_HOME) => fail(Fault::CoreName(culprit(&name)), at),
            Some(_) => fail(Fault::Foreign(culprit(&name)), at),
            None => Ok(name),
        }
    }

    fn constant(&mut self, parts: &[&Value], at: Position) -> Analysis<Kind> {
        let &[constant, value] = parts else { return malformed("const", at) };
        let constant = self.defined(name(constant, at)?, at)?;
        if self.interpreter.module(self.source).constants.contains(&constant) {
            return fail(Fault::DefinedTwice(culprit(&constant)), at);
        }
        let value = self.form(value, at, Place::Inner)?;
        self.interpreter.module_mut(self.source).constants.insert(constant.clone());
        self.interpreter.defined_at(&constant, Defined::Constant, at, None);
        Ok(Kind::Const(constant, value))
    }

    fn record(&mut self, parts: &[&Value], at: Position) -> Analysis<Kind> {
        let &[defined, ref written @ ..] = parts else { return malformed("record", at) };
        let (named, making) = record_names(defined, at)?;
        let (maker, written_maker) = self.operator(making, at, "record")?;
        let apart = !std::ptr::eq(named, making);
        let name = if apart { self.defined(name(named, at)?, at)? } else { maker.clone() };
        self.type_undefined(&name, at)?;
        let shape = self.record_shape(&written_maker, written);
        let listed = match &shape {
            Some(Value::Cons(cell)) => cell.rest.clone(),
            _ => Value::Empty,
        };
        self.interpreter.defined_at(&maker, Defined::Operator, at, shape);
        if apart {
            self.interpreter.defined_at(&name, Defined::Type, at, None);
        }
        self.made += 1;
        let (id, outer) = (self.made, mem::replace(&mut self.function, self.made));
        let locals = self.locals.len();
        let last = written.iter().rposition(|field| items(field).any(is_default)).unwrap_or_default();
        let mut names = HashSet::default();
        let (mut fields, mut keys) = (Vec::with_capacity(written.len()), Vec::with_capacity(written.len()));
        let mut places = Vec::with_capacity(written.len());
        for (index, field) in written.iter().enumerate() {
            places.push(self.place(field, at));
            let (field, key) = self.field(field, at, &mut names, index < last)?;
            fields.push(field);
            keys.push(key);
        }
        let made_as = refusing(Type::new(name.clone(), &fields), at)?;
        for (field, (key, place)) in keys.iter().zip(places).enumerate() {
            if let Kind::Constant(value) = &key.default.kind {
                refusing(made_as.field_written(field, value, &mut self.interpreter.symbols), place)?;
            }
        }
        let made_as = self.interpreter.symbols.define(made_as);
        self.interpreter.module_mut(self.source).types.insert(name.clone());
        let constant = |key: &Key| match &key.default.kind {
            Kind::Constant(value) => Some(value.clone()),
            _ => None,
        };
        let required = keys.iter().any(|key| matches!(key.default.kind, Kind::Missing(_)));
        let constructor =
            Constructor::new(&made_as, keys.iter().map(constant), required, &mut self.interpreter.symbols);
        let constructor = Some(self.interpreter.symbols.construct(&name, &maker, constructor));
        let read = |key: &Key| Node { at, kind: Kind::Local(Rc::clone(&key.local), Cell::new(false)) };
        let body = [Node { at, kind: Kind::Record(made_as, keys.iter().map(read).collect()) }];
        self.function = outer;
        self.forget(locals);
        let parameters = Parameters { required: Box::default(), rest: None, keys: keys.into() };
        let lambda = Lambda {
            name: Some(maker.clone()),
            id,
            at,
            group: None,
            constructor,
            written: listed,
            parameters,
            block: None,
            body: body.into(),
            result: None,
        };
        let made = Kind::Fn(maker, Rc::new(lambda));
        if !apart {
            return Ok(made);
        }
        Ok(Kind::Begin(Box::new([Node { at, kind: made }, Node { at, kind: Kind::Constant(Value::Symbol(name)) }])))
    }

    fn type_group(&mut self, parts: &[&Value], at: Position) -> Analysis<Kind> {
        let &[defined, ref types @ ..] = parts else { return malformed("type-group", at) };
        if let Value::Keyword(core) = defined
            && self.interpreter.symbols.groups.has(core)
        {
            return fail(Fault::CoreGroup(culprit(defined)), at);
        }
        let written = name(defined, at)?;
        let group = if self.is_others(&written) {
            if !self.interpreter.symbols.groups.has(&written) {
                return refuse(Fault::NotAGroup(culprit(&written)), at);
            }
            written
        } else {
            self.defined(written, at)?
        };
        let mut held = Vec::with_capacity(types.len());
        for written in types {
            held.push(self.held_type(written, at)?);
        }
        self.type_undefined(&group, at)?;
        if !self.interpreter.symbols.group(&group, &self.module, &held) {
            return fail(Fault::CircularGroup(culprit(&group)), at);
        }
        self.interpreter.module_mut(self.source).types.insert(group.clone());
        self.interpreter.defined_at(&group, Defined::Group, at, None);
        Ok(Kind::Constant(Value::Symbol(group)))
    }

    fn record_shape(&mut self, written: &Symbol, fields: &[&Value]) -> Option<Value> {
        let mut parts = Vec::with_capacity(fields.len() * 2);
        for &field in fields {
            let held: Vec<&Value> = if field.is_list() { items(field).collect() } else { vec![field] };
            let Some(Value::Symbol(name)) = held.first() else { return None };
            parts.push(Value::Keyword(self.interpreter.symbols.keyword(name.name())));
            let default = held.iter().position(|part| is_default(part)).and_then(|at| held.get(at + 1));
            parts.push(default.map_or_else(|| Value::Symbol(name.clone()), |&form| form.clone()));
        }
        shape(written, Value::list(&parts))
    }

    fn type_undefined(&self, name: &Symbol, at: Position) -> Analysis<()> {
        if !self.interpreter.module(self.source).types.contains(name) {
            return Ok(());
        }
        fail(Fault::DefinedTwice(culprit(name)), at)
    }

    fn type_name(&self, written: &Symbol, at: Position) -> Analysis<Symbol> {
        let module = self.interpreter.module(self.source);
        let known = if written.home() == Some(self.home) && module.is_loading() {
            module.types.contains(written)
        } else {
            self.interpreter.symbols.names_type(written)
        };
        if known { Ok(written.clone()) } else { refuse(Fault::NotAType(culprit(written)), at) }
    }

    fn held_type(&mut self, written: &Value, at: Position) -> Analysis<Symbol> {
        match written {
            Value::Keyword(width) if builtins::WIDTHS.contains(&width.name()) => {
                fail(Fault::ByWidth(culprit(written)), at)
            }
            _ => self.declared_type(written, at),
        }
    }

    fn declared_type(&mut self, written: &Value, at: Position) -> Analysis<Symbol> {
        match written {
            Value::Keyword(core) if self.interpreter.symbols.is_core_type(core) => Ok(core.clone()),
            Value::Symbol(name) if !written.is_dots() => self.type_name(name, at),
            Value::Cons(cell) if is_called(cell, VECTOR_TYPE) => {
                let element = match items(&cell.rest).collect::<Vec<_>>().as_slice() {
                    [Value::Symbol(name)] => Value::Symbol(self.type_name(name, at)?),
                    [element] => (*element).clone(),
                    _ => return refuse(Fault::NotAType(culprit(written)), at),
                };
                let item = Item::of(&element, &self.interpreter.symbols).map_err(|_| Fault::NotAType(culprit(written)));
                Ok(self.interpreter.symbols.vector_type(&refusing(item, at)?))
            }
            _ => refuse(Fault::NotAType(culprit(written)), at),
        }
    }

    fn field(
        &mut self,
        field: &Value,
        at: Position,
        names: &mut HashSet<Symbol>,
        seen: bool,
    ) -> Analysis<(Field, Key)> {
        let at = self.place(field, at);
        let parts = if let Value::Cons(_) = field { written(field).unwrap_or_default() } else { vec![field] };
        let (name, held, default) = match *parts.as_slice() {
            [name] => (name, None, None),
            [name, held] if !is_default(held) => (name, Some(held), None),
            [name, default, form] if is_default(default) => (name, None, Some(form)),
            [name, held, default, form] if is_default(default) => (name, Some(held), Some(form)),
            _ => return malformed("record", at),
        };
        let (name, keyword) = self.field_name(name, at, names)?;
        let (held, zero, parts) = match held {
            Some(held) => self.held(held, at, names)?,
            None => (Held::Value(None), None, Box::default()),
        };
        let defaulted = default.is_some() || zero.is_some();
        let default = match (default, zero) {
            (Some(default), _) => self.form(default, at, Place::Inner)?,
            (None, Some(zero)) => zero,
            (None, None) => Box::new(Node { at, kind: Kind::Missing(keyword.clone()) }),
        };
        let local = self.local(name);
        let parts = match &held {
            Held::Many(item, _, names) if !names.is_empty() => {
                let locals = if seen { self.part_locals(&local, &parts, at) } else { Box::default() };
                Some(Parts { item: item.clone(), names: names.clone(), defaulted, locals })
            }
            Held::Value(_) | Held::One(_) | Held::Many(..) => None,
        };
        let key = Key { keyword: keyword.clone(), local, default, parts };
        Ok((Field { name: keyword, held }, key))
    }

    fn held(
        &mut self,
        held: &Value,
        at: Position,
        names: &mut HashSet<Symbol>,
    ) -> Analysis<(Held, Zero, Box<[Symbol]>)> {
        let Value::Cons(cell) = held else {
            let at = if let Value::Vector(..) = held { self.place(held, at) } else { at };
            let (held, zero) = self.held_one(held, at)?;
            return Ok((held, zero, Box::default()));
        };
        let at = self.place(held, at);
        if !matches!(&cell.first, Value::Symbol(head) if head.is_core_named(VECTOR_TYPE)) {
            return refuse(Fault::NotAType(culprit(held)), at);
        }
        let mut parts = items(&cell.rest);
        let Some(item) = parts.next() else { return malformed("record", at) };
        let item = self.field_type(item, at)?;
        let parts: Vec<&Value> = parts.collect();
        if item == Item::Any && !parts.is_empty() {
            return refuse(Fault::NotOfNumbers(culprit(held)), at);
        }
        let (count, (names, keywords)): (_, (Vec<_>, Vec<_>)) = match parts.as_slice() {
            [] => {
                let kind = self.interpreter.symbols.vector_type(&item);
                let zero = Value::vector(Vector::new(item));
                return Ok((Held::Value(Some(kind)), Some(constant(zero, at)), Box::default()));
            }
            [size @ (Value::Integer(_) | Value::Big(_))] => (refusing(size_of(size), at)?, Default::default()),
            parts => {
                let named: Vec<_> =
                    parts.iter().map(|name| self.field_name(name, at, names)).collect::<Analysis<_>>()?;
                (named.len(), named.into_iter().unzip())
            }
        };
        let zero = self.zero(&item, Some(count), at)?;
        Ok((Held::Many(item, count, keywords.into()), zero, names.into()))
    }

    fn field_name(
        &mut self,
        value: &Value,
        at: Position,
        keywords: &mut HashSet<Symbol>,
    ) -> Analysis<(Symbol, Symbol)> {
        let name = name(value, at)?;
        if name.name() == IGNORED || name.name().starts_with('&') || !is_symbol(name.name()) {
            return fail(Fault::NotAName(culprit(&name)), at);
        }
        let keyword = self.interpreter.symbols.keyword(name.name());
        if !keywords.insert(keyword.clone()) {
            return fail(Fault::NamedTwice(culprit(&name)), at);
        }
        Ok((name, keyword))
    }

    fn held_one(&mut self, held: &Value, at: Position) -> Analysis<(Held, Zero)> {
        match held {
            Value::Keyword(big) if big.name() == "bigint" => fail(Fault::BigField(culprit(held)), at),
            Value::Keyword(core) if Element::of(held).is_err() && self.interpreter.symbols.is_core_type(core) => {
                let zero = core_zero(core.name()).map(|zero| constant(zero, at));
                Ok((Held::Value(Some(core.clone())), zero))
            }
            Value::Symbol(name) if !held.is_dots() => {
                let named = self.type_name(name, at)?;
                match self.interpreter.symbols.type_named(&named).cloned() {
                    Some(made_as) if made_as.is_of_numbers() => {
                        let item = Item::Record(made_as);
                        let zero = self.zero(&item, None, at)?;
                        Ok((Held::One(item), zero))
                    }
                    Some(made_as) => Ok((Held::Value(Some(named)), self.zero(&Item::Record(made_as), None, at)?)),
                    None => Ok((Held::Value(Some(named)), None)),
                }
            }
            _ => {
                let item = self.field_type(held, at)?;
                if item == Item::Any {
                    return refuse(Fault::NotAType(culprit(held)), at);
                }
                let zero = self.zero(&item, None, at)?;
                Ok((Held::One(item), zero))
            }
        }
    }

    fn zero(&mut self, item: &Item, count: Option<usize>, at: Position) -> Analysis<Zero> {
        let one = match item {
            Item::Number(_) => item.read(&[0; 8]),
            Item::Any => unreachable!("a field packs no vector of any values"),
            Item::Record(made_as) => match self.interpreter.symbols.constructor(&made_as.name).map(Counted::zero) {
                None | Some(Fallback::Required) => return Ok(None),
                Some(Fallback::Made(record)) => record,
                Some(Fallback::Computed) => return self.made_zero(made_as, count, at).map(Some),
            },
        };
        let Some(count) = count else { return Ok(Some(constant(one, at))) };
        if count.saturating_mul(item.bytes()) > BYTES_LIMIT {
            return Ok(None);
        }
        let bytes = match &one {
            Value::Record(record) => record.packed().repeat(count),
            _ => vec![0; count * item.bytes()],
        };
        Ok(Some(constant(gathered(item, &bytes, count), at)))
    }

    fn made_zero(&mut self, made_as: &Counted<Type>, count: Option<usize>, at: Position) -> Analysis<Box<Node>> {
        let made = Value::list(&[Value::Symbol(made_as.name.clone())]);
        let form = match count {
            None => made,
            Some(count) => {
                let [quote, collect, take, produce, vector] =
                    ["quote", "collect", "take", "produce", "vector"].map(|name| self.interpreter.symbols.core(name));
                let quoted = Value::list(&[Value::Symbol(quote), Value::Symbol(made_as.name.clone())]);
                let count = Value::Integer(i64::try_from(count).unwrap_or(i64::MAX));
                let made = Value::list(&[Value::Symbol(take), Value::list(&[Value::Symbol(produce), made]), count]);
                let into = Value::list(&[Value::Symbol(vector), quoted]);
                let as_keyword = Value::Keyword(self.interpreter.symbols.keyword("as"));
                Value::list(&[Value::Symbol(collect), made, as_keyword, into])
            }
        };
        self.form(&form, at, Place::Inner)
    }

    fn field_type(&mut self, held: &Value, at: Position) -> Analysis<Item> {
        let named = match held {
            Value::Symbol(name) if !held.is_dots() => Value::Symbol(self.type_name(name, at)?),
            _ => held.clone(),
        };
        let found = Item::of(&named, &self.interpreter.symbols).map_err(|kind| match kind {
            Fault::NotAVectorType(_) => Fault::NotAType(culprit(held)),
            Fault::NotOfNumbers(_) => Fault::NotOfNumbers(culprit(held)),
            kind => kind,
        });
        refusing(found, at)
    }

    fn part_locals(&mut self, whole: &Rc<Local>, names: &[Symbol], at: Position) -> Box<[(Rc<Local>, Node)]> {
        let nth = self.interpreter.symbols.core("nth");
        let mut locals = Vec::with_capacity(names.len());
        for (index, name) in names.iter().enumerate() {
            let index = Kind::Constant(Value::Integer(index.try_into().unwrap_or(i64::MAX)));
            let read = [Kind::Local(Rc::clone(whole), Cell::new(false)), index].map(|kind| Node { at, kind });
            let callee = Box::new(Callee::Builtin(Builtin::Nth, nth.clone()));
            locals.push((self.local(name.clone()), Node { at, kind: Kind::Call(callee, read.into()) }));
        }
        locals.into()
    }

    fn template(&mut self, template: &Value, at: Position, level: usize, element: bool) -> Analysis<Template> {
        let at = self.place(template, at);
        let (cell, splice) = match template {
            Value::Cons(cell) if marker(cell).is_some() => return fail(Fault::QuotedMarker(culprit(template)), at),
            Value::Cons(cell) => return self.template_list(cell, at, level),
            Value::Table(stamp, table) => return self.template_table(template, &table.at(*stamp), at, level),
            Value::Vector(stamp, vector) if vector.at(*stamp).is_any() => {
                return self.template_vector(template, &vector.at(*stamp), at, level);
            }
            Value::Set(stamp, set) => return self.template_set(template, &set.at(*stamp), at, level),
            Value::Comma(cell) => (cell, false),
            Value::CommaAt(cell) => (cell, true),
            _ => return Ok(Template::Constant(template.clone())),
        };
        if level > 1 {
            self.descend(at)?;
            let inner = Box::new(self.template(&cell.first, at, level - 1, element)?);
            self.depth -= 1;
            return Ok(Template::Marker(inner, splice));
        }
        if splice && !element {
            return malformed("backquote", at);
        }
        let node = self.form(&cell.first, at, Place::Inner)?;
        Ok(if splice { Template::Splice(node) } else { Template::Unquote(node) })
    }

    fn template_list(&mut self, cell: &Counted<Cons>, at: Position, level: usize) -> Analysis<Template> {
        self.descend(at)?;
        let nested = short_form(cell).is_some_and(|(prefix, _)| prefix == "`");
        let mut parts = vec![self.template(&cell.first, at, level, true)?];
        for part in items(&cell.rest) {
            parts.push(self.template(part, at, level + usize::from(nested), !nested)?);
        }
        self.depth -= 1;
        Ok(Template::List(parts.into(), cell.is_shorthand()))
    }

    fn template_vector(&mut self, template: &Value, vector: &Vector, at: Position, level: usize) -> Analysis<Template> {
        self.descend(at)?;
        let mut parts = Vec::with_capacity(vector.length());
        for part in vector.slots().into_iter().flatten() {
            parts.push(self.template(part, at, level, true)?);
        }
        self.depth -= 1;
        if parts.iter().all(|part| matches!(part, Template::Constant(_))) {
            return Ok(Template::Constant(template.clone()));
        }
        Ok(Template::Vector(parts.into()))
    }

    fn template_set(&mut self, template: &Value, set: &Table, at: Position, level: usize) -> Analysis<Template> {
        self.descend(at)?;
        let mut parts = Vec::with_capacity(set.length());
        for member in set.keys() {
            parts.push(self.template(member, at, level, true)?);
        }
        self.depth -= 1;
        if parts.iter().all(|part| matches!(part, Template::Constant(_))) {
            return Ok(Template::Constant(template.clone()));
        }
        Ok(Template::Set(parts.into()))
    }

    fn template_table(&mut self, template: &Value, table: &Table, at: Position, level: usize) -> Analysis<Template> {
        self.descend(at)?;
        let mut values = Vec::with_capacity(table.length());
        for value in table.values() {
            values.push(self.template(value, at, level, false)?);
        }
        self.depth -= 1;
        if values.iter().all(|value| matches!(value, Template::Constant(_))) {
            return Ok(Template::Constant(template.clone()));
        }
        Ok(Template::Table(table.keys().cloned().collect(), values.into()))
    }

    fn lambda(
        &mut self,
        name: Option<(Symbol, Symbol)>,
        group: Option<Rc<Group>>,
        parameters: &Value,
        body: &[&Value],
        at: Position,
        definer: Option<&'static str>,
    ) -> Analysis<Rc<Lambda>> {
        self.made += 1;
        let (id, outer) = (self.made, mem::replace(&mut self.function, self.made));
        let (locals, blocks, reached) =
            (self.locals.len(), self.blocks.len(), mem::replace(&mut self.reached, usize::MAX));
        let listed = parameters.clone();
        let written = self.written(parameters);
        let writing = mem::replace(&mut self.writing, written);
        if definer.is_some() {
            let parameters = HashSet::default();
            self.declared.push(Declared { at, parameters, locals: Vec::new(), result: None, inline: None });
        }
        let mut names = HashSet::default();
        let parameters = self.parameters(parameters, at, &mut names, Shape::Parameters);
        self.writing = writing;
        let parameters = parameters?;
        if let Some(declared) = self.declared.last_mut().filter(|_| definer.is_some()) {
            declared.parameters = names;
        }
        let (name, written) = name.unzip();
        let block = written.map(|written| self.open_block(written));
        let body = self.declaring(body, at, Place::Inner, definer)?;
        let reads = self.reached < id;
        self.reached = self.reached.min(reached);
        self.function = outer;
        self.forget(locals);
        self.blocks.truncate(blocks);
        let declared = definer.and_then(|_| self.declared.pop());
        let result = match declared {
            Some(declared) => self.settle(declared, name.as_ref().filter(|_| group.is_none()), reads)?,
            None => None,
        };
        let constructor = None;
        Ok(Rc::new(Lambda { name, id, at, group, constructor, written: listed, parameters, block, body, result }))
    }

    fn settle(&mut self, declared: Declared, global: Option<&Symbol>, reads: bool) -> Analysis<Option<Symbol>> {
        let Declared { at, locals, result, inline, .. } = declared;
        if let Some((name, ..)) = locals.iter().find(|(.., bound)| !bound) {
            return fail(Fault::NotALocal(culprit(name)), at);
        }
        if let (Some(inline), Some(global)) = (inline, global) {
            if reads {
                self.interpreter.warn_at(inline, &Lint::InlineReads(culprit(global)));
            }
            for at in self.interpreter.unit.called.remove(global).unwrap_or_default() {
                self.interpreter.warn_at(at, &Lint::CalledEarly(culprit(global)));
            }
        }
        Ok(result)
    }

    fn parameters(
        &mut self,
        parameters: &Value,
        at: Position,
        names: &mut HashSet<Symbol>,
        shape: Shape,
    ) -> Analysis<Parameters> {
        let list = self.place(parameters, at);
        let untyped = |parts: &Vec<&Value>| shape == Shape::Parameters || !parts.iter().any(|part| part.is_colon());
        let Some(parameters) = written(parameters).filter(untyped) else { return malformed(shape.label(), list) };
        let (mut required, mut rest, mut keys) = (Vec::new(), None, Vec::new());
        let mut left = parameters.into_iter().peekable();
        while let Some(parameter) = left.next_if(|next| !opens_keys(next)) {
            let is_rest = left.next_if(|next| next.is_dots()).is_some();
            match (is_rest, rest.is_some()) {
                (false, false) if is_typed(parameter) => {
                    let (group, typed) = self.typed(parameter, list, shape)?;
                    for name in group {
                        let name = parameter_name(name, list, names)?;
                        required.push(Target::Name(self.bound(name, list, Some((typed.clone(), Typing::Parameter)))));
                    }
                }
                (false, false) => required.push(self.target(parameter, list, names)?),
                (true, false) => rest = Some(self.rest(parameter, list, names, shape)?),
                (_, true) => return malformed(shape.label(), list),
            }
        }
        if rest.is_some() && left.peek().is_some() {
            return fail(Fault::RestAndKeywords(shape.label()), list);
        }
        while let Some(parameter) = left.next() {
            let (keyword, typed) = if is_typed(parameter) {
                let (group, typed) = self.typed(parameter, list, shape)?;
                let [keyword] = group[..] else { return malformed(shape.label(), list) };
                (keyword, Some(typed))
            } else {
                (parameter, None)
            };
            let (Value::Keyword(keyword), Some(default)) = (keyword, left.next()) else {
                return malformed(shape.label(), list);
            };
            keys.push(self.key(keyword, default, list, names, typed)?);
        }
        Ok(Parameters { required: required.into(), rest, keys: keys.into() })
    }

    fn typed<'v>(&mut self, group: &'v Value, at: Position, shape: Shape) -> Analysis<(Vec<&'v Value>, Symbol)> {
        let mut names: Vec<&Value> = items(group).collect();
        match names.split_off(names.len().saturating_sub(2)).as_slice() {
            [colon, written] if shape == Shape::Parameters && colon.is_colon() && !names.is_empty() => {
                Ok((names, self.declared_type(written, at)?))
            }
            _ => malformed(shape.label(), at),
        }
    }

    fn target(&mut self, parameter: &Value, at: Position, names: &mut HashSet<Symbol>) -> Analysis<Target> {
        if let Value::Table(stamp, table) = parameter {
            return self.table_pattern(&table.at(*stamp), at, names);
        }
        if let Value::Cons(cell) = parameter {
            if marker(cell).is_some() {
                return fail(Fault::QuotedMarker(culprit(parameter)), at);
            }
            self.descend(at)?;
            let parameters = Box::new(self.parameters(parameter, at, names, Shape::Pattern)?);
            self.depth -= 1;
            return Ok(Target::List(parameters));
        }
        if let Value::Vector(stamp, vector) = parameter {
            return self.vector_pattern(&vector.at(*stamp), self.place(parameter, at), names);
        }
        let name = parameter_name(parameter, at, names)?;
        Ok(Target::Name(self.bound(name, at, None)))
    }

    fn table_pattern(&mut self, table: &Table, at: Position, names: &mut HashSet<Symbol>) -> Analysis<Target> {
        if table.length() == 0 {
            return malformed(Shape::Pattern.label(), at);
        }
        self.descend(at)?;
        let (mut keys, mut targets) = (Vec::with_capacity(table.length()), Vec::with_capacity(table.length()));
        for (key, value) in table.entries() {
            keys.push(key.clone());
            targets.push(self.target(value, at, names)?);
        }
        self.depth -= 1;
        Ok(Target::Table(Box::new(Keyed { keys: keys.into(), targets: targets.into() })))
    }

    fn vector_pattern(&mut self, vector: &Vector, at: Position, names: &mut HashSet<Symbol>) -> Analysis<Target> {
        let Some(slots) = vector.slots() else { return malformed(Shape::Pattern.label(), at) };
        let parts = Value::listed(slots.cloned().collect::<Vec<_>>());
        if items(&parts).any(|part| matches!(part, Value::Keyword(_))) {
            return malformed(Shape::Pattern.label(), at);
        }
        self.descend(at)?;
        let parameters = self.parameters(&parts, at, names, Shape::Pattern)?;
        self.depth -= 1;
        if parameters.required.is_empty() && parameters.rest.is_none() {
            return malformed(Shape::Pattern.label(), at);
        }
        Ok(Target::Vector(Box::new(parameters)))
    }

    fn rest(
        &mut self,
        parameter: &Value,
        at: Position,
        names: &mut HashSet<Symbol>,
        shape: Shape,
    ) -> Analysis<Rc<Local>> {
        let Value::Symbol(_) = parameter else { return malformed(shape.label(), at) };
        let name = parameter_name(parameter, at, names)?;
        Ok(self.bound(name, at, None))
    }

    fn key(
        &mut self,
        keyword: &Symbol,
        default: &Value,
        at: Position,
        names: &mut HashSet<Symbol>,
        typed: Option<Symbol>,
    ) -> Analysis<Key> {
        if !is_symbol(keyword.name()) {
            return fail(Fault::NotAName(culprit(Value::Keyword(keyword.clone()))), at);
        }
        let read = self.interpreter.reads(self.home, keyword.name());
        let name = parameter_name(&Value::Symbol(read), at, names)?;
        let default = self.form(default, at, Place::Inner)?;
        let local = self.watched_local(name, None, typed.map(|kind| (kind, Typing::Parameter)));
        Ok(Key { local, keyword: keyword.clone(), default, parts: None })
    }
}

fn arity(parameters: &Value) -> Option<(usize, bool)> {
    let parameters = written(parameters)?;
    let mut left = parameters.into_iter().peekable();
    let (mut required, mut more) = (0, false);
    while let Some(parameter) = left.next_if(|next| !opens_keys(next)) {
        if parameter.is_dots() || left.next_if(|next| next.is_dots()).is_some() {
            more = true;
        } else if is_typed(parameter) {
            required += items(parameter).count().saturating_sub(2);
        } else {
            required += 1;
        }
    }
    Some((required, more || left.peek().is_some()))
}

fn is_typed(parameter: &Value) -> bool {
    items(parameter).any(Value::is_colon)
}

fn opens_keys(parameter: &Value) -> bool {
    match parameter {
        Value::Keyword(_) => true,
        Value::Cons(cell) => matches!(cell.first, Value::Keyword(_)) && is_typed(parameter),
        _ => false,
    }
}

fn fail<T>(kind: Fault, at: Position) -> Analysis<T> {
    Err(Box::new(kind.at(at)))
}

fn placed<T>(result: Result<T, Fault>, at: Position) -> Analysis<T> {
    result.map_err(|kind| Box::new(kind.at(at)))
}

fn refuse<T>(fault: Fault, at: Position) -> Analysis<T> {
    refusing(Err(fault), at)
}

fn refusing<T>(result: Result<T, Fault>, at: Position) -> Analysis<T> {
    result.map_err(|fault| Box::new(fault.at(at).with_kind(ErrorKind::Definition)))
}

fn malformed<T>(form: &'static str, at: Position) -> Analysis<T> {
    fail(Fault::Malformed(culprit(form)), at)
}

fn head(cell: &Cons, at: Position) -> Analysis<&Symbol> {
    let Value::Symbol(operator) = &cell.first else { return fail(Fault::NotAName(culprit(&cell.first)), at) };
    if cell.first.is_dots() {
        return fail(Fault::Misplaced(DOTS), at);
    }
    Ok(operator)
}

fn misplaced(cell: &Cons, form: &'static str, at: Position, place: Place) -> Analysis<()> {
    let misplaced = match form {
        "fn" => place == Place::Inner && !unnamed(first(&cell.rest)) && !single(&cell.rest),
        "method" | "test" => place == Place::Inner,
        "const" | "macro" | "record" | "type-group" => place != Place::TopLevel,
        "require" | "shadow" | "export" | "declare" => true,
        _ => false,
    };
    if misplaced { fail(Fault::Misplaced(form), at) } else { Ok(()) }
}

fn table_kind(keys: Vec<Value>, values: Vec<Node>) -> Kind {
    let mut table = Table::sized(keys.len());
    for (key, value) in keys.iter().zip(&values) {
        match &value.kind {
            Kind::Constant(value) if table.insert(key.clone(), value.clone()).is_ok() => {}
            _ => return Kind::Table(keys.into(), values.into()),
        }
    }
    Kind::Constant(Value::table(table))
}

fn first(list: &Value) -> Option<&Value> {
    match list {
        Value::Cons(cell) => Some(&cell.first),
        _ => None,
    }
}

fn single(list: &Value) -> bool {
    matches!(list, Value::Cons(cell) if matches!(cell.rest, Value::Empty))
}

fn unnamed(first: Option<&Value>) -> bool {
    matches!(first, Some(Value::Cons(_) | Value::Empty))
}

fn quote(parts: &[&Value], at: Position) -> Analysis<Kind> {
    let &[datum] = parts else { return malformed("quote", at) };
    let mut pending = vec![(datum.clone(), at)];
    let mut walked = HashSet::default();
    while let Some((value, at)) = pending.pop() {
        if held(&value).is_some_and(|held| !walked.insert(held)) {
            continue;
        }
        match &value {
            Value::Cons(cell) if marker(cell).is_some() => {
                return fail(Fault::QuotedMarker(culprit(&value)), cell.position().unwrap_or(at));
            }
            Value::Cons(cell) | Value::Comma(cell) | Value::CommaAt(cell) => {
                pending.extend([(cell.rest.clone(), at), (cell.first.clone(), at)]);
            }
            Value::Table(stamp, table) => pending.extend(table.at(*stamp).values().map(|value| (value.clone(), at))),
            Value::Set(stamp, set) => pending.extend(set.at(*stamp).keys().map(|member| (member.clone(), at))),
            Value::Vector(stamp, vector) => {
                pending.extend(vector.at(*stamp).slots().into_iter().flatten().map(|value| (value.clone(), at)));
            }
            _ => {}
        }
    }
    Ok(Kind::Constant(datum.clone()))
}

fn held(value: &Value) -> Option<(*const (), u32)> {
    match value {
        Value::Cons(cell) | Value::Comma(cell) | Value::CommaAt(cell) => Some((Counted::as_ptr(cell).cast(), 0)),
        Value::Table(stamp, table) | Value::Set(stamp, table) => Some((Counted::as_ptr(table).cast(), *stamp)),
        Value::Vector(stamp, vector) => Some((Counted::as_ptr(vector).cast(), *stamp)),
        _ => None,
    }
}

fn written(list: &Value) -> Option<Vec<&Value>> {
    elements(list)
}

pub(crate) fn elements(list: &Value) -> Option<Vec<&Value>> {
    list.is_list().then(|| items(list).collect())
}

pub(crate) fn items(list: &Value) -> impl Iterator<Item = &Value> {
    let mut rest = list;
    iter::from_fn(move || {
        let Value::Cons(cell) = rest else { return None };
        rest = &cell.rest;
        Some(&cell.first)
    })
}

fn reach<'a>(roots: impl IntoIterator<Item = &'a Value>, reached: &mut HashSet<*const ()>) {
    let mut pending: Vec<Value> = roots.into_iter().cloned().collect();
    while let Some(value) = pending.pop() {
        if let Some((place, _)) = held(&value)
            && reached.insert(place)
        {
            pending.extend(parts_of(&value));
        }
    }
}

fn parts_of(value: &Value) -> Vec<Value> {
    match value {
        Value::Cons(cell) | Value::Comma(cell) | Value::CommaAt(cell) => vec![cell.first.clone(), cell.rest.clone()],
        Value::Table(stamp, table) => table.at(*stamp).values().cloned().collect(),
        Value::Set(stamp, set) => set.at(*stamp).keys().cloned().collect(),
        Value::Vector(stamp, vector) => vector.at(*stamp).slots().into_iter().flatten().cloned().collect(),
        _ => Vec::new(),
    }
}

fn name(value: &Value, at: Position) -> Analysis<Symbol> {
    match value {
        Value::Symbol(name) if !value.is_dots() && !value.is_colon() => Ok(name.clone()),
        _ => fail(Fault::NotAName(culprit(value)), at),
    }
}

fn case_values(values: &Value) -> Option<Box<[Value]>> {
    let values = match values {
        Value::Cons(cell) if short_form(cell).is_some() => return None,
        Value::Cons(_) => written(values)?,
        _ => vec![values],
    };
    let atoms = values.iter().all(|value| value.is_key());
    atoms.then(|| values.into_iter().cloned().collect())
}

fn parameter_name(value: &Value, at: Position, names: &mut HashSet<Symbol>) -> Analysis<Symbol> {
    let name = name(value, at)?;
    if name.name().starts_with('&') {
        return fail(Fault::NotAName(culprit(&name)), at);
    }
    if !names.insert(name.clone()) && name.name() != IGNORED {
        return fail(Fault::NamedTwice(culprit(&name)), at);
    }
    Ok(name)
}

fn record_names(defined: &Value, at: Position) -> Analysis<(&Value, &Value)> {
    if !defined.is_list() {
        return Ok((defined, defined));
    }
    match written(defined).unwrap_or_default().as_slice() {
        [name] => Ok((name, name)),
        [name, Value::Keyword(option), maker] if option.name() == "maker" => Ok((name, maker)),
        _ => malformed("record", at),
    }
}

fn is_default(value: &Value) -> bool {
    matches!(value, Value::Keyword(keyword) if keyword.name() == "default")
}

fn constructed(mut node: Box<Node>, constructor: &Counted<Constructor>) -> Box<Node> {
    let Kind::Call(callee, arguments) = &mut node.kind else { return node };
    let Callee::Global(name) = &**callee else { return node };
    let (pairs, []) = arguments.as_chunks() else { return node };
    let keyword = |[key, _]: &[Node; 2]| match &key.kind {
        Kind::Constant(Value::Keyword(keyword)) => Some(keyword.clone()),
        _ => None,
    };
    let Some(keywords) = pairs.iter().map(keyword).collect::<Option<Box<[Symbol]>>>() else { return node };
    let Some(plan) = constructor.plan(&keywords) else { return node };
    let name = name.clone();
    let values = mem::take(arguments).into_iter().skip(1).step_by(2).collect();
    node.kind = Kind::Make(Box::new(Make { name, plan, keywords, values }));
    node
}

fn got(mut node: Box<Node>) -> Box<Node> {
    let at = node.at;
    let Kind::Call(_, arguments) = &mut node.kind else { return node };
    let Some((inner, keys)) = arguments.split_first_mut() else { return node };
    let nested = match &inner.kind {
        Kind::Path(_) => true,
        Kind::Call(callee, held) => matches!(**callee, Callee::Builtin(Builtin::Get, _)) && held.len() == 2,
        _ => false,
    };
    let Some(rest) = keys[usize::from(!nested)..].iter().map(written_key).collect::<Option<Vec<_>>>() else {
        return node;
    };
    if rest.is_empty() {
        return node;
    }
    let mut path = match mem::replace(&mut inner.kind, Kind::Constant(Value::Empty)) {
        Kind::Path(path) => path,
        Kind::Call(_, held) if nested => {
            let mut held = held.into_iter();
            let (base, key) = held.next().zip(held.next()).expect("a get takes two");
            Box::new(Path { base, key, at: inner.at, rest: Vec::new() })
        }
        kind => {
            let key = Node { at: keys[0].at, kind: mem::replace(&mut keys[0].kind, Kind::Constant(Value::Empty)) };
            Box::new(Path { base: Node { at: inner.at, kind }, key, at, rest: Vec::new() })
        }
    };
    path.rest.extend(rest.into_iter().map(|key| (key, at)));
    node.kind = Kind::Path(path);
    node
}

fn written_key(node: &Node) -> Option<Value> {
    match &node.kind {
        Kind::Constant(key @ (Value::Symbol(_) | Value::Integer(_))) => Some(key.clone()),
        _ => None,
    }
}

fn shape(written: &Symbol, parameters: Value) -> Option<Value> {
    parameters.is_list().then(|| Value::cons(Value::Symbol(written.clone()), parameters, None))
}

fn is_called(cell: &Cons, operator: &str) -> bool {
    matches!(&cell.first, Value::Symbol(name) if name.is_core_named(operator))
}

fn checked(expansion: &Value, trusted: &HashSet<*const ()>) -> Result<(), Fault> {
    let mut seen = HashSet::default();
    let mut pending = vec![expansion.clone()];
    while let Some(value) = pending.pop() {
        match &value {
            Value::Function(_) => return Err(Fault::FunctionInCode),
            Value::Record(_) => return Err(Fault::RecordInCode(culprit(&value))),
            Value::Vector(stamp, vector) if vector.at(*stamp).is_records() => {
                return Err(Fault::RecordInCode(culprit(&value)));
            }
            Value::Vector(stamp, vector) if !vector.at(*stamp).is_any() => continue,
            _ => {}
        }
        if let Some((place, _)) = held(&value)
            && !trusted.contains(&place)
            && seen.insert(place)
        {
            pending.extend(parts_of(&value));
        }
    }
    Ok(())
}

type Zero = Option<Box<Node>>;

fn constant(value: Value, at: Position) -> Box<Node> {
    Box::new(Node { at, kind: Kind::Constant(value) })
}

fn core_zero(core: &str) -> Option<Value> {
    Some(match core {
        "int" => Value::Integer(0),
        "float" => Value::Float(Float::new(0.0)),
        "string" => Value::string(String::new()),

        "list" => Value::Empty,
        "table" => Value::table(Table::sized(0)),
        "set" => Value::set(Table::sized(0)),
        "boolean" => Value::False,
        _ => return None,
    })
}

fn size_of(size: &Value) -> Result<usize, Fault> {
    match size {
        Value::Integer(size) if *size < 1 => Err(Fault::BelowOne(culprit(size))),
        Value::Integer(size) => Ok(usize::try_from(*size).unwrap_or(usize::MAX)),
        _ if is_negative(size) => Err(Fault::BelowOne(culprit(size))),
        _ => Ok(usize::MAX),
    }
}
