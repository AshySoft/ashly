use crate::analyzer::{IGNORED, RESERVED, items};
use crate::layout::Counted;
use crate::outline::DOTS;
use std::mem;

use crate::Interpreter;
use crate::builtins;
use crate::embedding::HostValue;
use crate::error::{ANONYMOUS, Error, Fault, Position, is_core};
use crate::methods::{Signature, Wanted, alike};
use crate::modules::{self, USER, shown_module};
use crate::printer::{Viewing, culprit};
use crate::reader::{COLON, Reader};
use crate::value::{CORE_HOME, Function, Inside, Symbol, Value};

#[derive(Debug)]
pub enum Origin {
    File { path: String, line: u32, column: u32 },
    Prompt { module: String, line: u32, column: u32 },
    Core { module: String, line: u32, column: u32 },
    Rust,
}

#[derive(Debug)]
pub enum Signatures {
    Core,
    Standard(String),
    Defined(Vec<String>),
}

#[derive(Debug, PartialEq, Eq)]
pub struct Entered {
    pub start: (u32, u32),
    pub end: (u32, u32),
    pub module: String,
    pub defined: Vec<String>,
}

#[derive(Default)]
pub(crate) struct Defining {
    pub(crate) home: usize,
    keys: Vec<String>,
}

pub(crate) enum Defined {
    Constant,
    Operator,
    Method(Signature),
    Group,
    Type,
}

pub(crate) struct Definition {
    pub(crate) defined: Defined,
    pub(crate) at: Position,
    pub(crate) shape: Option<Value>,
}

impl Defined {
    fn key(&self, name: &Symbol) -> String {
        let name = name.name();
        match self {
            Self::Constant => format!("const {name}"),
            Self::Operator => format!("fn {name}"),
            Self::Method(wanted) => {
                let wanted: Vec<String> = Counted::parts(wanted).iter().map(Wanted::key).collect();
                format!("method {name} {}", wanted.join(" "))
            }
            Self::Group => format!("group {name}"),
            Self::Type => format!("type {name}"),
        }
    }

    fn replaces(&self, held: &Self) -> bool {
        match (self, held) {
            (Self::Constant, Self::Constant)
            | (Self::Group, Self::Group)
            | (Self::Operator, Self::Operator | Self::Method(_))
            | (Self::Method(_), Self::Operator) => true,
            (Self::Method(wanted), Self::Method(held)) => alike(wanted, held),
            _ => false,
        }
    }
}

impl Interpreter {
    pub fn record_entries(&mut self) {
        self.entered.get_or_insert_with(Vec::new);
    }

    pub fn take_entered(&mut self) -> Vec<Entered> {
        self.entered.as_mut().map(mem::take).unwrap_or_default()
    }

    pub(crate) fn entered_form(&mut self, start: Position, end: Position, source: u32) {
        let defined = self.defining.take().map(|defining| defining.keys).unwrap_or_default();
        let module = self.module(source).name.to_string();
        let (start, end) = ((start.line, start.column), (end.line, end.column));
        self.entered.get_or_insert_with(Vec::new).push(Entered { start, end, module, defined });
    }

    pub(crate) fn record_key(&mut self, home: usize, key: impl FnOnce() -> String) {
        if let Some(defining) = &mut self.defining
            && defining.home == home
        {
            defining.keys.push(key());
        }
    }

    pub(crate) fn defined_at(&mut self, name: &Symbol, defined: Defined, at: Position, shape: Option<Value>) {
        if let Some(home) = name.home() {
            self.record_key(home, || defined.key(name));
        }
        let places = self.definitions.entry(name.clone()).or_default();
        places.retain(|held| !defined.replaces(&held.defined));
        places.push(Definition { defined, at, shape });
    }

    pub fn switch_module(&mut self, module: &str) -> Result<(), Error> {
        self.switch_to(module).map_err(unplaced)
    }

    pub(crate) fn switch_to(&mut self, module: &str) -> Result<(), Fault> {
        if modules::is_builtin(module) {
            return Err(Fault::ReservedModule(culprit(module)));
        }
        let entered = self.modules.iter().position(|known| *known.name == *module && known.loaded);
        self.prompt = entered.ok_or_else(|| Fault::NotEntered(culprit(shown_module(module))))?;
        Ok(())
    }

    pub(crate) fn switch_by(&mut self, given: &Value) -> Result<(), Fault> {
        let module = match given {
            Value::Empty => USER.to_owned(),
            Value::Cons(cell) if matches!(cell.rest, Value::Empty) => match &cell.first {
                Value::Symbol(name) => match self.modules[self.prompt].shorts.get(name.name()) {
                    Some(module) => self.modules[module].name.to_string(),
                    None => return Err(Fault::Missing(culprit(name.name()))),
                },
                path if let Some(path) = path.as_text() => {
                    if !path.ends_with(".ash") {
                        return Err(Fault::NotEntered(culprit(&*path)));
                    }
                    self.module_of(&*path)
                }
                other => return Err(Fault::NotA(culprit(":symbol or :string"), culprit(other))),
            },
            _ => return Err(Fault::ArgumentCount(culprit("in-module"))),
        };
        self.switch_to(&module)
    }

    pub fn load_at(&mut self, module: &str, line: u32, column: u32, text: &str) -> Result<HostValue, Error> {
        if modules::is_builtin(module) {
            return Err(unplaced(Fault::ReservedModule(culprit(module))));
        }
        self.begin();
        let source = self.source(module, None);
        self.module_mut(source).loaded = true;
        let reader = Reader::starting(text, Position { source, line, column });
        let loaded = self.load_read(reader, source, 0).map_err(|error| error.placed(&self.paths));
        self.returned();
        loaded.map(|value| self.given_in(value, source))
    }

    pub fn definitions(&mut self, module: &str, name: &str) -> Result<Vec<Origin>, Error> {
        let source = self.entered(module)?;
        let Value::Symbol(name) = self.read_one(name, source)? else { return Ok(Vec::new()) };
        self.ready(&name);
        let defined = self.definitions.get(&name).into_iter().flatten();
        let mut origins: Vec<Origin> = defined
            .filter(|Definition { defined, .. }| self.still_defined(&name, defined))
            .map(|Definition { at, .. }| self.origin(*at))
            .collect();
        if origins.is_empty() && (name.builtin().is_some() || builtins::constant(&name).is_some()) {
            origins.push(Origin::Rust);
        }
        Ok(origins)
    }

    pub fn signatures(&mut self, module: &str, name: &str) -> Result<Signatures, Error> {
        let source = self.entered(module)?;
        let Value::Symbol(operator) = self.read_one(name, source)? else { return Ok(Signatures::Defined(Vec::new())) };
        if operator.is_core() {
            return Ok(Signatures::Core);
        }
        if operator.builtin().is_some() {
            return Ok(Signatures::Standard(format!("{}:{}", operator.module(), operator.name())));
        }
        let held = self.definitions.get(&operator).into_iter().flatten();
        let live = held.filter(|held| self.still_defined(&operator, &held.defined));
        let home = operator.home().and_then(|home| u32::try_from(home).ok());
        let _viewing = Viewing::new(home.map(|home| self.view(home)));
        Ok(Signatures::Defined(live.filter_map(|held| held.shape.as_ref()).map(ToString::to_string).collect()))
    }

    pub fn completions(&self, module: &str) -> Result<Vec<(String, &'static str)>, Error> {
        let here = self.module(self.entered(module)?);
        let functions = self.operators.names.iter().zip(&self.operators.values).filter_map(|(name, object)| {
            let kind = match &*object.as_ref()?.global().inside.borrow() {
                Inside::Code(code, _) if code.constructor.is_some() => "record",
                Inside::Code(..) | Inside::Methods(_) => "fn",
                Inside::Nothing | Inside::Builtin(_) => return None,
            };
            Some((name, kind))
        });
        let operators = functions.chain(self.macros.keys().map(|name| (name, "macro")));
        let constants = self.globals.names.iter().zip(&self.globals.values).filter(|(_, value)| value.is_some());
        let constants = constants.map(|(name, _)| (name, "constant"));
        let groups = self.symbols.groups.names().map(|name| (name, "group"));
        let loaded = builtins::STANDARD.iter().filter(|standard| self.modules[standard.home].loaded);
        let built_ins = loaded.flat_map(|standard| {
            let functions = standard.names.iter().map(|(plain, _)| (plain, "fn"));
            let constants = standard.constants.iter().map(|(plain, _)| (plain, "constant"));
            let found = move |(plain, kind): (&&str, &'static str)| {
                self.symbols.find(standard.home, plain).map(|name| (name, kind))
            };
            functions.chain(constants).filter_map(found)
        });
        let mut names = Vec::new();
        for (name, kind) in operators.chain(constants).chain(groups).chain(built_ins) {
            let Some(home) = name.home().filter(|&home| home != CORE_HOME) else { continue };
            if home == here.shorts.view.own {
                names.push((name.name().to_owned(), kind));
            } else if modules::exports(&self.modules[home], name) {
                let shorts = here.shorts.iter().filter(|&(_, target)| target == home);
                names.extend(shorts.map(|(short, _)| (format!("{short}:{}", name.name()), kind)));
            }
        }
        names.sort_unstable();
        names.dedup_by(|later, earlier| later.0 == earlier.0);
        Ok(names)
    }

    pub fn core_names(&self, module: &str) -> Result<Vec<String>, Error> {
        let here = self.module(self.entered(module)?);
        let core = &self.modules[CORE_HOME];
        let exported = self.symbols.interned(CORE_HOME).filter(|symbol| {
            modules::exports(core, symbol) || builtins::constant(symbol).is_some() || RESERVED.contains(&symbol.name())
        });
        let written = |name: &String| !here.shorts.shadows(name) && ![IGNORED, DOTS, COLON].contains(&name.as_str());
        let mut names: Vec<String> = exported.map(|symbol| symbol.name().to_owned()).filter(written).collect();
        names.sort_unstable();
        names.dedup();
        Ok(names)
    }

    pub fn is_macro_call(&mut self, module: &str, text: &str) -> Result<bool, Error> {
        let source = self.entered(module)?;
        let form = self.read_one(text, source)?;
        Ok(self.macro_called(&form).is_some())
    }

    #[expect(clippy::disallowed_methods, reason = "an editor expands a form outside a run")]
    pub fn expand_in(&mut self, module: &str, text: &str) -> Result<String, Error> {
        let start = Position::start(ANONYMOUS);
        let source = self.entered(module)?;
        let form = self.read_one(text, source)?;
        let _viewing = Viewing::new(Some(self.view(source)));
        let Some(function) = self.macro_called(&form) else { return Ok(form.to_string()) };
        let arguments: Vec<Value> = items(&form).skip(1).cloned().collect();
        let arguments: Vec<&Value> = arguments.iter().collect();
        let expansion = self.expand_with(&function, &arguments, start).map_err(|error| error.placed(&self.paths));
        self.returned();
        Ok(expansion?.to_string())
    }

    pub fn tests(&self, module: &str) -> Result<Vec<(String, HostValue)>, Error> {
        let home = self.entered(module)? as usize;
        let functions = self.modules[home].tests.iter().filter_map(|name| {
            let function = self.operators.get(name)?;
            Some((name.name().to_owned(), self.given(Value::Function(Counted::clone(function)))))
        });
        Ok(functions.collect())
    }

    pub fn is_loaded(&self, module: &str) -> bool {
        self.modules.iter().any(|known| *known.name == *module && known.is_loaded())
    }

    pub(crate) fn entered(&self, module: &str) -> Result<u32, Error> {
        let found = self.modules.iter().position(|known| *known.name == *module && known.loaded);
        let found = found.ok_or_else(|| unplaced(Fault::NotEntered(culprit(shown_module(module)))))?;
        Ok(u32::try_from(found).expect("an interpreter loads fewer than 2^31 modules"))
    }

    pub(crate) fn read_one(&mut self, text: &str, source: u32) -> Result<Value, Error> {
        let mut reader = Reader::new(text, source);
        let _viewing = Viewing::new(Some(self.view(source)));
        let form = reader.form(&mut self.symbols, &self.modules)?;
        let rest = reader.form(&mut self.symbols, &self.modules)?;
        match (form, rest) {
            (Some((_, form)), None) => Ok(form),
            (None, _) => Err(unplaced(Fault::NoForms)),
            (Some(_), Some((at, more))) => Err(Fault::Unreadable(culprit(&more)).read_at(at)),
        }
    }

    fn macro_called(&mut self, form: &Value) -> Option<Counted<Function>> {
        let Value::Cons(cell) = form else { return None };
        let Value::Symbol(operator) = &cell.first else { return None };
        if cell.is_shorthand() {
            return None;
        }
        self.ready_macro(operator);
        self.macros.get(operator).cloned()
    }

    pub(crate) fn still_defined(&self, name: &Symbol, defined: &Defined) -> bool {
        match defined {
            Defined::Constant => self.globals.get(name).is_some(),
            Defined::Operator => self.defines_operator(name),
            Defined::Method(wanted) => self.operators.get(name).is_some_and(
                |object| matches!(&*object.global().inside.borrow(), Inside::Methods(methods) if methods.holds(wanted)),
            ),
            Defined::Group => self.symbols.groups.has(name),
            Defined::Type => self.symbols.names_type(name),
        }
    }

    pub(crate) fn origin(&self, at: Position) -> Origin {
        let Position { line, column, .. } = at;
        match at.path_in(&self.paths) {
            _ if is_core(at.source) => Origin::Core { module: self.module(at.source).name.to_string(), line, column },
            Some(path) => Origin::File { path: path.to_owned(), line, column },
            None => Origin::Prompt { module: self.module(at.source).name.to_string(), line, column },
        }
    }
}

pub(crate) fn unplaced(fault: Fault) -> Error {
    fault.at(Position::start(ANONYMOUS))
}
