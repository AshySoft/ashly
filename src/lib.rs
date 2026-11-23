mod analyzer;
mod builtins;
mod collector;
mod env;
mod error;
mod eval;
mod printer;
mod reader;
#[cfg(test)]
mod tests;
mod value;

pub use error::{Error, ErrorKind, Position};
pub use printer::Culprit;
pub use value::{Cons, Function, Symbol, Value};

use std::collections::HashMap;
use std::iter;
use std::rc::{Rc, Weak};
use std::sync::Arc;

use analyzer::{Analyzer, Lambda};
use env::Frame;
use reader::Reader;
use value::Symbols;

const ANONYMOUS: usize = 0;

pub(crate) enum Operator {
    Function(Rc<Function>),
    Macro(Rc<Lambda>),
}

pub struct Interpreter {
    symbols: Symbols,
    variables: HashMap<Symbol, Value>,
    operators: HashMap<Symbol, Operator>,
    candidates: HashMap<*const Frame, Weak<Frame>>,
    sources: Vec<Arc<str>>,
    depth: usize,
    depth_limit: usize,
}

impl Interpreter {
    pub fn new(depth_limit: usize) -> Self {
        Self {
            symbols: Symbols::default(),
            variables: HashMap::new(),
            operators: HashMap::new(),
            candidates: HashMap::new(),
            sources: Vec::new(),
            depth: 0,
            depth_limit,
        }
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
        self.load_source(index + 1, text)
    }

    fn load_source(&mut self, source: usize, text: &str) -> Result<Value, Error> {
        let loaded = self.load_forms(source, text).map_err(|error| error.named(&self.sources));
        self.collect_cycles();
        loaded
    }

    fn load_forms(&mut self, source: usize, text: &str) -> Result<Value, Error> {
        let mut reader = Reader::new(text, source);
        let mut last = None;
        while let Some((at, form)) = reader.form(&mut self.symbols)? {
            last = Some(Analyzer::new(self).top_level(&form, at)?);
        }
        last.ok_or_else(|| ErrorKind::NoForms.at(Position::start(source)))
    }

    fn descend(&mut self, at: Position) -> Result<(), Error> {
        if self.depth == self.depth_limit {
            return Err(ErrorKind::RecursionTooDeep(self.depth_limit).at(at));
        }
        self.depth += 1;
        Ok(())
    }
}

impl Drop for Interpreter {
    fn drop(&mut self) {
        self.variables.clear();
        self.operators.clear();
        self.collect_cycles();
    }
}
