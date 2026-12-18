#![expect(clippy::disallowed_methods, reason = "an editor inspects values outside a run")]

use std::fmt::{self, Write};
use std::iter;
use std::rc::Rc;

use num_bigint::Sign;

use crate::Interpreter;
use crate::analyzer::items;
use crate::builtins::type_value;
use crate::code::{Code, Env, Upvalue, read_cell};
use crate::embedding::HostValue;
use crate::error::{Error, Position, framed, home, is_core};
use crate::host::Defined;
use crate::layout::Counted;
use crate::modules::{View, is_builtin, shown_module};
use crate::printer::{Viewing, controls_escaped, grouped};

use crate::value::{Function, Inside, Runs, Symbol, Value};
use crate::vector::{ANY, Item};
use crate::vm::function_named;
use crate::walk::Place;

const BRIEF: usize = 100;

pub struct Inspection {
    subject: Target,
    owner: u64,
    view: Option<Rc<View>>,
    title: String,
    kind: String,
    header: Vec<Entry>,
    body: Body,
}

pub struct Line {
    pub label: String,
    pub text: String,
    pub opens: Opens,
}

pub enum Opens {
    Nothing,
    Part(usize),
    Place { path: String, line: u32, column: u32 },
}

pub enum Part {
    Value(HostValue),
    Module(String),
}

struct Entry {
    label: String,
    text: String,
    target: Target,
}

enum Target {
    Nothing,
    Value(Value),
    Module(Rc<str>),
    Place(String, Position),
}

enum Body {
    Made(Vec<Entry>),
    List(Value, usize),
    Vector(Value),
    Table(Value),
    Set(Value),
    Text(Value, Vec<usize>),
}

pub(crate) struct Brief {
    text: String,
    left: usize,
}

impl Write for Brief {
    fn write_str(&mut self, written: &str) -> fmt::Result {
        for next in written.chars() {
            if next == '\n' {
                self.put('\\')?;
                self.put('n')?;
            } else {
                self.put(next)?;
            }
        }
        Ok(())
    }
}

impl Brief {
    fn put(&mut self, next: char) -> fmt::Result {
        if self.left == 0 {
            return Err(fmt::Error);
        }
        self.left -= 1;
        self.text.push(next);
        Ok(())
    }
}

pub(crate) fn briefly(write: impl FnOnce(&mut Brief) -> fmt::Result) -> String {
    let mut brief = Brief { text: String::new(), left: BRIEF };
    if write(&mut brief).is_err() {
        brief.text.push_str("...");
    }
    brief.text
}

pub(crate) fn brief(value: &Value) -> String {
    briefly(|brief| write!(brief, "{value}"))
}

fn cut(text: &str) -> String {
    briefly(|brief| brief.write_str(text))
}

fn entry(label: impl Into<String>, text: impl Into<String>, target: Target) -> Entry {
    Entry { label: label.into(), text: text.into(), target }
}

fn part(label: impl Into<String>, value: Value) -> Entry {
    entry(label, brief(&value), Target::Value(value))
}

fn count(count: usize) -> String {
    brief(&grouped(count))
}

impl Inspection {
    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn kind(&self) -> &str {
        &self.kind
    }

    pub fn header_count(&self) -> usize {
        self.header.len()
    }

    pub fn line_count(&self) -> usize {
        self.header.len() + self.body.count()
    }

    pub fn lines(&self, from: usize, count: usize) -> Vec<Line> {
        let _viewing = Viewing::new(self.view.clone());
        let headed = self.header.iter().skip(from).take(count).map(Entry::copied);
        let headed: Vec<Entry> = headed.collect();
        let start = from.saturating_sub(self.header.len());
        let bodied = self.body.entries(start, count - headed.len());
        let numbered = headed.into_iter().chain(bodied).zip(from..);
        numbered.map(|(entry, at)| entry.line(at)).collect()
    }

    pub fn subject(&self) -> Part {
        self.parted(self.subject.copied()).expect("a view shows a value or a module")
    }

    pub fn part(&self, number: usize) -> Option<Part> {
        let target = match number.checked_sub(self.header.len()) {
            None => self.header[number].target.copied(),
            Some(at) => self.body.entries(at, 1).pop()?.target,
        };
        self.parted(target)
    }

    fn parted(&self, target: Target) -> Option<Part> {
        match target {
            Target::Value(value) => Some(Part::Value(HostValue::viewed(value, self.owner, self.view.clone()))),
            Target::Module(module) => Some(Part::Module(module.to_string())),
            Target::Nothing | Target::Place(..) => None,
        }
    }
}

impl Entry {
    fn copied(&self) -> Self {
        Self { label: self.label.clone(), text: self.text.clone(), target: self.target.copied() }
    }

    fn line(self, at: usize) -> Line {
        let opens = match self.target {
            Target::Nothing => Opens::Nothing,
            Target::Value(_) | Target::Module(_) => Opens::Part(at),
            Target::Place(path, Position { line, column, .. }) => Opens::Place { path, line, column },
        };
        Line { label: self.label, text: self.text, opens }
    }
}

impl Target {
    fn copied(&self) -> Self {
        match self {
            Self::Nothing => Self::Nothing,
            Self::Value(value) => Self::Value(value.clone()),
            Self::Module(module) => Self::Module(Rc::clone(module)),
            Self::Place(path, at) => Self::Place(path.clone(), *at),
        }
    }
}

impl Body {
    fn count(&self) -> usize {
        match self {
            Self::Made(entries) => entries.len(),
            Self::List(_, length) => *length,
            Self::Vector(vector) => vector.as_vector().map_or(0, |vector| vector.length()),
            Self::Table(table) => table.as_table().map_or(0, |table| table.length()),
            Self::Set(set) => set.as_set().map_or(0, |set| set.length()),
            Self::Text(_, starts) => starts.len(),
        }
    }

    fn entries(&self, from: usize, count: usize) -> Vec<Entry> {
        let to = from.saturating_add(count).min(self.count());
        let ats = from..to;
        match self {
            Self::Made(entries) => entries.get(ats).unwrap_or_default().iter().map(Entry::copied).collect(),
            Self::List(list, _) => {
                let elements = items(list).skip(from).take(count).zip(from..);
                elements.map(|(element, at)| part(at.to_string(), element.clone())).collect()
            }
            Self::Vector(vector) => {
                let vector = vector.as_vector().expect("an inspected vector");
                ats.filter_map(|at| Some(part(at.to_string(), vector.get(at)?))).collect()
            }
            Self::Table(table) => {
                let table = table.as_table().expect("an inspected table");
                let pairs = table.flat().expect("an inspected table is flat").get(ats).unwrap_or_default();
                pairs.iter().map(|pair| part(brief(&pair.key), pair.value.clone())).collect()
            }
            Self::Set(set) => {
                let set = set.as_set().expect("an inspected set");
                let members = set.flat().expect("an inspected set is flat").get(ats.clone()).unwrap_or_default();
                members.iter().zip(ats).map(|(member, at)| part(at.to_string(), member.key.clone())).collect()
            }
            Self::Text(text, starts) => {
                let text = text.as_text().expect("an inspected string");
                ats.map(|at| {
                    let end = starts.get(at + 1).map_or(text.len(), |next| next - 1);
                    entry((at + 1).to_string(), controls_escaped(&text[starts[at]..end]), Target::Nothing)
                })
                .collect()
            }
        }
    }
}

impl Interpreter {
    pub fn inspect(&mut self, value: &HostValue) -> Result<Inspection, Error> {
        let held = self.taken(value)?;
        let view = value.view().or_else(|| Some(self.view(self.prompt_source())));
        let _viewing = Viewing::new(view.clone());
        let kind = brief(&type_value(&held, &mut self.symbols));
        let (header, body) = self.inspected(&held);
        let title = brief(&held);
        Ok(Inspection { subject: Target::Value(held), owner: self.id, view, title, kind, header, body })
    }

    pub fn inspect_module(&mut self, module: &str) -> Result<Inspection, Error> {
        let source = self.entered(module)?;
        let view = Some(self.view(source));
        let _viewing = Viewing::new(view.clone());
        let home = source as usize;
        let name = Rc::clone(&self.modules[home].name);
        let entries = self.module_entries(home);
        let (title, kind, body) = (cut(shown_module(&name)), "module".to_owned(), Body::Made(entries));
        Ok(Inspection { subject: Target::Module(name), owner: self.id, view, title, kind, header: Vec::new(), body })
    }

    fn inspected(&mut self, value: &Value) -> (Vec<Entry>, Body) {
        let made = |entries| (Vec::new(), Body::Made(entries));
        match value {
            Value::Empty | Value::Cons(_) => (Vec::new(), Body::List(value.clone(), items(value).count())),
            Value::Vector(stamp, vector) => {
                let vector = vector.at(*stamp);
                let element = match vector.item() {
                    Item::Number(element) => format!(":{}", element.name()),
                    Item::Record(made_as) => brief(&Value::Symbol(made_as.name.clone())),
                    Item::Any => format!(":{ANY}"),
                };
                let header = vec![
                    entry("element type", element, Target::Nothing),
                    entry("length", count(vector.length()), Target::Nothing),
                ];
                (header, Body::Vector(value.clone()))
            }
            Value::Table(stamp, table) => {
                let table = table.at(*stamp);
                let flat = Value::table(table.flat_copy());
                (vec![entry("count", count(table.length()), Target::Nothing)], Body::Table(flat))
            }
            Value::Set(stamp, set) => {
                let set = set.at(*stamp);
                let flat = Value::set(set.flat_copy());
                (vec![entry("count", count(set.length()), Target::Nothing)], Body::Set(flat))
            }
            Value::Record(record) => {
                made(record.entries().map(|(field, value)| part(field.name(), value.into_owned())).collect())
            }
            Value::String(stamp, text) => {
                let text = text.text(*stamp);
                let starts = iter::once(0).chain(text.match_indices('\n').map(|(at, _)| at + 1)).collect();
                let length = entry("length", count(text.chars().count()), Target::Nothing);
                (vec![length], Body::Text(value.clone(), starts))
            }
            Value::Integer(integer) if *integer >= 0 => {
                (bases(&format!("{integer:x}"), &format!("{integer:b}")), Body::Made(Vec::new()))
            }
            Value::Big(integer) if integer.sign() != Sign::Minus => {
                (bases(&integer.to_str_radix(16), &integer.to_str_radix(2)), Body::Made(Vec::new()))
            }
            Value::Symbol(symbol) => made(self.symbol_entries(symbol)),
            Value::Function(function) if function.generator => made(self.stream_entries(function)),
            Value::Function(function) => made(self.function_entries(function)),
            _ => made(Vec::new()),
        }
    }

    fn symbol_entries(&mut self, symbol: &Symbol) -> Vec<Entry> {
        let module = match symbol.home() {
            Some(home) => {
                let name = Rc::clone(&self.modules[home].name);
                entry("module", cut(shown_module(&name)), Target::Module(name))
            }
            None => entry("module", "none, it is uninterned", Target::Nothing),
        };
        let defined = self.defined(symbol).into_iter().map(|(kind, text, target)| entry(kind, text, target));
        iter::once(module).chain(defined).collect()
    }

    fn defined(&mut self, name: &Symbol) -> Vec<(&'static str, String, Target)> {
        let mut defined = Vec::new();
        if let Some(function) = self.function(name) {
            let function = Value::Function(function);
            defined.push(("function", brief(&function), Target::Value(function)));
        }
        if self.macros.contains_key(name) {
            let shape =
                self.shape(name).map_or_else(|| "a macro".to_owned(), |shape| self.written_in(name.home(), &shape));
            defined.push(("macro", shape, Target::Nothing));
        }
        if let Some(value) = self.constant(name) {
            defined.push(("constant", brief(&value), Target::Value(value)));
        }
        if self.symbols.type_named(name).is_some() {
            defined.push(("record", self.record_shape(name), Target::Nothing));
        }
        if self.symbols.groups.has(name) {
            let types: Vec<Value> = self.symbols.groups.types(name).into_iter().map(Value::Symbol).collect();
            defined.push(("group", self.written_in(name.home(), &Value::listed(types)), Target::Nothing));
        }
        defined
    }

    fn written_in(&self, home: Option<usize>, value: &Value) -> String {
        let _viewing = Viewing::new(home.map(|home| Rc::clone(&self.modules[home].shorts.view)));
        value.to_string()
    }

    fn shape(&self, name: &Symbol) -> Option<Value> {
        let definitions = self.definitions.get(name)?;
        let operator = definitions.iter().rev().find(|held| matches!(held.defined, Defined::Operator));
        operator.and_then(|held| held.shape.clone())
    }

    fn record_shape(&self, name: &Symbol) -> String {
        let constructor = self.symbols.constructor(name);
        let mut makers = self.operators.names.iter().zip(&self.operators.values);
        let maker = makers.find_map(|(maker, object)| match &*object.as_ref()?.global().inside.borrow() {
            Inside::Code(code, _)
                if code
                    .constructor
                    .as_ref()
                    .zip(constructor)
                    .is_some_and(|(made, wanted)| Counted::ptr_eq(made, wanted)) =>
            {
                Some(maker.clone())
            }
            _ => None,
        });
        let shape = maker.and_then(|maker| self.shape(&maker));
        self.written_in(name.home(), &shape.unwrap_or_else(|| Value::Symbol(name.clone())))
    }

    fn module_entries(&mut self, home: usize) -> Vec<Entry> {
        let module = &self.modules[home];
        let path = &self.paths[home];
        let file = match () {
            () if !path.is_empty() => entry("file", &**path, Target::Nothing),
            () if is_builtin(&module.name) => entry("file", "none, it is builtin", Target::Nothing),
            () => entry("file", "none", Target::Nothing),
        };
        let mut required: Vec<(String, Rc<str>)> = module
            .shorts
            .iter()
            .map(|(short, target)| (short.clone(), Rc::clone(&self.modules[target].name)))
            .collect();
        required.sort();
        let requires = required.into_iter().map(|(short, target)| {
            entry("require", format!("{} as {short}", shown_module(&target)), Target::Module(target))
        });
        let mut exported: Vec<Symbol> = module.exports.iter().cloned().collect();
        exported.sort_by(|left, right| left.name().cmp(right.name()));
        let exports = exported.iter().map(|name| entry("export", cut(name.name()), Target::Nothing));
        let mut entries: Vec<Entry> = iter::once(file).chain(requires).chain(exports).collect();
        let mut names: Vec<Symbol> = self.symbols.interned(home).cloned().collect();
        names.sort_by(|left, right| left.name().cmp(right.name()));
        for name in names {
            for (kind, text, target) in self.defined(&name) {
                entries.push(entry(name.name(), format!("{kind} {text}"), target));
            }
        }
        entries
    }

    fn function_entries(&self, function: &Counted<Function>) -> Vec<Entry> {
        let Runs::Global(global) = &function.runs else {
            return self.code_entries(&function.code, function.env.as_ref());
        };
        let named = entry("name", cut(&function_named(&function.code)), Target::Nothing);
        match &*global.inside.borrow() {
            Inside::Code(code, env) => self.code_entries(code, env.as_ref()),
            Inside::Methods(_) => {
                let name = function.code.name.as_ref().expect("a global is named");
                let methods = self.definitions.get(name).into_iter().flatten().filter(|held| {
                    matches!(held.defined, Defined::Method(_)) && self.still_defined(name, &held.defined)
                });
                let methods = methods.map(|held| {
                    let shape =
                        held.shape.as_ref().map_or_else(String::new, |shape| self.written_in(name.home(), shape));
                    entry("method", format!("{shape} at {}", framed(held.at, &self.paths)), Target::Nothing)
                });
                iter::once(named).chain(methods).collect()
            }
            Inside::Builtin(_) => vec![named, entry("code", "written in Rust", Target::Nothing)],
            Inside::Nothing => vec![named, entry("code", "none, a macro's definition emptied it", Target::Nothing)],
        }
    }

    fn code_entries(&self, code: &Code, env: Option<&Counted<Env>>) -> Vec<Entry> {
        let mut entries = vec![entry("name", cut(&function_named(code)), Target::Nothing)];
        if let Some(&at) = code.made_at.get() {
            let target = match at.path_in(&self.paths) {
                Some(path) if !is_core(at.source) => Target::Place(path.to_owned(), at),
                _ => Target::Nothing,
            };
            entries.push(entry("place", framed(at, &self.paths), target));
        }
        let home = code.made_at.get().map(|at| home(at.source));
        if let Some(written) = code.written.get() {
            entries.push(entry("parameters", self.written_in(home, written), Target::Nothing));
        }
        let upvalues = env.map_or(&[][..], Counted::parts);
        for (name, upvalue) in code.captured.iter().zip(upvalues) {
            if let (Some(name), Upvalue::Cell(cell)) = (name, upvalue) {
                entries.push(part(self.written_in(home, &Value::Symbol(name.clone())), read_cell(cell)));
            }
        }
        entries
    }

    fn stream_entries(&self, stream: &Counted<Function>) -> Vec<Entry> {
        match &stream.runs {
            Runs::Walk(place) => walk_entries(&place.borrow()),
            Runs::Through(function) => vec![part("calls", Value::Function(Counted::clone(function)))],
            Runs::Code | Runs::Global(_) => self.code_entries(&stream.code, stream.env.as_ref()),
        }
    }
}

fn walk_entries(place: &Place) -> Vec<Entry> {
    match place {
        [left @ (Value::Cons(_) | Value::Empty), Value::Empty, Value::Empty] => vec![part("items left", left.clone())],
        [series @ Value::String(stamp, text), Value::Integer(at), Value::Empty] => {
            let text = text.text(*stamp);
            let at = usize::try_from(*at).expect("a string is gone over from its start");
            vec![
                part("series", series.clone()),
                entry("next position", count(text[..at].chars().count()), Target::Nothing),
            ]
        }
        [series @ (Value::Vector(..) | Value::Table(..) | Value::Set(..)), Value::Integer(at), Value::Empty] => {
            vec![part("series", series.clone()), entry("next position", brief(&Value::Integer(*at)), Target::Nothing)]
        }
        [
            series @ (Value::Table(stamp, table) | Value::Set(stamp, table)),
            Value::Integer(at),
            Value::Integer(added),
        ] => {
            let cursor = |at: &i64| usize::try_from(*at).expect("a table is gone over from its start");
            let passed = table.at(*stamp).passed(cursor(at), cursor(added));
            vec![part("series", series.clone()), entry("next position", count(passed), Target::Nothing)]
        }
        [inner @ Value::Function(_), Value::Symbol(_), Value::Empty] => vec![part("stream", inner.clone())],
        [repeated, Value::Empty, Value::True] => vec![part("repeats", repeated.clone())],
        [last, at, _] => vec![entry("next", brief(at), Target::Nothing), entry("last", brief(last), Target::Nothing)],
    }
}

fn bases(hexadecimal: &str, binary: &str) -> Vec<Entry> {
    let grouped = |prefix: &str, digits: &str| {
        let mut text = prefix.to_owned();
        for (at, digit) in digits.chars().enumerate() {
            if at > 0 && (digits.len() - at).is_multiple_of(4) {
                text.push('_');
            }
            text.push(digit);
        }
        cut(&text)
    };
    vec![
        entry("hexadecimal", grouped("0x", hexadecimal), Target::Nothing),
        entry("binary", grouped("0b", binary), Target::Nothing),
    ]
}
