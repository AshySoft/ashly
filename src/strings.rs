use std::fmt::{self, Write};
use std::iter;
use std::ops::RangeInclusive;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::builtins::{natural, option, options};
use crate::error::ErrorKind;
use crate::printer::{Ungrouped, culprit, write_digits};
use crate::value::Value;
use crate::walk::{advance, lone, start};

const MOST_DECIMALS: usize = 1074;
const ROOM: usize = 8;
const WRITTEN: &str = "a string takes every write";
const PIECE: usize = 8192;

const COMBINED_ACCENTS: RangeInclusive<char> = '\u{300}'..='\u{36f}';

pub(crate) fn string(values: &[Value]) -> Value {
    if let [string @ Value::String(_)] = values {
        return string.clone();
    }
    let mut text = String::with_capacity(values.iter().map(room).sum());
    for value in values {
        write_text(&mut text, value);
    }
    Value::String(Rc::new(text))
}

pub(crate) fn join(series: &Value, separator: &Value) -> Result<Value, ErrorKind> {
    let Value::String(separator) = separator else { return Err(ErrorKind::NotAString(culprit(separator))) };
    let mut place = start(series.clone())?;
    let mut joined = String::new();
    let mut first = true;
    while let Some(item) = advance(&mut place) {
        if !first {
            joined.push_str(separator);
        }
        write_text(&mut joined, &item);
        first = false;
    }
    Ok(Value::String(Rc::new(joined)))
}

pub(crate) fn decimals(value: &Value, count: usize) -> Result<Value, ErrorKind> {
    let (digits, held) = match value {
        Value::Integer(integer) => (integer.to_string(), 0),
        Value::Big(integer) => (integer.to_string(), 0),
        Value::Float(float) => {
            let held = count.min(MOST_DECIMALS);
            (format!("{:.held$}", float.get()), held)
        }
        _ => return Err(ErrorKind::NotANumber(culprit(value))),
    };
    let mut text = match digits.strip_prefix('-') {
        Some(zeros) if !zeros.contains(|digit| matches!(digit, '1'..='9')) => zeros.to_owned(),
        _ => digits,
    };
    if held == 0 && count > 0 {
        text.push('.');
    }
    filled(&mut text, '0', count - held)?;
    Ok(Value::String(Rc::new(text)))
}

pub(crate) fn pad(value: &Value, given: &[Value]) -> Result<Value, ErrorKind> {
    let [start, end, with] = options(given, ["start", "end", "with"])?;
    let (start, end) = (start.map_or(Ok(0), natural)?, end.map_or(Ok(0), natural)?);
    let fill = with.map_or(Ok(' '), character)?;
    let mut text = String::new();
    write_text(&mut text, value);
    let width = text.chars().count();
    let before = start.saturating_sub(width);
    let after = end.saturating_sub(width + before);
    let mut padded = String::new();
    filled(&mut padded, fill, before)?;
    padded.push_str(&text);
    filled(&mut padded, fill, after)?;
    Ok(Value::String(Rc::new(padded)))
}

pub(crate) fn filled(text: &mut String, fill: char, count: usize) -> Result<(), ErrorKind> {
    let length = fill.len_utf8().checked_mul(count).ok_or(ErrorKind::TooLong)?;
    text.try_reserve(length).map_err(|_| ErrorKind::TooLong)?;
    text.extend(iter::repeat_n(fill, count));
    Ok(())
}

fn character(value: &Value) -> Result<char, ErrorKind> {
    let Value::String(text) = value else { return Err(ErrorKind::NotAString(culprit(value))) };
    let mut characters = text.chars();
    match (characters.next(), characters.next()) {
        (Some(character), None) => Ok(character),
        _ => Err(ErrorKind::NotACharacter(culprit(value))),
    }
}

pub(crate) fn split(text: &Value, options: &[Value]) -> Result<Value, ErrorKind> {
    let Value::String(text) = text else { return Err(ErrorKind::NotAString(culprit(text))) };
    let separator = match option(options, "separator")? {
        None => " ",
        Some(Value::String(separator)) if separator.is_empty() => {
            return Err(ErrorKind::NothingToSplitAt(culprit(Value::String(Rc::clone(separator)))));
        }
        Some(Value::String(separator)) => separator.as_str(),
        Some(other) => return Err(ErrorKind::NotAString(culprit(other))),
    };
    let parts = text.split(separator).map(|part| match part.as_bytes() {
        &[byte] => Value::String(lone(char::from(byte))),
        _ => Value::String(Rc::new(part.to_owned())),
    });
    Ok(Value::listed(parts.collect::<Vec<_>>()))
}

pub(crate) fn trim(text: &Value, start: bool, end: bool) -> Result<Value, ErrorKind> {
    let Value::String(text) = text else { return Err(ErrorKind::NotAString(culprit(text))) };
    let trimmed = if start { text.trim_start() } else { text.as_str() };
    let trimmed = if end { trimmed.trim_end() } else { trimmed };
    Ok(Value::String(Rc::new(trimmed.to_owned())))
}

pub(crate) fn recase(text: &Value, case: fn(&str) -> String) -> Result<Value, ErrorKind> {
    let Value::String(text) = text else { return Err(ErrorKind::NotAString(culprit(text))) };
    Ok(Value::String(Rc::new(case(text))))
}

pub(crate) fn cased(text: &str, one: fn(char) -> bool, other: fn(char) -> bool) -> bool {
    text.contains(one) && !text.contains(other)
}

pub(crate) fn every(text: &str, test: fn(char) -> bool) -> bool {
    !text.is_empty() && text.chars().all(test)
}

pub(crate) fn titlecase(text: &str) -> String {
    let mut titled = String::with_capacity(text.len());
    let mut inside = false;
    for character in text.chars() {
        let word = character.is_alphanumeric() || COMBINED_ACCENTS.contains(&character);
        if word && !inside {
            let mut first = character.to_uppercase();
            titled.extend(first.next());
            titled.extend(first.flat_map(char::to_lowercase));
        } else {
            titled.push(character);
        }
        inside = word || (inside && matches!(character, '\'' | '’'));
    }
    titled
}

pub(crate) fn write_text(text: &mut String, value: &Value) {
    match value {
        Value::Integer(integer) => write_integer(text, *integer),
        _ => text_into(text, value).expect(WRITTEN),
    }
}

pub(crate) fn text_into(out: &mut impl Write, value: &Value) -> fmt::Result {
    match value {
        Value::String(string) => out.write_str(string),
        Value::Symbol(symbol) | Value::Keyword(symbol) => out.write_str(symbol.name()),
        Value::Integer(_) | Value::Big(_) | Value::Float(_) => write_digits(value, out),
        _ => write!(out, "{}", Ungrouped(value)),
    }
}

pub(crate) struct Pieces<'a> {
    pub(crate) text: String,
    pub(crate) output: &'a mut dyn FnMut(&str),
    pub(crate) stop: &'a AtomicBool,
}

impl Pieces<'_> {
    pub(crate) fn send(&mut self) {
        if !self.text.is_empty() {
            (self.output)(&self.text);
            self.text.clear();
        }
    }
}

impl Write for Pieces<'_> {
    fn write_str(&mut self, piece: &str) -> fmt::Result {
        self.text.push_str(piece);
        if self.text.len() < PIECE {
            return Ok(());
        }
        self.send();
        if self.stop.load(Ordering::Relaxed) { Err(fmt::Error) } else { Ok(()) }
    }
}

fn write_integer(text: &mut String, integer: i64) {
    let mut digits = [0; 20];
    let (mut at, mut rest) = (digits.len(), integer.unsigned_abs());
    loop {
        at -= 1;
        digits[at] = b'0' + u8::try_from(rest % 10).expect("a digit");
        rest /= 10;
        if rest == 0 {
            break;
        }
    }
    if integer < 0 {
        text.push('-');
    }
    for &digit in &digits[at..] {
        text.push(char::from(digit));
    }
}

fn room(value: &Value) -> usize {
    match value {
        Value::String(string) => string.len(),
        Value::Symbol(symbol) | Value::Keyword(symbol) => symbol.name().len(),
        _ => ROOM,
    }
}
