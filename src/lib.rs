mod analyzer;
mod append;
mod bits;
mod builtins;
mod change;
mod code;
mod collector;
mod compiler;
mod embedding;
mod error;
mod files;
mod globals;
mod groups;
mod hash;
mod host;
mod lanes;
mod liveness;
mod mappings;
mod methods;
mod modules;
mod numbers;
mod outside;
mod path;
mod places;
mod printer;
mod reader;
mod real;
mod record;
mod regex;
mod sleep;
mod sort;
mod stack;
mod strings;
mod system;
mod table;
#[cfg(test)]
mod tests;
mod urandom;
mod value;
mod vector;
mod vm;
mod walk;

pub use embedding::{Arguments, HostValue, Raised};
pub use error::{Error, ErrorKind, Position};
pub use host::{Origin, Signatures};
pub use modules::{core_text, shown_module};
pub use places::{data_dir, module_path};
pub use printer::Shown;

use std::collections::HashMap;
use std::env;
use std::ffi::OsString;
use std::fmt::{self, Debug, Formatter};
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::{iter, mem};

use analyzer::{Analyzer, Node};
use code::{Cell, Code, Names};
use compiler::Compiler;
use error::{ANONYMOUS, CORE_SOURCE, Fault, PROMPT, home};
use files::{Module, Unit};
use globals::Globals;
use hash::ByAddress;
use host::Definition;
use methods::Methods;
use modules::{BITS, CORE, FILE, MATH, OS, RANDOM, REGEX, USER};
use outside::Outside;
use places::ModulePath;
use printer::QUOTA;
use reader::Reader;
use value::{Function, Symbol, Symbols, Value};
use vm::Machine;

type Output = Box<dyn FnMut(&str)>;

#[derive(Clone, Copy)]
enum Printing {
    Whole,
    Shown(usize),
    Cut,
}

pub(crate) enum Operator {
    Function(Rc<Function>),
    Macro(Rc<Function>),
    Methods(Box<Methods>),
}

pub struct Interpreter {
    symbols: Symbols,
    globals: Globals<Value>,
    operators: Globals<Operator>,
    candidates: HashMap<*const Cell, Weak<Cell>, ByAddress>,
    refused: Option<String>,
    modules: Vec<Module>,
    paths: Vec<Arc<str>>,
    machine: Machine,
    finished: Option<Value>,
    stop: Arc<AtomicBool>,
    expanding: Option<u32>,
    disassembly: Option<Output>,
    output: Option<Output>,
    printing: Printing,
    depth_limit: usize,
    dispatch: u64,
    outside: Outside,
    allowed: Option<Vec<&'static str>>,
    prompt: usize,
    entering: bool,
    history: Option<Vec<Value>>,
    recent: [Value; 3],
    unit: Unit,
    definitions: HashMap<Symbol, Vec<Definition>>,
    deferred: Vec<(Symbol, Position)>,
    end: Symbol,
    id: u64,
}

impl Interpreter {
    pub fn new(depth_limit: usize) -> Self {
        let stop: Arc<AtomicBool> = Arc::default();
        let id = embedding::interpreter_id();
        let mut interpreter = Self {
            symbols: Symbols::default(),
            globals: Globals::new(),
            operators: Globals::new(),
            candidates: HashMap::default(),
            refused: None,
            modules: [USER, CORE, OS, RANDOM, BITS, MATH, FILE, REGEX].map(Module::new).into(),
            paths: vec![Arc::default(); 8],
            machine: Machine::default(),
            finished: None,
            stop: Arc::clone(&stop),
            expanding: None,
            disassembly: None,
            output: None,
            printing: Printing::Whole,
            depth_limit,
            dispatch: 0,
            outside: Outside::new(stop, id),
            allowed: None,
            prompt: 0,
            entering: false,
            history: None,
            recent: [Value::Empty, Value::Empty, Value::Empty],
            unit: Unit::default(),
            definitions: HashMap::new(),
            deferred: Vec::new(),
            end: Symbol::fresh("end"),
            id,
        };
        interpreter.modules[0].loaded = true;
        interpreter.outside.runner_dir = env::current_dir().ok();
        interpreter.default_module_path(module_path(env::var_os(places::VARIABLE)));
        interpreter.symbols.name_types();
        interpreter
            .load_source(CORE_SOURCE, modules::core_text(CORE).expect("core is compiled in"))
            .expect("core loads");
        interpreter.modules[home(CORE_SOURCE)].loaded = true;
        interpreter.operators.seal();
        interpreter.symbols.recount();
        interpreter
    }

    pub fn stop_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.stop)
    }

    pub(crate) fn default_module_path(&mut self, chain: Result<Option<PathBuf>, String>) {
        let refused = chain.as_ref().err().cloned();
        self.set_module_path(chain.unwrap_or_default());
        self.refused = refused;
    }

    pub fn set_module_path(&mut self, directory: Option<PathBuf>) {
        self.refused = None;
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
        self.output = Some(Box::new(into));
        self.printing = Printing::Whole;
    }

    pub fn print_on_screen(&mut self, into: impl FnMut(&str) + 'static) {
        self.output = Some(Box::new(into));
        self.printing = Printing::Shown(QUOTA);
    }

    pub fn read(&mut self, text: &str) -> Result<Vec<HostValue>, Error> {
        let mut reader = Reader::new(text, self.prompt_source()).keeping_history(self.history.is_some());
        let shorts = &self.modules[self.prompt].shorts;
        let forms = iter::from_fn(|| reader.form(&mut self.symbols, shorts).transpose());
        let forms: Result<Vec<Value>, Error> = forms.map(|form| Ok(form?.1)).collect();
        self.collect_cycles();
        Ok(forms?.into_iter().map(|form| self.given(form)).collect())
    }

    pub fn load(&mut self, text: &str) -> Result<HostValue, Error> {
        self.begin();
        self.load_source(ANONYMOUS, text).map(|value| self.given(value))
    }

    pub fn load_entry(&mut self, text: &str) -> Result<HostValue, Error> {
        self.begin();
        self.entering = true;
        let entered = self.load_source(self.prompt_source(), text);
        self.entering = false;
        if let Ok(value) = &entered {
            self.remember_entry(value);
        }
        entered.map(|value| self.given(value))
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

    fn prompt_source(&self) -> u32 {
        u32::try_from(self.prompt).expect("an interpreter loads fewer than 2^31 modules") | PROMPT
    }

    pub fn load_file(&mut self, path: impl AsRef<Path>, text: &str) -> Result<HostValue, Error> {
        let module = self.module_of(&path);
        self.begin();
        let source = self.source(&module, Some(files::slashed(path.as_ref())));
        self.open(source);
        let loaded = self.load_source(source, text)?;
        self.forget_parts(source);
        self.module_mut(source).finish();
        self.finished(source).map_err(|error| error.placed(&self.paths))?;
        Ok(self.given(loaded))
    }

    fn load_source(&mut self, source: u32, text: &str) -> Result<Value, Error> {
        let loaded = self.load_forms(source, text, 0).map_err(|error| error.placed(&self.paths));
        self.returned();
        loaded
    }

    pub(crate) fn returned(&mut self) {
        self.outside.close();
        self.collect_cycles();
    }

    fn load_forms(&mut self, source: u32, text: &str, depth: usize) -> Result<Value, Error> {
        self.load_read(Reader::new(text, source).keeping_history(self.history.is_some()), source, depth)
    }

    fn load_read(&mut self, reader: Reader, source: u32, depth: usize) -> Result<Value, Error> {
        let outer = mem::take(&mut self.unit);
        let loaded = self.load_unit(reader, source, depth);
        self.unit = outer;
        loaded
    }

    fn load_unit(&mut self, mut reader: Reader, mut source: u32, depth: usize) -> Result<Value, Error> {
        let mut last = None;
        while let Some((at, form)) = reader.form(&mut self.symbols, &self.modules[home(source)].shorts)? {
            self.check_written(&form, at, source)?;
            let shadows = self.module(source).shadows.clone();
            match Analyzer::new(self, source, depth).top_level(&form, at) {
                Ok(value) => last = Some(value),
                Err(error) => {
                    self.module_mut(source).shadows = shadows;
                    return Err(*error);
                }
            }
            if self.entering && depth == 0 && source != self.prompt_source() {
                self.keep_promises(source)?;
                source = self.prompt_source();
                reader.move_to(source);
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
        self.operators.clear();
        self.collect_cycles();
    }
}
