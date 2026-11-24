use std::fmt::Write;
use std::rc::Rc;

use crate::builtins::option;
use crate::error::ErrorKind;
use crate::printer::culprit;
use crate::value::Value;
use crate::walk::{advance, start};

pub(crate) fn string(value: &Value) -> Value {
    if let Value::String(_) = value {
        return value.clone();
    }
    let mut text = String::new();
    write_text(&mut text, value);
    Value::String(Rc::new(text))
}

pub(crate) fn join(things: &Value, options: &[Value]) -> Result<Value, ErrorKind> {
    let separator = match option(options, "separator")? {
        None => "",
        Some(Value::String(separator)) => separator.as_str(),
        Some(other) => return Err(ErrorKind::NotAString(culprit(other))),
    };
    let mut place = start(things.clone())?;
    let mut joined = String::new();
    let mut first = true;
    while let Some(thing) = advance(&mut place) {
        if !first {
            joined.push_str(separator);
        }
        write_text(&mut joined, &thing);
        first = false;
    }
    Ok(Value::String(Rc::new(joined)))
}

fn write_text(text: &mut String, value: &Value) {
    match value {
        Value::String(string) => text.push_str(string),
        Value::Symbol(symbol) | Value::Keyword(symbol) => text.push_str(symbol.name()),
        _ => write!(text, "{value}").expect("a string takes every write"),
    }
}
