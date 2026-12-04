use std::collections::HashMap;
use std::rc::Rc;

use crate::Interpreter;
use crate::analyzer::RESERVED;
use crate::builtins::{self, Builtin};
use crate::error::{Error, Fault, Position};
use crate::printer::culprit;
use crate::reader::number;
use crate::value::{Symbol, Value};

pub(crate) const CORE: &str = "ashly";
pub(crate) const USER: &str = "user";
pub(crate) const OS: &str = "ashly/os";
pub(crate) const RANDOM: &str = "ashly/random";
pub(crate) const BITS: &str = "ashly/bits";
pub(crate) const MATH: &str = "ashly/math";
pub(crate) const FILE: &str = "ashly/file";
pub(crate) const REGEX: &str = "ashly/regex";
pub(crate) const LIBRARY: [&str; 6] = [OS, RANDOM, BITS, MATH, FILE, REGEX];
pub(crate) const PACKAGES: &str = "pkg";
pub(crate) const OWN: &str = "#";
const DEVICES: [&str; 22] = [
    "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8", "com9", "lpt1", "lpt2",
    "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
];

#[derive(Default)]
pub(crate) struct Shorts {
    names: HashMap<String, Rc<str>>,
}

impl Shorts {
    pub(crate) fn of(own: &Rc<str>) -> Self {
        Self { names: HashMap::from([(OWN.to_owned(), Rc::clone(own))]) }
    }

    pub(crate) fn get(&self, short: &str) -> Option<&Rc<str>> {
        self.names.get(short)
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = (&String, &Rc<str>)> {
        self.names.iter()
    }

    pub(crate) fn give(&mut self, short: &str, module: &str) {
        self.names.insert(short.to_owned(), module.into());
    }
}

impl Interpreter {
    pub(crate) fn variable_name(&mut self, name: &Symbol, module: &str) -> Result<Symbol, Fault> {
        match split(name.name()) {
            Some(_) => Ok(name.clone()),
            None if name.is_interned() && builtins::constant(name.name()).is_some() => {
                Ok(self.symbols.intern(&full(CORE, name.name())))
            }
            None => self.qualify(name, module),
        }
    }

    pub(crate) fn operator_name(&mut self, name: &Symbol, source: u32) -> Result<Symbol, Fault> {
        match split(name.name()) {
            Some((CORE, plain)) if self.is_core(plain) || RESERVED.contains(&plain) => Ok(self.symbols.intern(plain)),
            Some(_) => Ok(name.clone()),
            None if !name.is_interned() => Ok(name.clone()),
            None if RESERVED.contains(&name.name()) && !self.module(source).shadows.contains(name.name()) => {
                Ok(name.clone())
            }
            None if self.is_core(name.name()) && !self.module(source).shadows.contains(name.name()) => Ok(name.clone()),
            None => {
                let module = Rc::clone(&self.module(source).name);
                self.qualify(name, &module)
            }
        }
    }

    pub(crate) fn constant(&self, name: &Symbol) -> Option<Value> {
        if let Some(value) = constant(name) {
            return Some(value);
        }
        if let Some((module, _)) = split(name.name())
            && let Some(module) = self.modules.iter().find(|known| *known.name == *module)
            && module.is_loading()
            && !module.constants.contains(name)
        {
            return None;
        }
        self.globals.get(name).cloned()
    }

    pub(crate) fn shown<'n>(&self, operator: &'n str, module: &str) -> &'n str {
        let plain = plain(operator, module);
        if RESERVED.contains(&plain) || self.is_core(plain) { operator } else { plain }
    }

    pub(crate) fn is_core(&self, name: &str) -> bool {
        let sealed = |name| self.operators.is_sealed(name);
        Builtin::named(name).is_some() || self.symbols.find(name).is_some_and(sealed)
    }

    pub(crate) fn qualify(&mut self, name: &Symbol, module: &str) -> Result<Symbol, Fault> {
        if plainly(name.name()).is_some() {
            return Err(Fault::NotPlain(culprit(name.name())));
        }
        if module == CORE || !self.symbols.holds(name) {
            return Ok(name.clone());
        }
        Ok(self.symbols.intern(&full(module, name.name())))
    }

    pub(crate) fn reaches(&self, name: &Symbol, source: u32) -> Result<(), Fault> {
        let written = name.name();
        let Some((module, _)) = split(written).or_else(|| short(written)) else { return Ok(()) };
        let core = module == CORE && written.starts_with("#/");
        if core || self.module(source).shorts.iter().any(|(_, named)| **named == *module) {
            return Ok(());
        }
        Err(Fault::NoModule(culprit(shown_module(module)), culprit(name.name())))
    }

    pub(crate) fn exposes(&self, name: &Symbol, source: u32) -> Result<bool, Fault> {
        let Some((module, _)) = split(name.name()) else { return Ok(true) };
        if module == CORE || *self.module(source).name == *module {
            return Ok(true);
        }
        let Some(target) = self.modules.iter().find(|known| *known.name == *module) else { return Ok(false) };
        if !target.loaded || target.is_loading() {
            return Ok(false);
        }
        if target.exports.contains(name) || !self.defines(name) {
            Ok(true)
        } else {
            Err(Fault::Private(culprit(name.name())))
        }
    }

    pub(crate) fn defines(&self, name: &Symbol) -> bool {
        self.operators.get(name).is_some() || self.globals.get(name).is_some() || self.symbols.names_type(name)
    }

    pub(crate) fn exposes_now(&self, name: &Symbol, source: u32) -> Result<(), Fault> {
        let Some((module, _)) = split(name.name()) else { return Ok(()) };
        if module == CORE || *self.module(source).name == *module {
            return Ok(());
        }
        match self.modules.iter().find(|known| *known.name == *module) {
            Some(target) if target.loaded && !target.exports.contains(name) && self.defines(name) => {
                Err(Fault::Private(culprit(name.name())))
            }
            _ => Ok(()),
        }
    }

    pub(crate) fn check_written(&mut self, form: &Value, at: Position, source: u32) -> Result<(), Error> {
        let later = self.waiting(form, at, source)?;
        self.deferred.extend(later);
        Ok(())
    }

    pub(crate) fn waiting(&self, form: &Value, at: Position, source: u32) -> Result<Vec<(Symbol, Position)>, Error> {
        let (mut pending, mut later) = (vec![(form, at)], Vec::new());
        while let Some((value, at)) = pending.pop() {
            match value {
                Value::Symbol(name) => match self.exposes(name, source) {
                    Ok(true) => {}
                    Ok(false) => later.push((name.clone(), at)),
                    Err(fault) => return Err(fault.at(at)),
                },
                Value::Cons(cell) | Value::Comma(cell) | Value::CommaAt(cell) => {
                    let at = cell.position().unwrap_or(at);
                    pending.extend([(&cell.first, at), (&cell.rest, at)]);
                }
                Value::Table(table) => {
                    pending.extend(table.entries().flat_map(|(key, value)| [(key, at), (value, at)]));
                }
                _ => {}
            }
        }
        Ok(later)
    }

    pub(crate) fn check_deferred(&mut self, module: &str) -> Result<(), Error> {
        let (now, later) = std::mem::take(&mut self.deferred)
            .into_iter()
            .partition(|(name, _): &(Symbol, Position)| split(name.name()).is_some_and(|(owner, _)| owner == module));
        self.deferred = later;
        let exports =
            &self.modules.iter().find(|known| *known.name == *module).expect("a loaded module is known").exports;
        match now.into_iter().find(|(name, _)| !exports.contains(name) && self.defines(name)) {
            Some((name, at)) => Err(Fault::Private(culprit(name.name())).at(at)),
            None => Ok(()),
        }
    }

    pub(crate) fn keep_promises(&mut self, source: u32) -> Result<(), Error> {
        let promised = std::mem::take(&mut self.module_mut(source).promised);
        for (name, at) in promised {
            if !self.defines(&name) {
                let shown = plain(name.name(), &self.module(source).name).to_owned();
                return Err(Fault::NotDefinedToExport(culprit(shown)).at(at));
            }
        }
        Ok(())
    }

    pub(crate) fn built_in(&self, name: &Symbol) -> Option<Builtin> {
        let builtin = name.builtin()?;
        (name.standard() == 0 || self.modules[name.standard()].loaded).then_some(builtin)
    }
}

pub(crate) fn full(module: &str, plain: &str) -> String {
    if module == CORE { format!("{OWN}/{plain}") } else { format!("{OWN}{module}/{plain}") }
}

pub(crate) fn split(name: &str) -> Option<(&str, &str)> {
    let rest = name.strip_prefix(OWN)?;
    if let Some(inner) = rest.strip_prefix('/') {
        return match plainly(inner) {
            Some((module, plain)) => Some((&rest[..=module.len()], plain)),
            None => is_name(inner).then_some((CORE, inner)),
        };
    }
    if rest.starts_with('{') {
        let (module, plain) = rest.rsplit_once("}/")?;
        return is_name(plain).then_some((&rest[..=module.len()], plain));
    }
    plainly(rest).filter(|&(module, _)| module != CORE)
}

fn plainly(name: &str) -> Option<(&str, &str)> {
    let mut splits = name.rmatch_indices('/').map(|(slash, _)| (&name[..slash], &name[slash + 1..]));
    splits.find(|(module, plain)| is_name(plain) && module.split('/').all(is_part))
}

pub(crate) fn is_builtin(module: &str) -> bool {
    module == CORE || module.strip_prefix(CORE).is_some_and(|rest| rest.starts_with('/'))
}

pub(crate) fn is_name(name: &str) -> bool {
    !matches!(name, "" | "." | "true" | "false") && !name.starts_with([':', '#']) && number(name).is_none()
}

pub(crate) fn plain_part(name: &str) -> &str {
    split(name).map_or(name, |(_, plain)| plain)
}

pub(crate) fn own(name: &str) -> Option<&str> {
    let plain = name.strip_prefix(OWN)?;
    let foreign = plain.starts_with(['/', '\\', '|']) && plain != "/";
    (is_name(plain) && !foreign && plainly(plain).is_none()).then_some(plain)
}

pub(crate) fn short(name: &str) -> Option<(&str, &str)> {
    name.strip_prefix(OWN).filter(|rest| !rest.starts_with('/')).and_then(plainly)
}

pub(crate) fn is_marked(token: &str) -> Option<bool> {
    let name = token.starts_with(OWN).then(|| token.to_lowercase())?;
    Some(own(&name).is_some() || split(&name).is_some() || short(&name).is_some())
}

pub(crate) fn is_part(part: &str) -> bool {
    part.starts_with(|first: char| first.is_ascii_lowercase())
        && part.chars().all(|next| matches!(next, 'a'..='z' | '0'..='9' | '-'))
}

pub(crate) fn path_parts(path: &str) -> Result<Vec<&str>, Fault> {
    let parts: Vec<&str> = path.split('/').collect();
    if !parts.iter().all(|part| is_part(part)) {
        return Err(Fault::NotAModule(culprit(path)));
    }
    if parts.iter().any(|part| DEVICES.contains(part)) {
        return Err(Fault::ReservedModule(culprit(path)));
    }
    Ok(parts)
}

pub fn shown_module(module: &str) -> &str {
    module.strip_prefix('{').and_then(|inner| inner.strip_suffix('}')).unwrap_or(module)
}

pub fn core_text(module: &str) -> Option<&'static str> {
    match module {
        CORE => Some(include_str!("ash/core.ash")),
        OS => Some(include_str!("ash/os.ash")),
        RANDOM => Some(include_str!("ash/random.ash")),
        REGEX => Some(include_str!("ash/regex.ash")),
        _ => None,
    }
}

pub(crate) fn is_built_in(module: &str) -> bool {
    builtins::STANDARD.iter().any(|standard| standard.module == module)
}

pub(crate) fn constant(variable: &Symbol) -> Option<Value> {
    match split(variable.name())? {
        (CORE, plain) => builtins::constant(plain),
        (module, plain) => builtins::standard_constant(module, plain),
    }
}

pub(crate) fn shown_variable<'n>(variable: &'n str, module: &str) -> &'n str {
    let plain = plain(variable, module);
    if builtins::constant(plain).is_some() { variable } else { plain }
}

fn plain<'n>(name: &'n str, module: &str) -> &'n str {
    split(name).filter(|&(whose, _)| whose == module).map_or(name, |(_, plain)| plain)
}
