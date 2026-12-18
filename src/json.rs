use std::borrow::Cow;
use std::fmt::Write as _;
use std::mem;
use std::rc::Rc;

use crate::error::Fault;
use crate::gathered::{Fail, Gathered, Next, Place, Text, failed};
use crate::hash::HashSet;
use crate::layout::{Array, Maybe, Words};
use crate::numbers::{self, whole};
use crate::printer::{culprit, write_digits};
use crate::stepping::{self, items};
use crate::strings;
use crate::table::Table;
use crate::value::{Float, Value};
use crate::vector::Vector;
use crate::writing::data_of;

const WRITTEN: &str = "a string takes every write";

type Entries = Vec<(Option<Rc<str>>, Value)>;

struct Parser<'a> {
    bytes: &'a [u8],
    at: usize,
    complete: bool,
}

enum Open {
    Array(Vec<Value>),
    Object(Table, Value),
}

#[repr(C)]
pub(crate) struct Stream {
    gathered: Gathered,
    state: State,
}

#[repr(C)]
struct State {
    path: Maybe<Array<Words>>,
    shown: Value,
    found: Array<bool>,
    phase: Phase,
}

#[derive(Clone, Copy)]
#[repr(u8)]
enum Phase {
    Top,
    Entries(Expect),
    Skip,
    Into,
    Elements(Expect),
}

#[derive(Clone, Copy)]
#[repr(u8)]
enum Expect {
    First,
    Next,
    Separator,
}

pub(crate) fn parse(text: &Value) -> Result<Value, Fault> {
    let held = data_of(text)?;
    let pieces = held.pieces();
    let bytes: Cow<'_, [u8]> =
        if let [piece] = pieces[..] { Cow::Borrowed(piece) } else { Cow::Owned(pieces.concat()) };
    let mut parser = Parser { bytes: &bytes, at: 0, complete: true };
    let value = parser.value().and_then(|value| {
        parser.space();
        if parser.at < bytes.len() { Err(Fail::Bad(parser.at)) } else { Ok(value) }
    });
    value.map_err(|fail| failed(fail, Place::START, &bytes, Fault::NotJson))
}

impl Parser<'_> {
    fn space(&mut self) {
        while let Some(b' ' | b'\t' | b'\n' | b'\r') = self.bytes.get(self.at) {
            self.at += 1;
        }
    }

    fn short(&self) -> Fail {
        if self.complete { Fail::Bad(self.bytes.len()) } else { Fail::Short }
    }

    fn short_or_bad(&self, at: usize) -> Fail {
        if at == self.bytes.len() { self.short() } else { Fail::Bad(at) }
    }

    fn peek(&self) -> Result<u8, Fail> {
        self.bytes.get(self.at).copied().ok_or_else(|| self.short())
    }

    fn value(&mut self) -> Result<Value, Fail> {
        let mut open = Vec::new();
        loop {
            self.space();
            let mut value = match self.peek()? {
                b'[' => {
                    self.at += 1;
                    self.space();
                    if self.peek()? != b']' {
                        open.push(Open::Array(Vec::new()));
                        continue;
                    }
                    self.at += 1;
                    Value::vector(Vector::of_any([]))
                }
                b'{' => {
                    self.at += 1;
                    self.space();
                    if self.peek()? != b'}' {
                        let key = self.key()?;
                        open.push(Open::Object(Table::sized(0), key));
                        continue;
                    }
                    self.at += 1;
                    Value::table(Table::sized(0))
                }
                _ => self.scalar()?,
            };
            loop {
                let Some(top) = open.last_mut() else { return Ok(value) };
                match top {
                    Open::Array(items) => items.push(value),
                    Open::Object(table, key) => {
                        table.insert(mem::replace(key, Value::Empty), value).map_err(Fail::Fault)?;
                    }
                }
                self.space();
                let byte = self.peek()?;
                self.at += 1;
                match (byte, top) {
                    (b',', Open::Array(_)) => break,
                    (b',', Open::Object(_, key)) => {
                        self.space();
                        *key = self.key()?;
                        break;
                    }
                    (b']', Open::Array(_)) | (b'}', Open::Object(..)) => {
                        value = match open.pop().expect("a container is open") {
                            Open::Array(items) => Value::vector(Vector::of_any(items)),
                            Open::Object(table, _) => Value::table(table),
                        };
                    }
                    _ => return Err(Fail::Bad(self.at - 1)),
                }
            }
        }
    }

    fn key(&mut self) -> Result<Value, Fail> {
        if self.peek()? != b'"' {
            return Err(Fail::Bad(self.at));
        }
        let key = self.string()?;
        self.space();
        if self.peek()? != b':' {
            return Err(Fail::Bad(self.at));
        }
        self.at += 1;
        Ok(Value::string(key))
    }

    fn scalar(&mut self) -> Result<Value, Fail> {
        match self.peek()? {
            b'"' => self.string().map(Value::string),
            b'-' | b'0'..=b'9' => self.number(),
            b't' => self.literal(b"true", Value::True),
            b'f' => self.literal(b"false", Value::False),
            b'n' => self.literal(b"null", Value::Empty),
            _ => Err(Fail::Bad(self.at)),
        }
    }

    fn literal(&mut self, word: &[u8], value: Value) -> Result<Value, Fail> {
        let rest = &self.bytes[self.at..];
        let reached = rest.len().min(word.len());
        if let Some(wrong) = (0..reached).find(|&at| rest[at] != word[at]) {
            return Err(Fail::Bad(self.at + wrong));
        }
        if reached < word.len() {
            return Err(self.short());
        }
        self.at += word.len();
        Ok(value)
    }

    fn digits(&self, at: &mut usize) -> usize {
        let from = *at;
        while self.bytes.get(*at).is_some_and(u8::is_ascii_digit) {
            *at += 1;
        }
        *at - from
    }

    fn number(&mut self) -> Result<Value, Fail> {
        let start = self.at;
        let mut at = start + usize::from(self.bytes[start] == b'-');
        match self.bytes.get(at) {
            Some(b'0') => at += 1,
            Some(b'1'..=b'9') => {
                self.digits(&mut at);
            }
            _ => return Err(self.short_or_bad(at)),
        }
        let mut float = false;
        if self.bytes.get(at) == Some(&b'.') {
            at += 1;
            if self.digits(&mut at) == 0 {
                return Err(self.short_or_bad(at));
            }
            float = true;
        }
        if let Some(b'e' | b'E') = self.bytes.get(at) {
            at += 1;
            if let Some(b'+' | b'-') = self.bytes.get(at) {
                at += 1;
            }
            if self.digits(&mut at) == 0 {
                return Err(self.short_or_bad(at));
            }
            float = true;
        }
        if at == self.bytes.len() && !self.complete {
            return Err(Fail::Short);
        }
        let text = str::from_utf8(&self.bytes[start..at]).expect("a number is ASCII");
        self.at = at;
        let read = if float {
            text.parse::<f64>().ok().filter(|float| float.is_finite()).map(|float| Value::Float(Float::new(float)))
        } else {
            text.parse().ok().map(Value::Integer).or_else(|| numbers::read(text, 10))
        };
        read.ok_or_else(|| {
            Fail::Fault(if float {
                Fault::FloatOutOfRange(culprit(text))
            } else {
                Fault::IntegerTooLarge(culprit(text))
            })
        })
    }

    fn string(&mut self) -> Result<String, Fail> {
        let mut text = String::new();
        let mut at = self.at + 1;
        let mut run = at;
        loop {
            let Some(&byte) = self.bytes.get(at) else { return Err(self.short()) };
            match byte {
                b'"' | b'\\' => {
                    text.push_str(
                        str::from_utf8(&self.bytes[run..at]).map_err(|error| Fail::Bad(run + error.valid_up_to()))?,
                    );
                    if byte == b'"' {
                        self.at = at + 1;
                        return Ok(text);
                    }
                    at = self.escape(at, &mut text)?;
                    run = at;
                }
                0..=0x1f => return Err(Fail::Bad(at)),
                _ => at += 1,
            }
        }
    }

    fn escape(&self, at: usize, text: &mut String) -> Result<usize, Fail> {
        let Some(&kind) = self.bytes.get(at + 1) else { return Err(self.short()) };
        let character = match kind {
            b'"' => '"',
            b'\\' => '\\',
            b'/' => '/',
            b'b' => '\u{8}',
            b'f' => '\u{c}',
            b'n' => '\n',
            b'r' => '\r',
            b't' => '\t',
            b'u' => return self.unicode(at, text),
            _ => return Err(Fail::Bad(at + 1)),
        };
        text.push(character);
        Ok(at + 2)
    }

    fn unicode(&self, at: usize, text: &mut String) -> Result<usize, Fail> {
        let high = self.hex(at + 2)?;
        let (point, after) = match high {
            0xd800..=0xdbff => {
                match (self.bytes.get(at + 6), self.bytes.get(at + 7)) {
                    (Some(b'\\'), Some(b'u')) => {}
                    (None, _) | (Some(b'\\'), None) => return Err(self.short()),
                    _ => return Err(Fail::Bad(at)),
                }
                let low = self.hex(at + 8)?;
                if !(0xdc00..=0xdfff).contains(&low) {
                    return Err(Fail::Bad(at));
                }
                (0x10000 + ((high - 0xd800) << 10) + (low - 0xdc00), at + 12)
            }
            0xdc00..=0xdfff => return Err(Fail::Bad(at)),
            _ => (high, at + 6),
        };
        text.push(char::from_u32(point).expect("a scalar value is a character"));
        Ok(after)
    }

    fn hex(&self, from: usize) -> Result<u32, Fail> {
        let mut point = 0;
        for at in from..from + 4 {
            let Some(&byte) = self.bytes.get(at) else { return Err(self.short()) };
            let digit = char::from(byte).to_digit(16).ok_or(Fail::Bad(at))?;
            point = point * 16 + digit;
        }
        Ok(point)
    }

    fn delimited(&self, start: usize) -> Result<(), Fail> {
        if matches!(self.bytes[start], b'{' | b'[' | b'"') {
            return Ok(());
        }
        match self.bytes.get(self.at) {
            None if !self.complete => Err(Fail::Short),
            None | Some(b' ' | b'\t' | b'\n' | b'\r') => Ok(()),
            Some(_) => Err(Fail::Bad(self.at)),
        }
    }
}

enum Task {
    Value(Value, usize),
    Name(Rc<str>),
    Text(&'static str),
    Line(usize),
}

pub(crate) fn string(value: &Value, indent: &Value) -> Result<Value, Fault> {
    let indent = usize::try_from(whole(indent)?).map_err(|_| Fault::IndentBelowZero(culprit(indent)))?;
    let mut out = String::new();
    let mut tasks = vec![Task::Value(value.clone(), 0)];
    while let Some(task) = tasks.pop() {
        match task {
            Task::Text(text) => {
                strings::room(&mut out, strings::escaped(0))?;
                out.push_str(text);
            }
            Task::Name(name) => {
                strings::room(&mut out, strings::escaped(name.len()))?;
                quoted(&mut out, &name);
            }
            Task::Line(depth) => {
                strings::room(&mut out, strings::escaped(0))?;
                out.push('\n');
                strings::filled(&mut out, ' ', depth.saturating_mul(indent))?;
            }
            Task::Value(value, depth) => {
                strings::room(&mut out, strings::need(&value))?;
                write(&mut out, &mut tasks, &value, depth, indent)?;
            }
        }
    }
    Ok(Value::string(out))
}

fn write(out: &mut String, tasks: &mut Vec<Task>, value: &Value, depth: usize, indent: usize) -> Result<(), Fault> {
    match value {
        Value::Empty => out.push_str("null"),
        Value::True => out.push_str("true"),
        Value::False => out.push_str("false"),
        Value::Integer(_) | Value::Big(_) | Value::Float(_) | Value::Float32(_) => {
            write_digits(value, out).expect(WRITTEN);
        }
        Value::String(stamp, text) => quoted(out, &text.text(*stamp)),
        Value::Symbol(symbol) | Value::Keyword(symbol) => quoted(out, symbol.name()),
        Value::Cons(_) => {
            let elements = items(value).map(|item| item.map(|item| (None, item.clone())));
            opened(out, tasks, '[', elements.collect::<Result<_, _>>()?, depth, indent);
        }
        Value::Vector(stamp, vector) => {
            let vector = vector.at(*stamp);
            let elements = stepping::values(&vector)?.into_iter().map(|item| (None, item));
            opened(out, tasks, '[', elements.collect(), depth, indent);
        }
        Value::Set(stamp, set) => {
            let set = set.at(*stamp);
            let members = stepping::keys(&set).map(|item| item.map(|item| (None, item.clone())));
            opened(out, tasks, '[', members.collect::<Result<_, _>>()?, depth, indent);
        }
        Value::Table(stamp, table) => opened(out, tasks, '{', entries(&table.at(*stamp))?, depth, indent),
        Value::Record(record) => {
            let fields = record.entries().map(|(field, value)| (Some(field.name().into()), value.into_owned()));
            opened(out, tasks, '{', fields.collect(), depth, indent);
        }
        _ => return Err(Fault::NotAJsonValue(culprit(value))),
    }
    Ok(())
}

fn entries(table: &Table) -> Result<Entries, Fault> {
    let mut names = HashSet::default();
    let named = stepping::any(stepping::keys(table), |key| Ok::<_, Fault>(!matches!(key, Value::String(..))))?;
    let mut entries = Vec::with_capacity(table.length());
    for entry in stepping::entries(table) {
        let (key, value) = entry?;
        let name: Rc<str> = match key {
            Value::String(stamp, text) => (&*text.text(*stamp)).into(),
            Value::Symbol(symbol) | Value::Keyword(symbol) => symbol.name().into(),
            _ => return Err(Fault::NotAJsonKey(culprit(key))),
        };
        if named && !names.insert(Rc::clone(&name)) {
            return Err(Fault::KeyTwice(culprit(Value::string(name.to_string()))));
        }
        entries.push((Some(name), value.clone()));
    }
    Ok(entries)
}

fn opened(out: &mut String, tasks: &mut Vec<Task>, open: char, items: Entries, depth: usize, indent: usize) {
    out.push(open);
    tasks.push(Task::Text(if open == '[' { "]" } else { "}" }));
    if items.is_empty() {
        return;
    }
    if indent > 0 {
        tasks.push(Task::Line(depth));
    }
    for (at, (name, value)) in items.into_iter().enumerate().rev() {
        tasks.push(Task::Value(value, depth + 1));
        if let Some(name) = name {
            tasks.push(Task::Text(if indent > 0 { ": " } else { ":" }));
            tasks.push(Task::Name(name));
        }
        if indent > 0 {
            tasks.push(Task::Line(depth + 1));
        }
        if at > 0 {
            tasks.push(Task::Text(","));
        }
    }
}

fn quoted(out: &mut String, text: &str) {
    out.push('"');
    let mut run = 0;
    for (at, byte) in text.bytes().enumerate() {
        let escape = match byte {
            b'"' => "\\\"",
            b'\\' => "\\\\",
            b'\n' => "\\n",
            b'\r' => "\\r",
            b'\t' => "\\t",
            0x08 => "\\b",
            0x0c => "\\f",
            0..=0x1f => "",
            _ => continue,
        };
        out.push_str(&text[run..at]);
        if escape.is_empty() {
            write!(out, "\\u{byte:04x}").expect(WRITTEN);
        } else {
            out.push_str(escape);
        }
        run = at + 1;
    }
    out.push_str(&text[run..]);
    out.push('"');
}

impl Stream {
    pub(crate) fn new(at: &Value) -> Result<Self, Fault> {
        let keys: Option<Vec<Value>> = match at {
            Value::False => None,
            Value::Empty | Value::Cons(_) => Some(items(at).owned()?),
            Value::Vector(stamp, vector) => Some(stepping::values(&vector.at(*stamp))?),
            _ => return Err(Fault::NotA(culprit("false, :list or :vector"), culprit(at))),
        };
        let path = keys
            .map(|keys| {
                keys.into_iter()
                    .map(|key| match key {
                        Value::String(stamp, text) => Ok(Words::from(&*text.text(stamp))),
                        other => Err(Fault::NotA(culprit(":string"), culprit(other))),
                    })
                    .collect::<Result<Array<_>, _>>()
            })
            .transpose()?;
        let state = State { path: path.into(), shown: at.clone(), found: Array::new(), phase: Phase::Top };
        Ok(Self { gathered: Gathered::new(), state })
    }

    pub(crate) fn next(&mut self) -> Result<Next, Fault> {
        let state = &mut self.state;
        let step = |text: &mut Text<'_>| {
            let mut parser = Parser { bytes: text.bytes, at: text.at, complete: text.complete };
            let stepped = state.step(&mut parser);
            text.at = parser.at;
            stepped
        };
        self.gathered.next(step, Fault::NotJson)
    }

    pub(crate) fn feed(&mut self, chunk: &Value, end: &Value) -> Result<(), Fault> {
        self.gathered.feed(chunk, end)
    }
}

impl State {
    fn step(&mut self, parser: &mut Parser<'_>) -> Result<Option<Next>, Fail> {
        parser.space();
        match self.phase {
            Phase::Top => {
                if parser.at == parser.bytes.len() {
                    return if parser.complete { Ok(Some(Next::End)) } else { Err(Fail::Short) };
                }
                if self.path.get().is_none() {
                    let start = parser.at;
                    let value = parser.value()?;
                    parser.delimited(start)?;
                    return Ok(Some(Next::Value(value)));
                }
                self.enter(parser)?;
            }
            Phase::Entries(expect) => self.entry(parser, expect)?,
            Phase::Skip => {
                parser.value()?;
                self.phase = Phase::Entries(Expect::Separator);
            }
            Phase::Into => self.enter(parser)?,
            Phase::Elements(expect) => {
                let byte = parser.peek()?;
                match (expect, byte) {
                    (Expect::First | Expect::Separator, b']') => {
                        parser.at += 1;
                        self.phase = if self.found.is_empty() { Phase::Top } else { Phase::Entries(Expect::Separator) };
                    }
                    (Expect::Separator, b',') => {
                        parser.at += 1;
                        self.phase = Phase::Elements(Expect::Next);
                    }
                    (Expect::First | Expect::Next, _) => {
                        let value = parser.value()?;
                        self.phase = Phase::Elements(Expect::Separator);
                        return Ok(Some(Next::Value(value)));
                    }
                    (Expect::Separator, _) => return Err(Fail::Bad(parser.at)),
                }
            }
        }
        Ok(None)
    }

    fn enter(&mut self, parser: &mut Parser<'_>) -> Result<(), Fail> {
        let length = self.path.get().map_or(0, |path| path.len());
        let array = self.found.len() == length;
        if parser.peek()? != if array { b'[' } else { b'{' } {
            return Err(Fail::Fault(Fault::NoJsonArray(culprit(&self.shown))));
        }
        parser.at += 1;
        if array {
            self.phase = Phase::Elements(Expect::First);
        } else {
            self.found.push(false);
            self.phase = Phase::Entries(Expect::First);
        }
        Ok(())
    }

    fn entry(&mut self, parser: &mut Parser<'_>, expect: Expect) -> Result<(), Fail> {
        let depth = self.found.len() - 1;
        match (expect, parser.peek()?) {
            (Expect::First | Expect::Separator, b'}') => {
                parser.at += 1;
                if !self.found[depth] {
                    return Err(Fail::Fault(Fault::NoJsonArray(culprit(&self.shown))));
                }
                self.found.edit().pop();
                self.phase = if self.found.is_empty() { Phase::Top } else { Phase::Entries(Expect::Separator) };
            }
            (Expect::Separator, b',') => {
                parser.at += 1;
                self.phase = Phase::Entries(Expect::Next);
            }
            (Expect::First | Expect::Next, b'"') => {
                let key = parser.key()?;
                let wanted = &self.path.get().expect("entries are gone through along a path")[depth];
                let Some(text) = key.as_text() else { unreachable!("a key is a string") };
                if *text != **wanted {
                    self.phase = Phase::Skip;
                } else if self.found[depth] {
                    return Err(Fail::Fault(Fault::KeyTwice(culprit(&key))));
                } else {
                    self.found[depth] = true;
                    self.phase = Phase::Into;
                }
            }
            _ => return Err(Fail::Bad(parser.at)),
        }
        Ok(())
    }
}
