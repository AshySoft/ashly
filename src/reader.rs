use std::rc::Rc;

use crate::error::{Error, ErrorKind, Position};
use crate::value::{Symbol, Symbols, Value};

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
    Quote { prefix: &'static str, operator: Symbol },
    Comma { prefix: &'static str },
}

impl<'a> Reader<'a> {
    pub(crate) fn new(text: &'a str) -> Self {
        Self { text, offset: 0, position: Position { line: 1, column: 1 }, open: Vec::new() }
    }

    pub(crate) fn form(&mut self, symbols: &mut Symbols) -> Result<Option<(Position, Value)>, Error> {
        let mut start = None;
        loop {
            self.skip_blank();
            let at = *start.get_or_insert(self.position);
            let value = match self.peek() {
                None => return self.open.last().map_or(Ok(None), |open| Err(open.unfinished())),
                Some(')') => self.close()?,
                Some(opener @ ('(' | '\'' | '`' | ',')) => {
                    self.nest(opener, symbols)?;
                    continue;
                }
                Some('.') if self.at_dot() => {
                    self.dot()?;
                    continue;
                }
                Some('"') => self.string()?,
                Some(_) => self.token(symbols)?,
            };
            if let Some(form) = self.deliver(value)? {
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
            self.position = Position { line: self.position.line + 1, column: 1 };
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
            Kind::List { .. } | Kind::Quote { .. } => (depth + 1, backquotes),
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

    fn close(&mut self) -> Result<Value, Error> {
        let at = self.position;
        self.bump();
        match self.open.pop() {
            None => Err(ErrorKind::UnmatchedParen.at(at)),
            Some(Open { kind: Kind::List { dot: Some(dot), tail: None, .. }, .. }) => {
                Err(ErrorKind::MisplacedDot.at(dot))
            }
            Some(Open { at, kind: Kind::List { items, tail, .. }, .. }) => {
                Ok(items.into_iter().rfold(tail.unwrap_or(Value::Empty), |cdr, car| Value::cons(car, cdr, Some(at))))
            }
            Some(open) => Err(open.unfinished()),
        }
    }

    fn deliver(&mut self, mut value: Value) -> Result<Option<Value>, Error> {
        loop {
            value = match self.open.last_mut() {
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
                Some(Open { at, kind: Kind::Quote { operator, .. }, .. }) => {
                    let at = Some(*at);
                    Value::cons(Value::Symbol(operator.clone()), Value::cons(value, Value::Empty, at), at)
                }
                Some(Open { kind: Kind::Comma { prefix: ",@" }, .. }) => Value::CommaAt(Rc::new(value)),
                Some(Open { kind: Kind::Comma { .. }, .. }) => Value::Comma(Rc::new(value)),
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
                Some('"') => return Ok(Value::String(string.into())),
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

    fn token(&mut self, symbols: &mut Symbols) -> Result<Value, Error> {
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
            None if token.starts_with('#') => ErrorKind::Unreadable(token.to_owned()),
            None => return Ok(symbol(token, symbols)),
        };
        Err(kind.at(at))
    }
}

impl Open {
    fn unfinished(&self) -> Error {
        let kind = match &self.kind {
            Kind::List { .. } => ErrorKind::UnclosedList,
            Kind::Quote { prefix, .. } | Kind::Comma { prefix } => ErrorKind::MissingOperand(prefix),
        };
        kind.at(self.at)
    }
}

fn symbol(token: &str, symbols: &mut Symbols) -> Value {
    let name = token.to_lowercase();
    match (name.as_str(), name.strip_prefix(':')) {
        ("true", _) => Value::True,
        ("false", _) => Value::False,
        (_, Some(keyword)) => Value::Keyword(symbols.intern(keyword)),
        (name, None) => Value::Symbol(symbols.intern(name)),
    }
}

fn ends_token(next: char) -> bool {
    next.is_whitespace() || matches!(next, '(' | ')' | '\'' | '`' | ',' | '"' | ';')
}

fn number(token: &str) -> Option<Result<Value, ErrorKind>> {
    let unsigned = token.strip_prefix(['+', '-']).unwrap_or(token);
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    match unsigned.split_once('.') {
        None if digits(unsigned) => {
            Some(token.parse().map(Value::Integer).map_err(|_| ErrorKind::IntegerOutOfRange(token.to_owned())))
        }
        Some((whole, fraction)) if digits(whole) && digits(fraction) => Some(match token.parse::<f64>() {
            Ok(float) if float.is_finite() => Ok(Value::Float(if float == 0.0 { 0.0 } else { float })),
            _ => Err(ErrorKind::FloatOutOfRange(token.to_owned())),
        }),
        _ => None,
    }
}
