mod analyzer;
mod builtins;
mod code;
mod collector;
mod compiler;
mod error;
mod globals;
mod printer;
mod reader;
#[cfg(test)]
mod tests;
mod value;
mod vm;

pub use error::{Error, ErrorKind, Position};
pub use printer::Culprit;
pub use value::{Cons, Float, Function, Symbol, Value};

use std::collections::HashMap;
use std::iter;
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use analyzer::{Analyzer, Node};
use code::{Cell, Code, Names};
use compiler::Compiler;
use globals::Globals;
use reader::Reader;
use value::Symbols;
use vm::Machine;

const ANONYMOUS: u32 = 0;
const PRELUDE: &str = include_str!("prelude.ash");

type Disassembly = Box<dyn FnMut(&str)>;

pub(crate) enum Operator {
    Function(Rc<Function>),
    Macro(Rc<Function>),
}

pub struct Interpreter {
    symbols: Symbols,
    globals: Globals<Value>,
    operators: Globals<Operator>,
    candidates: HashMap<*const Cell, Weak<Cell>>,
    sources: Vec<Arc<str>>,
    machine: Machine,
    stop: Arc<AtomicBool>,
    disassembly: Option<Disassembly>,
    depth_limit: usize,
}

impl Interpreter {
    pub fn new(depth_limit: usize) -> Self {
        let mut interpreter = Self {
            symbols: Symbols::default(),
            globals: Globals::new(),
            operators: Globals::new(),
            candidates: HashMap::new(),
            sources: Vec::new(),
            machine: Machine::default(),
            stop: Arc::default(),
            disassembly: None,
            depth_limit,
        };
        interpreter.load_named("prelude.ash", PRELUDE).expect("the prelude loads");
        interpreter.operators.seal();
        interpreter
    }

    pub fn stop_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.stop)
    }

    pub fn disassemble(&mut self, into: impl FnMut(&str) + 'static) {
        self.disassembly = Some(Box::new(into));
    }

    pub fn read(&mut self, text: &str) -> Result<Vec<Value>, Error> {
        let mut reader = Reader::new(text, ANONYMOUS);
        let forms = iter::from_fn(|| reader.form(&mut self.symbols).transpose()).map(|form| Ok(form?.1)).collect();
        self.collect_cycles();
        forms
    }

    pub fn load(&mut self, text: &str) -> Result<Value, Error> {
        self.load_source(ANONYMOUS, text)
    }

    pub fn load_named(&mut self, name: &str, text: &str) -> Result<Value, Error> {
        let index = self.sources.iter().position(|source| **source == *name).unwrap_or_else(|| {
            self.sources.push(name.into());
            self.sources.len() - 1
        });
        self.load_source(u32::try_from(index + 1).expect("an interpreter loads fewer than 2^32 sources"), text)
    }

    fn load_source(&mut self, source: u32, text: &str) -> Result<Value, Error> {
        let loaded = self.load_forms(source, text).map_err(|error| error.named(&self.sources));
        self.collect_cycles();
        loaded
    }

    fn load_forms(&mut self, source: u32, text: &str) -> Result<Value, Error> {
        let mut reader = Reader::new(text, source);
        let mut last = None;
        while let Some((at, form)) = reader.form(&mut self.symbols)? {
            last = Some(Analyzer::new(self).top_level(&form, at).map_err(|error| *error)?);
        }
        last.ok_or_else(|| ErrorKind::NoForms.at(Position::start(source)))
    }

    pub(crate) fn compile(&mut self, node: &Node) -> Rc<Code> {
        let code = Compiler::top_level(self, node);
        if let Some(disassembly) = &mut self.disassembly {
            let names =
                Names { globals: &self.globals.names, operators: &self.operators.names, sources: &self.sources };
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
