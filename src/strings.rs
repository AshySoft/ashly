use std::borrow::Cow;
use std::fmt::{self, Write};
use std::iter;
use std::ops::RangeInclusive;
use std::sync::atomic::{AtomicBool, Ordering};

use unicode_normalization::UnicodeNormalization;
use unicode_segmentation::UnicodeSegmentation;

use crate::budget;
use crate::builtins::{natural, option, options};
use crate::error::Fault;
use crate::numbers::whole;
use crate::printer::{Ungrouped, culprit, write_digits};
use crate::value::Value;
use crate::vector::{Element, Item, Vector};
use crate::walk::{Walk, lone};

const MOST_DECIMALS: usize = 1074;
const ROOM: usize = 8;
const WRITTEN: &str = "a string takes every write";
const PIECE: usize = 8192;

const COMBINED_ACCENTS: RangeInclusive<char> = '\u{300}'..='\u{36f}';

pub(crate) fn character(point: &Value) -> Result<Value, Fault> {
    let found = u32::try_from(whole(point)?).ok().and_then(char::from_u32);
    let found = found.ok_or_else(|| Fault::NotACodePoint(culprit(point)))?;
    Ok(Value::string(found))
}

pub(crate) fn code(text: &Value) -> Result<Value, Fault> {
    Ok(Value::Integer(u32::from(sole(text)?).into()))
}

pub(crate) fn string(values: &[Value]) -> Value {
    if let [string @ Value::String(..)] = values {
        return string.clone();
    }
    let mut text = String::with_capacity(values.iter().map(room).sum());
    for value in values {
        write_text(&mut text, value);
    }
    Value::string(text)
}

pub(crate) fn join(series: &Value, separator: &Value) -> Result<Value, Fault> {
    let Some(separator) = separator.as_text() else { return Err(Fault::NotAString(culprit(separator))) };
    let mut walk = Walk::of(series.clone())?;
    let mut joined = String::new();
    let mut first = true;
    while let Some(item) = walk.next()? {
        if !first {
            joined.push_str(&separator);
        }
        write_text(&mut joined, &item);
        first = false;
    }
    Ok(Value::string(joined))
}

pub(crate) fn decimals(value: &Value, count: usize) -> Result<Value, Fault> {
    let (digits, held) = match value {
        Value::Integer(integer) => (integer.to_string(), 0),
        Value::Big(integer) => {
            budget::spend(crate::numbers::words(integer))?;
            (integer.to_string(), 0)
        }
        Value::Float(float) => {
            let held = count.min(MOST_DECIMALS);
            (format!("{:.held$}", float.get()), held)
        }
        Value::Float32(float) => {
            let held = count.min(MOST_DECIMALS);
            (format!("{:.held$}", f64::from(float.get())), held)
        }
        _ => return Err(Fault::NotANumber(culprit(value))),
    };
    let mut text = match digits.strip_prefix('-') {
        Some(zeros) if !zeros.contains(|digit| matches!(digit, '1'..='9')) => zeros.to_owned(),
        _ => digits,
    };
    if held == 0 && count > 0 {
        text.push('.');
    }
    filled(&mut text, '0', count - held)?;
    Ok(Value::string(text))
}

pub(crate) fn pad(value: &Value, given: &[Value]) -> Result<Value, Fault> {
    let [start, end, with] = options(given, ["start", "end", "with"])?;
    let (start, end) = (start.map_or(Ok(0), natural)?, end.map_or(Ok(0), natural)?);
    let fill = with.map_or(Ok(' '), sole)?;
    let mut text = String::new();
    write_text(&mut text, value);
    let width = text.chars().count();
    let before = start.saturating_sub(width);
    let after = end.saturating_sub(width + before);
    let mut padded = String::new();
    filled(&mut padded, fill, before)?;
    padded.push_str(&text);
    filled(&mut padded, fill, after)?;
    Ok(Value::string(padded))
}

pub(crate) fn filled(text: &mut String, fill: char, count: usize) -> Result<(), Fault> {
    let length = fill.len_utf8().checked_mul(count).ok_or(Fault::TooLong)?;
    budget::spend_count(count)?;
    text.try_reserve(length).map_err(|_| Fault::TooLong)?;
    text.extend(iter::repeat_n(fill, count));
    Ok(())
}

pub(crate) fn sole(value: &Value) -> Result<char, Fault> {
    let Some(text) = value.as_text() else { return Err(Fault::NotAString(culprit(value))) };
    let mut characters = text.chars();
    match (characters.next(), characters.next()) {
        (Some(character), None) => Ok(character),
        _ => Err(Fault::NotACharacter(culprit(value))),
    }
}

pub(crate) fn split(text: &Value, options: &[Value]) -> Result<Value, Fault> {
    let Some(text) = text.as_text() else { return Err(Fault::NotAString(culprit(text))) };
    let given = option(options, "separator")?;
    let separator = match given.map(|given| (given, given.as_text())) {
        None => Cow::Borrowed(" "),
        Some((given, Some(separator))) if separator.is_empty() => {
            return Err(Fault::NothingToSplitAt(culprit(given)));
        }
        Some((_, Some(separator))) => Cow::Owned(separator.to_owned()),
        Some((other, None)) => return Err(Fault::NotAString(culprit(other))),
    };
    budget::spend_count(text.len())?;
    let parts = text.split(&*separator).map(|part| match part.as_bytes() {
        &[byte] => lone(char::from(byte)),
        _ => Value::string(part.to_owned()),
    });
    Ok(Value::listed(parts.collect::<Vec<_>>()))
}

pub(crate) fn trim(text: &Value, start: bool, end: bool) -> Result<Value, Fault> {
    let Some(text) = text.as_text() else { return Err(Fault::NotAString(culprit(text))) };
    budget::spend_count(text.len())?;
    let trimmed = if start { text.trim_start() } else { &text };
    let trimmed = if end { trimmed.trim_end() } else { trimmed };
    Ok(Value::string(trimmed.to_owned()))
}

pub(crate) fn recase(text: &Value, case: fn(&str) -> String) -> Result<Value, Fault> {
    let Some(text) = text.as_text() else { return Err(Fault::NotAString(culprit(text))) };
    budget::spend_count(text.len())?;
    Ok(Value::string(case(&text)))
}

pub(crate) fn fold_case(text: &str) -> String {
    caseless::default_case_fold_str(text)
}

pub(crate) fn segments(text: &Value, cut: fn(&str) -> Vec<&str>) -> Result<Value, Fault> {
    let Some(text) = text.as_text() else { return Err(Fault::NotAString(culprit(text))) };
    budget::spend_count(text.len())?;
    Ok(Value::listed(cut(&text).into_iter().map(|piece| Value::string(piece.to_owned())).collect::<Vec<_>>()))
}

pub(crate) fn graphemes(text: &str) -> Vec<&str> {
    text.graphemes(true).collect()
}

pub(crate) fn words(text: &str) -> Vec<&str> {
    text.unicode_words().collect()
}

pub(crate) fn sentences(text: &str) -> Vec<&str> {
    text.split_sentence_bounds().collect()
}

pub(crate) fn normalize(text: &Value, options: &[Value]) -> Result<Value, Fault> {
    let Some(text) = text.as_text() else { return Err(Fault::NotAString(culprit(text))) };
    let form = option(options, "form")?;
    budget::spend_count(text.len())?;
    let named = match form {
        None => "nfc",
        Some(Value::Keyword(form)) => form.name(),
        Some(_) => "",
    };
    let normal: String = match named {
        "nfc" => text.nfc().collect(),
        "nfd" => text.nfd().collect(),
        "nfkc" => text.nfkc().collect(),
        "nfkd" => text.nfkd().collect(),
        _ => return Err(Fault::NotAForm(culprit(form.expect("a form named none of the four was given")))),
    };
    Ok(Value::string(normal))
}

pub(crate) fn encode(text: &Value) -> Result<Value, Fault> {
    let Some(text) = text.as_text() else { return Err(Fault::NotAString(culprit(text))) };
    budget::spend_count(text.len())?;
    Ok(Value::vector(Vector::of_bytes(&Item::Number(Element::Uint8), text.as_bytes())))
}

pub(crate) fn decode(bytes: &Value) -> Result<Value, Fault> {
    let Some(vector) = bytes.as_vector() else { return Err(Fault::NotA(culprit("(vector :uint8)"), culprit(bytes))) };
    if vector.element() != Some(Element::Uint8) {
        return Err(Fault::NotA(culprit("(vector :uint8)"), culprit(bytes)));
    }
    budget::spend_count(vector.length())?;
    let text = String::from_utf8(vector.chunks().collect::<Vec<_>>().concat());
    text.map(Value::string).map_err(|_| Fault::NotText(culprit(bytes)))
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
        Value::String(stamp, string) => {
            let string = string.text(*stamp);
            budget::charge_count(string.len());
            out.write_str(&string)
        }
        Value::Symbol(symbol) | Value::Keyword(symbol) => {
            budget::charge_count(symbol.name().len());
            out.write_str(symbol.name())
        }
        Value::Integer(_) | Value::Big(_) | Value::Float(_) | Value::Float32(_) => write_digits(value, out),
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
        Value::String(stamp, string) => string.text(*stamp).len(),
        Value::Symbol(symbol) | Value::Keyword(symbol) => symbol.name().len(),
        _ => ROOM,
    }
}
