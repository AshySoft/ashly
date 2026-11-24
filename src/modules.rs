use std::collections::HashMap;
use std::rc::Rc;

use crate::Interpreter;
use crate::analyzer::RESERVED;
use crate::builtins::{self, Builtin};
use crate::error::ErrorKind;
use crate::printer::culprit;
use crate::reader::number;
use crate::value::{Symbol, Value};

pub(crate) const CORE: &str = "/core";
pub(crate) const USER: &str = "/user";
pub(crate) const OWN: &str = "#";

pub(crate) type Shorts = HashMap<String, Rc<str>>;

impl Interpreter {
    pub(crate) fn variable_name(&mut self, name: &Symbol, module: &str) -> Result<Symbol, ErrorKind> {
        match split(name.name()) {
            Some(_) => Ok(name.clone()),
            None if builtins::constant(name.name()).is_some() => {
                Ok(self.symbols.intern(&format!("{CORE}/{}", name.name())))
            }
            None => self.qualify(name, module),
        }
    }

    pub(crate) fn operator_name(&mut self, name: &Symbol, module: &str) -> Result<Symbol, ErrorKind> {
        match split(name.name()) {
            Some((CORE, plain)) if self.is_core(plain) => Ok(self.symbols.intern(plain)),
            Some(_) => Ok(name.clone()),
            None if self.is_reserved(name.name()) => Ok(name.clone()),
            None => self.qualify(name, module),
        }
    }

    pub(crate) fn is_reserved(&self, name: &str) -> bool {
        RESERVED.contains(&name) || self.is_core(name)
    }

    pub(crate) fn shown<'n>(&self, operator: &'n str, module: &str) -> &'n str {
        let plain = plain(operator, module);
        if self.is_reserved(plain) { operator } else { plain }
    }

    fn is_core(&self, name: &str) -> bool {
        let sealed = |name| self.operators.is_sealed(name);
        Builtin::named(name).is_some() || self.symbols.find(name).is_some_and(sealed)
    }

    pub(crate) fn qualify(&mut self, name: &Symbol, module: &str) -> Result<Symbol, ErrorKind> {
        if let Some((short, _)) = shortened(name.name()) {
            return Err(ErrorKind::NotLoaded(culprit(short), culprit(name.name())));
        }
        if module == CORE || !self.symbols.holds(name) {
            return Ok(name.clone());
        }
        Ok(self.symbols.intern(&format!("{module}/{}", name.name())))
    }
}

pub(crate) fn split(name: &str) -> Option<(&str, &str)> {
    let (module, plain) = shortened(name.strip_prefix('/')?)?;
    Some((&name[..=module.len()], plain))
}

pub(crate) fn shortened(name: &str) -> Option<(&str, &str)> {
    let mut splits = name.rmatch_indices('/').map(|(slash, _)| (&name[..slash], &name[slash + 1..]));
    splits.find(|(module, plain)| is_name(plain) && module.split('/').all(is_part))
}

pub(crate) fn is_name(name: &str) -> bool {
    !matches!(name, "" | "." | "true" | "false") && !name.starts_with([':', '#']) && number(name).is_none()
}

pub(crate) fn own(name: &str) -> Option<&str> {
    let plain = name.strip_prefix(OWN)?.strip_prefix('/')?;
    (is_name(plain) && split(plain).is_none() && shortened(plain).is_none()).then_some(plain)
}

pub(crate) fn last(module: &str) -> &str {
    module.rsplit_once('/').map_or(module, |(_, last)| last)
}

pub(crate) fn is_relative(name: &str) -> bool {
    name.starts_with("./") || name.starts_with("../")
}

pub(crate) fn resolve(name: &str, from: &str) -> Result<String, ErrorKind> {
    let mut parts: Vec<&str> = from.split('/').collect();
    parts.pop();
    let mut steps = name.split('/').peekable();
    while let Some(step) = steps.next_if(|&step| matches!(step, "." | "..")) {
        if step == ".." {
            parts.pop();
        }
        if parts.is_empty() {
            return Err(ErrorKind::AboveRoot(culprit(name)));
        }
    }
    parts.extend(steps);
    let module = parts.join("/");
    if is_module(&module) { Ok(module) } else { Err(ErrorKind::NotAModule(culprit(name))) }
}

pub fn check_module(module: &str) -> Result<(), ErrorKind> {
    if matches!(module, USER | CORE) {
        return Err(ErrorKind::Reserved(culprit(module)));
    }
    if is_module(module) {
        return Ok(());
    }
    let unrooted = module.split('/').all(is_part);
    Err(if unrooted { ErrorKind::NoSlash(culprit(module)) } else { ErrorKind::NotAModule(culprit(module)) })
}

fn is_module(name: &str) -> bool {
    name.strip_prefix('/').is_some_and(|parts| parts.split('/').all(is_part))
}

pub(crate) fn is_part(part: &str) -> bool {
    part.starts_with(|first: char| first.is_ascii_lowercase())
        && part.chars().all(|next| matches!(next, 'a'..='z' | '0'..='9' | '-' | '_'))
}

pub(crate) fn constant(variable: &Symbol) -> Option<Value> {
    builtins::constant(variable.name().strip_prefix(CORE)?.strip_prefix('/')?)
}

pub(crate) fn shown_variable<'n>(variable: &'n str, module: &str) -> &'n str {
    let plain = plain(variable, module);
    if builtins::constant(plain).is_some() { variable } else { plain }
}

fn plain<'n>(name: &'n str, module: &str) -> &'n str {
    name.strip_prefix(module).and_then(|rest| rest.strip_prefix('/')).unwrap_or(name)
}
