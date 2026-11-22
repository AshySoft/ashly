use std::fmt::{self, Display, Formatter, Write};

use crate::reader::{BACKQUOTE, QUOTE};
use crate::value::{Cons, Value};

enum Piece<'a> {
    Value(&'a Value),
    Text(&'static str),
}

impl Display for Value {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let mut pending = vec![Piece::Value(self)];
        while let Some(piece) = pending.pop() {
            let value = match piece {
                Piece::Value(value) => value,
                Piece::Text(text) => {
                    f.write_str(text)?;
                    continue;
                }
            };
            match value {
                Self::Empty => f.write_str("()"),
                Self::False => f.write_str("false"),
                Self::True => f.write_str("true"),
                Self::Symbol(symbol) => f.write_str(symbol.name()),
                Self::Keyword(symbol) => write!(f, ":{}", symbol.name()),
                Self::Cons(cell) => f.write_str(list(cell, &mut pending)),
                Self::Integer(integer) => write!(f, "{integer}"),
                Self::Float(float) if float.fract() == 0.0 => write!(f, "{float}.0"),
                Self::Float(float) => write!(f, "{float}"),
                Self::String(string) => quoted_string(string, f),
                Self::Function(function) => match &function.lambda.name {
                    Some(name) => write!(f, "#<function {}>", name.name()),
                    None => f.write_str("#<function>"),
                },
                Self::Comma(operand) => {
                    pending.push(Piece::Value(operand));
                    match &**operand {
                        Self::Symbol(symbol) if symbol.name().starts_with('@') => f.write_str(", "),
                        _ => f.write_char(','),
                    }
                }
                Self::CommaAt(operand) => {
                    pending.push(Piece::Value(operand));
                    f.write_str(",@")
                }
            }?;
        }
        Ok(())
    }
}

fn list<'a>(cell: &'a Cons, pending: &mut Vec<Piece<'a>>) -> &'static str {
    if let Some((prefix, operand)) = short_form(cell) {
        pending.push(Piece::Value(operand));
        return prefix;
    }
    let mut pieces = vec![Piece::Value(&cell.car)];
    let mut rest = &cell.cdr;
    while let Value::Cons(next) = rest
        && short_form(next).is_none()
    {
        pieces.extend([Piece::Text(" "), Piece::Value(&next.car)]);
        rest = &next.cdr;
    }
    if !matches!(rest, Value::Empty) {
        pieces.extend([Piece::Text(" . "), Piece::Value(rest)]);
    }
    pieces.push(Piece::Text(")"));
    pending.extend(pieces.into_iter().rev());
    "("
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
