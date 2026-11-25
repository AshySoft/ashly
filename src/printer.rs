use std::fmt::{self, Display, Formatter, Write};

use crate::reader::{BACKQUOTE, QUOTE};
use crate::table::Table;
use crate::value::{Cons, Value};

const CULPRIT_LENGTH: usize = 40;

enum Piece<'a> {
    Value(&'a Value),
    Tail(&'a Cons),
    Text(&'static str),
}

struct Cut {
    text: String,
    room: usize,
}

#[derive(Debug)]
pub struct Culprit(String);

impl Display for Culprit {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl Display for Value {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let mut pending = vec![Piece::Value(self)];
        while let Some(piece) = pending.pop() {
            let value = match piece {
                Piece::Value(value) => value,
                Piece::Tail(cell) => {
                    f.write_str(tail(cell, &mut pending))?;
                    continue;
                }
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
                Self::Big(integer) => write!(f, "{integer}"),
                Self::Float(float) if float.get().fract() == 0.0 => write!(f, "{}.0", float.get()),
                Self::Float(float) => write!(f, "{}", float.get()),
                Self::Table(table) => f.write_str(entries(table, &mut pending)),
                Self::String(string) => quoted_string(string, f),
                Self::Function(function) => match &function.code.name {
                    Some(name) => write!(f, "#<function {}>", name.name()),
                    None => f.write_str("#<function>"),
                },
                Self::Comma(operand) => {
                    pending.push(Piece::Value(&operand.first));
                    match &operand.first {
                        Self::Symbol(symbol) if symbol.name().starts_with('@') => f.write_str(", "),
                        _ => f.write_char(','),
                    }
                }
                Self::CommaAt(operand) => {
                    pending.push(Piece::Value(&operand.first));
                    f.write_str(",@")
                }
            }?;
        }
        Ok(())
    }
}

impl Write for Cut {
    fn write_str(&mut self, printed: &str) -> fmt::Result {
        for next in printed.chars() {
            self.room = self.room.checked_sub(1).ok_or(fmt::Error)?;
            if next == '\n' {
                self.text.push_str("\\n");
            } else {
                self.text.push(next);
            }
        }
        Ok(())
    }
}

pub(crate) fn culprit(culprit: impl Display) -> Culprit {
    let mut cut = Cut { text: String::new(), room: CULPRIT_LENGTH };
    if write!(cut, "{culprit}").is_err() {
        cut.text.push_str("...");
    }
    Culprit(cut.text)
}

fn list<'a>(cell: &'a Cons, pending: &mut Vec<Piece<'a>>) -> &'static str {
    if let Some((prefix, operand)) = short_form(cell) {
        pending.push(Piece::Value(operand));
        return prefix;
    }
    pending.extend([Piece::Tail(cell), Piece::Value(&cell.first)]);
    "("
}

fn entries<'a>(table: &'a Table, pending: &mut Vec<Piece<'a>>) -> &'static str {
    pending.push(Piece::Text("}"));
    let start = pending.len();
    for entry in table.entries() {
        let separator = if pending.len() == start { "" } else { " " };
        pending.extend([
            Piece::Text(separator),
            Piece::Value(&entry.key),
            Piece::Text(" "),
            Piece::Value(&entry.value),
        ]);
    }
    pending[start..].reverse();
    "{"
}

fn tail<'a>(cell: &'a Cons, pending: &mut Vec<Piece<'a>>) -> &'static str {
    let Value::Cons(next) = &cell.rest else { return ")" };
    pending.extend([Piece::Tail(next), Piece::Value(&next.first)]);
    if next.first.is_dots() && !all_dots(&cell.first) { "" } else { " " }
}

fn all_dots(value: &Value) -> bool {
    matches!(value, Value::Symbol(symbol) if symbol.name().chars().all(|next| next == '.'))
}

pub(crate) fn short_form(cell: &Cons) -> Option<(&'static str, &Value)> {
    let (Value::Symbol(operator), Value::Cons(rest)) = (&cell.first, &cell.rest) else {
        return None;
    };
    let prefix = match operator.name() {
        QUOTE => "'",
        BACKQUOTE => "`",
        _ => return None,
    };
    matches!(rest.rest, Value::Empty).then_some((prefix, &rest.first))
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
