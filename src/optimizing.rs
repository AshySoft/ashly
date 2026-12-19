use std::iter;
use std::mem::{self, offset_of};
use std::rc::Rc;

use crate::Interpreter;
use crate::analyzer::{Binding, Block, Callee, Group, Key, Kind, Lambda, Local, Node, Parameters, Target, Template};
use crate::builtins::{Builtin, CORE, INNER, STANDARD, truth, written_type};
use crate::code::Typing;
use crate::error::{Error, Position, home};
use crate::formats::FORMATS;
use crate::hash::HashMap;
use crate::layout::{COUNT, Counted};
use crate::methods::Wanted;
use crate::modules::COMPILER;
use crate::printer::grouped;
use crate::stamps::GENERATION;
use crate::table::Table;
use crate::value::{CORE_HOME, Function, Symbol, Value};

const DEPTH: usize = 10_000;
const READ: &str = "read-analysis";
const SSA: &str = "ssa-form";
const MACHINE: &str = "machine-code";

pub(crate) const KINDS: [&str; 22] = [
    "empty", "gone", "false", "true", "integer", "float", "float32", "big", "symbol", "keyword", "cons", "table",
    "set", "vector", "record", "string", "short", "function", "handle", "process", "comma", "comma-at",
];
pub(crate) const PLAIN: [&str; 8] = ["empty", "gone", "false", "true", "integer", "float", "float32", "short"];
pub(crate) const STAMPED: [&str; 4] = ["table", "set", "vector", "string"];
const RECORDS: [&str; 3] = ["try", "block", "defer"];

pub(crate) const OPERATIONS: [(&str, Option<usize>); 51] = [
    ("retain", Some(1)),
    ("release", Some(1)),
    ("wrong-count", None),
    ("wrong-builtin-count", None),
    ("rest-arguments", None),
    ("argument-keywords", None),
    ("element", Some(2)),
    ("elements", Some(2)),
    ("element-keywords", Some(2)),
    ("match", Some(2)),
    ("match-table", Some(2)),
    ("entry", Some(2)),
    ("check-keywords", Some(2)),
    ("passed?", Some(2)),
    ("passed", Some(2)),
    ("whole", Some(2)),
    ("fill", Some(3)),
    ("check", Some(2)),
    ("check-result", Some(2)),
    ("captured", Some(2)),
    ("own-group", Some(1)),
    ("make-cell", Some(1)),
    ("get-cell", Some(1)),
    ("set-cell", Some(2)),
    ("closure", None),
    ("group", None),
    ("member", Some(2)),
    ("callable", Some(1)),
    ("undefined-call", Some(1)),
    ("spread", None),
    ("spread-builtin", None),
    ("append-all", None),
    ("make", None),
    ("build", None),
    ("markers", Some(2)),
    ("record", None),
    ("missing", Some(1)),
    ("path", Some(3)),
    ("define-fn", Some(2)),
    ("define-macro", Some(2)),
    ("define-method", Some(2)),
    ("define-const", Some(2)),
    ("reach", Some(1)),
    ("stick", Some(1)),
    ("unstick", Some(1)),
    ("tag", Some(1)),
    ("throw", Some(2)),
    ("case", Some(2)),
    ("walk", Some(1)),
    ("next", Some(1)),
    ("item", Some(1)),
];

#[repr(C)]
struct Record {
    previous: usize,
    kind: usize,
    frame: usize,
    stack: usize,
    landing: usize,
    value: Value,
}

macro_rules! tagged {
    ($($tagged:ident { $($variant:ident: $tag:literal),* $(,)? })*) => {
        $(impl $tagged {
            #[cfg(test)]
            pub(crate) const TAGS: &'static [&'static str] = &[$($tag),*];

            fn tag(&self) -> &'static str {
                match self {
                    $(Self::$variant { .. } => $tag,)*
                }
            }
        })*
    };
}

tagged! {
    Kind {
        Constant: "constant",
        Local: "local",
        Lambda: "lambda",
        Member: "member",
        If: "if",
        Case: "case",
        Begin: "begin",
        Set: "set",
        Let: "let",
        For: "for",
        While: "while",
        Flet: "flet",
        Block: "block",
        Return: "return",
        Try: "try",
        Defer: "defer",
        Region: "region",
        Fn: "fn",
        Macro: "macro",
        Method: "method",
        Const: "const",
        Call: "call",
        Spread: "spread",
        Template: "template",
        Table: "table",
        Record: "record",
        Missing: "missing",
        Path: "path",
        Make: "make",
        Sticker: "sticker",
    }
    Target {
        Name: "name",
        List: "list",
        Vector: "vector",
        Table: "table",
    }
    Callee {
        Global: "global",
        Local: "local",
        Builtin: "builtin",
    }
    Template {
        Constant: "constant",
        Unquote: "unquote",
        Splice: "splice",
        List: "list",
        Vector: "vector",
        Set: "set",
        Table: "table",
        Marker: "marker",
    }
}

struct Numbered<T> {
    numbers: HashMap<*const T, usize>,
    held: Vec<Rc<T>>,
}

struct Handing<'s> {
    interpreter: &'s mut Interpreter,
    locals: Numbered<Local>,
    blocks: Numbered<Block>,
    groups: Numbered<Group>,
    builtins: Vec<(Symbol, Builtin)>,
    globals: Vec<Symbol>,
}

#[cfg_attr(not(test), expect(dead_code, reason = "a script's code reaches the compiler once it makes machine code"))]
impl Interpreter {
    pub(crate) fn read_analysis(&mut self, node: &Node) -> Result<Value, Error> {
        self.compiled(READ, node)
    }

    pub(crate) fn ssa_form(&mut self, node: &Node) -> Result<Value, Error> {
        self.compiled(SSA, node)
    }

    pub(crate) fn machine_code(&mut self, node: &Node) -> Result<Value, Error> {
        self.compiled(MACHINE, node)
    }

    #[cfg(test)]
    pub(crate) fn machine_described(&mut self, node: &Node) -> Value {
        let mut handing = Handing::new(self);
        handing.analysis(node);
        handing.machine()
    }

    fn compiled(&mut self, entry: &str, node: &Node) -> Result<Value, Error> {
        self.unseen(DEPTH, |interpreter| {
            let source = interpreter.load_once(COMPILER, None, node.at, 0)?;
            let mut handing = Handing::new(interpreter);
            let analysis = handing.analysis(node);
            let machine = (entry == MACHINE).then(|| handing.machine());
            let entry = interpreter.symbols.intern(home(source), entry);
            let entered = interpreter.function(&entry).expect("the compiler defines its entries");
            let arguments: Vec<&Value> = iter::once(&analysis).chain(&machine).collect();
            interpreter.expand_with(&entered, &arguments, node.at)
        })
    }
}

impl<T> Numbered<T> {
    fn new() -> Self {
        Self { numbers: HashMap::default(), held: Vec::new() }
    }

    fn number(&mut self, held: &Rc<T>) -> Value {
        let next = self.held.len();
        let number = *self.numbers.entry(Rc::as_ptr(held)).or_insert(next);
        if number == next {
            self.held.push(Rc::clone(held));
        }
        grouped(number)
    }

    fn maybe(&mut self, held: Option<&Rc<T>>) -> Value {
        held.map_or(Value::False, |held| self.number(held))
    }

    fn described(&self, describe: impl Fn(&T) -> Vec<Value>) -> Value {
        Value::listed(self.held.iter().map(|held| Value::listed(describe(held))))
    }
}

impl<'s> Handing<'s> {
    fn new(interpreter: &'s mut Interpreter) -> Self {
        let (locals, blocks, groups) = (Numbered::new(), Numbered::new(), Numbered::new());
        Self { interpreter, locals, blocks, groups, builtins: Vec::new(), globals: Vec::new() }
    }

    fn analysis(&mut self, node: &Node) -> Value {
        let node = self.node(node);
        let [parameter, variable] = ["parameter", "variable"].map(|typing| self.keyword(typing));
        let symbols = &self.interpreter.symbols;
        let locals = self.locals.described(|local| {
            let (kind, typing) = match &local.typed {
                Some((kind, Typing::Parameter)) => (written_type(kind, symbols), parameter.clone()),
                Some((kind, Typing::Variable)) => (written_type(kind, symbols), variable.clone()),
                None => (Value::False, Value::False),
            };
            let captured = truth(local.captured.get());
            vec![Value::Symbol(local.name.clone()), grouped(local.owner), captured, kind, typing]
        });
        let blocks = self.blocks.described(|block| {
            vec![Value::Symbol(block.name.clone()), grouped(block.owner), truth(block.nonlocal.get())]
        });
        let groups = self.groups.described(|group| vec![grouped(group.owner)]);
        Value::list(&[node, locals, blocks, groups])
    }

    fn machine(&mut self) -> Value {
        let kinds = KINDS.iter().enumerate().map(|(kind, name)| (self.keyword(name), grouped(kind))).collect();
        let [plain, stamped] = [&PLAIN[..], &STAMPED].map(|named| self.keywords(named));
        let records = RECORDS.iter().enumerate().map(|(kind, name)| (self.keyword(name), grouped(kind))).collect();
        let entry = Counted::<Function>::BODY + offset_of!(Function, entry);
        let chain = size_of::<usize>() * (OPERATIONS.len() + CORE.len() + INNER.len() + FORMATS.len());
        let chain = chain + STANDARD.iter().map(|standard| size_of::<usize>() * standard.names.len()).sum::<usize>();
        let offsets = [
            ("count", COUNT),
            ("generation", GENERATION),
            ("entry", entry),
            ("chain", chain),
            ("previous", offset_of!(Record, previous)),
            ("kind", offset_of!(Record, kind)),
            ("frame", offset_of!(Record, frame)),
            ("stack", offset_of!(Record, stack)),
            ("landing", offset_of!(Record, landing)),
            ("value", offset_of!(Record, value)),
            ("record", size_of::<Record>()),
        ];
        let offsets = offsets.into_iter().map(|(name, offset)| (self.keyword(name), grouped(offset))).collect();
        let operations: Vec<_> =
            OPERATIONS.iter().enumerate().map(|(place, &(name, count))| (self.keyword(name), place, count)).collect();
        let builtins = self.builtins.iter().filter_map(|(name, builtin)| {
            Some((Value::Symbol(name.clone()), placed(name, *builtin)?, takes(*builtin)))
        });
        let functions = operations.into_iter().chain(builtins);
        let functions = functions
            .map(|(name, place, count)| (name, Value::list(&[grouped(place), count.map_or(Value::False, grouped)])));
        let unbound = self.globals.iter().filter(|name| self.interpreter.function(name).is_none());
        let unbound = unbound.map(|name| Value::Symbol(name.clone())).collect::<Vec<_>>();
        let machine = [
            ("kinds", keyed(kinds)),
            ("plain", plain),
            ("stamped", stamped),
            ("offsets", keyed(offsets)),
            ("records", keyed(records)),
            ("functions", keyed(functions.collect())),
            ("unbound", Value::listed(unbound)),
        ];
        keyed(machine.into_iter().map(|(name, part)| (self.keyword(name), part)).collect())
    }

    fn keyword(&mut self, name: &str) -> Value {
        Value::Keyword(self.interpreter.symbols.keyword(name))
    }

    fn keywords(&mut self, names: &[&str]) -> Value {
        Value::listed(names.iter().map(|name| self.keyword(name)).collect::<Vec<_>>())
    }

    fn tagged(&mut self, kind: &str, parts: impl IntoIterator<Item = Value>) -> Value {
        Value::listed(iter::once(self.keyword(kind)).chain(parts).collect::<Vec<_>>())
    }

    fn node(&mut self, node: &Node) -> Value {
        let at = place(node.at);
        let parts = match &node.kind {
            Kind::Constant(value) => vec![value.clone()],
            Kind::Local(local, _) => vec![self.locals.number(local)],
            Kind::Lambda(lambda) | Kind::Defer(lambda) => vec![self.lambda(lambda)],
            Kind::Member(group, member) => vec![self.groups.number(group), grouped(*member)],
            Kind::If(body, _) | Kind::Begin(body) | Kind::Region(body) => vec![self.nodes(body)],
            Kind::Case(key, clauses) => {
                let key = self.node(key);
                let clauses =
                    clauses.iter().map(|(values, body)| Value::list(&[Value::list(values), self.nodes(body)]));
                vec![key, Value::listed(clauses.collect::<Vec<_>>())]
            }
            Kind::Set(assignments) => {
                let assignments = assignments.iter().map(|(local, value)| self.assignment(local, value));
                vec![Value::listed(assignments.collect::<Vec<_>>())]
            }
            Kind::Let(bindings, body) => {
                let bindings = bindings.iter().map(|binding| self.binding(binding)).collect::<Vec<_>>();
                vec![Value::listed(bindings), self.nodes(body)]
            }
            Kind::For(binding, body) => vec![self.binding(binding), self.nodes(body)],
            Kind::While(test, body) => vec![self.node(test), self.nodes(body)],
            Kind::Flet(group, lambdas, body) => {
                let lambdas = lambdas.iter().map(|lambda| self.lambda(lambda)).collect::<Vec<_>>();
                vec![self.groups.number(group), Value::listed(lambdas), self.nodes(body)]
            }
            Kind::Block(block, body) => vec![self.blocks.number(block), self.nodes(body)],
            Kind::Return(block, value) => vec![self.blocks.number(block), self.node(value)],
            Kind::Try(form, handler) => vec![self.node(form), self.node(handler)],
            Kind::Fn(name, lambda) | Kind::Macro(name, lambda) => {
                vec![Value::Symbol(name.clone()), self.lambda(lambda)]
            }
            Kind::Method(method) => {
                let signature =
                    Counted::parts(&method.wanted).iter().map(|wanted| self.wanted(wanted)).collect::<Vec<_>>();
                let (name, source) = (Value::Symbol(method.name.clone()), Value::Integer(i64::from(method.source)));
                vec![name, Value::listed(signature), self.lambda(&method.lambda), source]
            }
            Kind::Const(name, value) => vec![Value::Symbol(name.clone()), self.node(value)],
            Kind::Call(callee, arguments) => vec![self.callee(callee), self.nodes(arguments)],
            Kind::Spread(callee, arguments) => {
                let (arguments, spreads): (Vec<_>, Vec<_>) =
                    arguments.iter().map(|(argument, spread)| (self.node(argument), truth(*spread))).unzip();
                vec![self.callee(callee), Value::listed(arguments), Value::listed(spreads)]
            }
            Kind::Template(template) => vec![self.template(template)],
            Kind::Table(keys, values) => vec![Value::list(keys), self.nodes(values)],
            Kind::Record(made_as, fields) => vec![Value::Symbol(made_as.name.clone()), self.nodes(fields)],
            Kind::Missing(keyword) => vec![Value::Keyword(keyword.clone())],
            Kind::Path(path) => {
                let rest = path.rest.iter().map(|(key, at)| Value::list(&[key.clone(), place(*at)]));
                let rest = Value::listed(rest.collect::<Vec<_>>());
                vec![self.node(&path.base), self.node(&path.key), place(path.at), rest]
            }
            Kind::Make(make) => {
                let keywords = make.keywords.iter().map(|keyword| Value::Keyword(keyword.clone())).collect::<Vec<_>>();
                vec![Value::Symbol(make.name.clone()), Value::listed(keywords), self.nodes(&make.values)]
            }
            Kind::Sticker(sticker, form) => vec![grouped(*sticker), self.node(form)],
        };
        self.tagged(node.kind.tag(), iter::once(at).chain(parts))
    }

    fn nodes(&mut self, nodes: &[Node]) -> Value {
        Value::listed(nodes.iter().map(|node| self.node(node)).collect::<Vec<_>>())
    }

    fn assignment(&mut self, local: &Rc<Local>, value: &Node) -> Value {
        Value::list(&[self.locals.number(local), self.node(value)])
    }

    fn binding(&mut self, Binding { target, value, at }: &Binding) -> Value {
        Value::list(&[place(*at), self.target(target), self.node(value)])
    }

    fn lambda(&mut self, lambda: &Lambda) -> Value {
        let name = lambda.name.clone().map_or(Value::False, Value::Symbol);
        let result =
            lambda.result.as_ref().map_or(Value::False, |result| written_type(result, &self.interpreter.symbols));
        Value::list(&[
            place(lambda.at),
            name,
            grouped(lambda.id),
            self.groups.maybe(lambda.group.as_ref()),
            truth(lambda.constructor.is_some()),
            lambda.written.clone(),
            self.parameters(&lambda.parameters),
            self.blocks.maybe(lambda.block.as_ref()),
            self.nodes(&lambda.body),
            result,
        ])
    }

    fn parameters(&mut self, parameters: &Parameters) -> Value {
        let required = parameters.required.iter().map(|target| self.target(target)).collect::<Vec<_>>();
        let keys = parameters.keys.iter().map(|key| self.key(key)).collect::<Vec<_>>();
        Value::list(&[Value::listed(required), self.locals.maybe(parameters.rest.as_ref()), Value::listed(keys)])
    }

    fn key(&mut self, Key { keyword, local, default, parts }: &Key) -> Value {
        let (local, default) = (self.locals.number(local), self.node(default));
        let parts = parts.as_ref().map_or(Value::False, |parts| {
            let names = parts.names.iter().map(|name| Value::Symbol(name.clone())).collect::<Vec<_>>();
            let assignments = parts.locals.iter().map(|(local, value)| self.assignment(local, value));
            let assignments = Value::listed(assignments.collect::<Vec<_>>());
            Value::list(&[
                parts.item.named(&mut self.interpreter.symbols),
                Value::listed(names),
                truth(parts.defaulted),
                assignments,
            ])
        });
        Value::list(&[Value::Keyword(keyword.clone()), local, default, parts])
    }

    fn target(&mut self, target: &Target) -> Value {
        let parts = match target {
            Target::Name(local) => vec![self.locals.number(local)],
            Target::List(parameters) | Target::Vector(parameters) => vec![self.parameters(parameters)],
            Target::Table(keyed) => {
                let targets = keyed.targets.iter().map(|target| self.target(target)).collect::<Vec<_>>();
                vec![Value::list(&keyed.keys), Value::listed(targets)]
            }
        };
        self.tagged(target.tag(), parts)
    }

    fn callee(&mut self, callee: &Callee) -> Value {
        if let Callee::Builtin(Builtin::Hosted(_), name) = callee {
            return self.callee(&Callee::Global(name.clone()));
        }
        let parts = match callee {
            Callee::Global(name) => {
                self.globals.push(name.clone());
                vec![Value::Symbol(name.clone())]
            }
            Callee::Local(group, member) => vec![self.groups.number(group), grouped(*member)],
            Callee::Builtin(Builtin::AppendAll(mask), name) => {
                vec![Value::Symbol(name.clone()), Value::Integer(i64::from(*mask))]
            }
            Callee::Builtin(builtin, name) => {
                self.builtins.push((name.clone(), *builtin));
                vec![Value::Symbol(name.clone()), Value::False]
            }
        };
        self.tagged(callee.tag(), parts)
    }

    fn wanted(&mut self, wanted: &Wanted) -> Value {
        match wanted {
            Wanted::Any => self.tagged("any", []),
            Wanted::Named(name) => {
                let named = written_type(name, &self.interpreter.symbols);
                self.tagged("named", [named])
            }
            Wanted::Equal(value) => self.tagged("equal", [value.clone()]),
        }
    }

    fn template(&mut self, template: &Template) -> Value {
        let parts = match template {
            Template::Constant(value) => vec![value.clone()],
            Template::Unquote(form) | Template::Splice(form) => vec![self.node(form)],
            Template::List(parts, shorthand) => vec![self.templates(parts), truth(*shorthand)],
            Template::Vector(parts) | Template::Set(parts) => vec![self.templates(parts)],
            Template::Table(keys, values) => vec![Value::list(keys), self.templates(values)],
            Template::Marker(part, splice) => vec![self.template(part), truth(*splice)],
        };
        self.tagged(template.tag(), parts)
    }

    fn templates(&mut self, templates: &[Template]) -> Value {
        Value::listed(templates.iter().map(|template| self.template(template)).collect::<Vec<_>>())
    }
}

fn place(Position { source, line, column }: Position) -> Value {
    Value::list(&[source, line, column].map(|part| Value::Integer(i64::from(part))))
}

fn keyed(pairs: Vec<(Value, Value)>) -> Value {
    let mut table = Table::default();
    for (key, value) in pairs {
        table.insert(key, value).expect("a keyword or symbol is a key");
    }
    Value::table(table)
}

fn placed(name: &Symbol, builtin: Builtin) -> Option<usize> {
    let own = name.builtin().is_some_and(|bound| mem::discriminant(&bound) == mem::discriminant(&builtin));
    let home = if own { name.home() } else { None };
    let lists = iter::once((Some(CORE_HOME), &CORE[..]))
        .chain(STANDARD.iter().map(|standard| (Some(standard.home), standard.names)))
        .chain([(None, INNER)]);
    let builtins = lists.flat_map(|(listed, names)| names.iter().map(move |&(named, _)| (listed, named)));
    let formats = FORMATS.iter().map(|&(named, _)| (None, named));
    let place = builtins.chain(formats).position(|(listed, named)| listed == home && named == name.name());
    Some(OPERATIONS.len() + place?)
}

fn takes(builtin: Builtin) -> Option<usize> {
    match builtin.arity() {
        Some((least, Some(most))) if least == most && !builtin.options() => Some(least),
        _ => None,
    }
}
