use std::borrow::Cow;
use std::cell::RefCell;
use std::fmt::{self, Debug, Display, Formatter, Write};
use std::rc::Rc;

use crate::analyzer::items;
use crate::budget;
use crate::code::Within;
use crate::embedding::HostValue;
use crate::modules::{View, shown_module};
use crate::reader::{BACKQUOTE, HISTORY, QUOTE, RECENT, UNINTERNED};
use crate::record::Record;
use crate::strings::write_text;
use crate::table::Table;
use crate::value::{CORE_HOME, Cons, Float, Float32, Function, Symbol, Value};
use crate::vector::Vector;

enum Piece {
    Value(Value),
    Tail(Rc<Cons>, &'static str),
    Text(&'static str),
    Name(Symbol),
    Elements(Value, usize),
}

const WIDTH: usize = 100;
pub(crate) const QUOTA: usize = 10_000;

thread_local! {
    static VIEW: RefCell<Option<Rc<View>>> = const { RefCell::new(None) };
}

#[must_use]
pub(crate) struct Viewing(Option<Rc<View>>);

impl Viewing {
    pub(crate) fn new(view: Option<Rc<View>>) -> Self {
        Self(VIEW.replace(view))
    }
}

impl Drop for Viewing {
    fn drop(&mut self) {
        VIEW.set(self.0.take());
    }
}

impl View {
    fn prefix<'a>(&'a self, symbol: &'a Symbol) -> Option<&'a str> {
        let home = symbol.home()?;
        let plain = home == self.own || (home == CORE_HOME && !self.shadows.contains(symbol.name()));
        (!plain).then(|| self.names.get(&home).map_or_else(|| shown_module(symbol.module()), |name| name))
    }
}

#[derive(Debug)]
pub struct Culprit(Blamed);

#[derive(Debug)]
pub(crate) enum Blamed {
    Text(String),
    Value(Value),
    Listed(Vec<Value>),
}

impl Display for Culprit {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let named = |value: &Value| {
            let mut out = Out::new(false);
            let _ = out.part(&Part::Value(Cow::Borrowed(value)), true, 0);
            out.text
        };
        match &self.0 {
            Blamed::Text(text) => f.write_str(text),
            Blamed::Value(value) => f.write_str(&named(value)),
            Blamed::Listed(values) => match values.iter().map(named).collect::<Vec<_>>().as_slice() {
                [] => Ok(()),
                [one] => f.write_str(one),
                [others @ .., last] => write!(f, "{} and {last}", others.join(", ")),
            },
        }
    }
}

pub(crate) fn listed(values: Vec<Value>) -> Culprit {
    Culprit(Blamed::Listed(values))
}

impl Display for Value {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        self.print(f, true)
    }
}

impl Debug for Value {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        self.print(f, true)
    }
}

impl Debug for Symbol {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write_symbol(self, f)
    }
}

impl Display for Symbol {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write_symbol(self, f)
    }
}

impl Debug for Float {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write_number(&Value::Float(*self), f, true)
    }
}

impl Debug for Float32 {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write_number(&Value::Float32(*self), f, true)
    }
}

impl Debug for Cons {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let mut pending = Vec::new();
        f.write_str(list(&Rc::new(self.clone()), &mut pending))?;
        Value::print_all(pending, f, true)
    }
}

impl Debug for Function {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write_function(self, f)
    }
}

fn write_function(function: &Function, f: &mut Formatter<'_>) -> fmt::Result {
    let kind = if function.generator { "stream" } else { "function" };
    match (&function.code.name, &function.code.within) {
        (Some(name), _) => {
            write!(f, "#[{kind} ")?;
            write_symbol(name, f)?;
            f.write_char(']')
        }
        (None, Some(Within::Global(name) | Within::Local(name))) => {
            write!(f, "#[{kind} in ")?;
            write_symbol(name, f)?;
            f.write_char(']')
        }
        (None, None) => write!(f, "#[{kind}]"),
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
        Self::print_all(vec![Piece::Value(self.clone())], f, groups)
    }

    fn print_all(mut pending: Vec<Piece>, f: &mut Formatter<'_>, groups: bool) -> fmt::Result {
        while let Some(piece) = pending.pop() {
            if !budget::going() {
                return Ok(());
            }
            let value = match piece {
                Piece::Value(value) => value,
                Piece::Tail(cell, end) => {
                    f.write_str(tail(&cell, end, &mut pending))?;
                    continue;
                }
                Piece::Text(text) => {
                    f.write_str(text)?;
                    continue;
                }
                Piece::Name(name) => {
                    f.write_str(name.name())?;
                    continue;
                }
                Piece::Elements(held, at) => {
                    let Value::Vector(stamp, vector) = &held else { unreachable!("elements are a vector's") };
                    let (next, spaced) = {
                        let vector = vector.at(*stamp);
                        if at == vector.length() {
                            (None, false)
                        } else {
                            let attached = vector.slot(at).is_some_and(Value::is_dots)
                                && !vector.slot(at.wrapping_sub(1)).is_some_and(all_dots);
                            (vector.get(at), at > 0 && !attached)
                        }
                    };
                    let Some(next) = next else {
                        f.write_char(']')?;
                        continue;
                    };
                    if spaced {
                        f.write_char(' ')?;
                    }
                    pending.push(Piece::Elements(held, at + 1));
                    pending.push(Piece::Value(next));
                    continue;
                }
            };
            match &value {
                Self::Empty | Self::Gone => f.write_str("()"),
                Self::False => f.write_str("false"),
                Self::True => f.write_str("true"),
                Self::Symbol(symbol) => write_symbol(symbol, f),
                Self::Keyword(symbol) => write!(f, ":{}", symbol.name()),
                Self::Cons(cell) => f.write_str(list(cell, &mut pending)),
                Self::Integer(_) | Self::Big(_) | Self::Float(_) | Self::Float32(_) => write_number(&value, f, groups),
                Self::Table(stamp, table) => f.write_str(entries(&table.at(*stamp), &mut pending)),
                Self::Set(stamp, set) => f.write_str(members(&set.at(*stamp), &mut pending)),
                Self::Vector(..) => {
                    pending.push(Piece::Elements(value.clone(), 0));
                    f.write_char('[')
                }
                Self::Record(record) => {
                    fields(record, &mut pending);
                    f.write_str("#[")?;
                    write_symbol(&record.made_as.name, f)
                }
                Self::String(stamp, string) => {
                    let string = string.text(*stamp);
                    budget::charge_count(string.len());
                    quoted_string(&string, f)
                }
                Self::Function(function) => write_function(function, f),
                Self::Handle(handle) => write!(f, "{handle}"),
                Self::Process(process) => write!(f, "{process}"),
                Self::Comma(operand) => {
                    pending.push(Piece::Value(operand.first.clone()));
                    match &operand.first {
                        Self::Symbol(symbol) if symbol.name().starts_with('@') => f.write_str(", "),
                        _ => f.write_char(','),
                    }
                }
                Self::CommaAt(operand) => {
                    pending.push(Piece::Value(operand.first.clone()));
                    f.write_str(",@")
                }
            }?;
        }
        Ok(())
    }
}

pub(crate) fn grouped(count: usize) -> Value {
    Value::Integer(i64::try_from(count).unwrap_or(i64::MAX))
}

pub(crate) fn culprit(culprit: impl Named) -> Culprit {
    Culprit(culprit.blamed())
}

pub(crate) fn shown_print(value: &Value, end: &str, left: usize) -> (String, Option<usize>) {
    let mut out = Out { left, groups: false, ..Out::new(true) };
    let whole = Part::Value(Cow::Borrowed(value));
    let shown = match value {
        Value::Cons(_)
        | Value::Table(..)
        | Value::Set(..)
        | Value::Vector(..)
        | Value::Record(_)
        | Value::Comma(_)
        | Value::CommaAt(_) => {
            let fits = out.fits(&whole, 0);
            out.part(&whole, fits, 0)
        }
        _ => {
            let mut text = String::new();
            write_text(&mut text, value);
            out.put(&text)
        }
    }
    .and_then(|()| out.put(end));
    if shown.is_ok() {
        return (out.text, Some(out.left));
    }
    if !out.text.ends_with('\n') {
        out.text.push('\n');
    }
    (out.text, None)
}

#[derive(Debug)]
pub struct Shown<'a>(pub &'a HostValue);

impl Display for Shown<'_> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let _viewing = Viewing::new(self.0.view());
        f.write_str(&Out::new(true).whole(&Part::Value(Cow::Borrowed(self.0.value()))))
    }
}

pub(crate) trait Named {
    fn blamed(&self) -> Blamed;
}

impl Named for Value {
    fn blamed(&self) -> Blamed {
        Blamed::Value(self.clone())
    }
}

impl<T: Named + ?Sized> Named for &T {
    fn blamed(&self) -> Blamed {
        (**self).blamed()
    }
}

impl<T: Named + ?Sized> Named for &mut T {
    fn blamed(&self) -> Blamed {
        (**self).blamed()
    }
}

impl Named for Symbol {
    fn blamed(&self) -> Blamed {
        Blamed::Value(Value::Symbol(self.clone()))
    }
}

macro_rules! named_by_text {
    ($($kind:ty),*) => {
        $(impl Named for $kind {
            fn blamed(&self) -> Blamed {
                let mut out = Out::new(false);
                let _ = out.put(&controls_escaped(&self.to_string()));
                Blamed::Text(out.text)
            }
        })*
    };
}

named_by_text!(str, String, i64, usize, u32);

pub(crate) struct Stop;

pub(crate) struct Out {
    text: String,
    lines: bool,
    column: usize,
    left: usize,
    closers: Vec<&'static str>,
    closing: usize,
    groups: bool,
}

enum Part<'a> {
    Value(Cow<'a, Value>),
    Text(Cow<'a, str>),
    Pair(Box<Part<'a>>, Box<Part<'a>>),
}

enum Shape<'a> {
    Atom,
    Prefix(&'static str, &'a Value),
    Group(&'static str, Vec<Part<'a>>, &'static str),
}

struct Room(usize);

impl Write for Room {
    fn write_str(&mut self, printed: &str) -> fmt::Result {
        for next in printed.chars() {
            if next == '\n' || self.0 == 0 {
                return Err(fmt::Error);
            }
            self.0 -= 1;
        }
        Ok(())
    }
}

struct Printed<'a>(&'a Value, bool);

impl Display for Printed<'_> {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        self.0.print(f, self.1)
    }
}

impl Part<'_> {
    fn flat(&self, out: &mut impl Write, groups: bool) -> fmt::Result {
        match self {
            Part::Value(value) => write!(out, "{}", Printed(value, groups)),
            Part::Text(text) => out.write_str(text),
            Part::Pair(key, value) => {
                key.flat(out, groups)?;
                out.write_char(' ')?;
                value.flat(out, groups)
            }
        }
    }
}

impl Out {
    fn new(lines: bool) -> Self {
        Self { text: String::new(), lines, column: 0, left: QUOTA, closers: Vec::new(), closing: 0, groups: true }
    }

    fn whole(mut self, part: &Part<'_>) -> String {
        let fits = self.fits(part, 0);
        let _ = self.part(part, fits, 0);
        self.text
    }

    fn put(&mut self, text: &str) -> Result<(), Stop> {
        for next in text.chars() {
            if self.left < self.closing + "...".len() + 2 {
                self.text.push_str("...");
                self.text.extend(self.closers.iter().rev().copied());
                return Err(Stop);
            }
            self.left -= 1;
            match next {
                '\n' if self.lines => {
                    self.text.push(next);
                    self.column = 0;
                }
                '\n' => {
                    self.text.push_str("\\n");
                    self.column += 2;
                }
                _ => {
                    self.text.push(next);
                    self.column += 1;
                }
            }
        }
        Ok(())
    }

    fn open(&mut self, closer: &'static str) {
        self.closers.push(closer);
        self.closing += closer.len();
    }

    fn close(&mut self) -> Result<(), Stop> {
        let closer = *self.closers.last().expect("a closer for what is open");
        self.put(closer)?;
        self.closers.pop();
        self.closing -= closer.len();
        Ok(())
    }

    fn fits(&self, part: &Part<'_>, after: usize) -> bool {
        !self.lines
            || WIDTH
                .checked_sub(self.column + after)
                .is_some_and(|room| part.flat(&mut Room(room), self.groups).is_ok())
    }

    fn part(&mut self, part: &Part<'_>, flat: bool, after: usize) -> Result<(), Stop> {
        match part {
            Part::Text(text) => self.put(text),
            Part::Pair(key, value) => {
                self.part(key, true, 0)?;
                self.put(" ")?;
                let fits = flat || self.fits(value, after);
                self.part(value, fits, after)
            }
            Part::Value(value) => match shape(value) {
                Shape::Atom => self.atom(value),
                Shape::Prefix(prefix, operand) => {
                    self.put(prefix)?;
                    self.part(&Part::Value(Cow::Borrowed(operand)), flat, after)
                }
                Shape::Group(open, parts, close) => self.group(open, &parts, close, flat, after),
            },
        }
    }

    fn group(
        &mut self,
        open: &str,
        parts: &[Part<'_>],
        close: &'static str,
        flat: bool,
        after: usize,
    ) -> Result<(), Stop> {
        self.put(open)?;
        self.open(close);
        let indent = self.column;
        let mut alone = false;
        for (at, part) in parts.iter().enumerate() {
            let after = if at + 1 == parts.len() { after + close.len() } else { 0 };
            if at > 0 {
                let separator = if attaches(&parts[at - 1], part) { "" } else { " " };
                if flat {
                    self.put(separator)?;
                } else if !alone && self.fits(part, after + separator.len()) {
                    self.put(separator)?;
                    self.part(part, true, after)?;
                    continue;
                } else {
                    self.put("\n")?;
                    self.put(&" ".repeat(indent))?;
                }
            }
            let fits = flat || self.fits(part, after);
            self.part(part, fits, after)?;
            alone = !fits;
        }
        self.close()
    }

    fn atom(&mut self, value: &Value) -> Result<(), Stop> {
        let text = Printed(value, self.groups).to_string();
        match text.strip_prefix('"').and_then(|inside| inside.strip_suffix('"')) {
            Some(inside) if matches!(value, Value::String(..)) => {
                self.put("\"")?;
                self.open("\"");
                self.put(inside)?;
                self.close()
            }
            _ => self.put(&text),
        }
    }
}

fn shape(value: &Value) -> Shape<'_> {
    match value {
        Value::Cons(cell) => match short_form(cell) {
            Some((prefix, operand)) => Shape::Prefix(prefix, operand),
            None => Shape::Group("(", each(value), ")"),
        },
        Value::Table(stamp, table) => {
            let entries = table
                .at(*stamp)
                .entries()
                .map(|(key, value)| pair(Part::Value(Cow::Owned(key.clone())), Part::Value(Cow::Owned(value.clone()))))
                .collect();
            Shape::Group("{", entries, "}")
        }
        Value::Set(stamp, set) => {
            let members = set.at(*stamp).keys().map(|member| Part::Value(Cow::Owned(member.clone()))).collect();
            Shape::Group("#{", members, "}")
        }
        Value::Vector(stamp, vector) => Shape::Group("[", vector_parts(&vector.at(*stamp)), "]"),
        Value::Record(record) => {
            let mut parts = vec![Part::Value(Cow::Owned(Value::Symbol(record.made_as.name.clone())))];
            parts.extend(record_fields(record));
            Shape::Group("#[", parts, "]")
        }
        Value::Comma(operand) => match &operand.first {
            Value::Symbol(symbol) if symbol.name().starts_with('@') => Shape::Prefix(", ", &operand.first),
            _ => Shape::Prefix(",", &operand.first),
        },
        Value::CommaAt(operand) => Shape::Prefix(",@", &operand.first),
        _ => Shape::Atom,
    }
}

fn record_fields(record: &Record) -> Vec<Part<'_>> {
    record
        .entries()
        .map(|(name, value)| pair(Part::Text(Cow::Owned(format!(":{}", name.name()))), Part::Value(value)))
        .collect()
}

fn pair<'a>(key: Part<'a>, value: Part<'a>) -> Part<'a> {
    Part::Pair(Box::new(key), Box::new(value))
}

fn each(list: &Value) -> Vec<Part<'_>> {
    items(list).map(|part| Part::Value(Cow::Borrowed(part))).collect()
}

fn vector_parts(vector: &Vector) -> Vec<Part<'static>> {
    vector.values().map(|value| Part::Value(Cow::Owned(value))).collect()
}

fn attaches(before: &Part<'_>, part: &Part<'_>) -> bool {
    matches!(part, Part::Value(value) if value.is_dots()) && !matches!(before, Part::Value(value) if all_dots(value))
}

fn list(cell: &Rc<Cons>, pending: &mut Vec<Piece>) -> &'static str {
    if let Some((prefix, operand)) = short_form(cell) {
        pending.push(Piece::Value(operand.clone()));
        return prefix;
    }
    pending.extend([Piece::Tail(Rc::clone(cell), ")"), Piece::Value(cell.first.clone())]);
    "("
}

pub(crate) fn write_digits(number: &Value, out: &mut impl Write) -> fmt::Result {
    match number {
        Value::Integer(integer) => write!(out, "{integer}"),
        Value::Big(integer) => write!(out, "{integer}"),
        Value::Float(float) if float.get().fract() == 0.0 => write!(out, "{}.0", float.get()),
        Value::Float(float) => write!(out, "{}", float.get()),
        Value::Float32(float) if float.get().fract() == 0.0 => write!(out, "{}.0", float.get()),
        Value::Float32(float) => write!(out, "{}", float.get()),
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
    if let Value::Float32(_) = number {
        f.write_char('f')?;
    }
    Ok(())
}

fn entries(table: &Table, pending: &mut Vec<Piece>) -> &'static str {
    pending.push(Piece::Text("}"));
    let start = pending.len();
    for (key, value) in table.entries() {
        let separator = if pending.len() == start { "" } else { " " };
        pending.extend([
            Piece::Text(separator),
            Piece::Value(key.clone()),
            Piece::Text(" "),
            Piece::Value(value.clone()),
        ]);
    }
    pending[start..].reverse();
    "{"
}

fn members(set: &Table, pending: &mut Vec<Piece>) -> &'static str {
    pending.push(Piece::Text("}"));
    let start = pending.len();
    for member in set.keys() {
        let separator = if pending.len() == start { "" } else { " " };
        pending.extend([Piece::Text(separator), Piece::Value(member.clone())]);
    }
    pending[start..].reverse();
    "#{"
}

fn fields(record: &Record, pending: &mut Vec<Piece>) {
    pending.push(Piece::Text("]"));
    for (field, value) in record.entries().rev() {
        pending.extend([
            Piece::Value(value.into_owned()),
            Piece::Text(" "),
            Piece::Name(field.clone()),
            Piece::Text(":"),
            Piece::Text(" "),
        ]);
    }
}

fn tail(cell: &Cons, end: &'static str, pending: &mut Vec<Piece>) -> &'static str {
    let Value::Cons(next) = &cell.rest else { return end };
    pending.extend([Piece::Tail(Rc::clone(next), end), Piece::Value(next.first.clone())]);
    if next.first.is_dots() && !all_dots(&cell.first) { "" } else { " " }
}

fn all_dots(value: &Value) -> bool {
    matches!(value, Value::Symbol(symbol) if symbol.name().chars().all(|next| next == '.'))
}

fn write_symbol(symbol: &Symbol, f: &mut impl Write) -> fmt::Result {
    if !symbol.is_interned() {
        f.write_str(UNINTERNED)?;
    }
    VIEW.with_borrow(|view| {
        let prefix = match view {
            Some(view) => view.prefix(symbol),
            None => symbol.home().map(|_| shown_module(symbol.module())),
        };
        prefix.map_or(Ok(()), |prefix| write!(f, "{prefix}:"))
    })?;
    f.write_str(symbol.name())
}

pub(crate) fn short_form(cell: &Cons) -> Option<(&'static str, &Value)> {
    let (Value::Symbol(operator), Value::Cons(rest)) = (&cell.first, &cell.rest) else {
        return None;
    };
    let prefix = match (operator.is_interned(), operator.name()) {
        (true, QUOTE) if operator.is_core() => "'",
        (true, BACKQUOTE) if operator.is_core() => "`",
        (false, RECENT) => RECENT,
        (false, HISTORY) => HISTORY,
        _ => return None,
    };
    matches!(rest.rest, Value::Empty).then_some((prefix, &rest.first))
}

pub(crate) fn marker(cell: &Cons) -> Option<(&'static str, &Value)> {
    short_form(cell).filter(|&(prefix, _)| matches!(prefix, RECENT | HISTORY))
}

fn quoted_string(string: &str, f: &mut Formatter<'_>) -> fmt::Result {
    f.write_char('"')?;
    for next in string.chars() {
        if matches!(next, '"' | '\\') {
            f.write_char('\\')?;
        }
        visible(next, f)?;
    }
    f.write_char('"')
}

fn visible(next: char, into: &mut impl Write) -> fmt::Result {
    if next.is_control() && !matches!(next, '\n' | '\t') {
        write!(into, "\\u{:04x}", u32::from(next))
    } else {
        into.write_char(next)
    }
}

pub(crate) fn controls_escaped(text: &str) -> String {
    let mut shown = String::with_capacity(text.len());
    for next in text.chars() {
        visible(next, &mut shown).expect("a string takes every write");
    }
    shown
}
