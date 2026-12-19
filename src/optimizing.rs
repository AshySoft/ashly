use std::iter;
use std::rc::Rc;

use crate::Interpreter;
use crate::analyzer::{Binding, Block, Callee, Group, Key, Kind, Lambda, Local, Node, Parameters, Target, Template};
use crate::builtins::{Builtin, truth, written_type};
use crate::code::Typing;
use crate::error::{Error, Position, home};
use crate::hash::HashMap;
use crate::layout::Counted;
use crate::methods::Wanted;
use crate::modules::COMPILER;
use crate::printer::grouped;
use crate::value::Value;

const DEPTH: usize = 10_000;
const READ: &str = "read-analysis";
const SSA: &str = "ssa-form";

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
}

#[cfg_attr(not(test), expect(dead_code, reason = "a script's code reaches the compiler once it makes machine code"))]
impl Interpreter {
    pub(crate) fn read_analysis(&mut self, node: &Node) -> Result<Value, Error> {
        self.compiled(READ, node)
    }

    pub(crate) fn ssa_form(&mut self, node: &Node) -> Result<Value, Error> {
        self.compiled(SSA, node)
    }

    fn compiled(&mut self, entry: &str, node: &Node) -> Result<Value, Error> {
        self.unseen(DEPTH, |interpreter| {
            let source = interpreter.load_once(COMPILER, None, node.at, 0)?;
            let analysis = Handing::new(interpreter).analysis(node);
            let entry = interpreter.symbols.intern(home(source), entry);
            let entered = interpreter.function(&entry).expect("the compiler defines its entries");
            interpreter.expand_with(&entered, &[&analysis], node.at)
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
        Self { interpreter, locals: Numbered::new(), blocks: Numbered::new(), groups: Numbered::new() }
    }

    fn analysis(mut self, node: &Node) -> Value {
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

    fn keyword(&mut self, name: &str) -> Value {
        Value::Keyword(self.interpreter.symbols.keyword(name))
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
        let parts = match callee {
            Callee::Global(name) => vec![Value::Symbol(name.clone())],
            Callee::Local(group, member) => vec![self.groups.number(group), grouped(*member)],
            Callee::Builtin(builtin, name) => {
                let spreads = match builtin {
                    Builtin::AppendAll(mask) => Value::Integer(i64::from(*mask)),
                    _ => Value::False,
                };
                vec![Value::Symbol(name.clone()), spreads]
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
