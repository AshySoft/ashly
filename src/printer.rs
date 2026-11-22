use std::fmt::{self, Display, Formatter, Write};

use crate::reader::{BACKQUOTE, QUOTE};
use crate::value::{Cons, Value};

impl Display for Value {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("()"),
            Self::False => f.write_str("false"),
            Self::True => f.write_str("true"),
            Self::Symbol(symbol) => f.write_str(symbol.name()),
            Self::Keyword(symbol) => write!(f, ":{}", symbol.name()),
            Self::Cons(cell) => list(cell, f),
            Self::Integer(integer) => write!(f, "{integer}"),
            Self::Float(float) if float.fract() == 0.0 => write!(f, "{float}.0"),
            Self::Float(float) => write!(f, "{float}"),
            Self::String(string) => quoted_string(string, f),
            Self::Function(function) => match &function.name {
                Some(name) => write!(f, "#<function {}>", name.name()),
                None => f.write_str("#<function>"),
            },
            Self::Comma(operand) => match &**operand {
                Self::Symbol(symbol) if symbol.name().starts_with('@') => write!(f, ", {operand}"),
                _ => write!(f, ",{operand}"),
            },
            Self::CommaAt(operand) => write!(f, ",@{operand}"),
        }
    }
}

fn list(cell: &Cons, f: &mut Formatter<'_>) -> fmt::Result {
    if let Some((prefix, operand)) = short_form(cell) {
        return write!(f, "{prefix}{operand}");
    }
    write!(f, "({}", cell.car)?;
    let mut rest = &cell.cdr;
    while let Value::Cons(next) = rest
        && short_form(next).is_none()
    {
        write!(f, " {}", next.car)?;
        rest = &next.cdr;
    }
    if !matches!(rest, Value::Empty) {
        write!(f, " . {rest}")?;
    }
    f.write_char(')')
}

fn short_form(cell: &Cons) -> Option<(&'static str, &Value)> {
    let (Value::Symbol(operator), Value::Cons(rest)) = (&cell.car, &cell.cdr) else {
        return None;
    };
    let prefix = match operator.name() {
        QUOTE => "'",
        BACKQUOTE => "`",
        _ => return None,
    };
    matches!(rest.cdr, Value::Empty).then_some((prefix, &rest.car))
}

fn quoted_string(string: &str, f: &mut Formatter<'_>) -> fmt::Result {
    f.write_char('"')?;
    for next in string.chars() {
        if matches!(next, '"' | '\\') {
            f.write_char('\\')?;
        }
        f.write_char(next)?;
    }
    f.write_char('"')
}
