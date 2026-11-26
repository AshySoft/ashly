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
pub use modules::check_module;
pub use printer::Culprit;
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

use analyzer::{Analyzer, Node};
use code::{Cell, Code, Names};
use compiler::Compiler;
use error::{ANONYMOUS, PRELUDE};
use files::Module;
use globals::Globals;
use methods::Methods;
use modules::{CORE, OS, RANDOM, USER};
use reader::Reader;
use value::Symbols;
use vm::Machine;

type Output = Box<dyn FnMut(&str)>;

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
    depth_limit: usize,
    dispatch: u64,
    urandom: Option<File>,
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
            depth_limit,
            dispatch: 0,
            urandom: None,
        };
        interpreter.symbols.name_types();
        interpreter.load_source(PRELUDE, include_str!("prelude.ash")).expect("the prelude loads");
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
    }

    pub fn read(&mut self, text: &str) -> Result<Vec<Value>, Error> {
        let mut reader = Reader::new(text, ANONYMOUS);
        let shorts = &self.modules[ANONYMOUS as usize].shorts;
        let forms = iter::from_fn(|| reader.form(&mut self.symbols, shorts).transpose());
        let forms = forms.map(|form| Ok(form?.1)).collect();
        self.collect_cycles();
        forms
    }

    pub fn load(&mut self, text: &str) -> Result<Value, Error> {
        self.begin();
        self.load_source(ANONYMOUS, text)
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
        let mut reader = Reader::new(text, source);
        let mut last = None;
        while let Some((at, form)) = reader.form(&mut self.symbols, &self.modules[source as usize].shorts)? {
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
