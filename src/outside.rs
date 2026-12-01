use std::ffi::OsString;
use std::os::unix::ffi::OsStringExt;
use std::rc::Rc;

use crate::error::Fault;
use crate::printer::culprit;
use crate::value::{Symbol, Value};
use crate::vector::{Element, Item, Vector};

#[derive(Clone, Copy)]
pub(crate) enum Read {
    Arguments,
}

#[derive(Default)]
pub(crate) struct Outside {
    arguments: Vec<Value>,
}

impl Outside {
    pub(crate) fn pass(&mut self, arguments: impl IntoIterator<Item = OsString>) {
        self.arguments = arguments.into_iter().map(OsString::into_vec).map(|bytes| named(&bytes)).collect();
    }

    pub(crate) fn compute(&mut self, read: Read, name: &Symbol, arguments: &mut [Value]) -> Result<Value, Fault> {
        match (read, arguments) {
            (Read::Arguments, []) => Ok(Value::list(&self.arguments)),
            _ => Err(Fault::ArgumentCount(culprit(name.name()))),
        }
    }
}

fn named(bytes: &[u8]) -> Value {
    match str::from_utf8(bytes) {
        Ok(text) => Value::String(Rc::new(text.to_owned())),
        Err(_) => Value::Vector(Rc::new(Vector::of_bytes(&Item::Number(Element::Uint8), bytes))),
    }
}
