use std::fmt::{self, Display, Formatter};

use crate::printer::Culprit;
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
    Unreadable(Culprit),
    TooDeep,
    IntegerOutOfRange(Culprit),
    FloatOutOfRange(Culprit),
    NoForms,
    Malformed(&'static str),
    NotAName(Culprit),
    Reserved(Culprit),
    NamedTwice(Culprit),
    Misplaced(&'static str),
    NoBlock(Culprit),
    UndefinedVariable(Culprit),
    UndefinedFunction(Culprit),
    ArgumentCount(Culprit),
    NotAKeyword(Culprit),
    NoKeywordValue(Culprit),
    UnknownKeyword(Culprit),
    RecursionTooDeep(usize),
    BlockExited(Culprit),
    NotAFunction(Culprit),
    NotAList(Culprit),
    EmptyList(Culprit),
    NotANumber(Culprit),
    NotAString(Culprit),
    FunctionInCode,
    DivisionByZero,
    Signaled(String),
}

impl ErrorKind {
    pub(crate) fn at(self, position: Position) -> Error {
        Error { kind: self, position }
    }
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
            Self::NoForms => f.write_str("no forms"),
            Self::Malformed(form) => write!(f, "malformed {form}"),
            Self::NotAName(value) => write!(f, "not a name: {value}"),
            Self::Reserved(name) => write!(f, "reserved name: {name}"),
            Self::NamedTwice(name) => write!(f, "named twice: {name}"),
            Self::Misplaced(form) => write!(f, "misplaced {form}"),
            Self::NoBlock(name) => write!(f, "no enclosing block: {name}"),
            Self::UndefinedVariable(name) => write!(f, "undefined variable: {name}"),
            Self::UndefinedFunction(name) => write!(f, "undefined function: {name}"),
            Self::ArgumentCount(name) => write!(f, "wrong number of arguments: {name}"),
            Self::NotAKeyword(value) => write!(f, "not a keyword: {value}"),
            Self::NoKeywordValue(keyword) => write!(f, "no value for keyword: {keyword}"),
            Self::UnknownKeyword(keyword) => write!(f, "unknown keyword: {keyword}"),
            Self::RecursionTooDeep(limit) => write!(f, "recursion deeper than {limit}"),
            Self::BlockExited(name) => write!(f, "block already exited: {name}"),
            Self::NotAFunction(value) => write!(f, "not a function: {value}"),
            Self::NotAList(value) => write!(f, "not a list: {value}"),
            Self::EmptyList(name) => write!(f, "{name} of ()"),
            Self::NotANumber(value) => write!(f, "not a number: {value}"),
            Self::NotAString(value) => write!(f, "not a string: {value}"),
            Self::FunctionInCode => f.write_str("function object in code"),
            Self::DivisionByZero => f.write_str("division by zero"),
            Self::Signaled(message) => f.write_str(message),
        }
    }
}

impl Display for Error {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.position, self.kind)
    }
}

impl std::error::Error for Error {}
