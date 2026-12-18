use std::borrow::Cow;
use std::fmt::Write as _;
use std::iter::repeat_n;
use std::mem;
use std::rc::Rc;

use crate::error::Fault;
use crate::gathered::{Fail, Place, failed};
use crate::hash::{HashMap, HashSet};
use crate::layout::Counted;
use crate::numbers;
use crate::printer::{culprit, write_digits};
use crate::record::Record;
use crate::stamps::Stamped;
use crate::stepping::{self, items};
use crate::strings;
use crate::table::Table;
use crate::text::Text;
use crate::value::{Float, Value};
use crate::vector::Vector;
use crate::writing::data_of;

const WRITTEN: &str = "a string takes every write";
const MARK: &[u8] = b"\xef\xbb\xbf";

#[derive(Clone, Copy, PartialEq, Eq)]
enum How {
    Implicit,
    Header,
    Dotted,
}

enum Node {
    Table(usize),
    Tables(Vec<usize>),
    Value(Value),
}

struct Tab {
    entries: Vec<(Rc<str>, Node)>,
    index: HashMap<Rc<str>, usize>,
    how: How,
}

struct Key {
    name: Rc<str>,
    at: usize,
}

enum Open {
    Array(Vec<Value>),
    Inline(usize, Vec<Key>),
}

enum Found {
    Missing,
    Implicit(usize),
    Tables,
    Other,
}

struct Parser<'a> {
    bytes: &'a [u8],
    at: usize,
    tabs: Vec<Tab>,
    stamps: Vec<Value>,
}

impl Tab {
    fn new(how: How) -> Self {
        Self { entries: Vec::new(), index: HashMap::default(), how }
    }

    fn find(&self, name: &str) -> Option<&Node> {
        self.index.get(name).map(|&at| &self.entries[at].1)
    }

    fn insert(&mut self, name: &Rc<str>, node: Node) {
        self.index.insert(Rc::clone(name), self.entries.len());
        self.entries.push((Rc::clone(name), node));
    }
}

pub(crate) fn parse(text: &Value) -> Result<Value, Fault> {
    let held = data_of(text)?;
    let pieces = held.pieces();
    let bytes: Cow<'_, [u8]> =
        if let [piece] = pieces[..] { Cow::Borrowed(piece) } else { Cow::Owned(pieces.concat()) };
    let mut parser = Parser { bytes: &bytes, at: 0, tabs: vec![Tab::new(How::Header)], stamps: Vec::new() };
    let document = parser.document().map_err(|fail| failed(fail, Place::START, &bytes, Fault::NotToml))?;
    Ok(Value::list(&[document, Value::listed(parser.stamps)]))
}

impl Parser<'_> {
    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.at).copied()
    }

    fn rest(&self) -> &[u8] {
        &self.bytes[self.at..]
    }

    fn blank(&mut self) {
        while let Some(b' ' | b'\t') = self.peek() {
            self.at += 1;
        }
    }

    fn newline(&mut self) -> bool {
        if self.peek() == Some(b'\n') {
            self.at += 1;
            true
        } else if self.rest().starts_with(b"\r\n") {
            self.at += 2;
            true
        } else {
            false
        }
    }

    fn comment(&mut self) -> Result<(), Fail> {
        if self.peek() != Some(b'#') {
            return Ok(());
        }
        self.at += 1;
        while let Some(byte) = self.peek() {
            match byte {
                b'\n' => break,
                b'\r' if self.rest().starts_with(b"\r\n") => break,
                b'\t' => {}
                0..=0x1f | 0x7f => return Err(Fail::Bad(self.at)),
                _ => {}
            }
            self.at += 1;
        }
        Ok(())
    }

    fn gap(&mut self) -> Result<(), Fail> {
        loop {
            self.blank();
            self.comment()?;
            if !self.newline() {
                return Ok(());
            }
        }
    }

    fn line_end(&mut self) -> Result<(), Fail> {
        self.blank();
        self.comment()?;
        if self.newline() || self.at == self.bytes.len() { Ok(()) } else { Err(Fail::Bad(self.at)) }
    }

    fn document(&mut self) -> Result<Value, Fail> {
        if let Err(error) = str::from_utf8(self.bytes) {
            return Err(Fail::Bad(error.valid_up_to()));
        }
        if self.bytes.starts_with(MARK) {
            return Err(Fail::Bad(0));
        }
        let mut current = 0;
        loop {
            self.blank();
            match self.peek() {
                None => break,
                Some(b'[') => current = self.header()?,
                Some(b'#' | b'\n' | b'\r') => {}
                Some(_) => {
                    let keys = self.entry_key()?;
                    let value = self.value()?;
                    self.assign(current, &keys, value)?;
                }
            }
            self.line_end()?;
        }
        Ok(self.finish(0))
    }

    fn header(&mut self) -> Result<usize, Fail> {
        let start = self.at;
        self.at += 1;
        let array = self.peek() == Some(b'[');
        if array {
            self.at += 1;
        }
        let keys = self.key()?;
        for _ in 0..=usize::from(array) {
            if self.peek() != Some(b']') {
                return Err(Fail::Bad(self.at));
            }
            self.at += 1;
        }
        self.open(&keys, array, start)
    }

    fn key(&mut self) -> Result<Vec<Key>, Fail> {
        let mut keys = Vec::new();
        loop {
            self.blank();
            let at = self.at;
            let name = self.simple_key()?;
            keys.push(Key { name, at });
            self.blank();
            if self.peek() != Some(b'.') {
                return Ok(keys);
            }
            self.at += 1;
        }
    }

    fn simple_key(&mut self) -> Result<Rc<str>, Fail> {
        match self.peek() {
            Some(b'"') => self.basic().map(Rc::from),
            Some(b'\'') => self.literal().map(Rc::from),
            _ => {
                let start = self.at;
                while let Some(b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_') = self.peek() {
                    self.at += 1;
                }
                if self.at == start {
                    return Err(Fail::Bad(start));
                }
                Ok(Rc::from(str::from_utf8(&self.bytes[start..self.at]).expect("a bare key is ASCII")))
            }
        }
    }

    fn entry_key(&mut self) -> Result<Vec<Key>, Fail> {
        let keys = self.key()?;
        if self.peek() != Some(b'=') {
            return Err(Fail::Bad(self.at));
        }
        self.at += 1;
        self.blank();
        Ok(keys)
    }

    fn add(&mut self, tab: usize, name: &Rc<str>, how: How) -> usize {
        let fresh = self.tabs.len();
        self.tabs.push(Tab::new(how));
        self.tabs[tab].insert(name, Node::Table(fresh));
        fresh
    }

    fn assign(&mut self, mut tab: usize, keys: &[Key], value: Value) -> Result<(), Fail> {
        let (last, path) = keys.split_last().expect("a key has a name");
        for key in path {
            let found = match self.tabs[tab].find(&key.name) {
                None => None,
                Some(&Node::Table(inner)) if self.tabs[inner].how == How::Dotted => Some(inner),
                Some(_) => return Err(Fail::Bad(key.at)),
            };
            tab = match found {
                Some(inner) => inner,
                None => self.add(tab, &key.name, How::Dotted),
            };
        }
        if self.tabs[tab].find(&last.name).is_some() {
            return Err(Fail::Bad(last.at));
        }
        self.tabs[tab].insert(&last.name, Node::Value(value));
        Ok(())
    }

    fn open(&mut self, keys: &[Key], array: bool, start: usize) -> Result<usize, Fail> {
        let (last, path) = keys.split_last().expect("a key has a name");
        let mut tab = 0;
        for key in path {
            let found = match self.tabs[tab].find(&key.name) {
                None => None,
                Some(&Node::Table(inner)) => Some(inner),
                Some(Node::Tables(list)) => list.last().copied(),
                Some(Node::Value(_)) => return Err(Fail::Bad(key.at)),
            };
            tab = match found {
                Some(inner) => inner,
                None => self.add(tab, &key.name, How::Implicit),
            };
        }
        let found = match self.tabs[tab].find(&last.name) {
            None => Found::Missing,
            Some(&Node::Table(inner)) if self.tabs[inner].how == How::Implicit => Found::Implicit(inner),
            Some(Node::Tables(_)) => Found::Tables,
            Some(_) => Found::Other,
        };
        let fresh = self.tabs.len();
        match (found, array) {
            (Found::Missing, false) => {
                self.add(tab, &last.name, How::Header);
            }
            (Found::Implicit(inner), false) => {
                self.tabs[inner].how = How::Header;
                return Ok(inner);
            }
            (Found::Missing, true) => {
                self.tabs.push(Tab::new(How::Header));
                self.tabs[tab].insert(&last.name, Node::Tables(vec![fresh]));
            }
            (Found::Tables, true) => {
                self.tabs.push(Tab::new(How::Header));
                let at = self.tabs[tab].index[&last.name];
                if let Node::Tables(list) = &mut self.tabs[tab].entries[at].1 {
                    list.push(fresh);
                }
            }
            _ => return Err(Fail::Bad(start)),
        }
        Ok(fresh)
    }

    fn finish(&mut self, root: usize) -> Value {
        let mut made: Vec<Option<Value>> = vec![None; self.tabs.len() - root];
        for index in (root..self.tabs.len()).rev() {
            let entries = mem::take(&mut self.tabs[index].entries);
            let mut table = Table::sized(entries.len());
            for (name, node) in entries {
                let value = match node {
                    Node::Value(value) => value,
                    Node::Table(inner) => made[inner - root].take().expect("a table below is made first"),
                    Node::Tables(list) => Value::vector(Vector::of_any(
                        list.into_iter().map(|inner| made[inner - root].take().expect("a table below is made first")),
                    )),
                };
                table.insert(Value::string(name.to_string()), value).expect("a string is a key");
            }
            made[index - root] = Some(Value::table(table));
        }
        self.tabs.truncate(root.max(1));
        made[0].take().expect("the table is made")
    }

    fn value(&mut self) -> Result<Value, Fail> {
        let mut open = Vec::new();
        loop {
            let mut value = match self.peek() {
                Some(b'[') => {
                    self.at += 1;
                    self.gap()?;
                    if self.peek() != Some(b']') {
                        open.push(Open::Array(Vec::new()));
                        continue;
                    }
                    self.at += 1;
                    Value::vector(Vector::of_any([]))
                }
                Some(b'{') => {
                    self.at += 1;
                    self.gap()?;
                    if self.peek() != Some(b'}') {
                        let tab = self.tabs.len();
                        self.tabs.push(Tab::new(How::Dotted));
                        open.push(Open::Inline(tab, self.entry_key()?));
                        continue;
                    }
                    self.at += 1;
                    Value::table(Table::sized(0))
                }
                _ => self.scalar()?,
            };
            loop {
                match open.last_mut() {
                    None => return Ok(value),
                    Some(Open::Array(items)) => items.push(value),
                    Some(Open::Inline(tab, keys)) => {
                        let (tab, keys) = (*tab, mem::take(keys));
                        self.assign(tab, &keys, value)?;
                    }
                }
                self.gap()?;
                let byte = self.peek();
                let top = open.last_mut().expect("a container is open");
                match (byte, top) {
                    (Some(b','), Open::Array(_)) => {
                        self.at += 1;
                        self.gap()?;
                        if self.peek() != Some(b']') {
                            break;
                        }
                        self.at += 1;
                    }
                    (Some(b','), Open::Inline(_, keys)) => {
                        self.at += 1;
                        self.gap()?;
                        if self.peek() != Some(b'}') {
                            *keys = self.entry_key()?;
                            break;
                        }
                        self.at += 1;
                    }
                    (Some(b']'), Open::Array(_)) | (Some(b'}'), Open::Inline(..)) => self.at += 1,
                    _ => return Err(Fail::Bad(self.at)),
                }
                value = match open.pop().expect("a container is open") {
                    Open::Array(items) => Value::vector(Vector::of_any(items)),
                    Open::Inline(tab, _) => self.finish(tab),
                };
            }
        }
    }

    fn scalar(&mut self) -> Result<Value, Fail> {
        let text = match self.peek() {
            Some(b'"') if self.rest().starts_with(b"\"\"\"") => self.long(b'"')?,
            Some(b'"') => self.basic()?,
            Some(b'\'') if self.rest().starts_with(b"'''") => self.long(b'\'')?,
            Some(b'\'') => self.literal()?,
            Some(b't') => return self.word(b"true", Value::True),
            Some(b'f') => return self.word(b"false", Value::False),
            Some(b'+' | b'-' | b'0'..=b'9' | b'i' | b'n') => return self.number(),
            _ => return Err(Fail::Bad(self.at)),
        };
        Ok(Value::string(text))
    }

    fn word(&mut self, word: &[u8], value: Value) -> Result<Value, Fail> {
        if !self.rest().starts_with(word) {
            return Err(Fail::Bad(self.at));
        }
        self.at += word.len();
        Ok(value)
    }

    fn run(&mut self, text: &mut String, stops: &[u8]) {
        let start = self.at;
        while let Some(byte) = self.peek() {
            if byte < 0x20 || byte == 0x7f || stops.contains(&byte) {
                break;
            }
            self.at += 1;
        }
        text.push_str(str::from_utf8(&self.bytes[start..self.at]).expect("the text is UTF-8"));
    }

    fn basic(&mut self) -> Result<String, Fail> {
        self.at += 1;
        let mut text = String::new();
        loop {
            match self.peek() {
                Some(b'"') => {
                    self.at += 1;
                    return Ok(text);
                }
                Some(b'\\') => self.escape(&mut text)?,
                Some(b'\t') => {
                    text.push('\t');
                    self.at += 1;
                }
                None | Some(0..=0x1f | 0x7f) => return Err(Fail::Bad(self.at)),
                Some(_) => self.run(&mut text, b"\"\\"),
            }
        }
    }

    fn literal(&mut self) -> Result<String, Fail> {
        self.at += 1;
        let mut text = String::new();
        loop {
            match self.peek() {
                Some(b'\'') => {
                    self.at += 1;
                    return Ok(text);
                }
                Some(b'\t') => {
                    text.push('\t');
                    self.at += 1;
                }
                None | Some(0..=0x1f | 0x7f) => return Err(Fail::Bad(self.at)),
                Some(_) => self.run(&mut text, b"'"),
            }
        }
    }

    fn long(&mut self, quote: u8) -> Result<String, Fail> {
        self.at += 3;
        self.newline();
        let mut text = String::new();
        loop {
            match self.peek() {
                Some(byte) if byte == quote => {
                    let quotes = self.rest().iter().take_while(|&&byte| byte == quote).count();
                    if quotes > 5 {
                        return Err(Fail::Bad(self.at + 5));
                    }
                    self.at += quotes;
                    if quotes >= 3 {
                        text.extend(repeat_n(char::from(quote), quotes - 3));
                        return Ok(text);
                    }
                    text.extend(repeat_n(char::from(quote), quotes));
                }
                Some(b'\\') if quote == b'"' => self.backslash(&mut text)?,
                Some(b'\n' | b'\r') => {
                    if !self.newline() {
                        return Err(Fail::Bad(self.at));
                    }
                    text.push('\n');
                }
                Some(b'\t') => {
                    text.push('\t');
                    self.at += 1;
                }
                None | Some(0..=0x1f | 0x7f) => return Err(Fail::Bad(self.at)),
                Some(_) => self.run(&mut text, if quote == b'"' { b"\"\\" } else { b"'" }),
            }
        }
    }

    fn backslash(&mut self, text: &mut String) -> Result<(), Fail> {
        let mut look = self.at + 1;
        while let Some(b' ' | b'\t') = self.bytes.get(look) {
            look += 1;
        }
        let rest = &self.bytes[look..];
        if !(rest.starts_with(b"\n") || rest.starts_with(b"\r\n")) {
            return self.escape(text);
        }
        self.at = look;
        loop {
            self.blank();
            if !self.newline() {
                return Ok(());
            }
        }
    }

    fn escape(&mut self, text: &mut String) -> Result<(), Fail> {
        let at = self.at;
        let character = match self.bytes.get(at + 1) {
            Some(b'b') => '\u{8}',
            Some(b't') => '\t',
            Some(b'n') => '\n',
            Some(b'f') => '\u{c}',
            Some(b'r') => '\r',
            Some(b'e') => '\u{1b}',
            Some(b'"') => '"',
            Some(b'\\') => '\\',
            Some(b'x') => return self.code(2, text),
            Some(b'u') => return self.code(4, text),
            Some(b'U') => return self.code(8, text),
            _ => return Err(Fail::Bad(at)),
        };
        text.push(character);
        self.at = at + 2;
        Ok(())
    }

    fn code(&mut self, count: usize, text: &mut String) -> Result<(), Fail> {
        let at = self.at;
        let digits = self.bytes.get(at + 2..at + 2 + count).ok_or(Fail::Bad(at))?;
        let mut point = 0u32;
        for &digit in digits {
            point = point * 16 + char::from(digit).to_digit(16).ok_or(Fail::Bad(at))?;
        }
        text.push(char::from_u32(point).ok_or(Fail::Bad(at))?);
        self.at = at + 2 + count;
        Ok(())
    }

    fn digits(&mut self, radix: u32) -> Result<String, Fail> {
        let mut digits = String::new();
        loop {
            match self.peek() {
                Some(byte) if char::from(byte).is_digit(radix) => {
                    digits.push(char::from(byte));
                    self.at += 1;
                }
                Some(b'_')
                    if !digits.is_empty()
                        && self.bytes.get(self.at + 1).is_some_and(|&next| char::from(next).is_digit(radix)) =>
                {
                    self.at += 1;
                }
                _ => break,
            }
        }
        if digits.is_empty() { Err(Fail::Bad(self.at)) } else { Ok(digits) }
    }

    fn number(&mut self) -> Result<Value, Fail> {
        let start = self.at;
        let bytes = self.bytes;
        let rest = &bytes[start..];
        let digits_at = |count: usize| rest.len() > count && rest[..count].iter().all(u8::is_ascii_digit);
        if digits_at(4) && rest[4] == b'-' {
            return self.date();
        }
        if digits_at(2) && rest[2] == b':' {
            let stamp = self.clock(start)?;
            return Ok(self.stamped(stamp));
        }
        let signed = matches!(rest.first(), Some(b'+' | b'-'));
        let body = start + usize::from(signed);
        let shown =
            |parser: &Self| str::from_utf8(&parser.bytes[start..parser.at]).expect("a number is ASCII").to_owned();
        if self.bytes[body..].starts_with(b"inf") || self.bytes[body..].starts_with(b"nan") {
            self.at = body + 3;
            return Err(Fail::Fault(Fault::FloatOutOfRange(culprit(shown(self)))));
        }
        let radix = match &self.bytes[body..] {
            [b'0', b'x', ..] => 16,
            [b'0', b'o', ..] => 8,
            [b'0', b'b', ..] => 2,
            _ => 10,
        };
        if radix != 10 {
            if signed {
                return Err(Fail::Bad(start));
            }
            self.at = body + 2;
            let digits = self.digits(radix)?;
            let read = i64::from_str_radix(&digits, radix).ok().map(Value::Integer);
            return read
                .or_else(|| numbers::read(&digits, radix))
                .ok_or_else(|| Fail::Fault(Fault::IntegerTooLarge(culprit(shown(self)))));
        }
        self.at = body;
        let mut text = String::from(if rest.first() == Some(&b'-') { "-" } else { "" });
        let whole = self.digits(10)?;
        if whole.len() > 1 && whole.starts_with('0') {
            return Err(Fail::Bad(body));
        }
        text.push_str(&whole);
        let mut float = false;
        if self.peek() == Some(b'.') {
            self.at += 1;
            text.push('.');
            text.push_str(&self.digits(10)?);
            float = true;
        }
        if let Some(b'e' | b'E') = self.peek() {
            self.at += 1;
            text.push('e');
            if let Some(sign @ (b'+' | b'-')) = self.peek() {
                text.push(char::from(sign));
                self.at += 1;
            }
            text.push_str(&self.digits(10)?);
            float = true;
        }
        let read = if float {
            text.parse::<f64>().ok().filter(|float| float.is_finite()).map(|float| Value::Float(Float::new(float)))
        } else {
            text.parse().ok().map(Value::Integer).or_else(|| numbers::read(&text, 10))
        };
        read.ok_or_else(|| {
            let shown = culprit(shown(self));
            Fail::Fault(if float { Fault::FloatOutOfRange(shown) } else { Fault::IntegerTooLarge(shown) })
        })
    }

    fn fixed(&mut self, count: usize) -> Result<u32, Fail> {
        let digits = self.bytes.get(self.at..self.at + count).ok_or(Fail::Bad(self.at))?;
        let mut number = 0;
        for &digit in digits {
            if !digit.is_ascii_digit() {
                return Err(Fail::Bad(self.at));
            }
            number = number * 10 + u32::from(digit - b'0');
        }
        self.at += count;
        Ok(number)
    }

    fn expect(&mut self, byte: u8) -> Result<(), Fail> {
        if self.peek() != Some(byte) {
            return Err(Fail::Bad(self.at));
        }
        self.at += 1;
        Ok(())
    }

    fn date(&mut self) -> Result<Value, Fail> {
        let start = self.at;
        let year = self.fixed(4)?;
        self.expect(b'-')?;
        let month = self.fixed(2)?;
        self.expect(b'-')?;
        let day = self.fixed(2)?;
        if !(1..=12).contains(&month) || day == 0 || day > month_days(year, month) {
            return Err(Fail::Bad(start));
        }
        let rest = self.rest();
        let timed = matches!(rest.first(), Some(b'T' | b't'))
            || (rest.len() > 3 && rest[0] == b' ' && rest[1..3].iter().all(u8::is_ascii_digit) && rest[3] == b':');
        if !timed {
            return Ok(self.stamped(str::from_utf8(&self.bytes[start..self.at]).expect("a date is ASCII").to_owned()));
        }
        self.at += 1;
        let mut stamp = self.clock(start)?;
        let zone = self.at;
        match self.peek() {
            Some(b'Z' | b'z') => self.at += 1,
            Some(b'+' | b'-') => {
                self.at += 1;
                let hours = self.fixed(2)?;
                self.expect(b':')?;
                if hours > 23 || self.fixed(2)? > 59 {
                    return Err(Fail::Bad(zone));
                }
            }
            _ => {}
        }
        stamp.push_str(str::from_utf8(&self.bytes[zone..self.at]).expect("an offset is ASCII"));
        Ok(self.stamped(stamp))
    }

    fn clock(&mut self, start: usize) -> Result<String, Fail> {
        let time = self.at;
        let hour = self.fixed(2)?;
        self.expect(b':')?;
        let minute = self.fixed(2)?;
        let seconds = self.peek() == Some(b':');
        let mut second = 0;
        if seconds {
            self.at += 1;
            second = self.fixed(2)?;
        }
        if hour > 23 || minute > 59 || second > 60 {
            return Err(Fail::Bad(time));
        }
        let mut stamp = str::from_utf8(&self.bytes[start..self.at]).expect("a time is ASCII").to_owned();
        if seconds && self.peek() == Some(b'.') {
            self.at += 1;
            let from = self.at;
            while self.peek().is_some_and(|byte| byte.is_ascii_digit()) {
                self.at += 1;
            }
            if self.at == from {
                return Err(Fail::Bad(self.at));
            }
            stamp.push('.');
            stamp.push_str(str::from_utf8(&self.bytes[from..self.at.min(from + 9)]).expect("digits are ASCII"));
        }
        Ok(stamp)
    }

    fn stamped(&mut self, text: String) -> Value {
        let stamp = Value::string(text);
        self.stamps.push(stamp.clone());
        stamp
    }
}

fn month_days(year: u32, month: u32) -> u32 {
    match month {
        2 if year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400)) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

struct Frame {
    keys: Option<Vec<Value>>,
    items: Vec<Value>,
    at: usize,
    done: Vec<Value>,
}

impl Frame {
    fn of(value: &Value) -> Result<Option<Self>, Fault> {
        let (keys, items): (Option<Vec<Value>>, Vec<Value>) = match value {
            Value::Table(stamp, table) => {
                let table = table.at(*stamp);
                let entries =
                    stepping::entries(&table).map(|entry| entry.map(|(key, item)| (key.clone(), item.clone())));
                let (keys, items) = entries.collect::<Result<Vec<_>, _>>()?.into_iter().unzip();
                (Some(keys), items)
            }
            Value::Vector(stamp, vector) if vector.at(*stamp).is_any() => (None, stepping::values(&vector.at(*stamp))?),
            _ => return Ok(None),
        };
        Ok(Some(Self { keys, done: Vec::with_capacity(items.len()), items, at: 0 }))
    }

    fn made(self) -> Value {
        match self.keys {
            Some(keys) => {
                let mut table = Table::sized(keys.len());
                for (key, value) in keys.into_iter().zip(self.done) {
                    table.insert(key, value).expect("a key read back is a key");
                }
                Value::table(table)
            }
            None => Value::vector(Vector::of_any(self.done)),
        }
    }
}

pub(crate) fn dated(document: &Value, stamps: &Value, records: &Value) -> Result<Value, Fault> {
    let mut found: HashMap<*const Stamped<Text>, &Value> = HashMap::default();
    for (stamp, record) in items(stamps).zip(items(records)) {
        if let Value::String(_, text) = stamp? {
            found.insert(Counted::as_ptr(text), record?);
        }
    }
    let Some(top) = Frame::of(document)? else { return Ok(document.clone()) };
    let mut frames = vec![top];
    loop {
        let frame = frames.last_mut().expect("a frame is open");
        let Some(item) = frame.items.get(frame.at).cloned() else {
            let value = frames.pop().expect("a frame is open").made();
            match frames.last_mut() {
                Some(parent) => parent.done.push(value),
                None => return Ok(value),
            }
            continue;
        };
        frame.at += 1;
        match &item {
            Value::String(_, text) if found.contains_key(&Counted::as_ptr(text)) => {
                frame.done.push(found[&Counted::as_ptr(text)].clone());
            }
            _ => match Frame::of(&item)? {
                Some(inner) => frames.push(inner),
                None => frame.done.push(item),
            },
        }
    }
}

fn time_of(value: &Value) -> Option<&Counted<Record>> {
    match value {
        Value::Record(record)
            if record.made_as.name.module() == "ashly/time"
                && matches!(record.made_as.name.name(), "instant" | "civil") =>
        {
            Some(record)
        }
        _ => None,
    }
}

fn below(value: &Value) -> Result<Vec<Value>, Fault> {
    Ok(match value {
        Value::Record(record) if time_of(value).is_none() => {
            record.entries().map(|(_, value)| value.into_owned()).collect()
        }
        Value::Table(stamp, table) => stepping::table_values(&table.at(*stamp)).owned()?,
        Value::Cons(_) => items(value).owned()?,
        Value::Vector(stamp, vector) if vector.at(*stamp).is_any() => stepping::values(&vector.at(*stamp))?,
        Value::Set(stamp, set) => stepping::keys(&set.at(*stamp)).owned()?,
        _ => Vec::new(),
    })
}

pub(crate) fn times(value: &Value) -> Result<Value, Fault> {
    let mut found = Vec::new();
    let mut seen = HashSet::default();
    let mut pending = vec![value.clone()];
    while let Some(value) = pending.pop() {
        match time_of(&value) {
            Some(record) => {
                if seen.insert(Counted::as_ptr(record)) {
                    found.push(value.clone());
                }
            }
            None => pending.extend(below(&value)?),
        }
    }
    Ok(Value::listed(found))
}

enum Kind {
    Plain,
    Section,
    Sections,
}

fn is_tabular(value: &Value) -> bool {
    matches!(value, Value::Table(..)) || matches!(value, Value::Record(_)) && time_of(value).is_none()
}

fn kind(value: &Value) -> Result<Kind, Fault> {
    if is_tabular(value) {
        return Ok(Kind::Section);
    }
    let elements = match value {
        Value::Cons(_) | Value::Set(..) => below(value)?,
        Value::Vector(stamp, vector) if vector.at(*stamp).is_any() => below(value)?,
        _ => return Ok(Kind::Plain),
    };
    Ok(if !elements.is_empty() && elements.iter().all(is_tabular) { Kind::Sections } else { Kind::Plain })
}

enum Task {
    Value(Value),
    Key(Rc<str>),
    Text(&'static str),
}

struct Writer {
    out: String,
    stamps: HashMap<*const Record, String>,
    path: Vec<Rc<str>>,
}

struct Section {
    depth: usize,
    name: Option<Rc<str>>,
    value: Value,
    array: bool,
}

pub(crate) fn string(value: &Value, times: &Value, texts: &Value) -> Result<Value, Fault> {
    let mut stamps = HashMap::default();
    for (time, text) in items(times).zip(items(texts)) {
        let (time, text) = (time?, text?);
        let (Some(record), Some(text)) = (time_of(time), text.as_text()) else { continue };
        if text.starts_with(['+', '-']) {
            return Err(Fault::NotATomlDate(culprit(time)));
        }
        stamps.insert(Counted::as_ptr(record), text.to_owned());
    }
    if !is_tabular(value) {
        return Err(Fault::NotA(culprit(":table"), culprit(value)));
    }
    let mut writer = Writer { out: String::new(), stamps, path: Vec::new() };
    let mut sections = vec![Section { depth: 0, name: None, value: value.clone(), array: false }];
    while let Some(section) = sections.pop() {
        writer.section(section, &mut sections)?;
    }
    Ok(Value::string(writer.out))
}

fn entries(value: &Value) -> Result<Vec<(Rc<str>, Value)>, Fault> {
    if let Value::Record(record) = value {
        return Ok(record.entries().map(|(field, value)| (Rc::from(field.name()), value.into_owned())).collect());
    }
    let Some(table) = value.as_table() else { unreachable!("a section is a table or record") };
    let mut names = HashSet::default();
    let named = stepping::any(stepping::keys(&table), |key| Ok::<_, Fault>(!matches!(key, Value::String(..))))?;
    let mut entries = Vec::with_capacity(table.length());
    for entry in stepping::entries(&table) {
        let (key, value) = entry?;
        let name: Rc<str> = match key {
            Value::String(stamp, text) => (&*text.text(*stamp)).into(),
            Value::Symbol(symbol) | Value::Keyword(symbol) => symbol.name().into(),
            _ => return Err(Fault::NotATomlKey(culprit(key))),
        };
        if named && !names.insert(Rc::clone(&name)) {
            return Err(Fault::KeyTwice(culprit(Value::string(name.to_string()))));
        }
        entries.push((name, value.clone()));
    }
    Ok(entries)
}

impl Writer {
    fn section(&mut self, section: Section, sections: &mut Vec<Section>) -> Result<(), Fault> {
        self.path.truncate(section.depth.saturating_sub(1));
        self.path.extend(section.name);
        let entries = entries(&section.value)?;
        let (mut plain, mut lower) = (Vec::new(), Vec::new());
        for (name, value) in entries {
            match kind(&value)? {
                Kind::Plain => plain.push((name, value)),
                Kind::Section => lower.push((name, value, false)),
                Kind::Sections => lower.push((name, value, true)),
            }
        }
        if section.array || (section.depth > 0 && (!plain.is_empty() || lower.is_empty())) {
            let named = self.path.iter().map(|name| name.len()).fold(0, usize::saturating_add);
            strings::room(&mut self.out, strings::escaped(named))?;
            if !self.out.is_empty() {
                self.out.push('\n');
            }
            self.out.push_str(if section.array { "[[" } else { "[" });
            for (at, name) in self.path.iter().enumerate() {
                if at > 0 {
                    self.out.push('.');
                }
                key(&mut self.out, name);
            }
            self.out.push_str(if section.array { "]]\n" } else { "]\n" });
        }
        for (name, value) in plain {
            strings::room(&mut self.out, strings::escaped(name.len()))?;
            key(&mut self.out, &name);
            self.out.push_str(" = ");
            self.inline(value)?;
            self.out.push('\n');
        }
        let depth = section.depth + 1;
        for (name, value, array) in lower.into_iter().rev() {
            if array {
                for element in below(&value)?.into_iter().rev() {
                    sections.push(Section { depth, name: Some(Rc::clone(&name)), value: element, array: true });
                }
            } else {
                sections.push(Section { depth, name: Some(name), value, array: false });
            }
        }
        Ok(())
    }

    fn inline(&mut self, value: Value) -> Result<(), Fault> {
        let mut tasks = vec![Task::Value(value)];
        while let Some(task) = tasks.pop() {
            match task {
                Task::Text(text) => {
                    strings::room(&mut self.out, strings::escaped(0))?;
                    self.out.push_str(text);
                }
                Task::Key(name) => {
                    strings::room(&mut self.out, strings::escaped(name.len()))?;
                    key(&mut self.out, &name);
                }
                Task::Value(value) => {
                    strings::room(&mut self.out, strings::need(&value))?;
                    self.written(&value, &mut tasks)?;
                }
            }
        }
        Ok(())
    }

    fn written(&mut self, value: &Value, tasks: &mut Vec<Task>) -> Result<(), Fault> {
        if let Some(record) = time_of(value) {
            let text = self.stamps.get(&Counted::as_ptr(record)).ok_or_else(|| Fault::NotATomlValue(culprit(value)))?;
            strings::room(&mut self.out, text.len())?;
            self.out.push_str(text);
            return Ok(());
        }
        match value {
            Value::True => self.out.push_str("true"),
            Value::False => self.out.push_str("false"),
            Value::Integer(_) | Value::Big(_) | Value::Float(_) | Value::Float32(_) => {
                write_digits(value, &mut self.out).expect(WRITTEN);
            }
            Value::String(stamp, text) => quoted(&mut self.out, &text.text(*stamp)),
            Value::Symbol(symbol) | Value::Keyword(symbol) => quoted(&mut self.out, symbol.name()),
            Value::Table(..) | Value::Record(_) => {
                let entries = entries(value)?;
                if entries.is_empty() {
                    self.out.push_str("{}");
                    return Ok(());
                }
                self.out.push_str("{ ");
                tasks.push(Task::Text(" }"));
                for (at, (name, value)) in entries.into_iter().enumerate().rev() {
                    tasks.push(Task::Value(value));
                    tasks.push(Task::Text(" = "));
                    tasks.push(Task::Key(name));
                    if at > 0 {
                        tasks.push(Task::Text(", "));
                    }
                }
            }
            Value::Cons(_) | Value::Set(..) | Value::Vector(..) => {
                self.out.push('[');
                tasks.push(Task::Text("]"));
                let elements = match value {
                    Value::Vector(stamp, vector) if !vector.at(*stamp).is_any() => {
                        stepping::values(&vector.at(*stamp))?
                    }
                    _ => below(value)?,
                };
                for (at, element) in elements.into_iter().enumerate().rev() {
                    tasks.push(Task::Value(element));
                    if at > 0 {
                        tasks.push(Task::Text(", "));
                    }
                }
            }
            _ => return Err(Fault::NotATomlValue(culprit(value))),
        }
        Ok(())
    }
}

fn key(out: &mut String, name: &str) {
    let bare = !name.is_empty() && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'));
    if bare {
        out.push_str(name);
    } else {
        quoted(out, name);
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
            0..=0x1f | 0x7f => "",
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
