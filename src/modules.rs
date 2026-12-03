use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use crate::Interpreter;
use crate::analyzer::RESERVED;
use crate::builtins::{self, Builtin};
use crate::error::{ANONYMOUS, Error, Fault, PROMPT, Position};
use crate::printer::culprit;
use crate::reader::number;
use crate::value::{Symbol, Value};

pub(crate) const CORE: &str = "/";
pub(crate) const USER: &str = "user";
pub(crate) const OS: &str = "/os";
pub(crate) const RANDOM: &str = "/random";
pub(crate) const BITS: &str = "/bits";
pub(crate) const MATH: &str = "/math";
pub(crate) const FILE: &str = "/file";
pub(crate) const REGEX: &str = "/regex";
pub(crate) const REPL: &str = "/repl";
pub(crate) const LIBRARY: [&str; 6] = [OS, RANDOM, BITS, MATH, FILE, REGEX];
pub(crate) const RECENT: [&str; 3] = ["value1", "value2", "value3"];
pub(crate) const HISTORY: &str = "history";
pub(crate) const OWN: &str = "#";
pub(crate) const SHARED: &str = "@";
const DEVICES: [&str; 22] = [
    "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8", "com9", "lpt1", "lpt2",
    "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
];

#[derive(Default)]
pub(crate) struct Shorts {
    names: HashMap<String, Rc<str>>,
    loaded: HashSet<Rc<str>>,
    reading: RefCell<HashSet<String>>,
    read: RefCell<HashSet<String>>,
}

pub(crate) enum Claim {
    Give,
    Keep,
}

impl Shorts {
    pub(crate) fn of(own: &Rc<str>) -> Self {
        Self { names: HashMap::from([(OWN.to_owned(), Rc::clone(own))]), ..Self::default() }
    }

    pub(crate) fn get(&self, short: &str) -> Option<&Rc<str>> {
        self.names.get(short)
    }

    pub(crate) fn read(&self, prefix: &str) -> Option<&Rc<str>> {
        self.reading.borrow_mut().insert(prefix.to_owned());
        self.names.get(prefix)
    }

    pub(crate) fn next_form(&self) {
        let reading = std::mem::take(&mut *self.reading.borrow_mut());
        self.read.borrow_mut().extend(reading);
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = (&String, &Rc<str>)> {
        self.names.iter()
    }

    pub(crate) fn has_loaded(&self, module: &str) -> bool {
        self.loaded.contains(module)
    }

    pub(crate) fn unread(&self) {
        self.reading.borrow_mut().clear();
        self.read.borrow_mut().clear();
    }

    pub(crate) fn claim(&self, nickname: &str, module: &str) -> Result<Claim, Fault> {
        match self.names.get(nickname) {
            Some(taken) if **taken == *module => Ok(Claim::Keep),
            Some(taken) => Err(Fault::NicknameTaken(culprit(nickname), taken.as_ref().to_owned())),
            None if self.read.borrow().contains(nickname) => Err(Fault::NicknameRead(culprit(nickname))),
            None => Ok(Claim::Give),
        }
    }

    pub(crate) fn loads(&mut self, module: &str) {
        self.loaded.insert(module.into());
    }

    pub(crate) fn give(&mut self, nickname: &str, module: &str) {
        self.names.insert(nickname.to_owned(), module.into());
    }
}

impl Interpreter {
    pub(crate) fn variable_name(&mut self, name: &Symbol, module: &str) -> Result<Symbol, Fault> {
        match split(name.name()) {
            Some((module, _)) => self.known(name, module),
            None if name.is_interned() && builtins::constant(name.name()).is_some() => {
                Ok(self.symbols.intern(&full(CORE, name.name())))
            }
            None => self.qualify(name, module),
        }
    }

    pub(crate) fn operator_name(&mut self, name: &Symbol, source: u32) -> Result<Symbol, Fault> {
        if let Some(repl) = self.repl_name(name, source, true) {
            return Ok(repl);
        }
        match split(name.name()) {
            Some((CORE, plain)) if self.is_core(plain) || RESERVED.contains(&plain) => Ok(self.symbols.intern(plain)),
            Some((module, _)) => self.known(name, module),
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

    pub(crate) fn repl_name(&self, name: &Symbol, source: u32, operator: bool) -> Option<Symbol> {
        if source & PROMPT == 0 || !name.is_interned() || split(name.name()).is_some() {
            return None;
        }
        let repl = self.symbols.find(&full(REPL, name.name()))?;
        let module = self.module(source);
        let held = |name: &Symbol| {
            if operator { self.operators.get(name).is_some() } else { self.globals.get(name).is_some() }
        };
        let defined = |own: &Symbol| {
            held(own) || if operator { module.operators.contains(own) } else { module.constants.contains(own) }
        };
        if self.symbols.find(&full(&module.name, name.name())).is_some_and(defined) {
            return None;
        }
        held(repl).then(|| repl.clone())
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
        if shortened(name.name()).is_some() {
            return Err(Fault::NotPlain(culprit(name.name())));
        }
        if module == CORE || !self.symbols.holds(name) {
            return Ok(name.clone());
        }
        Ok(self.symbols.intern(&full(module, name.name())))
    }

    pub(crate) fn reaches(&self, name: &Symbol, source: u32) -> Result<(), Fault> {
        let Some((module, _)) = split(name.name()) else { return Ok(()) };
        self.may_name(&self.module(source).name, module)?;
        if module == CORE || !module.starts_with('/') || (module == REPL && source & PROMPT != 0) {
            return Ok(());
        }
        if self.module(source).shorts.has_loaded(module) {
            return Ok(());
        }
        Err(Fault::Unloaded(culprit(module), culprit(name.name())))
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

    fn defines(&self, name: &Symbol) -> bool {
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

    pub(crate) fn holds(&self, module: &str) -> bool {
        self.modules.iter().any(|known| *known.name == *module)
    }

    fn known(&self, name: &Symbol, module: &str) -> Result<Symbol, Fault> {
        no_device(module)?;
        if self.holds(module) || (!is_standard(module) && self.found(module).is_ok_and(|path| path.is_file())) {
            return Ok(name.clone());
        }
        Err(Fault::NoModule(culprit(module), culprit(name.name())))
    }

    pub(crate) fn may_name(&self, writer: &str, module: &str) -> Result<(), Fault> {
        if is_standard(writer) && !is_standard(module) {
            return Err(Fault::NamesOther(culprit(module)));
        }
        let shared = module.starts_with(SHARED);
        if writer.starts_with(SHARED) && !shared && !is_standard(module) {
            return Err(Fault::NamesPlain(culprit(module)));
        }
        if shared && self.shared.is_none() {
            return Err(Fault::NoShared(culprit(module)));
        }
        Ok(())
    }
}

pub(crate) fn full(module: &str, plain: &str) -> String {
    let slash = if module == CORE { "" } else { "/" };
    format!("{OWN}{module}{slash}{plain}")
}

pub(crate) fn split(name: &str) -> Option<(&str, &str)> {
    let rest = name.strip_prefix(OWN)?;
    let Some(inner) = rest.strip_prefix(CORE) else { return shortened(rest) };
    match plainly(inner) {
        Some((module, plain)) => Some((&rest[..=module.len()], plain)),
        None => is_name(inner).then_some((CORE, inner)),
    }
}

fn shortened(name: &str) -> Option<(&str, &str)> {
    let Some(inner) = name.strip_prefix(SHARED) else { return plainly(name) };
    plainly(inner).map(|(module, plain)| (&name[..=module.len()], plain))
}

fn plainly(name: &str) -> Option<(&str, &str)> {
    let mut splits = name.rmatch_indices('/').map(|(slash, _)| (&name[..slash], &name[slash + 1..]));
    splits.find(|(module, plain)| is_name(plain) && module.split('/').all(is_part))
}

pub(crate) fn is_shared(module: &str) -> bool {
    module.strip_prefix(SHARED).is_some_and(is_module)
}

pub(crate) fn is_standard(module: &str) -> bool {
    module.starts_with(CORE)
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
    (is_name(plain) && !foreign && !is_relative(plain) && split(name).is_none()).then_some(plain)
}

pub(crate) fn is_marked(token: &str) -> Option<bool> {
    let name = token.starts_with(OWN).then(|| token.to_lowercase())?;
    Some(own(&name).is_some() || split(&name).is_some())
}

pub(crate) fn is_relative(name: &str) -> bool {
    name.starts_with("./") || name.starts_with("../")
}

pub(crate) fn resolve(name: &str, from: &str) -> Result<String, Fault> {
    let mark = [CORE, SHARED].into_iter().find(|&mark| from.starts_with(mark)).unwrap_or_default();
    let mut parts: Vec<&str> = from[mark.len()..].split('/').collect();
    parts.pop();
    let mut steps = name.split('/').peekable();
    while let Some(step) = steps.next_if(|&step| matches!(step, "." | "..")) {
        if step == ".." && parts.pop().is_none() {
            let above =
                if mark == SHARED { Fault::AboveShared(culprit(name)) } else { Fault::AboveRoot(culprit(name)) };
            return Err(above);
        }
    }
    parts.extend(steps);
    let module = parts.join("/");
    if is_module(&module) { Ok(format!("{mark}{module}")) } else { Err(Fault::NotAModule(culprit(name))) }
}

pub fn check_module(module: &str) -> Result<(), Error> {
    module_named(module).map_err(|fault| fault.at(Position::start(ANONYMOUS)))
}

pub(crate) fn module_named(module: &str) -> Result<(), Fault> {
    if module == USER || module.starts_with('/') {
        return Err(Fault::ReservedModule(culprit(module)));
    }
    if !is_module(module) {
        return Err(Fault::NotAModule(culprit(module)));
    }
    no_device(module)
}

pub(crate) fn no_device(module: &str) -> Result<(), Fault> {
    let mut parts = module.strip_prefix(SHARED).unwrap_or(module).split('/');
    if parts.any(|part| DEVICES.contains(&part)) { Err(Fault::ReservedModule(culprit(module))) } else { Ok(()) }
}

fn is_module(name: &str) -> bool {
    name.split('/').all(is_part)
}

pub(crate) fn is_part(part: &str) -> bool {
    part.starts_with(|first: char| first.is_ascii_lowercase())
        && part.chars().all(|next| matches!(next, 'a'..='z' | '0'..='9' | '-' | '_'))
}

pub fn core_text(module: &str) -> Option<&'static str> {
    match module {
        CORE => Some(include_str!("ash/core.ash")),
        REPL => Some(include_str!("ash/internal/repl.ash")),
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
