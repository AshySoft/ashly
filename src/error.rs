use std::fmt::{self, Display, Formatter};

use crate::reader::DEPTH_LIMIT;

#[derive(Clone, Copy, Debug)]
pub struct Position {
    pub line: usize,
    pub column: usize,
}

#[derive(Debug)]
pub struct Error {
    pub kind: ErrorKind,
    pub position: Position,
}

#[derive(Debug)]
pub enum ErrorKind {
    UnclosedList,
    UnclosedString,
    UnmatchedParen,
    MissingOperand(&'static str),
    UnknownEscape(char),
    MisplacedDot,
    LoneColon,
    CommaOutsideBackquote,
    Unreadable(String),
    TooDeep,
    IntegerOutOfRange(String),
    FloatOutOfRange(String),
}

impl Display for Position {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.line, self.column)
    }
}

impl Display for ErrorKind {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnclosedList => f.write_str("unclosed list"),
            Self::UnclosedString => f.write_str("unclosed string"),
            Self::UnmatchedParen => f.write_str("unmatched )"),
            Self::MissingOperand(prefix) => write!(f, "nothing after {prefix}"),
            Self::UnknownEscape(escaped) => write!(f, "unknown escape: \\{}", escaped.escape_debug()),
            Self::MisplacedDot => f.write_str("misplaced dot"),
            Self::LoneColon => f.write_str("keyword with no name"),
            Self::CommaOutsideBackquote => f.write_str("comma outside a backquote"),
            Self::Unreadable(token) => write!(f, "unreadable token: {token}"),
            Self::TooDeep => write!(f, "lists nested more than {DEPTH_LIMIT} deep"),
            Self::IntegerOutOfRange(token) => write!(f, "integer out of range: {token}"),
            Self::FloatOutOfRange(token) => write!(f, "float out of range: {token}"),
        }
    }
}

impl Display for Error {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.position, self.kind)
    }
}

impl std::error::Error for Error {}
