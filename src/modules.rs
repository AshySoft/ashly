use crate::Interpreter;
use crate::analyzer::RESERVED;
use crate::builtins::Builtin;
use crate::error::PRELUDE;
use crate::reader::number;
use crate::value::Symbol;

pub(crate) const CORE: &str = "core";
pub(crate) const USER: &str = "user";

impl Interpreter {
    pub(crate) fn module(source: u32) -> &'static str {
        if source == PRELUDE { CORE } else { USER }
    }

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

fn is_part(part: &str) -> bool {
    part.starts_with(|first: char| first.is_ascii_lowercase())
        && part.chars().all(|next| matches!(next, 'a'..='z' | '0'..='9' | '-' | '_'))
}

pub(crate) fn plain<'n>(name: &'n str, module: &str) -> &'n str {
    name.strip_prefix(module).and_then(|rest| rest.strip_prefix('/')).unwrap_or(name)
}
