use std::fmt::Write;
use std::rc::Rc;

use crate::value::Value;

pub(crate) fn string(value: &Value) -> Value {
    if let Value::String(_) = value {
        return value.clone();
    }
    let mut text = String::new();
    write_text(&mut text, value);
    Value::String(Rc::new(text))
}

fn write_text(text: &mut String, value: &Value) {
    match value {
        Value::String(string) => text.push_str(string),
        Value::Symbol(symbol) | Value::Keyword(symbol) => text.push_str(symbol.name()),
        _ => write!(text, "{value}").expect("a string takes every write"),
    }
}
