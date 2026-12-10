mod analyzer;
mod append;
mod bits;
mod budget;
mod builtins;
mod bytes;
mod change;
mod code;
mod collector;
mod compiler;
mod compression;
mod csv;
mod debugger;
mod embedding;
mod encodings;
mod error;
mod files;
mod format;
mod formats;
mod gathered;
mod globals;
mod grants;
mod groups;
mod hash;
mod hashes;
mod host;
mod http;
mod inspect;
mod json;
mod lanes;
mod lint;
mod liveness;
mod made;
mod mappings;
mod methods;
mod modules;
mod net;
mod numbers;
mod outline;
mod outside;
mod path;
mod pathnames;
mod places;
mod printer;
mod process;
mod profile;
mod reader;
mod readers;
mod real;
mod record;
mod regex;
mod sets;
mod sleep;
mod sort;
mod stack;
mod stamps;
mod standard;
mod stickers;
mod strings;
mod system;
mod table;
#[cfg(test)]
mod tests;
mod text;
#[cfg(feature = "tls")]
mod tls;
mod toml;
mod tracing;
mod urandom;
mod url;
mod value;
mod vector;
mod vm;
mod walk;
mod writing;
mod yaml;

pub use debugger::{DebugFrame, DebugVariable, Restart};
pub use embedding::{Arguments, HostValue, Raised};
pub use error::{Error, ErrorKind, Frame, Position};
pub use grants::Grants;
pub use host::{Entered, Origin, Signatures};
pub use inspect::{Inspection, Line, Opens, Part};
pub use lint::Warning;
pub use modules::{BUILTIN_MODULES, core_text, shown_module};
pub use outline::top_level_forms;
pub use outside::Temporaries;
pub use places::{data_dir, module_path};
pub use printer::Shown;
pub use profile::{ProfileReport, ProfiledFunction};
pub use standard::{Input, StandardStream, Terminal};
pub use stickers::{Recorded, StickerCount, StickerRecording};
pub use tracing::{TraceEnd, TraceEntry};

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::env;
use std::ffi::OsString;
use std::fmt::{self, Debug, Formatter};
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Instant;
use std::{iter, mem};

use analyzer::{Analyzer, IGNORED, Node, RESERVED};
use budget::{Budget, Spending};
use code::{Cell, Code, Names};
use compiler::Compiler;
use error::{ANONYMOUS, CORE_SOURCE, Fault, PROMPT};
use files::{Module, Unit};
use globals::Globals;
use hash::ByAddress;
use host::{Defining, Definition};
use lint::Warned;
use modules::{
    BASE64, BITS, BYTES, CORE, CSV, DECIMAL, DEFLATE, FILE, GZIP, HASH, HEX, HTTP, JSON, MATH, NET, OS, PROCESS,
    PROPERTY, RANDOM, REGEX, STATS, TIME, TOML, URL, USER, WEBSOCKET, YAML, ZLIB, ZSTD,
};
use outside::Outside;
use places::ModulePath;
use printer::{QUOTA, Viewing};
use reader::Reader;
use value::{CORE_HOME, Function, Inside, Symbol, Symbols, Value};
use vm::{Carried, Machine};

type Output = Box<dyn FnMut(&str)>;

const CAUGHT_KEYS: [&str; 9] =
    ["kind", "message", "place", "frames", "function", "tail-called", "times", "data", "status"];

struct Printed {
    into: Output,
    screen: bool,
}

pub struct Interpreter {
    symbols: Symbols,
    globals: Globals<Value>,
    operators: Globals<Rc<Function>>,
    macros: HashMap<Symbol, Rc<Function>>,
    candidates: HashMap<*const Cell, Weak<Cell>, ByAddress>,
    modules: Vec<Module>,
    paths: Vec<Arc<str>>,
    machine: Machine,
    finished: Option<Value>,
    stop: Arc<AtomicBool>,
    budget: Rc<Budget>,
    disassembly: Option<Output>,
    output: Option<Printed>,
    errors: Option<Printed>,
    left: Option<usize>,
    depth_limit: usize,
    fast_depth: usize,
    debugging: Option<Box<debugger::Debugging>>,
    tracing: Option<Box<tracing::Tracing>>,
    sticking: Option<Box<stickers::Sticking>>,
    stickers: Option<Box<stickers::Stickers>>,
    profile: Option<Box<profile::Profile>>,
    core_frames: bool,
    caught_keys: [Value; 9],
    carried: RefCell<Carried>,
    dispatch: u64,
    outside: Outside,
    allowed: Vec<&'static str>,
    prompt: usize,
    entering: bool,
    history: Option<Vec<Value>>,
    recent: [Value; 3],
    unit: Unit,
    definitions: HashMap<Symbol, Vec<Definition>>,
    entered: Option<Vec<Entered>>,
    defining: Option<Defining>,
    end: Symbol,
    id: u64,
    warned: Option<Vec<Warned>>,
    lints: bool,
}

impl Interpreter {
    pub fn new(depth_limit: usize) -> Self {
        let stop: Arc<AtomicBool> = Arc::default();
        let id = embedding::interpreter_id();
        let mut symbols = Symbols::default();
        let caught_keys = CAUGHT_KEYS.map(|key| Value::Keyword(symbols.keyword(key)));
        let mut interpreter = Self {
            symbols,
            globals: Globals::new(),
            operators: Globals::new(),
            macros: HashMap::new(),
            candidates: HashMap::default(),
            modules: Vec::new(),
            paths: Vec::new(),
            machine: Machine::default(),
            finished: None,
            stop: Arc::clone(&stop),
            budget: Budget::new(Arc::clone(&stop)),
            disassembly: None,
            output: None,
            errors: None,
            left: Some(QUOTA),
            depth_limit,
            fast_depth: depth_limit,
            debugging: None,
            tracing: None,
            sticking: None,
            stickers: None,
            profile: None,
            core_frames: false,
            caught_keys,
            carried: RefCell::default(),
            dispatch: 0,
            outside: Outside::new(stop, id),
            allowed: Vec::new(),
            prompt: 0,
            entering: false,
            history: None,
            recent: [Value::Empty, Value::Empty, Value::Empty],
            unit: Unit::default(),
            definitions: HashMap::new(),
            entered: None,
            defining: None,
            end: Symbol::fresh("end"),
            id,
            warned: None,
            lints: false,
        };
        for module in [
            USER, CORE, OS, RANDOM, BITS, MATH, FILE, REGEX, NET, URL, HTTP, WEBSOCKET, PROCESS, PROPERTY, JSON, CSV,
            TIME, TOML, YAML, BASE64, HEX, BYTES, HASH, GZIP, ZLIB, DEFLATE, ZSTD, DECIMAL, STATS,
        ] {
            interpreter.add_module(module, Arc::default());
        }
        interpreter.modules[0].loaded = true;
        interpreter.outside.runner_dir = env::current_dir().ok();
        interpreter.symbols.name_types();
        interpreter.export_built_ins();
        interpreter
            .load_source(CORE_SOURCE, modules::core_text(CORE).expect("core is compiled in"), false)
            .expect("core loads");
        interpreter.modules[CORE_HOME].loaded = true;
        interpreter.symbols.recount();
        interpreter
    }

    fn export_built_ins(&mut self) {
        let core =
            builtins::CORE.iter().map(|&(name, _)| name).chain(builtins::CONSTANTS.iter().map(|&(name, _)| name));
        let core = core.chain(RESERVED).chain([IGNORED, reader::DOTS]).map(|name| self.symbols.core(name)).collect();
        self.modules[CORE_HOME].exports = core;
        for standard in &builtins::STANDARD {
            self.modules[standard.home].exports = self.built_in_exports(standard.home);
        }
    }

    fn built_in_exports(&mut self, home: usize) -> HashSet<Symbol> {
        let Some(standard) = builtins::STANDARD.iter().find(|standard| standard.home == home) else {
            return HashSet::new();
        };
        let names =
            standard.names.iter().map(|&(name, _)| name).chain(standard.constants.iter().map(|&(name, _)| name));
        names.map(|name| self.symbols.intern(home, name)).collect()
    }

    pub fn stop_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.stop)
    }

    pub fn temporaries(&self) -> Temporaries {
        self.outside.temporaries.clone()
    }

    pub fn set_steps(&mut self, steps: Option<u64>) {
        self.budget.set_steps(steps);
    }

    pub fn steps_left(&self) -> Option<u64> {
        self.budget.steps_left()
    }

    pub fn set_deadline(&mut self, deadline: Option<Instant>) {
        self.budget.set_deadline(deadline);
    }

    pub fn set_grants(&mut self, grants: &Grants) {
        self.outside.reach.set(grants);
    }

    pub fn set_module_path(&mut self, directory: Option<PathBuf>) {
        let working = self.outside.runner_dir.clone().unwrap_or_default();
        self.outside.module_path =
            directory.map(|given| ModulePath { whole: places::absolute(&given, &working), given });
    }

    pub fn pass_arguments(&mut self, arguments: impl IntoIterator<Item: Into<OsString>>) {
        self.outside.pass(arguments.into_iter().map(Into::into));
    }

    pub fn disassemble(&mut self, into: impl FnMut(&str) + 'static) {
        self.disassembly = Some(Box::new(into));
    }

    pub fn print(&mut self, into: impl FnMut(&str) + 'static) {
        self.output = Some(Printed { into: Box::new(into), screen: false });
    }

    pub fn print_on_screen(&mut self, into: impl FnMut(&str) + 'static) {
        self.output = Some(Printed { into: Box::new(into), screen: true });
    }

    pub fn print_errors(&mut self, into: impl FnMut(&str) + 'static) {
        self.errors = Some(Printed { into: Box::new(into), screen: false });
    }

    pub fn print_errors_on_screen(&mut self, into: impl FnMut(&str) + 'static) {
        self.errors = Some(Printed { into: Box::new(into), screen: true });
    }

    pub fn read_input_from(&mut self, input: impl Input + 'static) {
        self.outside.input = Some(Box::new(input));
    }

    pub fn answer_terminals(&mut self, answer: impl Fn(StandardStream) -> Option<Terminal> + 'static) {
        self.outside.terminals = Some(Box::new(answer));
    }

    pub fn read(&mut self, text: &str) -> Result<Vec<HostValue>, Error> {
        let source = self.prompt_source();
        let mut reader = Reader::new(text, source).keeping_history(self.history.is_some());
        let _viewing = Viewing::new(Some(self.view(source)));
        let forms = iter::from_fn(|| reader.form(&mut self.symbols, &self.modules).transpose());
        let forms: Result<Vec<Value>, Error> = forms.map(|form| Ok(form?.1)).collect();
        self.collect_cycles();
        Ok(forms?.into_iter().map(|form| self.given_in(form, source)).collect())
    }

    pub fn load(&mut self, text: &str) -> Result<HostValue, Error> {
        self.begin();
        self.load_source(ANONYMOUS, text, false).map(|value| self.given_in(value, ANONYMOUS))
    }

    pub fn load_entry(&mut self, text: &str) -> Result<HostValue, Error> {
        self.begin();
        self.entering = true;
        let entered = self.load_source(self.prompt_source(), text, false);
        self.entering = false;
        if let Ok(value) = &entered {
            self.remember_entry(value);
        }
        entered.map(|value| self.given_in(value, self.prompt_source()))
    }

    pub fn show_core_frames(&mut self) {
        self.core_frames = true;
    }

    pub fn keep_history(&mut self) {
        self.history.get_or_insert_with(Vec::new);
    }

    pub fn history_len(&self) -> usize {
        self.history.as_ref().map_or(0, Vec::len)
    }

    pub fn clear_history(&mut self) {
        if let Some(history) = &mut self.history {
            history.clear();
        }
        self.recent = [Value::Empty, Value::Empty, Value::Empty];
    }

    pub fn history_value(&self, number: usize) -> Option<HostValue> {
        let value = self.historic(number)?.clone();
        Some(self.given_in(value, self.prompt_source()))
    }

    pub fn keep_value(&mut self, value: &HostValue) -> Result<usize, Error> {
        let value = self.taken(value)?;
        self.remember_entry(&value);
        Ok(self.history_len().saturating_sub(1))
    }

    pub fn error_value(&mut self, error: &Error) -> HostValue {
        let (table, _) = self.error_table(error);
        self.given_in(table, self.prompt_source())
    }

    pub(crate) fn historic(&self, number: usize) -> Option<&Value> {
        self.history.as_ref()?.get(number)
    }

    pub(crate) fn recent(&self, nth: usize) -> Option<&Value> {
        self.recent.get(nth.checked_sub(1)?)
    }

    fn remember_entry(&mut self, value: &Value) {
        if let Some(history) = &mut self.history {
            history.push(value.clone());
        }
        self.recent.rotate_right(1);
        self.recent[0] = value.clone();
    }

    pub fn prompt_module(&self) -> &str {
        &self.modules[self.prompt].name
    }

    pub(crate) fn prompt_source(&self) -> u32 {
        u32::try_from(self.prompt).expect("an interpreter loads fewer than 2^31 modules") | PROMPT
    }

    pub fn load_file(&mut self, path: impl AsRef<Path>, text: &str) -> Result<HostValue, Error> {
        let module = self.module_of(&path);
        self.begin();
        let source = self.source(&module, Some(files::slashed(path.as_ref())));
        self.open(source);
        let loaded = self.load_source(source, text, true)?;
        self.forget_parts(source);
        self.module_mut(source).finish();
        self.finished(source);
        Ok(self.given_in(loaded, source))
    }

    pub(crate) fn load_source(&mut self, source: u32, text: &str, file: bool) -> Result<Value, Error> {
        let loaded = self.load_forms(source, text, 0, file).map_err(|error| error.placed(&self.paths));
        self.returned();
        loaded
    }

    pub(crate) fn returned(&mut self) {
        self.outside.close();
        self.collect_cycles();
    }

    fn load_forms(&mut self, source: u32, text: &str, depth: usize, file: bool) -> Result<Value, Error> {
        let reader = Reader::new(text, source).keeping_history(self.history.is_some());
        self.load_read(if file { reader.past_shebang().whole() } else { reader }, source, depth)
    }

    fn load_read(&mut self, reader: Reader, source: u32, depth: usize) -> Result<Value, Error> {
        let outer = mem::take(&mut self.unit);
        if depth > 0 {
            let loaded = self.load_unit(reader.streaming(), source, depth);
            self.unit = outer;
            return loaded;
        }
        let (reader, stuck) = match self.start_sticking() {
            Some((places, stuck)) => (reader.marking(places), Some(stuck)),
            None => (reader, None),
        };
        let unstuck = if stuck.is_none() { self.sticking.take() } else { None };
        let loaded = self.load_unit(reader.streaming(), source, depth);
        match stuck {
            Some(stuck) => self.end_sticking(stuck),
            None => self.sticking = unstuck,
        }
        self.unit = outer;
        loaded
    }

    fn load_unit(&mut self, mut reader: Reader, mut source: u32, depth: usize) -> Result<Value, Error> {
        let _spending = Spending::new(&self.budget);
        let mut last = None;
        let recording = depth == 0 && self.entered.is_some() && !error::is_core(source);
        if recording {
            self.defining = None;
        }
        loop {
            let _viewing = Viewing::new(Some(self.view(source)));
            let Some((at, form)) = reader.form(&mut self.symbols, &self.modules)? else { break };
            if depth == 0
                && let Some(sticking) = &mut self.sticking
            {
                sticking.find(reader.found.drain(..), &form);
            }
            if recording {
                self.defining.get_or_insert_with(Defining::default).home = error::home(source);
            }
            last = Some(Analyzer::new(self, source, depth).top_level(&form, at).map_err(|error| *error)?);
            if recording && !reader.is_within() {
                self.entered_form(at, reader.position(), source);
            }
            if self.entering && depth == 0 && !reader.is_within() && source != self.prompt_source() {
                self.keep_promises(source)?;
                source = self.prompt_source();
                reader.move_to(source);
            }
        }
        let _viewing = Viewing::new(Some(self.view(source)));
        if reader.is_whole() && self.warned.is_some() && !error::is_core(source) {
            for (name, at) in mem::take(&mut self.unit.required) {
                if !reader.prefixes.contains(&name) {
                    self.warn_at(at, &lint::Lint::UnusedRequire(name));
                }
            }
        }
        self.keep_promises(source)?;
        last.ok_or_else(|| Fault::NoForms.at(Position::start(source)))
    }

    pub(crate) fn compile(&mut self, node: &Node) -> Rc<Code> {
        let code = Compiler::top_level(self, node);
        if let Some(disassembly) = &mut self.disassembly {
            let names = Names { globals: &self.globals.names, operators: &self.operators.names, paths: &self.paths };
            let mut listing = String::new();
            code.disassemble("top level", &names, &mut listing);
            disassembly(&listing);
        }
        code
    }
}

impl Debug for Interpreter {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let loaded: Vec<&str> =
            self.modules.iter().filter(|module| module.loaded).map(|module| &*module.name).collect();
        let path = self.outside.module_path.as_ref().map(|root| &root.given);
        f.debug_struct("Interpreter").field("module_path", &path).field("modules", &loaded).finish_non_exhaustive()
    }
}

impl Drop for Interpreter {
    fn drop(&mut self) {
        self.globals.clear();
        for function in self.operators.values.iter().flatten() {
            function.global().inside.replace(Inside::Nothing);
        }
        self.operators.clear();
        self.collect_cycles();
    }
}
