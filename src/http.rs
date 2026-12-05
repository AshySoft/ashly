use std::fmt::Write as _;
use std::rc::Rc;

use crate::analyzer::items;
use crate::error::Fault;
use crate::printer::culprit;
use crate::value::{Symbol, Value};
use crate::vector::{Element, Item, Vector};
use crate::writing::pieces;

#[derive(Clone, Copy)]
pub(crate) enum Http {
    Text,
    Line,
    Length,
    Target,
}

impl Http {
    pub(crate) fn arity(self) -> (usize, Option<usize>) {
        match self {
            Self::Target => (2, Some(2)),
            _ => (1, Some(1)),
        }
    }
}

pub(crate) fn compute(http: Http, name: &Symbol, arguments: &[Value]) -> Result<Value, Fault> {
    match (http, arguments) {
        (Http::Text, [chunks]) => text(joined(chunks)?),
        (Http::Line, [chunks]) => line(chunks),
        (Http::Length, [data]) => {
            let length: usize = pieces(data)?.iter().map(|piece| piece.len()).sum();
            Ok(Value::Integer(i64::try_from(length).unwrap_or(i64::MAX)))
        }
        (Http::Target, [path, query]) => Ok(target(path, query)),
        _ => Err(Fault::ArgumentCount(culprit(name))),
    }
}

fn joined(chunks: &Value) -> Result<Vec<u8>, Fault> {
    let mut bytes = Vec::new();
    for chunk in items(chunks) {
        for piece in pieces(chunk)? {
            bytes.extend_from_slice(piece);
        }
    }
    Ok(bytes)
}

fn text(bytes: Vec<u8>) -> Result<Value, Fault> {
    match String::from_utf8(bytes) {
        Ok(text) => Ok(Value::String(Rc::new(text))),
        Err(error) => {
            let bytes = Vector::of_bytes(&Item::Number(Element::Uint8), &error.into_bytes());
            Err(Fault::NotText(culprit(Value::Vector(Rc::new(bytes)))))
        }
    }
}

fn line(chunks: &Value) -> Result<Value, Fault> {
    let bytes = joined(chunks)?;
    let Some(at) = bytes.iter().position(|&byte| byte == b'\n') else { return Ok(Value::False) };
    let mut line = bytes[..at].to_vec();
    line.pop_if(|last| *last == b'\r');
    let rest = &bytes[at + 1..];
    let mut parts = vec![text(line)?];
    if !rest.is_empty() {
        parts.push(Value::Vector(Rc::new(Vector::of_bytes(&Item::Number(Element::Uint8), rest))));
    }
    Ok(Value::listed(parts))
}

fn target(path: &Value, query: &Value) -> Value {
    let escaped = |value: &Value, more: &str| match value {
        Value::String(text) => escape(text, more),
        _ => String::new(),
    };
    let mut written = escaped(path, "/");
    if written.is_empty() {
        written.push('/');
    }
    let query = escaped(query, "/?");
    if !query.is_empty() {
        written.push('?');
        written.push_str(&query);
    }
    Value::String(Rc::new(written))
}

fn escape(text: &str, more: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for &byte in text.as_bytes() {
        let kept =
            byte.is_ascii_alphanumeric() || b"-._~!$&'()*+,;=:@%".contains(&byte) || more.as_bytes().contains(&byte);
        if kept {
            escaped.push(char::from(byte));
        } else {
            let _ = write!(escaped, "%{byte:02X}");
        }
    }
    escaped
}
