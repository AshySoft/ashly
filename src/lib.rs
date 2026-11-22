mod error;
mod printer;
mod reader;
#[cfg(test)]
mod tests;
mod value;

pub use error::{Error, ErrorKind, Position};
pub use value::{Cons, Function, Symbol, Value};

use reader::Reader;
use value::Symbols;

#[derive(Default)]
pub struct Interpreter {
    symbols: Symbols,
}

impl Interpreter {
    pub fn read(&mut self, text: &str) -> Result<Vec<Value>, Error> {
        Reader::new(text, &mut self.symbols).forms()
    }
}
