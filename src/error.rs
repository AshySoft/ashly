use std::fmt::{self, Display, Formatter};
use std::io;
use std::sync::Arc;

use crate::printer::{Culprit, controls_escaped, escaped_name, grouped};
use crate::reader::DEPTH_LIMIT;
use crate::value::Value;
use crate::{modules, system};

const SHOWN_FRAMES: usize = 20;
pub(crate) const TOP_LEVEL: &str = "top level";

pub(crate) const ANONYMOUS: u32 = 0;
pub(crate) const CORE_SOURCE: u32 = 1;
pub(crate) const OS: u32 = 2;
pub(crate) const RANDOM: u32 = 3;
pub(crate) const BITS: u32 = 4;
pub(crate) const MATH: u32 = 5;
pub(crate) const FILE: u32 = 6;
pub(crate) const REGEX: u32 = 7;
pub(crate) const NET: u32 = 8;
pub(crate) const URL: u32 = 9;
pub(crate) const HTTP: u32 = 10;
pub(crate) const WEBSOCKET: u32 = 11;
pub(crate) const PROCESS: u32 = 12;
pub(crate) const PROPERTY: u32 = 13;
pub(crate) const JSON: u32 = 14;
pub(crate) const CSV: u32 = 15;
pub(crate) const TIME: u32 = 16;
pub(crate) const TOML: u32 = 17;
pub(crate) const YAML: u32 = 18;
pub(crate) const BASE64: u32 = 19;
pub(crate) const HEX: u32 = 20;
pub(crate) const BYTES: u32 = 21;
pub(crate) const HASH: u32 = 22;
pub(crate) const GZIP: u32 = 23;
pub(crate) const ZLIB: u32 = 24;
pub(crate) const DEFLATE: u32 = 25;
pub(crate) const ZSTD: u32 = 26;
pub(crate) const DECIMAL: u32 = 27;
pub(crate) const STATS: u32 = 28;
pub(crate) const TLS: u32 = 29;
pub(crate) const COMPILER: u32 = 30;
pub(crate) const PROMPT: u32 = 1 << 31;
pub(crate) const HOST_CALL: Position = Position::start(CORE_SOURCE);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(C)]
pub struct Position {
    pub(crate) source: u32,
    pub line: u32,
    pub column: u32,
}

#[derive(Debug)]
pub struct Error {
    message: String,
    unfinished: bool,
    kind: ErrorKind,
    pub position: Position,
    pub frames: Vec<Frame>,
    paths: Vec<Arc<str>>,
    status: Option<u8>,
    data: Option<Data>,
    pub(crate) called: bool,
    pub(crate) debugged: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Data {
    Held(u64),
    Status(i64),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    pub function: String,
    pub position: Position,
    pub tail_called: Option<Position>,
    pub times: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    Error,
    Type,
    Value,
    Arguments,
    Undefined,
    Missing,
    Arithmetic,
    Pattern,
    NoCase,
    NoMethod,
    Depth,
    Exited,
    Definition,
    System,
    Stopped,
    Form,
    Module,
    Read,
}

const KINDS: [(ErrorKind, &str); 18] = [
    (ErrorKind::Error, "error"),
    (ErrorKind::Type, "type"),
    (ErrorKind::Value, "value"),
    (ErrorKind::Arguments, "arguments"),
    (ErrorKind::Undefined, "undefined"),
    (ErrorKind::Missing, "missing"),
    (ErrorKind::Arithmetic, "arithmetic"),
    (ErrorKind::Pattern, "pattern"),
    (ErrorKind::NoCase, "no-case"),
    (ErrorKind::NoMethod, "no-method"),
    (ErrorKind::Depth, "depth"),
    (ErrorKind::Exited, "exited"),
    (ErrorKind::Definition, "definition"),
    (ErrorKind::System, "system"),
    (ErrorKind::Stopped, "stopped"),
    (ErrorKind::Form, "form"),
    (ErrorKind::Module, "module"),
    (ErrorKind::Read, "read"),
];

impl ErrorKind {
    pub fn name(self) -> &'static str {
        KINDS.iter().find(|&&(kind, _)| kind == self).map(|&(_, name)| name).expect("every kind is named")
    }

    pub(crate) fn raised(name: &str) -> Option<Self> {
        let kind = KINDS.iter().find(|&&(_, named)| named == name).map(|&(kind, _)| kind)?;
        kind.is_raised().then_some(kind)
    }

    pub(crate) fn is_raised(self) -> bool {
        !matches!(
            self,
            Self::Depth | Self::Exited | Self::Definition | Self::Stopped | Self::Form | Self::Module | Self::Read
        )
    }
}

#[derive(Debug)]
pub(crate) enum Fault {
    UnclosedList,
    UnclosedTable,
    UnclosedSet,
    UnclosedVector,
    UnclosedString,
    UnmatchedParen,
    UnmatchedBrace,
    UnmatchedBracket,
    MissingOperand(&'static str),
    EndsAfter(&'static str),
    UnknownEscape(String),
    CommaOutsideBackquote,
    Unreadable(Culprit),
    TooDeep,
    IntegerTooLarge(Culprit),
    FloatOutOfRange(Culprit),
    NoForms,
    CannotLoad(String, io::Error),
    CannotRead(String, io::Error),
    CannotList(String, io::Error),
    CannotWrite(String, io::Error),
    CannotMake(String, io::Error),
    CannotRemove(String, io::Error),
    CannotRename(String, String, io::Error),
    CannotCopy(String, String, io::Error),
    Unremovable(String),
    AbsolutePart(String),
    NoName(String),
    NoParent(String),
    Network(String, io::Error),
    NotAPort(Culprit),
    Closed(Culprit),
    NotNamed(Culprit),
    Encrypted(Culprit),
    NotAsciiHost(Culprit),
    NotAUrl(Culprit),
    NotAnEscape(Culprit),
    NotAbsolute(Culprit),
    NotAWebsocketUrl(Culprit),
    NotJson(u64, u64),
    NotAJsonKey(Culprit),
    NotAJsonValue(Culprit),
    KeyTwice(Culprit),
    IndentBelowZero(Culprit),
    NoJsonArray(Culprit),
    NotCsv(u64, u64),
    WrongFieldsAt(u64, usize, usize),
    WrongFieldsIn(usize, usize, usize),
    ColumnTwice(Culprit),
    NotACsvField(Culprit),
    RowWithoutFields(Culprit),
    NotToml(u64, u64),
    NotATomlKey(Culprit),
    NotATomlValue(Culprit),
    NotATomlDate(Culprit),
    NotYaml(u64, u64),
    SecondYamlDocument(u64, u64),
    UnknownYamlTag(Culprit),
    NotAYamlKey(Culprit),
    NotAYamlValue(Culprit),
    NotBase64(u64),
    NotHex(u64),
    NotAByteOrder(Culprit),
    NotALevel(Culprit),
    NotCompressed(&'static str),
    NoProgram,
    HoldsNul(Culprit),
    NotAVariableName(Culprit),
    InputGiven(Culprit),
    OutputPiped(Culprit),
    OutputRead(Culprit),
    Program(String, io::Error),
    ExitedWith(String, i64),
    Unrelated(String, String),
    UnclosedClass(String),
    NoInput,
    NotText(Culprit),
    NotAStandardStream(Culprit),
    NotAWrittenStream(Culprit),
    NotAStatus(Culprit),
    Exit(u8),
    CircularLoad(String),
    NotAModule(Culprit),
    NoModule(Culprit, Culprit),
    Missing(Culprit),
    NoModulePath(Culprit),
    NoFile(Culprit),
    RegisteredFile(Culprit),
    Late(&'static str),
    ShadowTwice,
    NotCores(Culprit),
    NameGiven(Culprit, String),
    Malformed(Culprit),
    NotAName(Culprit),
    Unnameable(Culprit),
    Foreign(Culprit),
    CoreName(Culprit),
    ReservedModule(Culprit),
    NotEntered(Culprit),
    NotTraceable(Culprit),
    Constant(Culprit),
    RestAndKeywords(&'static str),
    RestInMethod,
    NoMethods(Culprit),
    NoMethod(Culprit, Culprit),
    NeitherCloser(Culprit, Box<[Culprit; 3]>),
    MethodCount(Culprit, usize),
    NamedTwice(Culprit),
    TypedParameter(Culprit),
    NotALocal(Culprit),
    DefinedTwice(Culprit),
    Misplaced(&'static str),
    NoBlock(Culprit),
    DeferOutsideBody,
    ReturnOutOfDefer(Culprit),
    LeftDeferred(Culprit),
    NoCase(Culprit),
    NoMatch(Culprit),
    UndefinedVariable(Culprit),
    UndefinedFunction(Culprit),
    ValueGone(Culprit),
    NotStopped(usize),
    Private(Culprit),
    ExportedTwice(Culprit),
    NotDefinedToExport(Culprit),
    ArgumentCount(Culprit),
    NotAKeyword(Culprit),
    NotASymbolOrString(Culprit),
    NotANumberOrString(Culprit),
    NotANumberOrRecord(Culprit),
    NoKeywordValue(Culprit),
    NotGiven(Culprit),
    UnknownKeyword(Culprit),
    GivenTwice(Culprit),
    NoValueFor(Culprit),
    NoDirectiveFor(Culprit),
    RecursionTooDeep(usize),
    Stopped,
    StickerReached(usize),
    BlockExited(Culprit),
    NotAFunction(Culprit),
    NotATable(Culprit),
    NotASet(Culprit),
    Shapeless,
    NotAVector(Culprit),
    LengthsDiffer(usize, usize),
    NotAVectorType(Culprit),
    NotAType(Culprit),
    ByWidth(Culprit),
    CoreGroup(Culprit),
    NotAGroup(Culprit),
    CircularGroup(Culprit),
    NotOfNumbers(Culprit),
    RecordTooLarge(Culprit),
    NotA(Culprit, Culprit),
    In(Box<Fault>, &'static str, Culprit),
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
    VectorTooLong,
    NotEmpty(Culprit),
    NotASequence(Culprit),
    NothingToReplace(Culprit),
    NothingToSplitAt(Culprit),
    NotADirective(Culprit),
    NotWalkable(Culprit),
    NotOpened(Culprit),
    NotOneArgument(Culprit),
    NotTwoArguments(Culprit),
    NotAGenerator(Culprit),
    NoNext(Culprit),
    NotAKey(Culprit),
    NotAPair(Culprit),
    NoKey(Culprit),
    NoElement(Culprit),
    NoByte(String, Culprit),
    NoKeyValue(Culprit),
    UnpairedKey(Culprit),
    NotAList(Culprit),
    EmptyList(Culprit),
    NotANumber(Culprit),
    NotAnInteger(Culprit),
    NotInHistory(Culprit),
    NotAString(Culprit),
    NotAPath(Culprit),
    NotACharacter(Culprit),
    NotAForm(Culprit),
    NotACodePoint(Culprit),
    FunctionInCode,
    RecordInCode(Culprit),
    QuotedMarker(Culprit),
    DivisionByZero,
    NegativePower(Culprit),
    LogarithmOf(Culprit),
    NotInUnit(Culprit),
    BelowOne(Culprit),
    BelowZero(Culprit),
    RootOfNegative(Culprit),
    LowAboveHigh(Culprit, Culprit),
    AcoshBelowOne(Culprit),
    NoRealResult(Culprit),
    NoWidth(Culprit),
    LogarithmTo(Culprit),
    ZeroToZero,
    ZeroStep,
    NegativeCount(Culprit),
    CountBelowOne(Culprit),
    Unordered(Culprit),
    NotAKind(Culprit),
    OtherInterpreter(Culprit),
    NotAPattern(Culprit, String),
    Backtracks(Culprit),
    Signaled(ErrorKind, String, Option<Value>),
}

impl Fault {
    fn is_unfinished(&self) -> bool {
        matches!(
            self,
            Self::UnclosedList
                | Self::UnclosedTable
                | Self::UnclosedSet
                | Self::UnclosedVector
                | Self::UnclosedString
                | Self::EndsAfter(_)
        )
    }

    pub(crate) fn at(self, position: Position) -> Error {
        let (kind, unfinished, message) = (self.kind(), self.is_unfinished(), self.to_string());
        let status = if let Self::Exit(status) = self { Some(status) } else { None };
        let data = if let Self::ExitedWith(_, status) = self { Some(Data::Status(status)) } else { None };
        let frames = Vec::new();
        Error {
            message,
            unfinished,
            kind,
            position,
            frames,
            paths: Vec::new(),
            status,
            data,
            called: false,
            debugged: false,
        }
    }

    pub(crate) fn carried(&mut self) -> Option<Value> {
        if let Self::Signaled(_, _, data) = self { data.take() } else { None }
    }

    pub(crate) fn read_at(self, position: Position) -> Error {
        self.at(position).with_kind(ErrorKind::Read)
    }

    fn kind(&self) -> ErrorKind {
        match self {
            Self::UnclosedList
            | Self::UnclosedTable
            | Self::UnclosedSet
            | Self::UnclosedVector
            | Self::UnclosedString
            | Self::UnmatchedParen
            | Self::UnmatchedBrace
            | Self::UnmatchedBracket
            | Self::MissingOperand(_)
            | Self::EndsAfter(_)
            | Self::UnknownEscape(_)
            | Self::CommaOutsideBackquote
            | Self::Unreadable(_)
            | Self::NoForms => ErrorKind::Read,
            Self::CannotLoad(..)
            | Self::CircularLoad(_)
            | Self::NotAModule(_)
            | Self::NoModule(..)
            | Self::Missing(_)
            | Self::NoModulePath(_)
            | Self::NoFile(_)
            | Self::RegisteredFile(_)
            | Self::Late(_)
            | Self::ShadowTwice
            | Self::NameGiven(..)
            | Self::ReservedModule(_)
            | Self::NotEntered(_) => ErrorKind::Module,
            Self::TooDeep
            | Self::Malformed(_)
            | Self::NotAName(_)
            | Self::Constant(_)
            | Self::RestAndKeywords(_)
            | Self::RestInMethod
            | Self::NamedTwice(_)
            | Self::TypedParameter(_)
            | Self::NotALocal(_)
            | Self::Misplaced(_)
            | Self::NoBlock(_)
            | Self::DeferOutsideBody
            | Self::ReturnOutOfDefer(_)
            | Self::FunctionInCode
            | Self::RecordInCode(_)
            | Self::QuotedMarker(_) => ErrorKind::Form,
            Self::Foreign(_)
            | Self::NotTraceable(_)
            | Self::CoreName(_)
            | Self::NoMethods(_)
            | Self::MethodCount(..)
            | Self::DefinedTwice(_)
            | Self::ExportedTwice(_)
            | Self::NotDefinedToExport(_)
            | Self::RecordTooLarge(_)
            | Self::BigField(_)
            | Self::ByWidth(_)
            | Self::CoreGroup(_)
            | Self::CircularGroup(_)
            | Self::BelowOne(_) => ErrorKind::Definition,
            Self::UndefinedVariable(_)
            | Self::UndefinedFunction(_)
            | Self::ValueGone(_)
            | Self::Private(_)
            | Self::NotCores(_) => ErrorKind::Undefined,
            Self::ArgumentCount(_)
            | Self::NotAKeyword(_)
            | Self::NoKeywordValue(_)
            | Self::NotGiven(_)
            | Self::UnknownKeyword(_)
            | Self::GivenTwice(_)
            | Self::NoValueFor(_)
            | Self::NoDirectiveFor(_)
            | Self::UnpairedKey(_) => ErrorKind::Arguments,
            Self::NoKey(_)
            | Self::NoElement(_)
            | Self::NoByte(..)
            | Self::NoNext(_)
            | Self::NoName(_)
            | Self::NoParent(_)
            | Self::NotInHistory(_)
            | Self::NotStopped(_)
            | Self::EmptyList(_) => ErrorKind::Missing,
            Self::NotAFunction(_)
            | Self::NotATable(_)
            | Self::NotASet(_)
            | Self::NotAVector(_)
            | Self::NotA(..)
            | Self::NotAJsonKey(_)
            | Self::NotAJsonValue(_)
            | Self::NotACsvField(_)
            | Self::NotATomlKey(_)
            | Self::NotATomlValue(_)
            | Self::NotAYamlKey(_)
            | Self::NotAYamlValue(_)
            | Self::NotAMapping(_)
            | Self::NotACollection(_)
            | Self::HoldsNothing(_)
            | Self::NotKeyed(_)
            | Self::NotAMappingOrRecord(_)
            | Self::NotAListOrString(_)
            | Self::NotAListOrVector(_)
            | Self::NotASequence(_)
            | Self::NotOpened(_)
            | Self::NotWalkable(_)
            | Self::NotAGenerator(_)
            | Self::NotAList(_)
            | Self::NotANumber(_)
            | Self::NotAnInteger(_)
            | Self::NotAString(_)
            | Self::NotAPath(_)
            | Self::NotASymbolOrString(_)
            | Self::NotANumberOrString(_)
            | Self::NotANumberOrRecord(_) => ErrorKind::Type,
            Self::NoKeyValue(_)
            | Self::NotAKey(_)
            | Self::NotAPair(_)
            | Self::Shapeless
            | Self::LengthsDiffer(..)
            | Self::NotAVectorType(_)
            | Self::NotAType(_)
            | Self::NotAGroup(_)
            | Self::NotOfNumbers(_)
            | Self::NoRoom(..)
            | Self::Mixed(_)
            | Self::TooLong
            | Self::VectorTooLong
            | Self::NotEmpty(_)
            | Self::NothingToReplace(_)
            | Self::NothingToSplitAt(_)
            | Self::NotADirective(_)
            | Self::NotOneArgument(_)
            | Self::NotTwoArguments(_)
            | Self::NotACharacter(_)
            | Self::NotAForm(_)
            | Self::NotACodePoint(_)
            | Self::Unnameable(_)
            | Self::BelowZero(_)
            | Self::LowAboveHigh(..)
            | Self::NoWidth(_)
            | Self::ZeroStep
            | Self::NegativeCount(_)
            | Self::CountBelowOne(_)
            | Self::Unordered(_)
            | Self::NotAKind(_)
            | Self::OtherInterpreter(_)
            | Self::NotAPattern(..)
            | Self::Backtracks(_)
            | Self::NotText(_)
            | Self::NotAStandardStream(_)
            | Self::NotAWrittenStream(_)
            | Self::NotAStatus(_)
            | Self::Unremovable(_)
            | Self::AbsolutePart(_)
            | Self::Unrelated(..)
            | Self::UnclosedClass(_)
            | Self::NotAPort(_)
            | Self::Closed(_)
            | Self::NotNamed(_)
            | Self::Encrypted(_)
            | Self::NotAsciiHost(_)
            | Self::NotAUrl(_)
            | Self::NotAnEscape(_)
            | Self::NotAbsolute(_)
            | Self::NotAWebsocketUrl(_)
            | Self::NotJson(..)
            | Self::KeyTwice(_)
            | Self::IndentBelowZero(_)
            | Self::NoJsonArray(_)
            | Self::NotCsv(..)
            | Self::WrongFieldsAt(..)
            | Self::WrongFieldsIn(..)
            | Self::ColumnTwice(_)
            | Self::RowWithoutFields(_)
            | Self::NotToml(..)
            | Self::NotATomlDate(_)
            | Self::NotYaml(..)
            | Self::SecondYamlDocument(..)
            | Self::UnknownYamlTag(_)
            | Self::NotBase64(_)
            | Self::NotHex(_)
            | Self::NotAByteOrder(_)
            | Self::NotALevel(_)
            | Self::NotCompressed(_)
            | Self::NoProgram
            | Self::HoldsNul(_)
            | Self::NotAVariableName(_)
            | Self::InputGiven(_)
            | Self::OutputPiped(_)
            | Self::OutputRead(_) => ErrorKind::Value,
            Self::DivisionByZero
            | Self::NegativePower(_)
            | Self::LogarithmOf(_)
            | Self::LogarithmTo(_)
            | Self::NotInUnit(_)
            | Self::AcoshBelowOne(_)
            | Self::RootOfNegative(_)
            | Self::NoRealResult(_)
            | Self::ZeroToZero
            | Self::IntegerTooLarge(_)
            | Self::FloatOutOfRange(_) => ErrorKind::Arithmetic,
            Self::NoMatch(_) => ErrorKind::Pattern,
            Self::NoCase(_) => ErrorKind::NoCase,
            Self::NoMethod(..) | Self::NeitherCloser(..) => ErrorKind::NoMethod,
            Self::RecursionTooDeep(_) => ErrorKind::Depth,
            Self::BlockExited(_) | Self::LeftDeferred(_) => ErrorKind::Exited,
            Self::CannotRead(..)
            | Self::CannotList(..)
            | Self::CannotWrite(..)
            | Self::CannotMake(..)
            | Self::CannotRemove(..)
            | Self::CannotRename(..)
            | Self::CannotCopy(..)
            | Self::Network(..)
            | Self::Program(..)
            | Self::ExitedWith(..)
            | Self::NoInput => ErrorKind::System,
            Self::Stopped | Self::StickerReached(_) | Self::Exit(_) => ErrorKind::Stopped,
            Self::In(fault, ..) => fault.kind(),
            Self::Signaled(kind, ..) => *kind,
        }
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
    pub fn kind(&self) -> ErrorKind {
        self.kind
    }

    pub fn message(&self) -> String {
        self.message.clone()
    }

    pub fn exit_status(&self) -> Option<u8> {
        self.status
    }

    pub fn is_unfinished(&self) -> bool {
        self.unfinished
    }

    pub(crate) fn with_kind(mut self, kind: ErrorKind) -> Self {
        self.kind = kind;
        self
    }

    pub(crate) fn data(&self) -> Option<Data> {
        self.data
    }

    pub(crate) fn held(&self) -> Option<u64> {
        if let Some(Data::Held(ticket)) = self.data { Some(ticket) } else { None }
    }

    pub(crate) fn holding(mut self, ticket: u64) -> Self {
        self.data = Some(Data::Held(ticket));
        self
    }

    pub(crate) fn marked_debugged(mut self) -> Self {
        self.debugged = true;
        self
    }

    pub(crate) fn with_frames(mut self, frames: Vec<Frame>) -> Self {
        self.frames = frames;
        self
    }

    pub(crate) fn loaded_at(mut self, at: Position) -> Self {
        add_frame(&mut self.frames, TOP_LEVEL, at, None);
        self
    }

    pub(crate) fn placed(mut self, paths: &[Arc<str>]) -> Self {
        paths.clone_into(&mut self.paths);
        self
    }

    pub fn path(&self, at: Position) -> Option<&str> {
        at.path_in(&self.paths)
    }

    pub fn place(&self) -> String {
        located(self.position, &self.paths)
    }

    pub fn place_at(&self, at: Position) -> String {
        framed(at, &self.paths)
    }
}

pub(crate) fn add_frame(frames: &mut Vec<Frame>, function: &str, position: Position, tail_called: Option<Position>) {
    match frames.last_mut() {
        Some(last) if last.function == function && last.position == position && last.tail_called == tail_called => {
            last.times += 1;
        }
        _ => frames.push(Frame { function: function.to_owned(), position, tail_called, times: 1 }),
    }
}

pub(crate) fn framed(at: Position, paths: &[Arc<str>]) -> String {
    match core_module(at.source) {
        Some(module) => format!("{module}:{at}"),
        None => located(at, paths),
    }
}

const fn core_module(source: u32) -> Option<&'static str> {
    match source {
        CORE_SOURCE => Some(modules::CORE),
        OS => Some(modules::OS),
        RANDOM => Some(modules::RANDOM),
        REGEX => Some(modules::REGEX),
        _ => None,
    }
}

pub(crate) const fn home(source: u32) -> usize {
    (source & !PROMPT) as usize
}

pub(crate) const fn is_core(source: u32) -> bool {
    matches!(
        source,
        CORE_SOURCE
            | OS
            | RANDOM
            | FILE
            | REGEX
            | NET
            | HTTP
            | WEBSOCKET
            | PROCESS
            | PROPERTY
            | JSON
            | CSV
            | TIME
            | TOML
            | YAML
            | BASE64
            | HEX
            | BYTES
            | HASH
            | GZIP
            | ZLIB
            | DEFLATE
            | ZSTD
            | DECIMAL
            | STATS
            | TLS
            | COMPILER
    )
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

impl Display for Fault {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnclosedList => f.write_str("unclosed list"),
            Self::UnclosedTable => f.write_str("unclosed table"),
            Self::UnclosedSet => f.write_str("unclosed set"),
            Self::UnclosedVector => f.write_str("unclosed vector"),
            Self::UnclosedString => f.write_str("unclosed string"),
            Self::UnmatchedParen => f.write_str("unmatched )"),
            Self::UnmatchedBrace => f.write_str("unmatched }"),
            Self::UnmatchedBracket => f.write_str("unmatched ]"),
            Self::MissingOperand(prefix) | Self::EndsAfter(prefix) => write!(f, "nothing after {prefix}"),
            Self::UnknownEscape(escaped) => write!(f, "unknown escape: \\{escaped}"),
            Self::CommaOutsideBackquote => f.write_str("comma outside a backquote"),
            Self::Unreadable(token) => write!(f, "unreadable token: {token}"),
            Self::TooDeep => write!(f, "lists nested more than {} deep", grouped(DEPTH_LIMIT)),
            Self::IntegerTooLarge(name) => write!(f, "integer too large: {name}"),
            Self::FloatOutOfRange(token) => write!(f, "float out of range: {token}"),
            Self::NoForms => f.write_str("no forms"),
            Self::CannotLoad(path, error) => write!(f, "cannot load {path}: {error}"),
            Self::CannotRead(path, error) => write!(f, "cannot read {path}: {error}"),
            Self::CannotList(path, error) => write!(f, "cannot list {path}: {error}"),
            Self::CannotWrite(path, error) => write!(f, "cannot write {path}: {error}"),
            Self::CannotMake(path, error) => write!(f, "cannot make {path}: {error}"),
            Self::CannotRemove(path, error) => write!(f, "cannot remove {path}: {error}"),
            Self::CannotRename(path, new, error) => write!(f, "cannot rename {path} to {new}: {error}"),
            Self::CannotCopy(path, new, error) => write!(f, "cannot copy {path} to {new}: {error}"),
            Self::Unremovable(path) => write!(f, "cannot remove a root, . or ..: {path}"),
            Self::AbsolutePart(part) => write!(f, "absolute after the first part: {part}"),
            Self::NoName(path) => write!(f, "no name: {path}"),
            Self::NoParent(path) => write!(f, "no parent: {path}"),
            Self::Network(what, error) | Self::Program(what, error) => write!(f, "{what}: {error}"),
            Self::NotAPort(port) => write!(f, "not a port: {port}"),
            Self::Closed(handle) => write!(f, "closed: {handle}"),
            Self::NotNamed(socket) => write!(f, "not connected by net:connect: {socket}"),
            Self::Encrypted(socket) => write!(f, "already encrypted: {socket}"),
            Self::NotAsciiHost(host) => write!(f, "not an ASCII host: {host}"),
            Self::NotAUrl(url) => write!(f, "not a URL: {url}"),
            Self::NotAnEscape(escape) => write!(f, "not a percent escape: {escape}"),
            Self::NotAbsolute(url) => write!(f, "not an absolute URL: {url}"),
            Self::NotAWebsocketUrl(url) => write!(f, "not a ws or wss URL: {url}"),
            Self::NotJson(line, column) => write!(f, "not valid JSON at line {line}, column {column}"),
            Self::NotAJsonKey(key) => write!(f, "not a JSON key: {key}"),
            Self::NotAJsonValue(value) => write!(f, "not a JSON value: {value}"),
            Self::KeyTwice(key) => write!(f, "a key given twice: {key}"),
            Self::IndentBelowZero(indent) => write!(f, "indent below 0: {indent}"),
            Self::NoJsonArray(path) => write!(f, "no JSON array at {path}"),
            Self::NotCsv(line, column) => write!(f, "not valid CSV at line {line}, column {column}"),
            Self::WrongFieldsAt(line, found, wanted) => {
                write!(f, "wrong number of fields at line {line}: {found}, not {wanted}")
            }
            Self::WrongFieldsIn(row, found, wanted) => {
                write!(f, "wrong number of fields in row {row}: {found}, not {wanted}")
            }
            Self::ColumnTwice(name) => write!(f, "a column named twice: {name}"),
            Self::NotACsvField(field) => write!(f, "not a CSV field: {field}"),
            Self::RowWithoutFields(row) => write!(f, "a row with no fields: {row}"),
            Self::NotToml(line, column) => write!(f, "not valid TOML at line {line}, column {column}"),
            Self::NotATomlKey(key) => write!(f, "not a TOML key: {key}"),
            Self::NotATomlValue(value) => write!(f, "not a TOML value: {value}"),
            Self::NotATomlDate(date) => write!(f, "not a TOML date: {date}"),
            Self::NotYaml(line, column) => write!(f, "not valid YAML at line {line}, column {column}"),
            Self::SecondYamlDocument(line, column) => {
                write!(f, "a second YAML document at line {line}, column {column}")
            }
            Self::UnknownYamlTag(tag) => write!(f, "unknown YAML tag: {tag}"),
            Self::NotAYamlKey(key) => write!(f, "not a YAML key: {key}"),
            Self::NotAYamlValue(value) => write!(f, "not a YAML value: {value}"),
            Self::NotBase64(at) => write!(f, "not valid base64 at character {at}"),
            Self::NotHex(at) => write!(f, "not valid hexadecimal at character {at}"),
            Self::NotAByteOrder(order) => write!(f, "not a byte order: {order}"),
            Self::NotALevel(level) => write!(f, "not a compression level: {level}"),
            Self::NotCompressed(format) => write!(f, "not valid {format} data"),
            Self::NoProgram => f.write_str("no program"),
            Self::HoldsNul(word) => write!(f, "holds a NUL: {word}"),
            Self::NotAVariableName(name) => write!(f, "not a variable name: {name}"),
            Self::InputGiven(process) => write!(f, "input given at start: {process}"),
            Self::OutputPiped(process) => write!(f, "its output goes to another process: {process}"),
            Self::OutputRead(process) => write!(f, "its output has been read: {process}"),
            Self::ExitedWith(program, status) => write!(f, "{program} exited with status {status}"),
            Self::Unrelated(path, base) => write!(f, "cannot relate {path} to {base}"),
            Self::UnclosedClass(pattern) => write!(f, "unclosed [ in pattern: {pattern}"),
            Self::CircularLoad(path) => write!(f, "circular load: {path}"),
            Self::NotAModule(name) => {
                write!(f, "module names begin with a letter and hold only a-z, 0-9 and -: {name}")
            }
            Self::NoModule(module, name) => write!(f, "no module {module}: {name}"),
            Self::Missing(module) => write!(f, "no module {module}"),
            Self::NoModulePath(module) => write!(f, "no module path: {module}"),
            Self::NoFile(path) => write!(f, "relative path with no file: {path}"),
            Self::RegisteredFile(module) => write!(f, "registered and a file: {module}"),
            Self::Late(form) => write!(f, "{form} after another form"),
            Self::ShadowTwice => f.write_str("shadow twice in one unit"),
            Self::NotCores(name) => write!(f, "not core's: {name}"),
            Self::NameGiven(name, module) => write!(f, "{name} already names module {module}"),
            Self::Malformed(form) => write!(f, "malformed {form}"),
            Self::NotAName(value) | Self::Unnameable(value) => write!(f, "not a name: {value}"),
            Self::Foreign(name) => write!(f, "another module's name: {name}"),
            Self::CoreName(name) => write!(f, "core's name: {name}"),
            Self::ReservedModule(name) => write!(f, "reserved name: {name}"),
            Self::NotEntered(name) => write!(f, "not loaded: {name}"),
            Self::NotTraceable(name) => write!(f, "not traceable: {name}"),
            Self::Constant(name) => write!(f, "constant: {name}"),
            Self::RestAndKeywords(form) => write!(f, "a rest and keywords in one {form}"),
            Self::RestInMethod => f.write_str("a rest parameter in a method"),
            Self::NoMethods(name) => write!(f, "no methods: {name}"),
            Self::NoMethod(name, types) => write!(f, "no method: {name} of {types}"),
            Self::NeitherCloser(name, clash) => {
                let [types, group, other] = &**clash;
                write!(f, "{name} of {types}: neither {group} nor {other} is closer")
            }
            Self::MethodCount(name, count) => {
                write!(f, "methods of {name} take {count} argument{}", if *count == 1 { "" } else { "s" })
            }
            Self::NamedTwice(name) => write!(f, "named twice: {name}"),
            Self::TypedParameter(name) => write!(f, "typed in its parameter list: {name}"),
            Self::NotALocal(name) => write!(f, "not a local: {name}"),
            Self::DefinedTwice(name) => write!(f, "defined twice: {name}"),
            Self::Misplaced(form) => write!(f, "misplaced {form}"),
            Self::NoCase(value) => write!(f, "no case for: {value}"),
            Self::NoMatch(value) => write!(f, "does not match its pattern: {value}"),
            Self::NoBlock(name) => write!(f, "no enclosing block: {name}"),
            Self::DeferOutsideBody => f.write_str("defer outside a body"),
            Self::ReturnOutOfDefer(name) | Self::LeftDeferred(name) => {
                write!(f, "return out of deferred forms: {name}")
            }
            Self::UndefinedVariable(name) => write!(f, "undefined variable: {name}"),
            Self::UndefinedFunction(name) => write!(f, "undefined function: {name}"),
            Self::ValueGone(name) => write!(f, "value gone: {name}"),
            Self::NotStopped(level) => write!(f, "no level stopped: {level}"),
            Self::Private(name) => write!(f, "private: {name}"),
            Self::ExportedTwice(name) => write!(f, "exported twice: {name}"),
            Self::NotDefinedToExport(name) => write!(f, "exported but not defined: {name}"),
            Self::ArgumentCount(name) => write!(f, "wrong number of arguments: {name}"),
            Self::NotAKeyword(value) => write!(f, "not a keyword: {value}"),
            Self::NotANumberOrRecord(value) => write!(f, "not of type :number or a record: {value}"),
            Self::NotANumberOrString(value) => write!(f, "not of type :number or :string: {value}"),
            Self::NotASymbolOrString(value) => write!(f, "not of type :symbol, :keyword or :string: {value}"),
            Self::NoKeywordValue(keyword) => write!(f, "no value for keyword: {keyword}"),
            Self::NotGiven(keyword) => write!(f, "not given: {keyword}"),
            Self::UnknownKeyword(keyword) => write!(f, "unknown keyword: {keyword}"),
            Self::GivenTwice(keyword) => write!(f, "given twice: {keyword}"),
            Self::NoValueFor(directive) => write!(f, "no value for: {directive}"),
            Self::NoDirectiveFor(value) => write!(f, "no directive for: {value}"),
            Self::RecursionTooDeep(limit) => write!(f, "recursion deeper than {}", grouped(*limit)),
            Self::Stopped => f.write_str("stopped"),
            Self::StickerReached(sticker) => write!(f, "sticker reached: {sticker}"),
            Self::Exit(status) => write!(f, "exited with status {status}"),
            Self::NoInput => f.write_str("no standard input"),
            Self::NotText(bytes) => write!(f, "not valid UTF-8: {bytes}"),
            Self::NotAStandardStream(value) => write!(f, "not :input, :output or :error: {value}"),
            Self::NotAWrittenStream(value) => write!(f, "not :output or :error: {value}"),
            Self::NotAStatus(value) => write!(f, "not from 0 to 255: {value}"),
            Self::BlockExited(name) => write!(f, "block already exited: {name}"),
            Self::NotAFunction(value) => write!(f, "not of type :fn, :stream or :symbol: {value}"),
            Self::Shapeless => f.write_str("neither keys and values in turn nor pairs: ()"),
            Self::NotATable(value) => write!(f, "not of type :table: {value}"),
            Self::NotASet(value) => write!(f, "not of type :set: {value}"),
            Self::LengthsDiffer(first, other) => {
                write!(f, "lengths differ: {} and {}", grouped(*first), grouped(*other))
            }
            Self::NotAVector(value) => write!(f, "not of type :vector: {value}"),
            Self::RecordTooLarge(name) => write!(f, "record too large: {name}"),
            Self::NotOfNumbers(name) => write!(f, "not a type of numbers: {name}"),
            Self::NotA(name, value) => write!(f, "not of type {name}: {value}"),
            Self::In(kind, place, name) => write!(f, "{kind}, in {place} {name}"),
            Self::BigField(written) => write!(f, "not a field's type: {written}, write :int"),
            Self::NotAGroup(name) => write!(f, "not a type group: {name}"),
            Self::CircularGroup(name) => write!(f, "circular type group: {name}"),
            Self::NotAType(value) => write!(f, "not a type: {value}"),
            Self::CoreGroup(group) => write!(f, "core's group, which no file joins: {group}"),
            Self::ByWidth(width) => write!(f, "no method or group goes by an integer's size: {width}, write :int"),
            Self::NotAVectorType(value) => write!(f, "not a vector's type: {value}"),
            Self::NoRoom(element, value) => write!(f, "out of range for {element}: {value}"),
            Self::Mixed(value) => write!(f, "not all of one kind: {value}"),
            Self::NotAMapping(value) => write!(f, "not of type :list or :table: {value}"),
            Self::NotACollection(value) => write!(f, "not of type :collection: {value}"),
            Self::NotAListOrVector(value) => write!(f, "not of type :sequence: {value}"),
            Self::NotAListOrString(value) => write!(f, "not of type :sequence or :string: {value}"),
            Self::TooLong => f.write_str("string too long"),
            Self::VectorTooLong => f.write_str("vector too long"),
            Self::NotEmpty(value) => write!(f, "not empty: {value}"),
            Self::HoldsNothing(value) => write!(f, "not of type :sequence, :table or :set: {value}"),
            Self::NotKeyed(value) => write!(f, "not of type :sequence, :table or a record: {value}"),
            Self::NotAMappingOrRecord(value) => write!(f, "not of type :list, :table or a record: {value}"),
            Self::NothingToSplitAt(value) => write!(f, "nothing to split at: {value}"),
            Self::NotADirective(directive) => write!(f, "not a directive: {directive}"),
            Self::NothingToReplace(value) => write!(f, "nothing to replace: {value}"),
            Self::NotASequence(value) => write!(f, "not of type :sequence, :string, :int or :stream: {value}"),
            Self::NotOpened(value) => write!(f, "not of type :collection or :stream: {value}"),
            Self::NotOneArgument(value) => write!(f, "not a function of one argument: {value}"),
            Self::NotTwoArguments(value) => write!(f, "not a function of two arguments: {value}"),
            Self::NotAGenerator(value) => write!(f, "not of type :stream: {value}"),
            Self::NoNext(value) => write!(f, "no next item: {value}"),
            Self::NotWalkable(value) => write!(f, "not of type :series: {value}"),
            Self::NotAKey(value) => write!(f, "not a key: {value}"),
            Self::NotAPair(value) => write!(f, "not a pair: {value}"),
            Self::NoKey(key) => write!(f, "no such key: {key}"),
            Self::NoElement(index) => write!(f, "no such element: {index}"),
            Self::NoByte(path, at) => write!(f, "no such byte in {path}: {at}"),
            Self::NoKeyValue(key) | Self::UnpairedKey(key) => write!(f, "no value for key: {key}"),
            Self::NotAList(value) => write!(f, "not of type :list: {value}"),
            Self::EmptyList(name) => write!(f, "{name} of ()"),
            Self::NotANumber(value) => write!(f, "not of type :number: {value}"),
            Self::NotAnInteger(value) => write!(f, "not of type :int: {value}"),
            Self::NotInHistory(value) => write!(f, "not in the history: {value}"),
            Self::NotACharacter(value) => write!(f, "not a string of one character: {value}"),
            Self::NotAForm(value) => write!(f, "not a normal form: {value}"),
            Self::NotACodePoint(value) => write!(f, "not a code point: {value}"),
            Self::NotAString(value) => write!(f, "not of type :string: {value}"),
            Self::NotAPath(value) => write!(f, "not of type :string or (vector :{}): {value}", system::ELEMENT.name()),
            Self::FunctionInCode => f.write_str("function object in code"),
            Self::RecordInCode(record) => write!(f, "record in code: {record}"),
            Self::QuotedMarker(marker) => write!(f, "misplaced {marker}"),
            Self::ZeroStep => f.write_str("step of 0"),
            Self::Unordered(value) => write!(f, "can't be ordered: {value}"),
            Self::CountBelowOne(count) => write!(f, "count below 1: {count}"),
            Self::NegativeCount(count) => write!(f, "count below 0: {count}"),
            Self::NotInUnit(number) => write!(f, "not between -1 and 1: {number}"),
            Self::NoWidth(width) => write!(f, "not from 1 to 64: {width}"),
            Self::BelowZero(number) | Self::RootOfNegative(number) => write!(f, "below 0: {number}"),
            Self::LowAboveHigh(low, high) => write!(f, "low above high: {low}, {high}"),
            Self::BelowOne(number) | Self::AcoshBelowOne(number) => write!(f, "below 1: {number}"),
            Self::LogarithmOf(number) => write!(f, "logarithm of {number}"),
            Self::LogarithmTo(base) => write!(f, "logarithm to base {base}"),
            Self::NoRealResult(name) => write!(f, "no real result: {name}"),
            Self::NegativePower(power) => write!(f, "integer to a negative power: {power}"),
            Self::ZeroToZero => f.write_str("zero to the power 0.0"),
            Self::DivisionByZero => f.write_str("division by zero"),
            Self::NotAKind(value) => write!(f, "not a kind a script raises: {value}"),
            Self::OtherInterpreter(value) => write!(f, "made by another interpreter: {value}"),
            Self::NotAPattern(pattern, reason) => write!(f, "not a pattern: {pattern}, {reason}"),
            Self::Backtracks(pattern) => write!(f, "pattern backtracks past 10000000 steps: {pattern}"),
            Self::Signaled(_, message, _) => f.write_str(message),
        }
    }
}

impl Display for Error {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let shown = |at: Position| escaped_name(&framed(at, &self.paths));
        write!(f, "{}: {}", escaped_name(&located(self.position, &self.paths)), controls_escaped(&self.message))?;
        if let [only] = &*self.frames
            && only.function == TOP_LEVEL
            && only.position == self.position
            && only.tail_called.is_none()
            && only.times == 1
        {
            return Ok(());
        }
        for frame in self.frames.iter().take(SHOWN_FRAMES) {
            write!(f, "\n  in {} at {}", controls_escaped(&frame.function), shown(frame.position))?;
            if let Some(tail) = frame.tail_called {
                write!(f, ", reached by tail calls, the last at {}", shown(tail))?;
            }
            if frame.times > 1 {
                write!(f, ", {} times", grouped(frame.times))?;
            }
        }
        match self.frames.len().checked_sub(SHOWN_FRAMES) {
            Some(more @ 1..) => write!(f, "\n  ... and {} more", grouped(more)),
            _ => Ok(()),
        }
    }
}

impl std::error::Error for Error {}
