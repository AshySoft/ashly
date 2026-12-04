use crate::analyzer::items;
use std::rc::Rc;

use crate::builtins;
use crate::embedding::HostValue;
use crate::error::{ANONYMOUS, Error, Fault, Position, home, is_core};
use crate::files::Module;
use crate::methods::{Signature, alike};
use crate::modules::{self, CORE, OWN, USER, shown_module};
use crate::printer::culprit;
use crate::reader::Reader;
use crate::value::{Function, Symbol, Value};
use crate::{Interpreter, Operator};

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

pub(crate) enum Defined {
    Constant,
    Operator,
    Method(Signature),
    Group,
    Type,
}

pub(crate) struct Definition {
    defined: Defined,
    at: Position,
    shape: Option<Value>,
}

impl Defined {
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
    pub(crate) fn defined_at(&mut self, name: &Symbol, defined: Defined, at: Position, shape: Option<Value>) {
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
                    Some(module) => module.to_string(),
                    None => return Err(Fault::Missing(culprit(name.name()))),
                },
                Value::String(path) if path.ends_with(".ash") => self.module_of(&**path),
                Value::String(path) => return Err(Fault::NotEntered(culprit(&**path))),
                other => return Err(Fault::NotA(":symbol or :string".to_owned(), culprit(other))),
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
        loaded.map(|value| self.given(value))
    }

    pub fn definitions(&mut self, module: &str, name: &str) -> Result<Vec<Origin>, Error> {
        let source = self.entered(module)?;
        let Value::Symbol(written) = self.read_one(name, source)? else { return Ok(Vec::new()) };
        let operator = self.operator_name(&written, source).map_err(unplaced)?;
        let variable = self.variable_name(&written, module).map_err(unplaced)?;
        let mut origins = Vec::new();
        for (name, operators) in [(&operator, true), (&variable, false)] {
            for Definition { defined, at, .. } in self.definitions.get(name).into_iter().flatten() {
                if matches!(defined, Defined::Operator | Defined::Method(_)) == operators
                    && self.still_defined(name, defined)
                {
                    origins.push(self.origin(*at));
                }
            }
        }
        let core = operator.builtin().is_some() || modules::constant(&variable).is_some();
        if origins.is_empty() && core {
            origins.push(Origin::Rust);
        }
        Ok(origins)
    }

    pub fn signatures(&mut self, module: &str, name: &str) -> Result<Signatures, Error> {
        let source = self.entered(module)?;
        let Value::Symbol(written) = self.read_one(name, source)? else { return Ok(Signatures::Defined(Vec::new())) };
        let operator = self.operator_name(&written, source).map_err(unplaced)?;
        if modules::split(operator.name()).is_none() {
            return Ok(Signatures::Core);
        }
        if operator.builtin().is_some() {
            return Ok(Signatures::Standard(operator.name().to_owned()));
        }
        let held = self.definitions.get(&operator).into_iter().flatten();
        let live = held.filter(|held| self.still_defined(&operator, &held.defined));
        Ok(Signatures::Defined(live.filter_map(|held| held.shape.as_ref()).map(ToString::to_string).collect()))
    }

    pub fn completions(&self, module: &str) -> Result<Vec<(String, &'static str)>, Error> {
        let here = self.module(self.entered(module)?);
        let operators = self.operators.names.iter().zip(&self.operators.values).filter_map(|(name, operator)| {
            let kind = match operator.as_ref()? {
                Operator::Macro(_) => "macro",
                Operator::Function(function) if function.code.constructor.is_some() => "record",
                Operator::Function(_) | Operator::Methods(_) => "fn",
            };
            Some((name, kind))
        });
        let constants = self.globals.names.iter().zip(&self.globals.values).filter(|(_, value)| value.is_some());
        let constants = constants.map(|(name, _)| (name, "constant"));
        let groups = self.symbols.groups.names().map(|name| (name, "group"));
        let defined = operators.chain(constants).chain(groups).map(|(name, kind)| (name.name().to_owned(), kind));
        let loaded = builtins::STANDARD.iter().filter(|standard| self.modules[standard.home].loaded);
        let built_ins = loaded.flat_map(|standard| {
            let functions = standard.names.iter().map(|(plain, _)| (plain, "fn"));
            let constants = standard.constants.iter().map(|(plain, _)| (plain, "constant"));
            functions.chain(constants).map(|(plain, kind)| (modules::full(standard.module, plain), kind))
        });
        let mut names = Vec::new();
        for (name, kind) in defined.chain(built_ins) {
            let Some((home, plain)) = modules::split(&name).filter(|&(home, _)| home != CORE) else { continue };
            let exported = |known: &Module| {
                self.symbols.find(&name).is_none_or(|name| known.exports.contains(name) || !self.defines(name))
            };
            if *here.name != *home && !self.modules.iter().find(|known| *known.name == *home).is_some_and(exported) {
                continue;
            }
            for (short, target) in here.shorts.iter() {
                if **target == *home {
                    let written = if short == OWN { format!("{OWN}{plain}") } else { format!("{OWN}{short}/{plain}") };
                    names.push((written, kind));
                }
            }
            if *here.name == *home {
                names.push((plain.to_owned(), kind));
            }
        }
        names.sort_unstable();
        names.dedup_by(|later, earlier| later.0 == earlier.0);
        Ok(names)
    }

    pub fn is_macro_call(&mut self, module: &str, text: &str) -> Result<bool, Error> {
        let source = self.entered(module)?;
        let form = self.read_one(text, source)?;
        Ok(self.macro_called(&form, source).is_some())
    }

    pub fn expand_in(&mut self, module: &str, text: &str) -> Result<String, Error> {
        let start = Position::start(ANONYMOUS);
        let source = self.entered(module)?;
        let form = self.read_one(text, source)?;
        let Some(function) = self.macro_called(&form, source) else { return Ok(form.to_string()) };
        let arguments: Vec<Value> = items(&form).skip(1).cloned().collect();
        let arguments: Vec<&Value> = arguments.iter().collect();
        self.expanding = Some(source);
        let expansion = self.expand_with(&function, &arguments, start);
        self.expanding = None;
        let expansion = self.faithful(&expansion.map_err(|error| error.placed(&self.paths))?, source);
        self.returned();
        Ok(expansion.to_string())
    }

    fn entered(&self, module: &str) -> Result<u32, Error> {
        let found = self.modules.iter().position(|known| *known.name == *module && known.loaded);
        let found = found.ok_or_else(|| unplaced(Fault::NotEntered(culprit(shown_module(module)))))?;
        Ok(u32::try_from(found).expect("an interpreter loads fewer than 2^31 modules"))
    }

    fn read_one(&mut self, text: &str, source: u32) -> Result<Value, Error> {
        let mut reader = Reader::new(text, source);
        let shorts = &self.modules[home(source)].shorts;
        let form = reader.form(&mut self.symbols, shorts)?;
        let rest = reader.form(&mut self.symbols, shorts)?;
        match (form, rest) {
            (Some((at, form)), None) => {
                self.waiting(&form, at, source)?;
                Ok(form)
            }
            (None, _) => Err(unplaced(Fault::NoForms)),
            (Some(_), Some((at, more))) => Err(Fault::Unreadable(culprit(&more)).read_at(at)),
        }
    }

    fn macro_called(&mut self, form: &Value, source: u32) -> Option<Rc<Function>> {
        let Value::Cons(cell) = form else { return None };
        let Value::Symbol(operator) = &cell.first else { return None };
        if cell.is_shorthand() {
            return None;
        }
        let operator = self.operator_name(operator, source).ok()?;
        match self.operators.get(&operator) {
            Some(Operator::Macro(function)) => Some(Rc::clone(function)),
            _ => None,
        }
    }

    fn still_defined(&self, name: &Symbol, defined: &Defined) -> bool {
        match defined {
            Defined::Constant => self.globals.get(name).is_some(),
            Defined::Operator => self.operators.get(name).is_some(),
            Defined::Method(wanted) => {
                matches!(self.operators.get(name), Some(Operator::Methods(methods)) if methods.holds(wanted))
            }
            Defined::Group => self.symbols.groups.has(name),
            Defined::Type => self.symbols.names_type(name),
        }
    }

    fn origin(&self, at: Position) -> Origin {
        let Position { line, column, .. } = at;
        match at.path_in(&self.paths) {
            _ if is_core(at.source) => Origin::Core { module: self.module(at.source).name.to_string(), line, column },
            Some(path) => Origin::File { path: path.to_owned(), line, column },
            None => Origin::Prompt { module: self.module(at.source).name.to_string(), line, column },
        }
    }

    fn faithful(&mut self, form: &Value, target: u32) -> Value {
        let Value::Cons(cell) = form else { return form.clone() };
        let mut parts: Vec<Value> = items(form).map(|part| self.faithful(part, target)).collect();
        if let (Value::Symbol(head), Some(at)) = (&cell.first, cell.position())
            && !cell.is_shorthand()
            && home(at.source) != home(target)
        {
            parts[0] = self.written_as(head, at.source, target);
        }
        Value::list(&parts)
    }

    fn written_as(&mut self, head: &Symbol, written: u32, target: u32) -> Value {
        let unchanged = Value::Symbol(head.clone());
        let (Ok(there), Ok(here)) = (self.operator_name(head, written), self.operator_name(head, target)) else {
            return unchanged;
        };
        match () {
            () if there == here => unchanged,
            () if modules::split(there.name()).is_some() => Value::Symbol(there),
            () => Value::Symbol(self.symbols.intern(&modules::full(modules::CORE, there.name()))),
        }
    }
}

fn unplaced(fault: Fault) -> Error {
    fault.at(Position::start(ANONYMOUS))
}
