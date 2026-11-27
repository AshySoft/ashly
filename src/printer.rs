use std::borrow::Cow;
use std::fmt::{self, Display, Formatter, Write};

use crate::analyzer::items;
use crate::code::Within;
use crate::reader::{BACKQUOTE, QUOTE, VECTOR};
use crate::record::Record;
use crate::table::Table;
use crate::value::{Cons, Value};
use crate::vector::{Element, Item, Vector, literal};

const CULPRIT_LENGTH: usize = 40;

enum Piece<'a> {
    Value(&'a Value),
    Read(Value),
    Tail(&'a Cons, &'static str),
    Text(&'a str),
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
        self.print(f, true)
    }
}

pub(crate) struct Ungrouped<'a>(pub(crate) &'a Value);

impl Display for Ungrouped<'_> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        self.0.print(f, false)
    }
}

impl Value {
    fn print(&self, f: &mut Formatter<'_>, groups: bool) -> fmt::Result {
        Self::print_all(vec![Piece::Value(self)], f, groups)
    }

    fn print_all(mut pending: Vec<Piece<'_>>, f: &mut Formatter<'_>, groups: bool) -> fmt::Result {
        while let Some(piece) = pending.pop() {
            let value = match piece {
                Piece::Value(value) => value,
                Piece::Read(value) => {
                    value.print(f, groups)?;
                    continue;
                }
                Piece::Tail(cell, end) => {
                    f.write_str(tail(cell, end, &mut pending))?;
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
                Self::Integer(_) | Self::Big(_) | Self::Float(_) => write_number(value, f, groups),
                Self::Table(table) => f.write_str(entries(table, &mut pending)),
                Self::Vector(vector) => elements(vector, f, groups),
                Self::Record(record) => {
                    fields(record, &mut pending);
                    pending.push(Piece::Text(record.made_as.path()));
                    f.write_str("#<")
                }
                Self::String(string) => quoted_string(string, f),
                Self::Function(function) => {
                    let kind = if function.generator { "generator" } else { "function" };
                    match (&function.code.name, &function.code.within) {
                        (Some(name), _) => write!(f, "#<{kind} {}>", name.name()),
                        (None, Some(Within::Global(name))) if !name.name().starts_with('#') => {
                            write!(f, "#<{kind} in #/{}>", name.name())
                        }
                        (None, Some(Within::Global(name) | Within::Local(name))) => {
                            write!(f, "#<{kind} in {}>", name.name())
                        }
                        (None, None) => write!(f, "#<{kind}>"),
                    }
                }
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

pub(crate) fn grouped(count: usize) -> Value {
    Value::Integer(i64::try_from(count).unwrap_or(i64::MAX))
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
    match &cell.rest {
        Value::Cons(parts) if is_vector_form(cell) => {
            pending.extend([Piece::Tail(parts, "]"), Piece::Value(&parts.first)]);
            "["
        }
        _ => {
            pending.extend([Piece::Tail(cell, ")"), Piece::Value(&cell.first)]);
            "("
        }
    }
}

fn is_vector_form(cell: &Cons) -> bool {
    is_vector(&cell.first) && literal(&items(&cell.rest).cloned().collect::<Vec<_>>()).is_none()
}

pub(crate) fn write_digits(number: &Value, out: &mut impl Write) -> fmt::Result {
    match number {
        Value::Integer(integer) => write!(out, "{integer}"),
        Value::Big(integer) => write!(out, "{integer}"),
        Value::Float(float) if float.get().fract() == 0.0 => write!(out, "{}.0", float.get()),
        Value::Float(float) => write!(out, "{}", float.get()),
        _ => unreachable!("only numbers are written as such"),
    }
}

fn write_number(number: &Value, f: &mut Formatter<'_>, groups: bool) -> fmt::Result {
    if !groups {
        return write_digits(number, f);
    }
    let mut digits = String::new();
    write_digits(number, &mut digits)?;
    let start = usize::from(digits.starts_with('-'));
    let end = digits.find('.').unwrap_or(digits.len());
    for (at, digit) in digits.char_indices() {
        if at > start && at < end && (end - at).is_multiple_of(3) {
            f.write_char('_')?;
        }
        f.write_char(digit)?;
    }
    Ok(())
}

fn elements(vector: &Vector, f: &mut Formatter<'_>, groups: bool) -> fmt::Result {
    f.write_char('[')?;
    let typed = match vector.item() {
        Item::Number(Element::Int64 | Element::Float) => vector.length() == 0,
        _ => true,
    };
    match vector.item() {
        Item::Number(element) if typed => write!(f, ":{}", element.name())?,
        Item::Number(_) => {}
        Item::Record(made_as) => f.write_str(made_as.name.name())?,
    }
    for (at, value) in vector.values().enumerate() {
        if typed || at > 0 {
            f.write_char(' ')?;
        }
        match &value {
            Value::Record(record) => {
                f.write_str("#<")?;
                let mut pending = Vec::new();
                fields(record, &mut pending);
                pending.pop();
                Value::print_all(pending, f, groups)?;
            }
            number => write_number(number, f, groups)?,
        }
    }
    f.write_char(']')
}

fn entries<'a>(table: &'a Table, pending: &mut Vec<Piece<'a>>) -> &'static str {
    pending.push(Piece::Text("}"));
    let start = pending.len();
    for (key, value) in table.entries() {
        let separator = if pending.len() == start { "" } else { " " };
        pending.extend([Piece::Text(separator), Piece::Value(key), Piece::Text(" "), Piece::Value(value)]);
    }
    pending[start..].reverse();
    "{"
}

fn fields<'a>(record: &'a Record, pending: &mut Vec<Piece<'a>>) {
    pending.push(Piece::Text(">"));
    for (field, value) in record.entries().rev() {
        let value = match value {
            Cow::Borrowed(value) => Piece::Value(value),
            Cow::Owned(value) => Piece::Read(value),
        };
        pending.extend([value, Piece::Text(" "), Piece::Text(field.name()), Piece::Text(" ")]);
    }
}

fn tail<'a>(cell: &'a Cons, end: &'static str, pending: &mut Vec<Piece<'a>>) -> &'static str {
    let Value::Cons(next) = &cell.rest else { return end };
    pending.extend([Piece::Tail(next, end), Piece::Value(&next.first)]);
    if next.first.is_dots() && !all_dots(&cell.first) { "" } else { " " }
}

fn all_dots(value: &Value) -> bool {
    matches!(value, Value::Symbol(symbol) if symbol.name().chars().all(|next| next == '.'))
}

pub(crate) fn is_vector(first: &Value) -> bool {
    matches!(first, Value::Symbol(operator) if operator.name() == VECTOR)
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
