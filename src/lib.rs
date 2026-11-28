mod analyzer;
mod append;
mod bits;
mod builtins;
mod change;
mod code;
mod collector;
mod compiler;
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
mod path;
mod printer;
mod reader;
mod real;
mod record;
mod sleep;
mod sort;
mod stack;
mod strings;
mod table;
#[cfg(test)]
mod tests;
mod urandom;
mod value;
mod vector;
mod vm;
mod walk;

pub use error::{Error, ErrorKind, Position};
pub use host::Origin;
pub use modules::{check_module, core_text};
pub use printer::{Culprit, Shown};
pub use record::Record;
pub use table::Table;
pub use value::{Cons, Float, Function, Symbol, Value};
pub use vector::Vector;

use std::collections::HashMap;
use std::fs::File;
use std::iter;
use std::path::PathBuf;
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use analyzer::items;
use analyzer::{Analyzer, Node};
use code::{Cell, Code, Names};
use compiler::Compiler;
use error::{ANONYMOUS, CORE_SOURCE, PROMPT, home};
use files::Module;
use globals::Globals;
use host::Definition;
use methods::Methods;
use modules::{CORE, OS, RANDOM, USER};
use printer::{QUOTA, culprit};
use reader::Reader;
use value::Symbols;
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
    candidates: HashMap<*const Cell, Weak<Cell>>,
    root: PathBuf,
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
    urandom: Option<File>,
    prompt: usize,
    entering: bool,
    definitions: HashMap<Symbol, Vec<Definition>>,
}

impl Interpreter {
    pub fn new(root: impl Into<PathBuf>, depth_limit: usize) -> Self {
        let mut interpreter = Self {
            symbols: Symbols::default(),
            globals: Globals::new(),
            operators: Globals::new(),
            candidates: HashMap::new(),
            root: root.into(),
            modules: [USER, CORE, OS, RANDOM].map(Module::new).into(),
            paths: vec![Arc::default(); 4],
            machine: Machine::default(),
            finished: None,
            stop: Arc::default(),
            expanding: None,
            disassembly: None,
            output: None,
            printing: Printing::Whole,
            depth_limit,
            dispatch: 0,
            urandom: None,
            prompt: 0,
            entering: false,
            definitions: HashMap::new(),
        };
        interpreter.modules[0].loaded = true;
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

    pub fn read(&mut self, text: &str) -> Result<Vec<Value>, Error> {
        let mut reader = Reader::new(text, self.prompt_source());
        let shorts = &self.modules[self.prompt].shorts;
        let forms = iter::from_fn(|| reader.form(&mut self.symbols, shorts).transpose());
        let forms = forms.map(|form| Ok(form?.1)).collect();
        self.collect_cycles();
        forms
    }

    pub fn load(&mut self, text: &str) -> Result<Value, Error> {
        self.begin();
        self.load_source(ANONYMOUS, text)
    }

    pub fn load_entry(&mut self, text: &str) -> Result<Value, Error> {
        self.begin();
        self.entering = true;
        let entered = self.load_source(self.prompt_source(), text);
        self.entering = false;
        entered
    }

    pub fn prompt_module(&self) -> &str {
        &self.modules[self.prompt].name
    }

    fn prompt_source(&self) -> u32 {
        let index = u32::try_from(self.prompt).expect("an interpreter loads fewer than 2^31 modules");
        if index == ANONYMOUS { ANONYMOUS } else { index | PROMPT }
    }

    pub fn load_module(&mut self, module: &str, text: &str) -> Result<Value, Error> {
        modules::check_module(module).map_err(|kind| kind.at(Position::start(ANONYMOUS)))?;
        self.begin();
        let source = self.source(module);
        self.open(source);
        let loaded = self.load_source(source, text)?;
        self.forget_parts(source);
        Ok(loaded)
    }

    fn load_source(&mut self, source: u32, text: &str) -> Result<Value, Error> {
        let loaded = self.load_forms(source, text, 0).map_err(|error| error.placed(&self.paths));
        self.collect_cycles();
        loaded
    }

    fn load_forms(&mut self, source: u32, text: &str, depth: usize) -> Result<Value, Error> {
        self.load_read(Reader::new(text, source), source, depth)
    }

    fn load_read(&mut self, mut reader: Reader, mut source: u32, depth: usize) -> Result<Value, Error> {
        let mut last = None;
        while let Some((at, form)) = reader.form(&mut self.symbols, &self.modules[home(source)].shorts)? {
            if let Some(module) = (self.entering && depth == 0).then(|| in_module(&form)).flatten() {
                source = self.switch(module.map_err(|kind| kind.at(at))?, at)?;
                reader.move_to(source);
                last = Some(Value::True);
                continue;
            }
            let shadows = self.module(source).shadows.clone();
            match Analyzer::new(self, source, depth).top_level(&form, at) {
                Ok(value) => last = Some(value),
                Err(error) => {
                    self.module_mut(source).shadows = shadows;
                    return Err(*error);
                }
            }
        }
        last.ok_or_else(|| ErrorKind::NoForms.at(Position::start(source)))
    }

    fn switch(&mut self, module: &Value, at: Position) -> Result<u32, Error> {
        let Value::Symbol(name) = module else { return Err(ErrorKind::NotAModule(culprit(module)).at(at)) };
        let name = name.name();
        if name.starts_with('/') {
            return Err(ErrorKind::Reserved(culprit(name)).at(at));
        }
        let entered = self.modules.iter().position(|known| *known.name == *name && known.loaded);
        self.prompt = entered.ok_or_else(|| ErrorKind::NotEntered(culprit(name)).at(at))?;
        Ok(self.prompt_source())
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

impl Drop for Interpreter {
    fn drop(&mut self) {
        self.globals.clear();
        self.operators.clear();
        self.collect_cycles();
    }
}

fn in_module(form: &Value) -> Option<Result<&Value, ErrorKind>> {
    let Value::Cons(cell) = form else { return None };
    let Value::Symbol(operator) = &cell.first else { return None };
    (operator.name() == "in-module").then(|| match items(&cell.rest).collect::<Vec<_>>().as_slice() {
        [module] => Ok(*module),
        _ => Err(ErrorKind::Malformed("in-module")),
    })
}
