use std::rc::Rc;

use crate::error::{Error, ErrorKind, Position};
use crate::modules::{self, OWN, Shorts};
use crate::printer::culprit;
use crate::table::Table;
use crate::value::{Float, Symbol, Symbols, Value};

pub(crate) const DEPTH_LIMIT: usize = 1000;
pub(crate) const QUOTE: &str = "quote";
pub(crate) const BACKQUOTE: &str = "backquote";

pub(crate) struct Reader<'a> {
    text: &'a str,
    offset: usize,
    position: Position,
    open: Vec<Open>,
}

struct Open {
    at: Position,
    depth: usize,
    backquotes: usize,
    kind: Kind,
}

enum Kind {
    List { items: Vec<Value>, dot: Option<Position>, tail: Option<Value> },
    Table { table: Table, key: Option<(Value, Position)> },
    Quote { prefix: &'static str, operator: Symbol },
    Comma { prefix: &'static str },
}

impl<'a> Reader<'a> {
    pub(crate) fn new(text: &'a str, source: u32) -> Self {
        Self { text, offset: 0, position: Position::start(source), open: Vec::new() }
    }

    pub(crate) fn form(&mut self, symbols: &mut Symbols, shorts: &Shorts) -> Result<Option<(Position, Value)>, Error> {
        let mut start = None;
        loop {
            self.skip_blank();
            let at = *start.get_or_insert(self.position);
            let mut here = self.position;
            let value = match self.peek() {
                None => return self.open.last().map_or(Ok(None), |open| Err(open.unfinished())),
                Some(closer @ (')' | '}')) => {
                    let value;
                    (value, here) = self.close(closer)?;
                    value
                }
                Some(opener @ ('(' | '{' | '\'' | '`' | ',')) => {
                    self.nest(opener, symbols)?;
                    continue;
                }
                Some('.') if self.at_dot() => {
                    self.dot()?;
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
            '(' => Kind::List { items: Vec::new(), dot: None, tail: None },
            '{' => Kind::Table { table: Table::placed(at), key: None },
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
            Kind::List { .. } | Kind::Table { .. } | Kind::Quote { .. } => (depth + 1, backquotes),
        };
        self.open.push(Open { at, depth, backquotes, kind });
        Ok(())
    }

    fn at_dot(&self) -> bool {
        let mut rest = self.text[self.offset..].chars();
        rest.next() == Some('.') && rest.next().is_none_or(ends_token)
    }

    fn dot(&mut self) -> Result<(), Error> {
        let at = self.position;
        self.bump();
        match self.open.last_mut() {
            Some(Open { kind: Kind::List { items, dot: dot @ None, .. }, .. }) if !items.is_empty() => {
                *dot = Some(at);
                Ok(())
            }
            _ => Err(ErrorKind::MisplacedDot.at(at)),
        }
    }

    fn close(&mut self, closer: char) -> Result<(Value, Position), Error> {
        let here = self.position;
        self.bump();
        let unmatched = if closer == ')' { ErrorKind::UnmatchedParen } else { ErrorKind::UnmatchedBrace };
        match (self.open.pop(), closer) {
            (Some(Open { kind: Kind::List { dot: Some(dot), tail: None, .. }, .. }), ')') => {
                Err(ErrorKind::MisplacedDot.at(dot))
            }
            (Some(Open { at, kind: Kind::List { items, tail, .. }, .. }), ')') => {
                let tail = tail.unwrap_or(Value::Empty);
                Ok((items.into_iter().rfold(tail, |cdr, car| Value::cons(car, cdr, Some(at))), at))
            }
            (Some(Open { kind: Kind::Table { key: Some((key, at)), .. }, .. }), '}') => {
                Err(ErrorKind::NoKeyValue(culprit(key)).at(at))
            }
            (Some(Open { at, kind: Kind::Table { table, .. }, .. }), '}') => Ok((Value::Table(Rc::new(table)), at)),
            (Some(open @ Open { kind: Kind::Quote { .. } | Kind::Comma { .. }, .. }), _) => Err(open.unfinished()),
            _ => Err(unmatched.at(here)),
        }
    }

    fn deliver(&mut self, mut value: Value, mut here: Position) -> Result<Option<Value>, Error> {
        loop {
            (value, here) = match self.open.last_mut() {
                None => return Ok(Some(value)),
                Some(Open { kind: Kind::List { items, dot: None, .. }, .. }) => {
                    items.push(value);
                    return Ok(None);
                }
                Some(Open { kind: Kind::List { dot: Some(dot), tail, .. }, .. }) => {
                    return match tail.replace(value) {
                        None => Ok(None),
                        Some(_) => Err(ErrorKind::MisplacedDot.at(*dot)),
                    };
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
                    Some(escaped) => return Err(ErrorKind::UnknownEscape(escaped).at(escape)),
                    None => break,
                },
                Some(next) => string.push(next),
                None => break,
            }
        }
        Err(ErrorKind::UnclosedString.at(at))
    }

    fn token(&mut self, symbols: &mut Symbols, shorts: &Shorts) -> Result<Value, Error> {
        let at = self.position;
        let start = self.offset;
        while self.peek().is_some_and(|next| !ends_token(next)) {
            self.bump();
        }
        let text = self.text;
        let token = &text[start..self.offset];
        let kind = match number(token) {
            Some(Ok(number)) => return Ok(number),
            Some(Err(kind)) => kind,
            None if token == ":" => ErrorKind::LoneColon,
            None if token.starts_with('#') && modules::own(token).is_none() => ErrorKind::Unreadable(culprit(token)),
            None => return symbol(token, symbols, shorts).map_err(|kind| kind.at(at)),
        };
        Err(kind.at(at))
    }
}

impl Open {
    fn unfinished(&self) -> Error {
        let kind = match &self.kind {
            Kind::List { .. } => ErrorKind::UnclosedList,
            Kind::Table { .. } => ErrorKind::UnclosedTable,
            Kind::Quote { prefix, .. } | Kind::Comma { prefix } => ErrorKind::MissingOperand(prefix),
        };
        kind.at(self.at)
    }
}

fn enter(table: &mut Table, key: &mut Option<(Value, Position)>, value: Value, at: Position) -> Result<(), Error> {
    if let Some((key, at)) = key.take() {
        return table.insert(&key, &value).map_err(|kind| kind.at(at));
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

fn whole(name: String, shorts: &Shorts) -> Result<String, ErrorKind> {
    if modules::is_relative(&name) {
        return modules::resolve(&name, &shorts[OWN]);
    }
    let parts = modules::own(&name).map(|plain| (OWN, plain)).or_else(|| modules::shortened(&name));
    let full = parts.and_then(|(short, plain)| Some(format!("{}/{plain}", shorts.get(short)?)));
    Ok(full.unwrap_or(name))
}

fn ends_token(next: char) -> bool {
    next.is_whitespace() || matches!(next, '(' | ')' | '{' | '}' | '\'' | '`' | ',' | '"' | ';')
}

fn word(token: &str, unsigned: &str, radix: u32) -> Result<Value, ErrorKind> {
    let digits = &unsigned[2..];
    if token != unsigned || digits.is_empty() || !digits.chars().all(|digit| digit.is_digit(radix)) {
        return Err(ErrorKind::Unreadable(culprit(token)));
    }
    let word = u64::from_str_radix(digits, radix).map_err(|_| ErrorKind::IntegerOutOfRange(culprit(token)))?;
    Ok(Value::Integer(word.cast_signed()))
}

pub(crate) fn number(token: &str) -> Option<Result<Value, ErrorKind>> {
    let unsigned = token.strip_prefix(['+', '-']).unwrap_or(token);
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    match unsigned.as_bytes() {
        [b'0', b'x' | b'X', ..] => return Some(word(token, unsigned, 16)),
        [b'0', b'b' | b'B', ..] => return Some(word(token, unsigned, 2)),
        _ => {}
    }
    match unsigned.split_once('.') {
        None if digits(unsigned) => {
            Some(token.parse().map(Value::Integer).map_err(|_| ErrorKind::IntegerOutOfRange(culprit(token))))
        }
        Some((whole, fraction)) if digits(whole) && digits(fraction) => Some(match token.parse::<f64>() {
            Ok(float) if float.is_finite() => Ok(Value::Float(Float::new(float))),
            _ => Err(ErrorKind::FloatOutOfRange(culprit(token))),
        }),
        _ => None,
    }
}
