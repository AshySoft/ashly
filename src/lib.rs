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

use analyzer::{Analyzer, Lambda};
use env::Frame;
use reader::Reader;
use value::Symbols;

pub(crate) enum Operator {
    Function(Rc<Function>),
    Macro(Rc<Lambda>),
}

pub struct Interpreter {
    symbols: Symbols,
    variables: HashMap<Symbol, Value>,
    operators: HashMap<Symbol, Operator>,
    candidates: HashMap<*const Frame, Weak<Frame>>,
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
            depth: 0,
            depth_limit,
        }
    }

    pub fn read(&mut self, text: &str) -> Result<Vec<Value>, Error> {
        let mut reader = Reader::new(text);
        let forms = iter::from_fn(|| reader.form(&mut self.symbols).transpose()).map(|form| Ok(form?.1)).collect();
        self.collect_cycles();
        forms
    }

    pub fn load(&mut self, text: &str) -> Result<Value, Error> {
        let loaded = self.load_forms(text);
        self.collect_cycles();
        loaded
    }

    fn load_forms(&mut self, text: &str) -> Result<Value, Error> {
        let mut reader = Reader::new(text);
        let mut last = None;
        while let Some((at, form)) = reader.form(&mut self.symbols)? {
            last = Some(Analyzer::new(self).top_level(&form, at)?);
        }
        last.ok_or_else(|| ErrorKind::NoForms.at(Position { line: 1, column: 1 }))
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
