use std::fmt::{self, Write};
use std::iter;
use std::ops::RangeInclusive;
use std::slice;
use std::sync::atomic::{AtomicBool, Ordering};

use num_bigint::Sign;
use unicode_normalization::UnicodeNormalization;
use unicode_segmentation::UnicodeSegmentation;

use crate::builtins::{natural, option, options};
use crate::error::Fault;
use crate::numbers::whole;
use crate::printer::{Ungrouped, culprit, write_digits};
use crate::stepping::Countdown;
use crate::value::Value;
use crate::vector::{Element, Item, Vector};
use crate::walk::{Walk, lone};

const MOST_DECIMALS: usize = 1074;
const ROOM: usize = 8;
const INTEGER: usize = 20;
const FLOAT: usize = 32;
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

pub(crate) fn string(values: &[Value]) -> Result<Value, Fault> {
    if let [string @ Value::String(..)] = values {
        return Ok(string.clone());
    }
    let mut text = String::new();
    room(&mut text, values.iter().map(spare).fold(0, usize::saturating_add))?;
    for value in values {
        write_text(&mut text, value)?;
    }
    Ok(Value::string(text))
}

pub(crate) fn join(series: &Value, separator: &Value) -> Result<Value, Fault> {
    let Some(separator) = separator.as_text() else { return Err(Fault::NotAString(culprit(separator))) };
    let mut walk = Walk::of(series.clone())?;
    let mut joined = String::new();
    let mut first = true;
    while let Some(item) = walk.next()? {
        if !first {
            room(&mut joined, separator.len())?;
            joined.push_str(&separator);
        }
        write_text(&mut joined, &item)?;
        first = false;
    }
    Ok(Value::string(joined))
}

pub(crate) fn decimals(value: &Value, count: usize) -> Result<Value, Fault> {
    decimal_text(value, count).map(Value::string)
}

fn decimal_text(value: &Value, count: usize) -> Result<String, Fault> {
    let (digits, held) = match value {
        Value::Integer(integer) => (integer.to_string(), 0),
        Value::Big(integer) => (integer.to_string(), 0),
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
    Ok(text)
}

pub(crate) fn format(template: &Value, values: &[Value]) -> Result<Value, Fault> {
    let Some(template) = template.as_text() else { return Err(Fault::NotAString(culprit(template))) };
    let mut given = values.iter();
    let mut text = String::with_capacity(template.len());
    let mut left: &str = &template;
    while let Some(at) = left.find('%') {
        text.push_str(&left[..at]);
        left = directive(&left[at..], &mut given, &mut text)?;
    }
    text.push_str(left);
    match given.next() {
        Some(value) => Err(Fault::NoDirectiveFor(culprit(value))),
        None => Ok(Value::string(text)),
    }
}

fn directive<'a>(left: &'a str, given: &mut slice::Iter<'_, Value>, text: &mut String) -> Result<&'a str, Fault> {
    let bytes = left.as_bytes();
    let (mut at, mut group, mut zeros) = (1, false, false);
    loop {
        match bytes.get(at) {
            Some(b',') if !group => group = true,
            Some(b'0') if !zeros => zeros = true,
            _ => break,
        }
        at += 1;
    }
    let width = count_at(bytes, &mut at);
    let places = (bytes.get(at) == Some(&b'.')).then(|| {
        at += 1;
        count_at(bytes, &mut at)
    });
    let letter = left[at..].chars().next();
    let end = at + letter.map_or(0, char::len_utf8);
    let (seen, rest) = left.split_at(end);
    let bare = !group && !zeros && width.is_none() && places.is_none();
    let fits = match letter {
        Some('%' | 'n') if bare => {
            text.push(if letter == Some('%') { '%' } else { '\n' });
            return Ok(rest);
        }
        Some('s') => !group && !zeros && places.is_none(),
        Some('d') => places.is_none(),
        Some('x' | 'b') => !group && places.is_none(),
        Some('f') => places.is_none_or(|count| count.is_some()),
        _ => false,
    };
    let Some(letter) = letter.filter(|_| fits) else { return Err(Fault::NotADirective(culprit(seen))) };
    let Some(value) = given.next() else { return Err(Fault::NoValueFor(culprit(seen))) };
    let mut body = written(letter, value, places.flatten())?;
    let negative = body.starts_with('-');
    if negative {
        body.remove(0);
    }
    if group {
        body = grouped(&body);
    }
    let (width, sign) = (width.unwrap_or(0), usize::from(negative));
    let length = body.chars().count();
    let zeros = if zeros { width.saturating_sub(sign).saturating_sub(length) } else { 0 };
    filled(text, ' ', width.saturating_sub(sign.saturating_add(zeros).saturating_add(length)))?;
    if negative {
        text.push('-');
    }
    filled(text, '0', zeros)?;
    text.push_str(&body);
    Ok(rest)
}

fn count_at(bytes: &[u8], at: &mut usize) -> Option<usize> {
    let start = *at;
    let mut count: usize = 0;
    while let Some(digit @ b'0'..=b'9') = bytes.get(*at) {
        count = count.saturating_mul(10).saturating_add(usize::from(digit - b'0'));
        *at += 1;
    }
    (*at > start).then_some(count)
}

fn written(letter: char, value: &Value, places: Option<usize>) -> Result<String, Fault> {
    let mut body = String::new();
    match (letter, value) {
        ('s', _) => body = whole_text(value)?,
        ('f', Value::Float(_) | Value::Float32(_)) => match places {
            Some(count) => body = decimal_text(value, count)?,
            None => write_text(&mut body, value)?,
        },
        ('f', _) => return Err(Fault::NotA(culprit(":float"), culprit(value))),
        (_, Value::Integer(integer)) => {
            let integer = *integer;
            let magnitude = integer.unsigned_abs();
            let written = match letter {
                'x' => write!(body, "{}{magnitude:x}", if integer < 0 { "-" } else { "" }),
                'b' => write!(body, "{}{magnitude:b}", if integer < 0 { "-" } else { "" }),
                _ => write!(body, "{integer}"),
            };
            written.expect(WRITTEN);
        }
        (_, Value::Big(integer)) => {
            if integer.sign() == Sign::Minus {
                body.push('-');
            }
            let digits = match letter {
                'x' => integer.magnitude().to_str_radix(16),
                'b' => integer.magnitude().to_str_radix(2),
                _ => integer.magnitude().to_string(),
            };
            body.push_str(&digits);
        }
        _ => return Err(Fault::NotAnInteger(culprit(value))),
    }
    Ok(body)
}

fn grouped(body: &str) -> String {
    let (integral, rest) = body.split_at(body.find('.').unwrap_or(body.len()));
    let length = integral.chars().count();
    let mut out = String::with_capacity(body.len() + length / 3);
    for (index, digit) in integral.chars().enumerate() {
        if index > 0 && (length - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out.push_str(rest);
    out
}

pub(crate) fn pad(value: &Value, given: &[Value]) -> Result<Value, Fault> {
    let [start, end, with] = options(given, ["start", "end", "with"])?;
    let (start, end) = (start.map_or(Ok(0), natural)?, end.map_or(Ok(0), natural)?);
    let fill = with.map_or(Ok(' '), sole)?;
    let mut text = String::new();
    write_text(&mut text, value)?;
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
    let held = given.map(|given| (given, given.as_text()));
    let separator: &str = match &held {
        None => " ",
        Some((given, Some(separator))) if separator.is_empty() => {
            return Err(Fault::NothingToSplitAt(culprit(*given)));
        }
        Some((_, Some(separator))) => separator,
        Some((other, None)) => return Err(Fault::NotAString(culprit(*other))),
    };
    let parts = text.split(separator).map(|part| match part.as_bytes() {
        &[byte] => lone(char::from(byte)),
        _ => Value::string(part.to_owned()),
    });
    Ok(Value::listed(parts.collect::<Vec<_>>()))
}

pub(crate) fn trim(text: &Value, start: bool, end: bool) -> Result<Value, Fault> {
    let Some(text) = text.as_text() else { return Err(Fault::NotAString(culprit(text))) };
    let trimmed = if start { text.trim_start() } else { &text };
    let trimmed = if end { trimmed.trim_end() } else { trimmed };
    Ok(Value::string(trimmed.to_owned()))
}

pub(crate) fn recase(text: &Value, case: fn(&str) -> String) -> Result<Value, Fault> {
    let Some(text) = text.as_text() else { return Err(Fault::NotAString(culprit(text))) };
    Ok(Value::string(case(&text)))
}

pub(crate) fn fold_case(text: &str) -> String {
    caseless::default_case_fold_str(text)
}

pub(crate) fn segments(text: &Value, cut: fn(&str) -> Vec<&str>) -> Result<Value, Fault> {
    let Some(text) = text.as_text() else { return Err(Fault::NotAString(culprit(text))) };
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
    Ok(Value::vector(Vector::of_bytes(&Item::Number(Element::Uint8), text.as_bytes())))
}

pub(crate) fn decode(bytes: &Value) -> Result<Value, Fault> {
    let Some(vector) = bytes.as_vector() else { return Err(Fault::NotA(culprit("(vector :uint8)"), culprit(bytes))) };
    if vector.element() != Some(Element::Uint8) {
        return Err(Fault::NotA(culprit("(vector :uint8)"), culprit(bytes)));
    }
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

pub(crate) fn write_text(text: &mut String, value: &Value) -> Result<(), Fault> {
    match value {
        Value::Integer(integer) => {
            room(text, INTEGER)?;
            write_integer(text, *integer);
            Ok(())
        }
        Value::String(stamp, string) => pushed(text, &string.text(*stamp)),
        Value::Symbol(symbol) | Value::Keyword(symbol) => pushed(text, symbol.name()),
        _ => Roomy::into(text, |roomy| text_into(roomy, value)),
    }
}

fn pushed(text: &mut String, piece: &str) -> Result<(), Fault> {
    room(text, piece.len())?;
    text.push_str(piece);
    Ok(())
}

pub(crate) fn whole_text(value: &Value) -> Result<String, Fault> {
    let mut text = String::new();
    Roomy::into(&mut text, |roomy| write!(roomy, "{}", Ungrouped(value)))?;
    Ok(text)
}

#[inline]
pub(crate) fn room(out: &mut String, need: usize) -> Result<(), Fault> {
    if out.capacity() - out.len() >= need {
        return Ok(());
    }
    out.try_reserve(need).map_err(|_| Fault::TooLong)
}

pub(crate) fn bound(value: &Value) -> Option<usize> {
    match value {
        Value::String(stamp, text) => Some(text.text(*stamp).len()),
        Value::Symbol(symbol) | Value::Keyword(symbol) => Some(symbol.name().len()),
        Value::Integer(_) => Some(INTEGER),
        Value::Float(_) | Value::Float32(_) => Some(FLOAT),
        Value::Big(integer) => usize::try_from(integer.bits() / 3 + 2).ok(),
        _ => None,
    }
}

pub(crate) fn need(value: &Value) -> usize {
    escaped(bound(value).unwrap_or(0))
}

pub(crate) fn escaped(length: usize) -> usize {
    length.saturating_mul(6).saturating_add(PIECE)
}

struct Roomy<'a> {
    text: &'a mut String,
    failed: Option<Fault>,
    countdown: Countdown,
}

impl<'a> Roomy<'a> {
    fn into(text: &'a mut String, write: impl FnOnce(&mut Self) -> fmt::Result) -> Result<(), Fault> {
        let mut roomy = Self { text, failed: None, countdown: Countdown::new() };
        match write(&mut roomy) {
            Ok(()) => Ok(()),
            Err(fmt::Error) => Err(roomy.failed.unwrap_or(Fault::TooLong)),
        }
    }
}

impl Write for Roomy<'_> {
    #[inline]
    fn write_str(&mut self, text: &str) -> fmt::Result {
        if let Err(fault) = self.countdown.turn().map_err(Fault::from).and_then(|()| room(self.text, text.len())) {
            self.failed = Some(fault);
            return Err(fmt::Error);
        }
        self.text.push_str(text);
        Ok(())
    }
}

pub(crate) fn text_into(out: &mut impl Write, value: &Value) -> fmt::Result {
    match value {
        Value::String(stamp, string) => {
            let string = string.text(*stamp);
            out.write_str(&string)
        }
        Value::Symbol(symbol) | Value::Keyword(symbol) => out.write_str(symbol.name()),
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

fn spare(value: &Value) -> usize {
    bound(value).unwrap_or(ROOM)
}
