use std::collections::HashMap;
use std::rc::Rc;

use crate::Interpreter;
use crate::analyzer::RESERVED;
use crate::builtins::Builtin;
use crate::error::ErrorKind;
use crate::printer::culprit;
use crate::reader::number;
use crate::value::Symbol;

pub(crate) const CORE: &str = "core";
pub(crate) const USER: &str = "user";
pub(crate) const OWN: &str = "#";

pub(crate) type Shorts = HashMap<String, Rc<str>>;

impl Interpreter {
    pub(crate) fn variable_name(&mut self, name: &Symbol, module: &str) -> Symbol {
        if split(name.name()).is_some() { name.clone() } else { self.qualify(name, module) }
    }

    pub(crate) fn operator_name(&mut self, name: &Symbol, module: &str) -> Symbol {
        match split(name.name()) {
            Some((CORE, plain)) if self.is_core(plain) => self.symbols.intern(plain),
            Some(_) => name.clone(),
            None if self.is_reserved(name.name()) => name.clone(),
            None => self.qualify(name, module),
        }
    }

    pub(crate) fn is_reserved(&self, name: &str) -> bool {
        RESERVED.contains(&name) || self.is_core(name)
    }

    fn is_core(&self, name: &str) -> bool {
        let sealed = |name| self.operators.is_sealed(name);
        Builtin::named(name).is_some() || self.symbols.find(name).is_some_and(sealed)
    }

    pub(crate) fn qualify(&mut self, name: &Symbol, module: &str) -> Symbol {
        if module == CORE || !self.symbols.holds(name) {
            return name.clone();
        }
        self.symbols.intern(&format!("{module}/{}", name.name()))
    }
}

pub(crate) fn split(name: &str) -> Option<(&str, &str)> {
    let mut splits = name.rmatch_indices('/').map(|(slash, _)| (&name[..slash], &name[slash + 1..]));
    splits.find(|(module, plain)| is_name(plain) && module.split('/').all(is_part))
}

pub(crate) fn is_name(name: &str) -> bool {
    !matches!(name, "" | "." | "true" | "false") && !name.starts_with([':', '#']) && number(name).is_none()
}

pub(crate) fn own(name: &str) -> Option<&str> {
    let plain = name.strip_prefix(OWN)?.strip_prefix('/')?;
    (is_name(plain) && split(plain).is_none()).then_some(plain)
}

pub(crate) fn last(module: &str) -> &str {
    module.rsplit_once('/').map_or(module, |(_, last)| last)
}

pub(crate) fn resolve(name: &str, from: &str) -> Result<String, ErrorKind> {
    let mut parts: Vec<&str> = Vec::new();
    let mut steps = name.split('/').peekable();
    if matches!(steps.peek(), Some(&("." | ".."))) {
        parts.extend(from.split('/'));
        parts.pop();
    }
    while let Some(step) = steps.next_if(|&step| matches!(step, "." | "..")) {
        if step == ".." && parts.pop().is_none() {
            return Err(ErrorKind::AboveRoot(culprit(name)));
        }
    }
    parts.extend(steps);
    let module = parts.join("/");
    check_module(&module)?;
    Ok(module)
}

pub(crate) fn check_module(module: &str) -> Result<(), ErrorKind> {
    if !module.split('/').all(is_part) {
        return Err(ErrorKind::NotAModule(culprit(module)));
    }
    if matches!(module, USER | CORE | "true" | "false") {
        return Err(ErrorKind::Reserved(culprit(module)));
    }
    Ok(())
}

pub(crate) fn is_part(part: &str) -> bool {
    part.starts_with(|first: char| first.is_ascii_lowercase())
        && part.chars().all(|next| matches!(next, 'a'..='z' | '0'..='9' | '-' | '_'))
}

pub(crate) fn plain<'n>(name: &'n str, module: &str) -> &'n str {
    name.strip_prefix(module).and_then(|rest| rest.strip_prefix('/')).unwrap_or(name)
}
