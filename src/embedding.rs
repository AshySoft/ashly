use std::rc::Rc;

use crate::builtins;
use crate::error::{ANONYMOUS, Error, Fault, Position};
use crate::printer::culprit;
use crate::record::Record;
use crate::table::Table;
use crate::value::{Float, Value};
use crate::{Interpreter, analyzer};

impl Interpreter {
    pub fn symbol(&mut self, name: &str) -> Result<Value, Error> {
        builtins::symbol(&Value::from(name), &mut self.symbols).map_err(unplaced)
    }

    pub fn keyword(&mut self, name: &str) -> Result<Value, Error> {
        builtins::keyword(&Value::from(name), &mut self.symbols).map_err(unplaced)
    }
}

impl Value {
    pub fn table(pairs: impl IntoIterator<Item = (Value, Value)>) -> Result<Value, Error> {
        let pairs = pairs.into_iter();
        let mut table = Table::sized(pairs.size_hint().0);
        for (key, value) in pairs {
            table.insert(key, value).map_err(unplaced)?;
        }
        Ok(Value::Table(Rc::new(table)))
    }

    pub fn as_str(&self) -> Option<&str> {
        if let Value::String(text) = self { Some(text) } else { None }
    }

    pub fn as_integer(&self) -> Option<i64> {
        if let &Value::Integer(integer) = self { Some(integer) } else { None }
    }

    pub fn as_float(&self) -> Option<f64> {
        if let Value::Float(float) = self { Some(float.get()) } else { None }
    }

    pub fn elements(&self) -> Option<Vec<Value>> {
        match self {
            Value::Empty | Value::Cons(_) => Some(analyzer::items(self).cloned().collect()),
            Value::Vector(vector) => Some(vector.values().collect()),
            _ => None,
        }
    }
}

impl From<bool> for Value {
    fn from(truth: bool) -> Self {
        builtins::truth(truth)
    }
}

impl From<i64> for Value {
    fn from(integer: i64) -> Self {
        Value::Integer(integer)
    }
}

impl From<&str> for Value {
    fn from(text: &str) -> Self {
        Value::String(Rc::new(text.to_owned()))
    }
}

impl From<String> for Value {
    fn from(text: String) -> Self {
        Value::String(Rc::new(text))
    }
}

impl TryFrom<f64> for Value {
    type Error = Error;

    fn try_from(float: f64) -> Result<Self, Error> {
        if float.is_finite() {
            Ok(Value::Float(Float::new(float)))
        } else {
            Err(unplaced(Fault::FloatOutOfRange(culprit(&*float.to_string()))))
        }
    }
}

impl FromIterator<Value> for Value {
    fn from_iter<T: IntoIterator<Item = Value>>(values: T) -> Self {
        Value::listed(values.into_iter().collect::<Vec<_>>())
    }
}

impl Table {
    pub fn lookup(&self, key: &Value) -> Option<&Value> {
        self.get(key).ok().flatten()
    }

    pub fn pairs(&self) -> impl Iterator<Item = (&Value, &Value)> {
        self.entries()
    }
}

impl Record {
    pub fn fields(&self) -> impl Iterator<Item = (&str, Value)> {
        self.entries().map(|(field, value)| (field.name(), value.into_owned()))
    }
}

fn unplaced(fault: Fault) -> Error {
    fault.at(Position::start(ANONYMOUS))
}
