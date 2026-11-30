use std::fmt::{self, Display, Formatter};
use std::io;
use std::sync::Arc;

use crate::printer::{Culprit, grouped};
use crate::reader::DEPTH_LIMIT;

const SHOWN_CROSSINGS: usize = 10;

pub(crate) const ANONYMOUS: u32 = 0;
pub(crate) const CORE_SOURCE: u32 = 1;
pub(crate) const OS: u32 = 2;
pub(crate) const RANDOM: u32 = 3;
pub(crate) const REPL: u32 = 4;
pub(crate) const BITS: u32 = 5;
pub(crate) const MATH: u32 = 6;
pub(crate) const PROMPT: u32 = 1 << 31;

#[derive(Clone, Copy, Debug)]
pub struct Position {
    pub(crate) source: u32,
    pub line: u32,
    pub column: u32,
}

#[derive(Debug)]
pub struct Error {
    pub kind: ErrorKind,
    pub position: Position,
    pub trace: Vec<Position>,
    paths: Vec<Arc<str>>,
}

#[derive(Debug)]
pub enum ErrorKind {
    UnclosedList,
    UnclosedTable,
    UnclosedVector,
    UnclosedString,
    UnmatchedParen,
    UnmatchedBrace,
    UnmatchedBracket,
    MissingOperand(&'static str),
    EndsAfter(&'static str),
    UnknownEscape(char),
    LoneColon,
    CommaOutsideBackquote,
    Unreadable(Culprit),
    TooDeep,
    IntegerTooLarge(Culprit),
    FloatOutOfRange(Culprit),
    NoForms,
    CannotLoad(String, io::Error),
    CannotRead(&'static str, io::Error),
    CircularLoad(String),
    NotAModule(Culprit),
    AboveRoot(Culprit),
    NotPlain(Culprit),
    RootName(Culprit),
    NotLoaded(Culprit, Culprit),
    Unloaded(Culprit, Culprit),
    ShortNameTaken(Culprit, String),
    Malformed(&'static str),
    NotAName(Culprit),
    LocalFullName(&'static str, Culprit),
    Foreign(Culprit),
    Reserved(Culprit),
    NotEntered(Culprit),
    NotStandard(Culprit),
    PlainReserved(Culprit),
    UsedAsCores(Culprit),
    Constant(Culprit),
    RestAndKeywords(&'static str),
    RestInMethod,
    NoMethods(Culprit),
    NoMethod(Culprit, String),
    NeitherCloser(Culprit, String),
    MethodCount(Culprit, usize),
    NamedTwice(Culprit),
    DefinedTwice(Culprit),
    Misplaced(&'static str),
    NoBlock(Culprit),
    NoCase(Culprit),
    NoMatch(Culprit),
    UndefinedVariable(Culprit),
    UndefinedFunction(Culprit),
    ArgumentCount(Culprit),
    NotAKeyword(Culprit),
    NotASymbolOrString(Culprit),
    NotANumberOrString(Culprit),
    NotANumberOrRecord(Culprit),
    NoKeywordValue(Culprit),
    NotGiven(Culprit),
    UnknownKeyword(Culprit),
    GivenTwice(Culprit),
    RecursionTooDeep(usize),
    Stopped,
    BlockExited(Culprit),
    NotAFunction(Culprit),
    NotATable(Culprit),
    Shapeless,
    NotAVector(Culprit),
    LengthsDiffer(usize, usize),
    NotAVectorType(Culprit),
    Untyped(Culprit),
    NotAType(Culprit),
    ByWidth(Culprit),
    CoreGroup(Culprit),
    NotAGroup(Culprit),
    CircularGroup(Culprit),
    NotOfNumbers(Culprit),
    RecordTooLarge(Culprit),
    NotA(String, Culprit),
    InField(Box<ErrorKind>, Culprit),
    BigField(Culprit),
    NoRoom(&'static str, Culprit),
    Mixed(Culprit),
    NotAMapping(Culprit),
    NotACollection(Culprit),
    HoldsNothing(Culprit),
    NotKeyed(Culprit),
    NotAMappingOrRecord(Culprit),
    NotAListOrString(Culprit),
    NotAListOrVector(Culprit),
    TooLong,
    NotASequence(Culprit),
    NothingToReplace(Culprit),
    NothingToSplitAt(Culprit),
    NotWalkable(Culprit),
    NotOpened(Culprit),
    NotOneArgument(Culprit),
    NotAGenerator(Culprit),
    NoNext(Culprit),
    NotAKey(Culprit),
    NotAPair(Culprit),
    NoKey(Culprit),
    NoElement(Culprit),
    NoKeyValue(Culprit),
    NotAList(Culprit),
    EmptyList(Culprit),
    NotANumber(Culprit),
    NotAnInteger(Culprit),
    NotInHistory(Culprit),
    NotAString(Culprit),
    NotACharacter(Culprit),
    FunctionInCode,
    RecordInCode(Culprit),
    DivisionByZero,
    NegativePower(Culprit),
    LogarithmOf(Culprit),
    NotInUnit(Culprit),
    BelowOne(Culprit),
    BelowZero(Culprit),
    NoWidth(Culprit),
    LogarithmTo(Culprit),
    ZeroToZero,
    ZeroStep,
    NegativeCount(Culprit),
    CountBelowOne(Culprit),
    Unordered(Culprit),
    Signaled(String),
}

impl ErrorKind {
    pub fn is_unfinished(&self) -> bool {
        matches!(
            self,
            Self::UnclosedList | Self::UnclosedTable | Self::UnclosedVector | Self::UnclosedString | Self::EndsAfter(_)
        )
    }

    pub(crate) fn at(self, position: Position) -> Error {
        Error { kind: self, position, trace: Vec::new(), paths: Vec::new() }
    }
}

impl Position {
    pub(crate) const fn start(source: u32) -> Self {
        Self { source, line: 1, column: 1 }
    }

    pub(crate) fn in_core(self) -> bool {
        is_core(self.source)
    }

    pub(crate) fn path_in(self, paths: &[Arc<str>]) -> Option<&str> {
        paths.get(self.source as usize).map(AsRef::as_ref).filter(|path| !path.is_empty())
    }
}

impl Error {
    pub(crate) fn called_from(mut self, at: Position) -> Self {
        if self.trace.last().unwrap_or(&self.position).source != at.source {
            self.trace.push(at);
        }
        self
    }

    pub(crate) fn placed(mut self, paths: &[Arc<str>]) -> Self {
        paths.clone_into(&mut self.paths);
        self
    }

    pub fn path(&self, at: Position) -> Option<&str> {
        at.path_in(&self.paths)
    }
}

pub(crate) const fn home(source: u32) -> usize {
    (source & !PROMPT) as usize
}

pub(crate) const fn is_core(source: u32) -> bool {
    matches!(source, CORE_SOURCE | OS | RANDOM | REPL)
}

pub(crate) fn located(at: Position, paths: &[Arc<str>]) -> String {
    match at.path_in(paths) {
        Some(path) => format!("{path}:{at}"),
        None => at.to_string(),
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
            Self::UnclosedTable => f.write_str("unclosed table"),
            Self::UnclosedVector => f.write_str("unclosed vector"),
            Self::UnclosedString => f.write_str("unclosed string"),
            Self::UnmatchedParen => f.write_str("unmatched )"),
            Self::UnmatchedBrace => f.write_str("unmatched }"),
            Self::UnmatchedBracket => f.write_str("unmatched ]"),
            Self::MissingOperand(prefix) | Self::EndsAfter(prefix) => write!(f, "nothing after {prefix}"),
            Self::UnknownEscape(escaped) => write!(f, "unknown escape: \\{}", escaped.escape_debug()),
            Self::LoneColon => f.write_str("keyword with no name"),
            Self::CommaOutsideBackquote => f.write_str("comma outside a backquote"),
            Self::Unreadable(token) => write!(f, "unreadable token: {token}"),
            Self::TooDeep => write!(f, "lists nested more than {} deep", grouped(DEPTH_LIMIT)),
            Self::IntegerTooLarge(name) => write!(f, "integer too large: {name}"),
            Self::FloatOutOfRange(token) => write!(f, "float out of range: {token}"),
            Self::NoForms => f.write_str("no forms"),
            Self::CannotLoad(path, error) => write!(f, "cannot load {path}: {error}"),
            Self::CannotRead(path, error) => write!(f, "cannot read {path}: {error}"),
            Self::CircularLoad(path) => write!(f, "circular load: {path}"),
            Self::NotAModule(name) => {
                write!(f, "module names begin with a letter and hold only a-z, 0-9, - and _: {name}")
            }
            Self::NotPlain(name) => write!(f, "another module's name needs its #: #{name}"),
            Self::RootName(short) => write!(f, "{short} is a module at the root, use :as for another name"),
            Self::NotLoaded(short, name) => write!(f, "no module is loaded as {short}: {name}"),
            Self::Unloaded(module, name) => write!(f, "{module} is not loaded here: {name}"),
            Self::AboveRoot(name) => write!(f, "above the root: {name}"),
            Self::ShortNameTaken(short, module) => {
                write!(f, "{short} already stands for {module}, use :as for another name")
            }
            Self::Malformed(form) => write!(f, "malformed {form}"),
            Self::NotAName(value) => write!(f, "not a name: {value}"),
            Self::LocalFullName(local, name) => write!(f, "{local} can't take a full name: {name}"),
            Self::Foreign(name) => write!(f, "another module's name: {name}"),
            Self::Reserved(name) => write!(f, "reserved name: {name}"),
            Self::NotEntered(name) => write!(f, "not loaded: {name}"),
            Self::NotStandard(name) => write!(f, "no standard module: {name}"),
            Self::Constant(name) => write!(f, "constant: {name}"),
            Self::UsedAsCores(name) => write!(f, "already used as core's: {name}, write #/{name} there"),
            Self::PlainReserved(name) => write!(f, "reserved name: {name}, write #{name} to define your own"),
            Self::RestAndKeywords(form) => write!(f, "a rest and keywords in one {form}"),
            Self::RestInMethod => f.write_str("a rest parameter in a method"),
            Self::NoMethods(name) => write!(f, "no methods: {name}"),
            Self::NoMethod(name, types) => write!(f, "no method: {name} of {types}"),
            Self::NeitherCloser(name, clash) => write!(f, "{name} of {clash} is closer"),
            Self::MethodCount(name, count) => {
                write!(f, "methods of {name} take {count} argument{}", if *count == 1 { "" } else { "s" })
            }
            Self::NamedTwice(name) => write!(f, "named twice: {name}"),
            Self::DefinedTwice(name) => write!(f, "defined twice: {name}"),
            Self::Misplaced(form) => write!(f, "misplaced {form}"),
            Self::NoCase(value) => write!(f, "no case for: {value}"),
            Self::NoMatch(value) => write!(f, "does not match its pattern: {value}"),
            Self::NoBlock(name) => write!(f, "no enclosing block: {name}"),
            Self::UndefinedVariable(name) => write!(f, "undefined variable: {name}"),
            Self::UndefinedFunction(name) => write!(f, "undefined function: {name}"),
            Self::ArgumentCount(name) => write!(f, "wrong number of arguments: {name}"),
            Self::NotAKeyword(value) => write!(f, "not a keyword: {value}"),
            Self::NotANumberOrRecord(value) => write!(f, "not a number or a record: {value}"),
            Self::NotANumberOrString(value) => write!(f, "not a number or a string: {value}"),
            Self::NotASymbolOrString(value) => write!(f, "not a symbol or a string: {value}"),
            Self::NoKeywordValue(keyword) => write!(f, "no value for keyword: {keyword}"),
            Self::NotGiven(keyword) => write!(f, "not given: {keyword}"),
            Self::UnknownKeyword(keyword) => write!(f, "unknown keyword: {keyword}"),
            Self::GivenTwice(keyword) => write!(f, "given twice: {keyword}"),
            Self::RecursionTooDeep(limit) => write!(f, "recursion deeper than {}", grouped(*limit)),
            Self::Stopped => f.write_str("stopped"),
            Self::BlockExited(name) => write!(f, "block already exited: {name}"),
            Self::NotAFunction(value) => write!(f, "not a function: {value}"),
            Self::Shapeless => f.write_str("neither keys and values in turn nor pairs: ()"),
            Self::NotATable(value) => write!(f, "not a table: {value}"),
            Self::LengthsDiffer(first, other) => {
                write!(f, "lengths differ: {} and {}", grouped(*first), grouped(*other))
            }
            Self::NotAVector(value) => write!(f, "not a vector: {value}"),
            Self::RecordTooLarge(name) => write!(f, "record too large: {name}"),
            Self::NotOfNumbers(name) => write!(f, "not a type of numbers: {name}"),
            Self::NotA(name, value) => write!(f, "not of type {name}: {value}"),
            Self::InField(kind, field) => write!(f, "{kind}, in field {field}"),
            Self::BigField(written) => write!(f, "not a field's type: {written}, write :int"),
            Self::NotAGroup(name) => write!(f, "not a type group: {name}"),
            Self::CircularGroup(name) => write!(f, "circular type group: {name}"),
            Self::NotAType(value) => write!(f, "not a type: {value}"),
            Self::CoreGroup(group) => write!(f, "core's group, which no file joins: {group}"),
            Self::ByWidth(width) => write!(f, "no method or group goes by an integer's size: {width}, write :int"),
            Self::NotAVectorType(value) => write!(f, "not a vector's type: {value}"),
            Self::Untyped(vector) => write!(f, "no element to take its type from: {vector}, write its type first"),
            Self::NoRoom(element, value) => write!(f, "out of range for {element}: {value}"),
            Self::Mixed(value) => write!(f, "not all of one kind: {value}"),
            Self::NotAMapping(value) => write!(f, "not a list or a table: {value}"),
            Self::NotACollection(value) => write!(f, "not a list, a vector, a table or a string: {value}"),
            Self::NotAListOrVector(value) => write!(f, "not a list or a vector: {value}"),
            Self::NotAListOrString(value) => write!(f, "not a list, a vector or a string: {value}"),
            Self::TooLong => f.write_str("string too long"),
            Self::HoldsNothing(value) => write!(f, "not a list, a vector or a table: {value}"),
            Self::NotKeyed(value) => write!(f, "not a list, a vector, a table or a record: {value}"),
            Self::NotAMappingOrRecord(value) => write!(f, "not a list, a table or a record: {value}"),
            Self::NothingToSplitAt(value) => write!(f, "nothing to split at: {value}"),
            Self::NothingToReplace(value) => write!(f, "nothing to replace: {value}"),
            Self::NotASequence(value) => {
                write!(f, "not a list, a vector, a string, an integer or a generator: {value}")
            }
            Self::NotOpened(value) => write!(f, "not a list, a vector, a table, a string or a generator: {value}"),
            Self::NotOneArgument(value) => write!(f, "not a function of one argument: {value}"),
            Self::NotAGenerator(value) => write!(f, "not a generator: {value}"),
            Self::NoNext(value) => write!(f, "no next item: {value}"),
            Self::NotWalkable(value) => {
                write!(f, "not a list, a vector, a table, a string, an integer or a generator: {value}")
            }
            Self::NotAKey(value) => write!(f, "not a key: {value}"),
            Self::NotAPair(value) => write!(f, "not a pair: {value}"),
            Self::NoKey(key) => write!(f, "no such key: {key}"),
            Self::NoElement(index) => write!(f, "no such element: {index}"),
            Self::NoKeyValue(key) => write!(f, "no value for key: {key}"),
            Self::NotAList(value) => write!(f, "not a list: {value}"),
            Self::EmptyList(name) => write!(f, "{name} of ()"),
            Self::NotANumber(value) => write!(f, "not a number: {value}"),
            Self::NotAnInteger(value) => write!(f, "not an integer: {value}"),
            Self::NotInHistory(value) => write!(f, "not in the history: {value}"),
            Self::NotACharacter(value) => write!(f, "not a string of one character: {value}"),
            Self::NotAString(value) => write!(f, "not a string: {value}"),
            Self::FunctionInCode => f.write_str("function object in code"),
            Self::RecordInCode(record) => write!(f, "record in code: {record}"),
            Self::ZeroStep => f.write_str("step of 0"),
            Self::Unordered(value) => write!(f, "can't be ordered: {value}"),
            Self::CountBelowOne(count) => write!(f, "count below 1: {count}"),
            Self::NegativeCount(count) => write!(f, "count below 0: {count}"),
            Self::NotInUnit(number) => write!(f, "not between -1 and 1: {number}"),
            Self::NoWidth(width) => write!(f, "not from 1 to 64: {width}"),
            Self::BelowZero(number) => write!(f, "below 0: {number}"),
            Self::BelowOne(number) => write!(f, "below 1: {number}"),
            Self::LogarithmOf(number) => write!(f, "logarithm of {number}"),
            Self::LogarithmTo(base) => write!(f, "logarithm to base {base}"),
            Self::NegativePower(power) => write!(f, "integer to a negative power: {power}"),
            Self::ZeroToZero => f.write_str("zero to the power 0.0"),
            Self::DivisionByZero => f.write_str("division by zero"),
            Self::Signaled(message) => f.write_str(message),
        }
    }
}

impl Display for Error {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", located(self.position, &self.paths), self.kind)?;
        for &at in self.trace.iter().take(SHOWN_CROSSINGS) {
            write!(f, "\n  called from {}", located(at, &self.paths))?;
        }
        match self.trace.len().checked_sub(SHOWN_CROSSINGS) {
            Some(more @ 1..) => write!(f, "\n  ... and {more} more"),
            _ => Ok(()),
        }
    }
}

impl std::error::Error for Error {}
