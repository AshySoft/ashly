use std::borrow::Cow;
use std::fmt::Write as _;

use saphyr_parser::{Event, Marker, Parser, ScalarStyle, Span, Tag};

use crate::error::Fault;
use crate::gathered::{Fail, Gathered, Next, Place, Text};
use crate::hash::{HashMap, HashSet};
use crate::layout::{Array, Counted};
use crate::numbers;
use crate::printer::{culprit, write_digits};
use crate::stepping::{self, items};
use crate::strings;
use crate::table::Table;
use crate::value::{Float, Value};
use crate::vector::Vector;
use crate::writing::data_of;

const WRITTEN: &str = "a string takes every write";
const CORE: &str = "tag:yaml.org,2002:";
const LONGEST_KEY: usize = 1024;

enum Wrong {
    At(Marker),
    Second(Marker),
    Fault(Fault),
}

enum Key {
    Value(Value),
    Merge(Marker),
}

struct Mapping {
    own: Table,
    merged: Option<Table>,
    key: Option<Key>,
    anchor: usize,
}

enum Open {
    Sequence(Vec<Value>, usize),
    Mapping(Box<Mapping>),
}

#[derive(Default)]
struct Builder {
    anchors: HashMap<usize, Value>,
    open: Vec<Open>,
}

#[repr(C)]
pub(crate) struct Stream {
    gathered: Gathered,
    pending: Array<Value>,
}

impl Wrong {
    fn fault(self, start: Place) -> Fault {
        let placed = |marker: Marker| {
            let line = marker.line() as u64;
            let column = marker.col() as u64 + 1;
            if line == 1 { (start.line, start.column + column) } else { (start.line + line - 1, column) }
        };
        match self {
            Self::At(marker) => {
                let (line, column) = placed(marker);
                Fault::NotYaml(line, column)
            }
            Self::Second(marker) => {
                let (line, column) = placed(marker);
                Fault::SecondYamlDocument(line, column)
            }
            Self::Fault(fault) => fault,
        }
    }
}

pub(crate) fn parse(text: &Value) -> Result<Value, Fault> {
    let held = data_of(text)?;
    let pieces = held.pieces();
    let bytes: Cow<'_, [u8]> =
        if let [piece] = pieces[..] { Cow::Borrowed(piece) } else { Cow::Owned(pieces.concat()) };
    let text = str::from_utf8(&bytes).map_err(|error| {
        let place = Place::START.after(&bytes[..error.valid_up_to()]);
        Fault::NotYaml(place.line, place.column + 1)
    })?;
    let documents = documents(text, true).map_err(|wrong| wrong.fault(Place::START))?;
    Ok(documents.into_iter().next().unwrap_or(Value::Empty))
}

fn documents(text: &str, one: bool) -> Result<Vec<Value>, Wrong> {
    let mut parser = Parser::new_from_str(text);
    let mut documents = Vec::new();
    let mut builder = Builder::default();
    while let Some(next) = parser.next_event() {
        let (event, span) = next.map_err(|error| Wrong::At(within(text, *error.marker())))?;
        match event {
            Event::StreamEnd => break,
            Event::DocumentStart(_) => {
                if one && !documents.is_empty() {
                    return Err(Wrong::Second(span.start));
                }
                builder = Builder::default();
            }
            Event::StreamStart | Event::DocumentEnd | Event::Nothing => {}
            event => {
                if let Some(document) = builder.event(event, span)? {
                    documents.push(document);
                }
            }
        }
    }
    Ok(documents)
}

fn within(text: &str, marker: Marker) -> Marker {
    let length = text.chars().count();
    if marker.index() < length {
        return marker;
    }
    let lines = text.matches('\n').count();
    let column = text.rsplit('\n').next().map_or(0, |last| last.chars().count());
    Marker::new(length, lines + 1, column)
}

fn tag_name(tag: &Tag) -> String {
    if tag.handle == CORE { format!("!!{}", tag.suffix) } else { format!("{}{}", tag.handle, tag.suffix) }
}

fn core(tag: &Tag) -> Option<&str> {
    if tag.handle == CORE {
        Some(&tag.suffix)
    } else if tag.handle.is_empty() {
        tag.suffix.strip_prefix(CORE)
    } else {
        None
    }
}

fn is_open(tag: &Tag) -> bool {
    (tag.handle.is_empty() && tag.suffix == "!") || (tag.handle == "!" && tag.suffix.is_empty())
}

fn checked(tag: Option<&Tag>, kind: &str, at: Marker) -> Result<(), Wrong> {
    let Some(tag) = tag else { return Ok(()) };
    match core(tag) {
        _ if is_open(tag) => Ok(()),
        Some(named) if named == kind => Ok(()),
        Some("str" | "int" | "float" | "bool" | "null" | "seq" | "map") => Err(Wrong::At(at)),
        _ => Err(Wrong::Fault(Fault::UnknownYamlTag(culprit(tag_name(tag))))),
    }
}

impl Builder {
    fn event(&mut self, event: Event<'_>, span: Span) -> Result<Option<Value>, Wrong> {
        let at = span.start;
        let (value, anchor) = match event {
            Event::Scalar(text, style, anchor, tag) => {
                let keyed = matches!(self.open.last(), Some(Open::Mapping(mapping)) if mapping.key.is_none());
                if keyed && style == ScalarStyle::Plain && tag.is_none() && text == "<<" {
                    if let Some(Open::Mapping(mapping)) = self.open.last_mut() {
                        mapping.key = Some(Key::Merge(at));
                    }
                    return Ok(None);
                }
                (scalar(&text, style, tag.as_deref(), at)?, anchor)
            }
            Event::SequenceStart(anchor, tag) => {
                checked(tag.as_deref(), "seq", at)?;
                self.open.push(Open::Sequence(Vec::new(), anchor));
                return Ok(None);
            }
            Event::MappingStart(anchor, tag) => {
                checked(tag.as_deref(), "map", at)?;
                let mapping = Mapping { own: Table::sized(0), merged: None, key: None, anchor };
                self.open.push(Open::Mapping(Box::new(mapping)));
                return Ok(None);
            }
            Event::SequenceEnd | Event::MappingEnd => match self.open.pop().expect("a node is open") {
                Open::Sequence(items, anchor) => (Value::vector(Vector::of_any(items)), anchor),
                Open::Mapping(mapping) => (*mapping).made()?,
            },
            Event::Alias(anchor) => (self.anchors.get(&anchor).cloned().ok_or(Wrong::At(at))?, 0),
            _ => return Ok(None),
        };
        if anchor != 0 {
            self.anchors.insert(anchor, value.clone());
        }
        self.complete(value)
    }

    fn complete(&mut self, value: Value) -> Result<Option<Value>, Wrong> {
        match self.open.last_mut() {
            None => Ok(Some(value)),
            Some(Open::Sequence(items, _)) => {
                items.push(value);
                Ok(None)
            }
            Some(Open::Mapping(mapping)) => {
                match mapping.key.take() {
                    None => mapping.key = Some(Key::Value(value)),
                    Some(Key::Value(key)) => {
                        if mapping.own.get(&key).map_err(Wrong::Fault)?.is_some() {
                            return Err(Wrong::Fault(Fault::KeyTwice(culprit(key))));
                        }
                        mapping.own.insert(key, value).map_err(Wrong::Fault)?;
                    }
                    Some(Key::Merge(at)) => mapping.merge(&value, at)?,
                }
                Ok(None)
            }
        }
    }
}

#[expect(clippy::disallowed_methods, reason = "reading YAML text runs to its end")]
impl Mapping {
    fn merge(&mut self, value: &Value, at: Marker) -> Result<(), Wrong> {
        if self.merged.is_some() {
            return Err(Wrong::Fault(Fault::KeyTwice(culprit(Value::string("<<".to_owned())))));
        }
        let sources: Vec<Value> = match value {
            Value::Table(..) => vec![value.clone()],
            Value::Vector(stamp, vector) if vector.at(*stamp).is_any() => vector.at(*stamp).values().collect(),
            _ => return Err(Wrong::At(at)),
        };
        let mut merged = Table::sized(0);
        let mut seen = HashSet::default();
        for source in sources {
            if let Value::Table(stamp, table) = &source
                && !seen.insert((Counted::as_ptr(table), *stamp))
            {
                continue;
            }
            let Some(source) = source.as_table() else { return Err(Wrong::At(at)) };
            for (key, value) in source.entries() {
                if merged.get(key).map_err(Wrong::Fault)?.is_none() {
                    merged.insert(key.clone(), value.clone()).map_err(Wrong::Fault)?;
                }
            }
        }
        self.merged = Some(merged);
        Ok(())
    }

    fn made(self) -> Result<(Value, usize), Wrong> {
        let Some(mut table) = self.merged else { return Ok((Value::table(self.own), self.anchor)) };
        for (key, value) in self.own.entries() {
            table.insert(key.clone(), value.clone()).map_err(Wrong::Fault)?;
        }
        Ok((Value::table(table), self.anchor))
    }
}

fn scalar(text: &str, style: ScalarStyle, tag: Option<&Tag>, at: Marker) -> Result<Value, Wrong> {
    let string = || Value::string(text.to_owned());
    let Some(tag) = tag else {
        return if style == ScalarStyle::Plain { resolved(text) } else { Ok(string()) };
    };
    if is_open(tag) {
        return Ok(string());
    }
    let read = match core(tag) {
        Some("str") => return Ok(string()),
        Some("null") => null(text).then_some(Value::Empty),
        Some("bool") => boolean(text),
        Some("int") => return integer(text).unwrap_or(Err(Wrong::At(at))),
        Some("float") => {
            let decimal = digits(text.strip_prefix(['-', '+']).unwrap_or(text), 10);
            return float(text).or_else(|| decimal.then(|| float_of(text))).unwrap_or(Err(Wrong::At(at)));
        }
        Some("seq" | "map") => None,
        _ => return Err(Wrong::Fault(Fault::UnknownYamlTag(culprit(tag_name(tag))))),
    };
    read.ok_or(Wrong::At(at))
}

fn null(text: &str) -> bool {
    matches!(text, "" | "~" | "null" | "Null" | "NULL")
}

fn boolean(text: &str) -> Option<Value> {
    match text {
        "true" | "True" | "TRUE" => Some(Value::True),
        "false" | "False" | "FALSE" => Some(Value::False),
        _ => None,
    }
}

fn digits(text: &str, radix: u32) -> bool {
    !text.is_empty() && text.chars().all(|character| character.is_digit(radix))
}

fn integer(text: &str) -> Option<Result<Value, Wrong>> {
    let (digits_of, radix) = if let Some(rest) = text.strip_prefix("0o") {
        (rest, 8)
    } else if let Some(rest) = text.strip_prefix("0x") {
        (rest, 16)
    } else {
        (text, 10)
    };
    let unsigned = if radix == 10 { digits_of.trim_start_matches(['-', '+']) } else { digits_of };
    if !digits(unsigned, radix) || radix == 10 && digits_of.len() > unsigned.len() + 1 {
        return None;
    }
    let read = i64::from_str_radix(digits_of, radix).ok().map(Value::Integer);
    Some(
        read.or_else(|| numbers::read(digits_of, radix))
            .ok_or_else(|| Wrong::Fault(Fault::IntegerTooLarge(culprit(text)))),
    )
}

fn float_of(text: &str) -> Result<Value, Wrong> {
    text.parse::<f64>()
        .ok()
        .filter(|float| float.is_finite())
        .map(|float| Value::Float(Float::new(float)))
        .ok_or_else(|| Wrong::Fault(Fault::FloatOutOfRange(culprit(text))))
}

fn float(text: &str) -> Option<Result<Value, Wrong>> {
    let unsigned = text.strip_prefix(['-', '+']).unwrap_or(text);
    if matches!(unsigned, ".inf" | ".Inf" | ".INF") || matches!(text, ".nan" | ".NaN" | ".NAN") {
        return Some(Err(Wrong::Fault(Fault::FloatOutOfRange(culprit(text)))));
    }
    let (mantissa, exponent) = match unsigned.find(['e', 'E']) {
        Some(at) => (&unsigned[..at], Some(&unsigned[at + 1..])),
        None => (unsigned, None),
    };
    let (whole, fraction) = match mantissa.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (mantissa, None),
    };
    let numbered = match fraction {
        None => digits(whole, 10),
        Some(fraction) if whole.is_empty() => digits(fraction, 10),
        Some(fraction) => digits(whole, 10) && (fraction.is_empty() || digits(fraction, 10)),
    };
    let exponent_ok = exponent.is_none_or(|exponent| digits(exponent.strip_prefix(['-', '+']).unwrap_or(exponent), 10));
    (numbered && exponent_ok && (fraction.is_some() || exponent.is_some())).then(|| float_of(text))
}

fn resolved(text: &str) -> Result<Value, Wrong> {
    if null(text) {
        return Ok(Value::Empty);
    }
    if let Some(value) = boolean(text) {
        return Ok(value);
    }
    integer(text).or_else(|| float(text)).unwrap_or_else(|| Ok(Value::string(text.to_owned())))
}

impl Stream {
    pub(crate) fn new() -> Self {
        Self { gathered: Gathered::new(), pending: Array::new() }
    }

    pub(crate) fn next(&mut self) -> Result<Next, Fault> {
        if let Some(document) = self.pending.edit().pop() {
            return Ok(Next::Value(document));
        }
        let pending = &mut self.pending;
        self.gathered.next(|text| step(text, pending), Fault::NotYaml)
    }

    pub(crate) fn feed(&mut self, chunk: &Value, end: &Value) -> Result<(), Fault> {
        self.gathered.feed(chunk, end)
    }
}

fn step(text: &mut Text<'_>, pending: &mut Array<Value>) -> Result<Option<Next>, Fail> {
    if text.at == text.bytes.len() {
        return if text.complete { Ok(Some(Next::End)) } else { Err(Fail::Short) };
    }
    let cut = cut(text.bytes, text.at, text.complete).ok_or(Fail::Short)?;
    let source = str::from_utf8(&text.bytes[text.at..cut]).map_err(|error| Fail::Bad(text.at + error.valid_up_to()))?;
    let documents =
        documents(source, false).map_err(|wrong| Fail::Fault(wrong.fault(text.place.after(&text.bytes[..text.at]))))?;
    text.at = cut;
    let mut pending = pending.edit();
    pending.extend(documents.into_iter().rev());
    Ok(pending.pop().map(Next::Value))
}

fn marker(line: &[u8], mark: &[u8]) -> bool {
    line.starts_with(mark) && matches!(line.get(3), None | Some(b' ' | b'\t' | b'\r'))
}

fn cut(bytes: &[u8], at: usize, complete: bool) -> Option<usize> {
    let (mut content, mut started, mut opening) = (false, false, true);
    let mut line = at;
    while line < bytes.len() {
        let end = match bytes[line..].iter().position(|&byte| byte == b'\n') {
            Some(length) => line + length,
            None if complete => bytes.len(),
            None => return None,
        };
        let text = &bytes[line..end];
        let trimmed = text.trim_ascii_start();
        if marker(text, b"---") {
            if content || started {
                return Some(line);
            }
            (started, opening) = (true, false);
        } else if marker(text, b"...") {
            (content, started, opening) = (false, false, true);
        } else if !(trimmed.is_empty()
            || trimmed.starts_with(b"#")
            || text.first() == Some(&b'%') && opening && !content)
        {
            (content, opening) = (true, false);
        }
        line = end + 1;
    }
    complete.then_some(bytes.len())
}

#[derive(Clone, Copy)]
enum Spot {
    Top,
    Value,
    Item,
}

enum Task {
    Text(&'static str),
    Owned(String),
    Spaces(usize),
    Node(Value, usize, Spot),
}

pub(crate) fn string(value: &Value) -> Result<Value, Fault> {
    let mut out = String::new();
    let mut tasks = vec![Task::Node(value.clone(), 0, Spot::Top)];
    while let Some(task) = tasks.pop() {
        match task {
            Task::Text(text) => {
                strings::room(&mut out, strings::escaped(0))?;
                out.push_str(text);
            }
            Task::Owned(text) => {
                strings::room(&mut out, strings::escaped(text.len()))?;
                out.push_str(&text);
            }
            Task::Spaces(count) => strings::filled(&mut out, ' ', count)?,
            Task::Node(value, indent, spot) => {
                strings::room(&mut out, strings::need(&value))?;
                node(&mut out, &mut tasks, &value, indent, spot)?;
            }
        }
    }
    Ok(Value::string(out))
}

fn node(out: &mut String, tasks: &mut Vec<Task>, value: &Value, indent: usize, spot: Spot) -> Result<(), Fault> {
    let entries = match value {
        Value::Table(..) | Value::Record(_) => Some(entries(value)?),
        _ => None,
    };
    let items = match value {
        Value::Cons(_) => Some(items(value).owned()?),
        Value::Vector(stamp, vector) => Some(stepping::values(&vector.at(*stamp))?),
        Value::Set(stamp, set) => Some(stepping::keys(&set.at(*stamp)).owned()?),
        _ => None,
    };
    let empty = entries.as_ref().is_some_and(Vec::is_empty) || items.as_ref().is_some_and(Vec::is_empty);
    if empty || (entries.is_none() && items.is_none()) {
        if matches!(spot, Spot::Value) {
            out.push(' ');
        }
        match (entries.is_some(), items.is_some()) {
            (true, _) => out.push_str("{}"),
            (_, true) => out.push_str("[]"),
            _ => scalar_text(out, value)?,
        }
        out.push('\n');
        return Ok(());
    }
    let (inner, compact) = match spot {
        Spot::Top => (0, false),
        Spot::Value => {
            out.push('\n');
            (indent + 2, false)
        }
        Spot::Item => (indent + 2, true),
    };
    if let Some(entries) = entries {
        for (at, (key, value)) in entries.into_iter().enumerate().rev() {
            tasks.push(Task::Node(value, inner, Spot::Value));
            if key.chars().count() > LONGEST_KEY {
                tasks.push(Task::Text(":"));
                tasks.push(Task::Spaces(inner));
                tasks.push(Task::Text("\n"));
                tasks.push(Task::Owned(key));
                tasks.push(Task::Text("? "));
            } else {
                tasks.push(Task::Text(":"));
                tasks.push(Task::Owned(key));
            }
            if at > 0 || !compact {
                tasks.push(Task::Spaces(inner));
            }
        }
    } else {
        for (at, item) in items.expect("a collection has items").into_iter().enumerate().rev() {
            tasks.push(Task::Node(item, inner, Spot::Item));
            tasks.push(Task::Text("- "));
            if at > 0 || !compact {
                tasks.push(Task::Spaces(inner));
            }
        }
    }
    Ok(())
}

fn entries(value: &Value) -> Result<Vec<(String, Value)>, Fault> {
    if let Value::Record(record) = value {
        return Ok(record
            .entries()
            .map(|(field, value)| {
                let mut key = String::new();
                text(&mut key, field.name());
                (key, value.into_owned())
            })
            .collect());
    }
    let Some(table) = value.as_table() else { unreachable!("a mapping is a table or a record") };
    let mut names = HashSet::default();
    let named = stepping::any(stepping::keys(&table), |key| {
        Ok::<_, Fault>(matches!(key, Value::Symbol(_) | Value::Keyword(_)))
    })?;
    let mut entries = Vec::with_capacity(table.length());
    for entry in stepping::entries(&table) {
        let (key, value) = entry?;
        let mut written = String::new();
        match key {
            Value::String(stamp, name) => text(&mut written, &name.text(*stamp)),
            Value::Symbol(symbol) | Value::Keyword(symbol) => text(&mut written, symbol.name()),
            Value::Integer(_)
            | Value::Big(_)
            | Value::Float(_)
            | Value::Float32(_)
            | Value::True
            | Value::False
            | Value::Empty => {
                scalar_text(&mut written, key)?;
            }
            _ => return Err(Fault::NotAYamlKey(culprit(key))),
        }
        if named && matches!(key, Value::String(..) | Value::Symbol(_) | Value::Keyword(_)) {
            let name = match key {
                Value::String(stamp, name) => name.text(*stamp).to_owned(),
                Value::Symbol(symbol) | Value::Keyword(symbol) => symbol.name().to_owned(),
                _ => unreachable!("a key named by text"),
            };
            if !names.insert(name.clone()) {
                return Err(Fault::KeyTwice(culprit(Value::string(name))));
            }
        }
        entries.push((written, value.clone()));
    }
    Ok(entries)
}

fn scalar_text(out: &mut String, value: &Value) -> Result<(), Fault> {
    match value {
        Value::Empty => out.push_str("null"),
        Value::True => out.push_str("true"),
        Value::False => out.push_str("false"),
        Value::Integer(_) | Value::Big(_) | Value::Float(_) | Value::Float32(_) => {
            write_digits(value, out).expect(WRITTEN);
        }
        Value::String(stamp, name) => text(out, &name.text(*stamp)),
        Value::Symbol(symbol) | Value::Keyword(symbol) => text(out, symbol.name()),
        _ => return Err(Fault::NotAYamlValue(culprit(value))),
    }
    Ok(())
}

fn printed(character: char) -> bool {
    matches!(character, '\u{20}'..='\u{7e}' | '\u{a0}'..='\u{2027}' | '\u{202a}'..='\u{d7ff}' | '\u{e000}'..='\u{fefe}' | '\u{ff00}'..='\u{fffd}' | '\u{10000}'..)
}

fn plain(text: &str) -> bool {
    let Some(first) = text.chars().next() else { return false };
    let older = ["y", "n", "yes", "no", "on", "off"].iter().any(|word| text.eq_ignore_ascii_case(word));
    !older
        && matches!(resolved(text), Ok(Value::String(..)))
        && !"-?:,[]{}#&*!|>'\"%@` ".contains(first)
        && !text.starts_with("...")
        && !text.ends_with([' ', ':'])
        && !text.contains(": ")
        && !text.contains(" #")
        && text.chars().all(printed)
}

fn text(out: &mut String, text: &str) {
    if plain(text) {
        out.push_str(text);
        return;
    }
    out.push('"');
    for character in text.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\0' => out.push_str("\\0"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\u{0}'..='\u{1f}' | '\u{7f}'..='\u{9f}' => write!(out, "\\x{:02x}", u32::from(character)).expect(WRITTEN),
            '\u{2028}' | '\u{2029}' | '\u{feff}' | '\u{fffe}' | '\u{ffff}' => {
                write!(out, "\\u{:04x}", u32::from(character)).expect(WRITTEN);
            }
            _ => out.push(character),
        }
    }
    out.push('"');
}
