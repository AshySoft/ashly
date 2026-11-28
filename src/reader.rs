use std::borrow::Cow;
use std::rc::Rc;

use crate::error::{Error, ErrorKind, PROMPT, Position};
use crate::modules::{self, HISTORY, OWN, RECENT, REPL, Shorts};
use crate::numbers::read;
use crate::printer::culprit;
use crate::table::Table;
use crate::value::{Float, Symbol, Symbols, Value};
use crate::vector::literal;

pub(crate) const DEPTH_LIMIT: usize = 1000;
pub(crate) const QUOTE: &str = "quote";
pub(crate) const BACKQUOTE: &str = "backquote";
pub(crate) const DOTS: &str = "...";
pub(crate) const VECTOR: &str = "vector-of";
pub(crate) const UNINTERNED: &str = "#:";

pub(crate) struct Reader<'a> {
    text: &'a str,
    offset: usize,
    position: Position,
    open: Vec<Open>,
    history: bool,
}

struct Open {
    at: Position,
    depth: usize,
    backquotes: usize,
    kind: Kind,
}

enum Kind {
    List(Vec<Value>),
    Table { table: Table, key: Option<(Value, Position)> },
    Vector { parts: Vec<Value>, places: Vec<Position>, operator: Symbol },
    Quote { prefix: &'static str, operator: Symbol },
    Comma { prefix: &'static str },
}

impl<'a> Reader<'a> {
    pub(crate) fn new(text: &'a str, source: u32) -> Self {
        Self::starting(text, Position::start(source))
    }

    pub(crate) fn starting(text: &'a str, position: Position) -> Self {
        Self { text, offset: 0, position, open: Vec::new(), history: false }
    }

    #[must_use]
    pub(crate) fn keeping_history(mut self, history: bool) -> Self {
        self.history = history;
        self
    }

    pub(crate) fn move_to(&mut self, source: u32) {
        self.position.source = source;
    }

    pub(crate) fn form(&mut self, symbols: &mut Symbols, shorts: &Shorts) -> Result<Option<(Position, Value)>, Error> {
        let mut start = None;
        loop {
            self.skip_blank();
            let at = *start.get_or_insert(self.position);
            let mut here = self.position;
            let value = match self.peek() {
                None => return self.open.last().map_or(Ok(None), |open| Err(open.unfinished())),
                Some(closer @ (')' | '}' | ']')) => {
                    let value;
                    (value, here) = self.close(closer)?;
                    value
                }
                Some(opener @ ('(' | '{' | '[' | '\'' | '`' | ',')) => {
                    self.nest(opener, symbols)?;
                    continue;
                }
                Some('"') => self.string()?,
                Some(_) => self.token(symbols, shorts)?,
            };
            if let Some(form) = self.deliver(value, here)? {
                return Ok(Some((at, form)));
            }
        }
    }

    fn peek(&self) -> Option<char> {
        self.text[self.offset..].chars().next()
    }

    fn bump(&mut self) -> Option<char> {
        let next = self.peek()?;
        self.offset += next.len_utf8();
        if next == '\n' {
            self.position.line += 1;
            self.position.column = 1;
        } else {
            self.position.column += 1;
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
            '[' => Kind::Vector { parts: Vec::new(), places: Vec::new(), operator: symbols.intern(VECTOR) },
            '\'' => Kind::Quote { prefix: "'", operator: symbols.intern(QUOTE) },
            '`' => Kind::Quote { prefix: "`", operator: symbols.intern(BACKQUOTE) },
            _ if self.peek() == Some('@') => {
                self.bump();
                Kind::Comma { prefix: ",@" }
            }
            _ => Kind::Comma { prefix: "," },
        };
        let (depth, backquotes) = self.open.last().map_or((0, 0), |open| (open.depth, open.backquotes));
        let (depth, backquotes) = match &kind {
            Kind::Comma { .. } if backquotes == 0 => {
                return Err(ErrorKind::CommaOutsideBackquote.at(at));
            }
            Kind::Comma { .. } => (depth, backquotes - 1),
            _ if depth == DEPTH_LIMIT => return Err(ErrorKind::TooDeep.at(at)),
            Kind::Quote { prefix: "`", .. } => (depth + 1, backquotes + 1),
            Kind::List(_) | Kind::Table { .. } | Kind::Vector { .. } | Kind::Quote { .. } => (depth + 1, backquotes),
        };
        self.open.push(Open { at, depth, backquotes, kind });
        Ok(())
    }

    fn close(&mut self, closer: char) -> Result<(Value, Position), Error> {
        let here = self.position;
        self.bump();
        let unmatched = match closer {
            ')' => ErrorKind::UnmatchedParen,
            '}' => ErrorKind::UnmatchedBrace,
            _ => ErrorKind::UnmatchedBracket,
        };
        match (self.open.pop(), closer) {
            (Some(Open { at, kind: Kind::List(items), .. }), ')') => Ok((list(items, at), at)),
            (Some(Open { at, kind: Kind::Vector { parts, .. }, .. }), ']') if parts.is_empty() => {
                Err(ErrorKind::Untyped(culprit("[]")).at(at))
            }
            (Some(Open { at, kind: Kind::Vector { parts, places, operator }, .. }), ']') => match literal(&parts) {
                Some(Ok(vector)) => Ok((Value::Vector(Rc::new(vector)), at)),
                Some(Err((part, kind))) => Err(kind.at(places[part])),
                None => Ok((Value::cons(Value::Symbol(operator), list(parts, at), Some(at)), at)),
            },
            (Some(Open { kind: Kind::Table { key: Some((key, at)), .. }, .. }), '}') => {
                Err(ErrorKind::NoKeyValue(culprit(key)).at(at))
            }
            (Some(Open { at, kind: Kind::Table { table, .. }, .. }), '}') => Ok((Value::Table(Rc::new(table)), at)),
            (Some(Open { at, kind: Kind::Quote { prefix, .. } | Kind::Comma { prefix }, .. }), _) => {
                Err(ErrorKind::MissingOperand(prefix).at(at))
            }
            _ => Err(unmatched.at(here)),
        }
    }

    fn deliver(&mut self, mut value: Value, mut here: Position) -> Result<Option<Value>, Error> {
        loop {
            (value, here) = match self.open.last_mut() {
                None => return Ok(Some(value)),
                Some(Open { kind: Kind::List(items), .. }) => {
                    items.push(value);
                    return Ok(None);
                }
                Some(Open { kind: Kind::Vector { parts, places, .. }, .. }) => {
                    parts.push(value);
                    places.push(here);
                    return Ok(None);
                }
                Some(Open { kind: Kind::Table { table, key }, .. }) => {
                    enter(table, key, value, here)?;
                    return Ok(None);
                }
                Some(Open { at, kind: Kind::Quote { operator, .. }, .. }) => {
                    let list = Value::cons(value, Value::Empty, Some(*at));
                    (Value::cons(Value::Symbol(operator.clone()), list, Some(*at)), *at)
                }
                Some(Open { at, kind: Kind::Comma { prefix }, .. }) => (Value::marker(value, *prefix == ",@"), *at),
            };
            self.open.pop();
        }
    }

    fn string(&mut self) -> Result<Value, Error> {
        let at = self.position;
        self.bump();
        let mut string = String::new();
        loop {
            let escape = self.position;
            match self.bump() {
                Some('"') => return Ok(Value::String(Rc::new(string))),
                Some('\\') => match self.bump() {
                    Some(escaped @ ('"' | '\\')) => string.push(escaped),
                    Some('n') => string.push('\n'),
                    Some(escaped) => return Err(ErrorKind::UnknownEscape(escaped).at(escape)),
                    None => break,
                },
                Some(next) => string.push(next),
                None => break,
            }
        }
        Err(ErrorKind::UnclosedString.at(at))
    }

    fn step_back(&mut self, offset: usize) {
        self.position.column -= u32::try_from(self.offset - offset).expect("a token's dots are few");
        self.offset = offset;
    }

    fn token(&mut self, symbols: &mut Symbols, shorts: &Shorts) -> Result<Value, Error> {
        let at = self.position;
        let start = self.offset;
        while self.peek().is_some_and(|next| !ends_token(next)) {
            self.bump();
        }
        let text = self.text;
        let token = undotted(&text[start..self.offset]);
        self.step_back(start + token.len());
        let kind = match number(token) {
            Some(Ok(number)) => return Ok(number),
            Some(Err(kind)) => kind,
            None if token == ":" => ErrorKind::LoneColon,
            None if token.starts_with(UNINTERNED) => match uninterned(token) {
                Some(symbol) => return Ok(symbol),
                None => ErrorKind::Unreadable(culprit(token)),
            },
            None if token == "." || has_colon(token) => ErrorKind::Unreadable(culprit(token)),
            None if let Some(recent) = recent(token, at.source) => {
                return Ok(Value::Symbol(symbols.intern(&modules::full(REPL, recent))));
            }
            None if let Some(number) = numbered(token).filter(|_| self.history && at.source & PROMPT != 0) => {
                let history = Value::Symbol(symbols.intern(&modules::full(REPL, HISTORY)));
                return Ok(list(vec![history, Value::Integer(number)], at));
            }
            None if modules::is_marked(token) == Some(false) => ErrorKind::Unreadable(culprit(token)),
            None => return symbol(token, symbols, shorts).map_err(|kind| kind.at(at)),
        };
        Err(kind.at(at))
    }
}

impl Open {
    fn unfinished(&self) -> Error {
        let kind = match &self.kind {
            Kind::List(_) => ErrorKind::UnclosedList,
            Kind::Table { .. } => ErrorKind::UnclosedTable,
            Kind::Vector { .. } => ErrorKind::UnclosedVector,
            Kind::Quote { prefix, .. } | Kind::Comma { prefix } => ErrorKind::EndsAfter(prefix),
        };
        kind.at(self.at)
    }
}

fn list(items: Vec<Value>, at: Position) -> Value {
    items.into_iter().rfold(Value::Empty, |rest, first| Value::cons(first, rest, Some(at)))
}

fn enter(table: &mut Table, key: &mut Option<(Value, Position)>, value: Value, at: Position) -> Result<(), Error> {
    if let Some((key, at)) = key.take() {
        return table.insert(key, value).map_err(|kind| kind.at(at));
    }
    if table.get(&value).map_err(|kind| kind.at(at))?.is_some() {
        return Err(ErrorKind::NamedTwice(culprit(value)).at(at));
    }
    *key = Some((value, at));
    Ok(())
}

fn symbol(token: &str, symbols: &mut Symbols, shorts: &Shorts) -> Result<Value, ErrorKind> {
    let name = whole(token.to_lowercase(), shorts)?;
    Ok(match (name.as_str(), name.strip_prefix(':')) {
        ("true", _) => Value::True,
        ("false", _) => Value::False,
        (_, Some(keyword)) => Value::Keyword(symbols.intern(keyword)),
        (name, None) => Value::Symbol(symbols.intern(name)),
    })
}

fn recent(token: &str, source: u32) -> Option<&'static str> {
    let nth = token.strip_prefix(OWN)?.parse::<usize>().ok()?;
    RECENT.get(nth.checked_sub(1)?).copied().filter(|_| source & PROMPT != 0 && token.len() == 2)
}

fn numbered(token: &str) -> Option<i64> {
    let digits = token.strip_prefix("##")?;
    let canonical = digits.bytes().all(|digit| digit.is_ascii_digit()) && (digits == "0" || !digits.starts_with('0'));
    canonical.then(|| digits.parse().ok()).flatten()
}

fn uninterned(token: &str) -> Option<Value> {
    let name = token.strip_prefix(UNINTERNED)?.to_lowercase();
    is_plain(&name).then(|| Value::Symbol(Symbol::fresh(&name)))
}

pub(crate) fn is_plain(name: &str) -> bool {
    !name.starts_with(OWN) && is_symbol(name)
}

fn whole(name: String, shorts: &Shorts) -> Result<String, ErrorKind> {
    if modules::is_relative(&name) {
        return modules::resolve(&name, &shorts[OWN]);
    }
    let parts = modules::own(&name).map(|plain| (OWN, plain)).or_else(|| modules::split(&name));
    let full = parts.and_then(|(short, plain)| Some(modules::full(shorts.get(short)?, plain)));
    Ok(full.unwrap_or(name))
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

pub(crate) fn is_symbol(name: &str) -> bool {
    let other = name.starts_with(':') || matches!(name, "" | "." | "true" | "false");
    if name.starts_with(OWN) {
        return is_token(name) && modules::split(name).is_some();
    }
    !other && is_token(name) && number(name).is_none() && !modules::is_relative(name)
}

fn is_token(text: &str) -> bool {
    undotted(text) == text && !text.contains(ends_token) && !has_colon(text)
}

fn has_colon(token: &str) -> bool {
    token.chars().skip(1).any(|next| next == ':')
}

fn ends_token(next: char) -> bool {
    next.is_whitespace() || matches!(next, '(' | ')' | '{' | '}' | '[' | ']' | '\'' | '`' | ',' | '"' | ';')
}

fn word(token: &str, digits: &str, radix: u32, sizes: [usize; 2]) -> Result<Value, ErrorKind> {
    let digits = grouped(digits, radix, &sizes).ok_or_else(|| ErrorKind::Unreadable(culprit(token)))?;
    read(&digits, radix).ok_or_else(|| ErrorKind::IntegerTooLarge(culprit(token)))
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

pub(crate) fn number(token: &str) -> Option<Result<Value, ErrorKind>> {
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
    let (whole, fraction) = unsigned.split_once('.').map_or((unsigned, None), |(whole, part)| (whole, Some(part)));
    let digits = grouped(whole, 10, &[3]).map(|digits| [&token[..token.len() - unsigned.len()], &*digits].concat());
    match (digits, fraction) {
        (Some(digits), None) => {
            let integer = digits.parse().ok().map(Value::Integer).or_else(|| read(&digits, 10));
            Some(integer.ok_or_else(|| ErrorKind::IntegerTooLarge(culprit(token))))
        }
        (Some(digits), Some(part)) if !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()) => {
            Some(match format!("{digits}.{part}").parse::<f64>() {
                Ok(float) if float.is_finite() => Ok(Value::Float(Float::new(float))),
                _ => Err(ErrorKind::FloatOutOfRange(culprit(token))),
            })
        }
        _ => is_refused(unsigned).then(|| Err(ErrorKind::Unreadable(culprit(token)))),
    }
}

fn is_refused(unsigned: &str) -> bool {
    let based = matches!(unsigned.as_bytes(), [b'0', b'x' | b'X' | b'b' | b'B', ..]);
    based || (unsigned.starts_with(|first: char| first.is_ascii_digit()) && unsigned.contains('_'))
}
