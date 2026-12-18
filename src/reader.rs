use std::borrow::Cow;
use std::ptr;

use crate::error::{Error, Fault, PROMPT, Position, home};
use crate::files::Module;
use crate::hash::HashSet;
use crate::modules;
use crate::numbers::read;
use crate::printer::culprit;
use crate::stickers::{Found, Places, shared};
use crate::table::Table;
use crate::value::{Float, Float32, Symbol, Symbols, Value};
use crate::vector::literal;

pub(crate) const DEPTH_LIMIT: usize = 1000;
pub(crate) const QUOTE: &str = "quote";
pub(crate) const BACKQUOTE: &str = "backquote";
const FUNCTION: &str = "fn";
const BEGIN: &str = "begin";
pub(crate) const DOTS: &str = "...";
pub(crate) const COLON: &str = ":";
pub(crate) const UNINTERNED: &str = "#:";
pub(crate) const RECENT: &str = "#";
pub(crate) const HISTORY: &str = "##";
const CRLF: &str = "\r\n";
const SHEBANG: &str = "#!";

pub(crate) struct Reader<'a> {
    text: &'a str,
    offset: usize,
    position: Position,
    open: Vec<Open>,
    history: bool,
    streams: bool,
    whole: bool,
    pub(crate) prefixes: HashSet<String>,
    places: Places,
    pub(crate) found: Vec<Found>,
}

struct Open {
    at: Position,
    depth: usize,
    backquotes: usize,
    kind: Kind,
    marked: Vec<(usize, usize)>,
}

enum Kind {
    List(Vec<Value>),
    Begin { head: Value, delivered: bool },
    Table { table: Table, key: Option<(Value, Position)> },
    Set(Table),
    Vector(Vec<Value>),
    Quote { prefix: &'static str, operator: Symbol },
    Comma { prefix: &'static str },
}

impl<'a> Reader<'a> {
    pub(crate) fn new(text: &'a str, source: u32) -> Self {
        Self::starting(text, Position::start(source))
    }

    pub(crate) fn starting(text: &'a str, position: Position) -> Self {
        Self {
            text,
            offset: 0,
            position,
            open: Vec::new(),
            history: false,
            streams: false,
            whole: false,
            prefixes: HashSet::default(),
            places: Places::default(),
            found: Vec::new(),
        }
    }

    #[must_use]
    pub(crate) fn marking(mut self, places: Places) -> Self {
        self.places = places;
        self
    }

    #[must_use]
    pub(crate) fn streaming(mut self) -> Self {
        self.streams = true;
        self
    }

    #[must_use]
    pub(crate) fn past_shebang(mut self) -> Self {
        if self.offset == 0 && self.text.starts_with(SHEBANG) {
            self.offset = self.text.find('\n').unwrap_or(self.text.len());
        }
        self
    }

    #[must_use]
    pub(crate) fn whole(mut self) -> Self {
        self.whole = true;
        self
    }

    pub(crate) fn is_whole(&self) -> bool {
        self.whole
    }

    #[must_use]
    pub(crate) fn keeping_history(mut self, history: bool) -> Self {
        self.history = history;
        self
    }

    pub(crate) fn position(&self) -> Position {
        self.position
    }

    pub(crate) fn move_to(&mut self, source: u32) {
        self.position.source = source;
    }

    pub(crate) fn form(
        &mut self,
        symbols: &mut Symbols,
        modules: &[Module],
    ) -> Result<Option<(Position, Value)>, Error> {
        let mut start = None;
        loop {
            self.skip_blank();
            let at = *start.get_or_insert(self.position);
            let mut here = self.position;
            let value = match self.peek() {
                None => return self.open.last().map_or(Ok(None), |open| Err(open.unfinished())),
                Some(closer @ (')' | '}' | ']')) => {
                    let Some((value, closed)) = self.close(closer)? else {
                        start = None;
                        continue;
                    };
                    here = closed;
                    value
                }
                Some(opener @ ('(' | '{' | '[' | '\'' | '`' | ',')) => {
                    self.nest(opener, symbols)?;
                    continue;
                }
                Some('"') => self.string()?,
                Some('#') if self.text[self.offset + 1..].starts_with('"') => self.raw_string()?,
                Some('#') if self.text[self.offset + 1..].starts_with(['\'', '{']) => {
                    self.nest('#', symbols)?;
                    continue;
                }
                Some(_) => self.token(symbols, modules)?,
            };
            if let Some((streamed, form)) = self.deliver(value, here)? {
                if streamed.is_some() {
                    self.close_streamed();
                }
                return Ok(Some((streamed.unwrap_or(at), form)));
            }
        }
    }

    fn peek(&self) -> Option<char> {
        let rest = &self.text[self.offset..];
        if rest.starts_with(CRLF) { Some('\n') } else { rest.chars().next() }
    }

    fn bump(&mut self) -> Option<char> {
        let next = self.peek()?;
        self.offset += if self.text[self.offset..].starts_with(CRLF) { CRLF.len() } else { next.len_utf8() };
        if next == '\n' {
            self.position.line = self.position.line.saturating_add(1);
            self.position.column = 1;
        } else {
            self.position.column = self.position.column.saturating_add(1);
        }
        Some(next)
    }

    fn skip_blank(&mut self) {
        while let Some(next) = self.peek() {
            if next == ';' {
                while self.bump().is_some_and(|skipped| skipped != '\n') {}
            } else if next.is_whitespace() {
                self.bump();
            } else {
                break;
            }
        }
    }

    fn nest(&mut self, opener: char, symbols: &mut Symbols) -> Result<(), Error> {
        let at = self.position;
        self.bump();
        let kind = match opener {
            '(' => Kind::List(Vec::new()),
            '{' => Kind::Table { table: Table::placed(at), key: None },
            '[' => Kind::Vector(Vec::new()),
            '\'' => Kind::Quote { prefix: "'", operator: symbols.core(QUOTE) },
            '`' => Kind::Quote { prefix: "`", operator: symbols.core(BACKQUOTE) },
            '#' if self.bump() == Some('{') => Kind::Set(Table::placed(at)),
            '#' => Kind::Quote { prefix: "#'", operator: symbols.core(FUNCTION) },
            _ if self.peek() == Some('@') => {
                self.bump();
                Kind::Comma { prefix: ",@" }
            }
            _ => Kind::Comma { prefix: "," },
        };
        let (depth, backquotes) = self.open.last().map_or((0, 0), |open| (open.depth, open.backquotes));
        let (depth, backquotes) = match &kind {
            Kind::Comma { .. } if backquotes == 0 => {
                return Err(Fault::CommaOutsideBackquote.read_at(at));
            }
            Kind::Comma { .. } => (depth, backquotes - 1),
            _ if depth == DEPTH_LIMIT => return Err(Fault::TooDeep.read_at(at)),
            Kind::Quote { prefix: "`", .. } => (depth + 1, backquotes + 1),
            Kind::List(_)
            | Kind::Begin { .. }
            | Kind::Table { .. }
            | Kind::Set(_)
            | Kind::Vector(_)
            | Kind::Quote { .. } => (depth + 1, backquotes),
        };
        self.open.push(Open { at, depth, backquotes, kind, marked: Vec::new() });
        Ok(())
    }

    fn close(&mut self, closer: char) -> Result<Option<(Value, Position)>, Error> {
        let here = self.position;
        self.bump();
        let unmatched = match closer {
            ')' => Fault::UnmatchedParen,
            '}' => Fault::UnmatchedBrace,
            _ => Fault::UnmatchedBracket,
        };
        let closed = match (self.open.pop(), closer) {
            (Some(Open { kind: Kind::Begin { delivered: true, .. }, .. }), ')') => return Ok(None),
            (Some(Open { at, kind: Kind::Begin { head, .. }, .. }), ')') => Ok((list(vec![head], at), at)),
            (Some(Open { at, kind: Kind::List(items), marked, .. }), ')') => {
                let list = list(items, at);
                self.found_in(&list, marked);
                Ok((list, at))
            }
            (Some(Open { at, kind: Kind::Vector(parts), .. }), ']') => Ok((Value::vector(literal(parts, at)), at)),
            (Some(Open { kind: Kind::Table { key: Some((key, at)), .. }, .. }), '}') => {
                Err(Fault::NoKeyValue(culprit(key)).read_at(at))
            }
            (Some(Open { at, kind: Kind::Table { table, .. }, .. }), '}') => Ok((Value::table(table), at)),
            (Some(Open { at, kind: Kind::Set(set), .. }), '}') => Ok((Value::set(set), at)),
            (Some(Open { at, kind: Kind::Quote { prefix, .. } | Kind::Comma { prefix }, .. }), _) => {
                Err(Fault::MissingOperand(prefix).read_at(at))
            }
            _ => Err(unmatched.read_at(here)),
        };
        closed.map(Some)
    }

    fn deliver(&mut self, mut value: Value, mut here: Position) -> Result<Option<(Option<Position>, Value)>, Error> {
        loop {
            if self.opens_begin(&value) {
                let open = self.open.last_mut().expect("a begin opens in a list");
                open.kind = Kind::Begin { head: value, delivered: false };
                return Ok(None);
            }
            if !self.places.is_empty() {
                self.mark(&value, here);
            }
            (value, here) = match self.open.last_mut() {
                None => return Ok(Some((None, value))),
                Some(Open { at, kind: Kind::Begin { .. }, .. }) => {
                    let at = *at;
                    for open in &mut self.open {
                        if let Kind::Begin { delivered, .. } = &mut open.kind {
                            *delivered = true;
                        }
                    }
                    return Ok(Some((Some(at), value)));
                }
                Some(Open { kind: Kind::List(items), .. }) => {
                    items.push(value);
                    return Ok(None);
                }
                Some(Open { kind: Kind::Vector(parts), .. }) => {
                    parts.push(value);
                    return Ok(None);
                }
                Some(Open { kind: Kind::Table { table, key }, .. }) => {
                    enter(table, key, value, here)?;
                    return Ok(None);
                }
                Some(Open { kind: Kind::Set(set), .. }) => {
                    member(set, value, here)?;
                    return Ok(None);
                }
                Some(Open { at, kind: Kind::Quote { operator, .. }, .. }) => {
                    let list = Value::cons(value, Value::Empty, Some(*at));
                    (Value::placed(Value::Symbol(operator.clone()), list, Some(*at), true), *at)
                }
                Some(Open { at, kind: Kind::Comma { prefix }, .. }) => (Value::marker(value, *prefix == ",@"), *at),
            };
            self.open.pop();
        }
    }

    fn mark(&mut self, value: &Value, here: Position) {
        let Some(&number) = self.places.get(&(here.line, here.column)) else { return };
        if let Some(shared) = shared(value) {
            self.found.push(Found::Shared(shared, number));
            return;
        }
        match self.open.last_mut() {
            None | Some(Open { kind: Kind::Begin { .. }, .. }) => self.found.push(Found::Top(number)),
            Some(Open { kind: Kind::List(items), marked, .. }) => marked.push((items.len(), number)),
            Some(_) => {}
        }
    }

    fn found_in(&mut self, list: &Value, marked: Vec<(usize, usize)>) {
        for (index, number) in marked {
            let mut rest = list;
            for _ in 0..index {
                if let Value::Cons(cell) = rest {
                    rest = &cell.rest;
                }
            }
            if let Value::Cons(cell) = rest {
                self.found.push(Found::Slot(ptr::from_ref(&cell.first), number));
            }
        }
    }

    pub(crate) fn is_within(&self) -> bool {
        !self.open.is_empty()
    }

    fn close_streamed(&mut self) {
        loop {
            self.skip_blank();
            if self.peek() != Some(')') || !matches!(self.open.last(), Some(Open { kind: Kind::Begin { .. }, .. })) {
                return;
            }
            self.bump();
            self.open.pop();
        }
    }

    fn opens_begin(&self, value: &Value) -> bool {
        let Some((last, below)) = self.open.split_last() else { return false };
        self.streams
            && matches!(value, Value::Symbol(head) if head.is_core_named(BEGIN))
            && matches!(&last.kind, Kind::List(items) if items.is_empty())
            && below.iter().all(|open| matches!(open.kind, Kind::Begin { .. }))
    }

    fn string(&mut self) -> Result<Value, Error> {
        let at = self.position;
        self.bump();
        let mut string = String::new();
        loop {
            let escape = self.position;
            match self.bump() {
                Some('"') => return Ok(Value::string(string)),
                Some('\\') => match self.bump() {
                    Some(escaped @ ('"' | '\\')) => string.push(escaped),
                    Some('n') => string.push('\n'),
                    Some('u') => string.push(self.code_point(escape)?),
                    Some(escaped) => {
                        return Err(Fault::UnknownEscape(escaped.escape_debug().to_string()).read_at(escape));
                    }
                    None => break,
                },
                Some(next) => string.push(next),
                None => break,
            }
        }
        Err(Fault::UnclosedString.read_at(at))
    }

    fn code_point(&mut self, escape: Position) -> Result<char, Error> {
        let mut written = String::from("u");
        while written.len() < 5
            && let Some(digit) = self.peek().filter(char::is_ascii_hexdigit)
        {
            written.push(digit);
            self.bump();
        }
        let named = u32::from_str_radix(&written[1..], 16).ok().filter(|_| written.len() == 5).and_then(char::from_u32);
        named.ok_or_else(|| Fault::UnknownEscape(written).read_at(escape))
    }

    fn raw_string(&mut self) -> Result<Value, Error> {
        let at = self.position;
        self.bump();
        self.bump();
        let mut string = String::new();
        loop {
            match self.bump() {
                Some('"') => return Ok(Value::string(string)),
                Some('\\') => {
                    string.push('\\');
                    match self.bump() {
                        Some(next) => string.push(next),
                        None => break,
                    }
                }
                Some(next) => string.push(next),
                None => break,
            }
        }
        Err(Fault::UnclosedString.read_at(at))
    }

    fn step_back(&mut self, offset: usize) {
        self.position.column -= u32::try_from(self.offset - offset).expect("a token's dots are few");
        self.offset = offset;
    }

    fn token(&mut self, symbols: &mut Symbols, modules: &[Module]) -> Result<Value, Error> {
        let at = self.position;
        let start = self.offset;
        while self.peek().is_some_and(|next| !ends_token(next)) {
            self.bump();
        }
        let text = self.text;
        let token = undotted(&text[start..self.offset]);
        self.step_back(start + token.len());
        let name = token.to_lowercase();
        let kind = match number(token) {
            Some(Ok(number)) => return Ok(number),
            Some(Err(kind)) => kind,
            None if token.contains(char::is_control) => Fault::Unreadable(culprit(token)),
            None if token.starts_with(UNINTERNED) => match uninterned(token) {
                Some(symbol) => return Ok(symbol),
                None => Fault::Unreadable(culprit(token)),
            },
            None if let Some(nth) = recent(token, at.source) => return Ok(marker(RECENT, nth, at)),
            None if let Some(number) = numbered(token).filter(|_| self.history && at.source & PROMPT != 0) => {
                return Ok(marker(HISTORY, number, at));
            }
            None if ends_in_dot(token) || token.starts_with('#') || (token.starts_with(':') && has_colon(token)) => {
                Fault::Unreadable(culprit(token))
            }
            None if let Some(keyword) = name.strip_prefix(':').filter(|keyword| !keyword.is_empty()) => {
                return Ok(Value::Keyword(symbols.keyword(keyword)));
            }
            None => match (name.as_str(), name.split_once(':')) {
                ("true", _) => return Ok(Value::True),
                ("false", _) => return Ok(Value::False),
                (COLON, _) | (_, None) => {
                    return Ok(Value::Symbol(modules::plain(symbols, modules, home(at.source), &name)));
                }
                (_, Some(parts @ (prefix, plain))) if is_symbol(plain) => {
                    let found = modules::qualified(symbols, modules, home(at.source), parts, &name);
                    if found.is_ok() {
                        self.prefixes.insert(prefix.to_owned());
                    }
                    return found.map(Value::Symbol).map_err(|fault| fault.at(at));
                }
                _ => Fault::Unreadable(culprit(token)),
            },
        };
        Err(kind.read_at(at))
    }
}

impl Open {
    fn unfinished(&self) -> Error {
        let kind = match &self.kind {
            Kind::List(_) | Kind::Begin { .. } => Fault::UnclosedList,
            Kind::Table { .. } => Fault::UnclosedTable,
            Kind::Set(_) => Fault::UnclosedSet,
            Kind::Vector(_) => Fault::UnclosedVector,
            Kind::Quote { prefix, .. } | Kind::Comma { prefix } => Fault::EndsAfter(prefix),
        };
        kind.read_at(self.at)
    }
}

fn list(items: Vec<Value>, at: Position) -> Value {
    items.into_iter().rfold(Value::Empty, |rest, first| Value::cons(first, rest, Some(at)))
}

fn enter(table: &mut Table, key: &mut Option<(Value, Position)>, value: Value, at: Position) -> Result<(), Error> {
    if let Some((key, at)) = key.take() {
        return table.insert(key, value).map_err(|kind| kind.read_at(at));
    }
    if table.get(&value).map_err(|kind| kind.read_at(at))?.is_some() {
        return Err(Fault::NamedTwice(culprit(value)).read_at(at));
    }
    *key = Some((value, at));
    Ok(())
}

fn member(set: &mut Table, value: Value, at: Position) -> Result<(), Error> {
    if let Value::Comma(_) | Value::CommaAt(_) = value {
        set.admit(value);
        return Ok(());
    }
    if set.holds(&value).map_err(|kind| kind.read_at(at))? {
        return Err(Fault::NamedTwice(culprit(value)).read_at(at));
    }
    set.add(value).map_err(|kind| kind.read_at(at))
}

fn marker(prefix: &str, number: i64, at: Position) -> Value {
    let number = Value::cons(Value::Integer(number), Value::Empty, Some(at));
    Value::placed(Value::Symbol(Symbol::fresh(prefix)), number, Some(at), true)
}

fn recent(token: &str, source: u32) -> Option<i64> {
    let nth = token.strip_prefix(RECENT)?.parse::<i64>().ok()?;
    ((1..=3).contains(&nth) && source & PROMPT != 0 && token.len() == 2).then_some(nth)
}

fn numbered(token: &str) -> Option<i64> {
    let digits = token.strip_prefix("##")?;
    let canonical = digits.bytes().all(|digit| digit.is_ascii_digit()) && (digits == "0" || !digits.starts_with('0'));
    canonical.then(|| digits.parse().ok()).flatten()
}

fn uninterned(token: &str) -> Option<Value> {
    let name = token.strip_prefix(UNINTERNED)?.to_lowercase();
    is_symbol(&name).then(|| Value::Symbol(Symbol::fresh(&name)))
}

fn undotted(token: &str) -> &str {
    let mut stem = token;
    while let Some(shorter) = stem.strip_suffix(DOTS)
        && shorter.contains(|next| next != '.')
    {
        stem = shorter;
    }
    stem
}

pub(crate) fn is_keyword(name: &str) -> bool {
    !matches!(name.chars().next(), None | Some(':')) && is_token(&format!(":{name}"))
}

pub(crate) fn reads_as_symbol(name: &str) -> bool {
    name == COLON || is_symbol(name)
}

pub(crate) fn is_symbol(name: &str) -> bool {
    let other = name.starts_with([':', '#']) || matches!(name, "" | "." | "true" | "false");
    !other && is_token(name) && number(name).is_none()
}

fn is_token(text: &str) -> bool {
    !text.contains(char::is_control)
        && undotted(text) == text
        && !ends_in_dot(text)
        && !text.contains(ends_token)
        && !has_colon(text)
}

fn ends_in_dot(token: &str) -> bool {
    token.ends_with('.') && token != DOTS
}

fn has_colon(token: &str) -> bool {
    token.chars().skip(1).any(|next| next == ':')
}

pub(crate) fn ends_token(next: char) -> bool {
    next.is_whitespace() || matches!(next, '(' | ')' | '{' | '}' | '[' | ']' | '\'' | '`' | ',' | '"' | ';')
}

fn word(token: &str, digits: &str, radix: u32, sizes: [usize; 2]) -> Result<Value, Fault> {
    let digits = grouped(digits, radix, &sizes).ok_or_else(|| Fault::Unreadable(culprit(token)))?;
    read(&digits, radix).ok_or_else(|| Fault::IntegerTooLarge(culprit(token)))
}

fn grouped<'a>(text: &'a str, radix: u32, sizes: &[usize]) -> Option<Cow<'a, str>> {
    let digits = |group: &str| !group.is_empty() && group.chars().all(|digit| digit.is_digit(radix));
    let Some((before, last)) = text.rsplit_once('_') else { return digits(text).then_some(Cow::Borrowed(text)) };
    let size = last.len();
    let (first, others) = before.split_once('_').unwrap_or((before, ""));
    let mut others = others.split('_').filter(|_| !others.is_empty());
    let sized = sizes.contains(&size) && first.len() <= size && others.all(|group| group.len() == size);
    let digits = sized && text.split('_').all(digits);
    digits.then(|| Cow::Owned(text.replace('_', "")))
}

pub(crate) fn number(token: &str) -> Option<Result<Value, Fault>> {
    let unsigned = token.strip_prefix(['+', '-']).unwrap_or(token);
    if !unsigned.as_bytes().first().is_some_and(u8::is_ascii_digit) {
        return None;
    }
    if let Some(digits) = token.strip_prefix("0x") {
        return Some(word(token, digits, 16, [2, 4]));
    }
    if let Some(digits) = token.strip_prefix("0b") {
        return Some(word(token, digits, 2, [4, 8]));
    }
    let sign = &token[..token.len() - unsigned.len()];
    let (unsigned, single) = match unsigned.strip_suffix('f') {
        Some(rest) if rest.contains('.') => (rest, true),
        _ => (unsigned, false),
    };
    let (whole, fraction) = unsigned.split_once('.').map_or((unsigned, None), |(whole, part)| (whole, Some(part)));
    let digits = grouped(whole, 10, &[3]).map(|digits| [sign, &*digits].concat());
    match (digits, fraction) {
        (Some(digits), None) => {
            let integer = digits.parse().ok().map(Value::Integer).or_else(|| read(&digits, 10));
            Some(integer.ok_or_else(|| Fault::IntegerTooLarge(culprit(token))))
        }
        (Some(digits), Some(part)) if !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()) => {
            let text = format!("{digits}.{part}");
            let float = if single {
                text.parse::<f32>()
                    .ok()
                    .filter(|float| float.is_finite())
                    .map(|float| Value::Float32(Float32::new(float)))
            } else {
                text.parse::<f64>().ok().filter(|float| float.is_finite()).map(|float| Value::Float(Float::new(float)))
            };
            Some(float.ok_or_else(|| Fault::FloatOutOfRange(culprit(token))))
        }
        _ => is_refused(unsigned).then(|| Err(Fault::Unreadable(culprit(token)))),
    }
}

fn is_refused(unsigned: &str) -> bool {
    let based = matches!(unsigned.as_bytes(), [b'0', b'x' | b'X' | b'b' | b'B', ..]);
    based || (unsigned.starts_with(|first: char| first.is_ascii_digit()) && unsigned.contains('_'))
}
