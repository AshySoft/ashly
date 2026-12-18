use std::borrow::Cow;
use std::cmp::Ordering;
use std::f64::consts::PI;
use std::iter;
use std::slice;

use crate::analyzer::RESERVED;
use crate::bits::{self, Direction, Logic};
use crate::calls;
use crate::code::Code;
use crate::error::{self, ErrorKind, Fault, home};
use crate::formats::Format;
use crate::hash::HashSet;
use crate::http::Http;
use crate::lanes::{self, rows};
use crate::layout::{Counted, Lent};
use crate::made;
use crate::mappings::{Index, each, gather, get, get_each, is_alist, is_plist, only, pairs, table, with, without};
use crate::modules;
use crate::net::Net;
use crate::numbers::{
    Precision, absolute, float, floor_divide, folded, fused, gcd, int, integer, integer_root, is_even, is_integer,
    is_negative, lcm, lerp, number, order, power, sign, single, step, whole, widest,
};
use crate::outside::Read;
use crate::path::{get_along, has_along, has_key};
use crate::pathnames::Pathname;
use crate::printer::culprit;
use crate::process::Program;
use crate::reader::{self, is_keyword, is_symbol};
use crate::readers::Reading;
use crate::real::{Domain, arctangent, hypot, near, real};
use crate::regex::Scan;
use crate::sets;
use crate::sleep::clock;
use crate::sort::{clamp, extreme, ordered, sort};
use crate::stamps::{Places, Stamped};
use crate::standard::StandardStream;
use crate::stepping::{self, Countdown, Stopped};
use crate::strings::{
    cased, character, code, decimals, decode, encode, every, fold_case, format, graphemes, join, normalize, pad,
    recase, segments, sentences, sole, split, string, titlecase, trim, whole_text, words,
};
use crate::tls::Tls;
use crate::url::Url;
use crate::value::{Cons, Float, Float32, Function, Inside, Runs, Symbol, Symbols, Value};
use crate::vector::{ANY, ELEMENTS, Element, Item, Vector, element_at, filled, made, of, vector};
use crate::walk::{
    Walk, chain, drop, flatten, half, lone, mismatch, opened, partition, replace, search, sequence, slice, start, take,
    zip,
};

pub(crate) const OPERAND: &str = "an identity stands in for a missing operand";

#[derive(Clone, Copy)]
#[repr(u8)]
pub(crate) enum Builtin {
    Call,
    Expand,
    Error,
    Malformed,
    Cons,
    First,
    Rest,
    List,
    Append,
    AppendAll(u32),
    Vector,
    Fill,
    Into,
    Keyable,
    Special,
    Walker,
    VectorType,
    Rows,
    Literal,
    Nth,
    Reverse,
    Distinct,
    Identity,
    Range,
    Zip,
    Gather,
    Generator,
    Next,
    Positive,
    Partition,
    Chain,
    Opened,
    Flatten,
    Natural,
    Slice,
    Whole,
    Take,
    Drop,
    Half,
    Mismatch,
    Search,
    Replace,
    Sequence,
    Sort,
    Table,
    SetOf,
    Union,
    Intersection,
    Difference,
    Subset,
    Put,
    PutNth,
    With,
    Without,
    Only,
    Get,
    GetEach,
    HasKey,
    Has,
    Pairs,
    Keys,
    Values,
    Length,
    Not,
    Type,
    IsType,
    GroupTypes,
    TypeGroups,
    IsGroup,
    Gensym,
    Keyword,
    Symbol,
    Number,
    String,
    Join,
    Template,
    Decimals,
    Pad,
    Split,
    Trim,
    Print(StandardStream),
    Written,
    Culprit,
    Sleep,
    Urandom,
    Outside(Read),
    Pathname(Pathname),
    Net(Net),
    Tls(Tls),
    Url(Url),
    Http(Http),
    Reading(Reading),
    Format(Format),
    Regex(Scan),
    Character,
    Code,
    InModule,
    Time,
    Clock,
    TimeZones,
    ZoneSettings,
    Unsigned,
    Abs,
    Signum,
    Ceiling,
    Floor,
    Round,
    Int,
    Float,
    Float32,
    Power,
    Extreme(Comparison),
    Clamp,
    Lerp,
    Div,
    Isqrt,
    Hypot,
    Fma,
    Log,
    Real(fn(f64) -> f64, Domain),
    Arctangent,
    Near,
    BitNot,
    Combine(i8, fn(i64, i64) -> i64),
    Logic(Logic),
    WrapSubtract,
    Shift(Direction),
    Rotate(Direction),
    Wide,
    BitCount,
    BitLength,
    BitSet,
    BitField,
    BitString,
    Wrap(Element),
    Gcd,
    Lcm,
    Even,
    Odd,
    Arithmetic(Operator),
    Compare(Comparison),
    Sign(Comparison),
    Empty,
    Is(fn(&Value) -> bool),
    Shaped(fn(&Value) -> Result<bool, Fault>),
    Recase(fn(&str) -> String),
    Segments(fn(&str) -> Vec<&str>),
    Normalize,
    Encode,
    Decode,
    Text(fn(&str) -> bool),
    Hosted(u32),
    Process(Program),
}

#[derive(Clone, Copy)]
pub(crate) enum Lanes {
    Floats,
    Integers,
    OfKind,
    Wrapped(Element),
    Bits,
}

#[derive(Clone, Copy)]
#[repr(u8)]
pub(crate) enum Operator {
    Add,
    Subtract,
    Multiply,
    Divide,
    Modulo,
    Remainder,
}

#[derive(Clone, Copy)]
#[repr(u8)]
pub(crate) enum Comparison {
    Equal,
    Less,
    Greater,
    AtMost,
    AtLeast,
}

impl Builtin {
    pub(crate) fn inner(name: &str) -> Self {
        match name {
            "zip" => Self::Zip,
            "vector" => Self::Vector,
            "fill" => Self::Fill,
            "into" => Self::Into,
            "distinct" => Self::Distinct,
            "key?" => Self::Keyable,
            "special?" => Self::Special,
            "walker" => Self::Walker,
            "rows" => Self::Rows,
            "literal" => Self::Literal,
            "join" => Self::Join,
            "trim" => Self::Trim,
            "print" => Self::Print(StandardStream::Output),
            "print-error" => Self::Print(StandardStream::Error),
            "written" => Self::Written,
            "culprit" => Self::Culprit,
            "malformed" => Self::Malformed,
            "sleep" => Self::Sleep,
            "urandom" => Self::Urandom,
            "arguments" => Self::Outside(Read::Arguments),
            "place" => Self::Outside(Read::Place),
            "input-line" => Self::Outside(Read::Line),
            "input-bytes" => Self::Outside(Read::Bytes),
            "terminal" => Self::Outside(Read::Terminal),
            "terminal-width" => Self::Outside(Read::Width),
            "exit" => Self::Outside(Read::Exit),
            "file-granted" => Self::Outside(Read::Granted),
            "zone-file" => Self::Outside(Read::ZoneFile),
            "zone-link" => Self::Outside(Read::ZoneLink),
            "net-started" => Self::Net(Net::Started),
            "net-read" => Self::Net(Net::Read),
            "net-write" => Self::Net(Net::Write),
            "net-line" => Self::Net(Net::Line),
            "net-connect" => Self::Net(Net::Connect),
            "net-connect-within" => Self::Net(Net::ConnectWithin),
            "net-close" => Self::Net(Net::Close),
            "net-secure" => Self::Net(Net::Secure),
            "net-secured" => Self::Net(Net::Secured),
            "net-record" => Self::Net(Net::Record),
            "net-session" => Self::Net(Net::Session),
            "net-opened" => Self::Net(Net::Opened),
            "net-sealed" => Self::Net(Net::Sealed),
            "net-parting" => Self::Net(Net::Parting),
            "net-failed" => Self::Net(Net::Failed),
            "tls-digest" => Self::Tls(Tls::Digest),
            "tls-extract" => Self::Tls(Tls::Extract),
            "tls-expand" => Self::Tls(Tls::Expand),
            "tls-seal" => Self::Tls(Tls::Seal),
            "tls-open" => Self::Tls(Tls::Open),
            "tls-share" => Self::Tls(Tls::Share),
            "tls-agree" => Self::Tls(Tls::Agree),
            "tls-encapsulation" => Self::Tls(Tls::Encapsulation),
            "tls-decapsulate" => Self::Tls(Tls::Decapsulate),
            "tls-verify" => Self::Tls(Tls::Verify),
            "tls-trusted" => Self::Tls(Tls::Trusted),
            "net-frame" => Self::Net(Net::Frame),
            "net-next" => Self::Net(Net::Next),
            "net-head" => Self::Net(Net::Head),
            "websocket-url" => Self::Net(Net::WebsocketUrl),
            "websocket-open" => Self::Net(Net::WebsocketOpen),
            "websocket-accepted" => Self::Net(Net::WebsocketAccepted),
            "websocket-frame" => Self::Net(Net::WebsocketFrame),
            "websocket-write" => Self::Net(Net::WebsocketWrite),
            "websocket-next" => Self::Net(Net::WebsocketNext),
            "bytes-text" => Self::Http(Http::Text),
            "byte-length" => Self::Http(Http::Length),
            "http-target" => Self::Http(Http::Target),
            "http-date" => Self::Http(Http::Date),
            "http-chunk" => Self::Http(Http::Chunk),
            "net-within" => Self::Net(Net::Within),
            "process-run" => Self::Process(Program::Run),
            "process-start" => Self::Process(Program::Start),
            "process-line" => Self::Process(Program::Line),
            "process-environment" => Self::Process(Program::Environment),
            "file-reader" => Self::Reading(Reading::FileReader),
            "file-line" => Self::Reading(Reading::FileLine),
            "file-chunk" => Self::Reading(Reading::FileChunk),
            "json-parse" => Self::Reading(Reading::JsonParse),
            "json-string" => Self::Reading(Reading::JsonString),
            "line-reader" => Self::Reading(Reading::LineReader),
            "json-reader" => Self::Reading(Reading::JsonReader),
            "csv-parse" => Self::Reading(Reading::CsvParse),
            "csv-string" => Self::Reading(Reading::CsvString),
            "csv-reader" => Self::Reading(Reading::CsvReader),
            "yaml-reader" => Self::Reading(Reading::YamlReader),
            "hash-start" => Self::Reading(Reading::HashStart),
            "hash-feed" => Self::Reading(Reading::HashFeed),
            "hash-end" => Self::Reading(Reading::HashEnd),
            "decoder" => Self::Reading(Reading::Decoder),
            "encoder" => Self::Reading(Reading::Encoder),
            "encoder-feed" => Self::Reading(Reading::EncoderFeed),
            "encoder-end" => Self::Reading(Reading::EncoderEnd),
            "reader-next" => Self::Reading(Reading::Next),
            "reader-feed" => Self::Reading(Reading::Feed),
            "regex-find" => Self::Regex(Scan::Find),
            "regex-find-all" => Self::Regex(Scan::FindAll),
            "regex-split" => Self::Regex(Scan::Split),
            "regex-escape" => Self::Regex(Scan::Escape),
            "in-module" => Self::InModule,
            "time" => Self::Time,
            "clock" => Self::Clock,
            "time-zones" => Self::TimeZones,
            "zone-settings" => Self::ZoneSettings,
            "unsigned" => Self::Unsigned,
            "near" => Self::Near,
            "gather" => Self::Gather,
            "stream" => Self::Generator,
            "next" => Self::Next,
            "positive" => Self::Positive,
            "partition" => Self::Partition,
            "chain" => Self::Chain,
            "opened" => Self::Opened,
            "flatten" => Self::Flatten,
            "natural" => Self::Natural,
            "slice" => Self::Slice,
            "whole" => Self::Whole,
            "take" => Self::Take,
            "drop" => Self::Drop,
            "half" => Self::Half,
            "mismatch" => Self::Mismatch,
            "search" => Self::Search,
            "replace" => Self::Replace,
            "sequence" => Self::Sequence,
            "sort" => Self::Sort,
            "bits-length" => Self::BitLength,
            "bits-xor" => Self::Logic(Logic::Xor),
            "bits-and" => Self::Logic(Logic::And),
            _ => Self::Format(Format::named(name).expect("core names no other")),
        }
    }

    pub(crate) fn is_numeric(self) -> bool {
        matches!(
            self,
            Self::Abs
                | Self::Signum
                | Self::Ceiling
                | Self::Floor
                | Self::Round
                | Self::Int
                | Self::Float
                | Self::Float32
                | Self::Power
                | Self::Extreme(_)
                | Self::Clamp
                | Self::Lerp
                | Self::Div
                | Self::Isqrt
                | Self::Hypot
                | Self::Fma
                | Self::Log
                | Self::Wrap(_)
                | Self::BitNot
                | Self::Combine(..)
                | Self::Logic(_)
                | Self::WrapSubtract
                | Self::Shift(_)
                | Self::Rotate(_)
                | Self::BitCount
                | Self::BitLength
                | Self::BitSet
                | Self::BitField
                | Self::Real(..)
                | Self::Arctangent
                | Self::Gcd
                | Self::Lcm
                | Self::Even
                | Self::Odd
                | Self::Arithmetic(_)
                | Self::Compare(_)
                | Self::Sign(_)
        )
    }

    pub(crate) fn calls(self) -> bool {
        matches!(self, Self::Call | Self::Expand)
    }

    pub(crate) fn lanes(self) -> Option<Lanes> {
        Some(match self {
            Self::Float => Lanes::Wrapped(Element::Float),
            Self::Float32 => Lanes::Wrapped(Element::Float32),
            Self::Log | Self::Real(..) | Self::Arctangent | Self::Hypot => Lanes::Floats,
            Self::Abs
            | Self::Signum
            | Self::Ceiling
            | Self::Floor
            | Self::Round
            | Self::Power
            | Self::Extreme(_)
            | Self::Clamp
            | Self::Lerp
            | Self::Div
            | Self::Isqrt
            | Self::Fma
            | Self::Gcd
            | Self::Lcm => Lanes::OfKind,
            Self::Int => Lanes::Integers,
            Self::Wrap(element) => Lanes::Wrapped(element),
            Self::BitNot
            | Self::Logic(_)
            | Self::Combine(..)
            | Self::WrapSubtract
            | Self::Shift(_)
            | Self::Rotate(_)
            | Self::BitCount
            | Self::BitLength
            | Self::BitField => Lanes::Bits,
            _ => return None,
        })
    }

    pub(crate) fn options(self) -> bool {
        matches!(
            self,
            Self::Error
                | Self::Range
                | Self::Gensym
                | Self::Pad
                | Self::Split
                | Self::Normalize
                | Self::Log
                | Self::Arctangent
                | Self::Shift(_)
                | Self::Rotate(_)
                | Self::Wide
                | Self::BitField
                | Self::BitString
        )
    }

    pub(crate) fn takes(self, count: usize) -> bool {
        self.arity().is_none_or(|(least, most)| least <= count && most.is_none_or(|most| most >= count))
    }

    pub(crate) fn arity(self) -> Option<(usize, Option<usize>)> {
        Some(match self {
            Self::Arithmetic(Operator::Modulo | Operator::Remainder)
            | Self::Cons
            | Self::Nth
            | Self::Has
            | Self::Subset
            | Self::IsType
            | Self::Decimals
            | Self::Power
            | Self::Div
            | Self::BitSet
            | Self::Range
            | Self::Shift(_)
            | Self::Rotate(_)
            | Self::Wide
            | Self::Outside(
                Read::Byte | Read::Append | Read::Resize | Read::Replace | Read::Rename | Read::Copy | Read::Granted,
            )
            | Self::Pathname(Pathname::Relative | Pathname::Matches)
            | Self::Regex(Scan::Find | Scan::FindAll | Scan::Split) => (2, Some(2)),
            Self::List
            | Self::Table
            | Self::SetOf
            | Self::String
            | Self::Gcd
            | Self::Lcm
            | Self::Arithmetic(Operator::Add | Operator::Multiply)
            | Self::Logic(_)
            | Self::Combine(..) => (0, None),
            Self::Gensym
            | Self::Outside(
                Read::Arguments | Read::Bytes | Read::TemporaryFile | Read::TemporaryDirectory | Read::ZoneLink,
            ) => (0, Some(0)),
            Self::Call
            | Self::Append
            | Self::With
            | Self::Without
            | Self::Only
            | Self::Union
            | Self::Intersection
            | Self::Difference
            | Self::GetEach
            | Self::Extreme(_)
            | Self::Arithmetic(_)
            | Self::Compare(_)
            | Self::WrapSubtract
            | Self::Hypot
            | Self::Template
            | Self::Pathname(Pathname::Join) => (1, None),
            Self::Get | Self::HasKey => (2, None),
            Self::Put => (3, None),
            Self::Expand
            | Self::Error
            | Self::Split
            | Self::Pad
            | Self::Log
            | Self::Arctangent
            | Self::BitField
            | Self::BitString
            | Self::First
            | Self::Rest
            | Self::VectorType
            | Self::Reverse
            | Self::Distinct
            | Self::Identity
            | Self::Pairs
            | Self::Keys
            | Self::Values
            | Self::Length
            | Self::Not
            | Self::Type
            | Self::GroupTypes
            | Self::TypeGroups
            | Self::IsGroup
            | Self::Keyword
            | Self::Symbol
            | Self::Number
            | Self::Recase(_)
            | Self::Segments(_)
            | Self::Normalize
            | Self::Encode
            | Self::Decode
            | Self::Text(_)
            | Self::Abs
            | Self::Signum
            | Self::Ceiling
            | Self::Floor
            | Self::Round
            | Self::Int
            | Self::Float
            | Self::Float32
            | Self::Real(..)
            | Self::Isqrt
            | Self::Wrap(_)
            | Self::Even
            | Self::Odd
            | Self::Sign(_)
            | Self::Is(_)
            | Self::Shaped(_)
            | Self::Empty
            | Self::BitNot
            | Self::BitCount
            | Self::BitLength
            | Self::Character
            | Self::Code
            | Self::Outside(
                Read::Size
                | Read::List
                | Read::Directory
                | Read::Place
                | Read::Line
                | Read::Terminal
                | Read::Width
                | Read::Exit
                | Read::MakeDirectory
                | Read::Remove
                | Read::Info
                | Read::ZoneFile,
            )
            | Self::Pathname(
                Pathname::Name | Pathname::Parent | Pathname::Stem | Pathname::Extension | Pathname::Normalize,
            )
            | Self::Regex(Scan::Escape) => (1, Some(1)),
            Self::PutNth | Self::Clamp | Self::Lerp | Self::Fma | Self::Outside(Read::Fill | Read::Write) => {
                (3, Some(3))
            }
            Self::Net(net) => net.arity(),
            Self::Tls(tls) => tls.arity(),
            Self::Url(url) => url.arity(),
            Self::Http(http) => http.arity(),
            Self::Reading(reading) => reading.arity(),
            Self::Format(format) => format.arity(),
            Self::Process(program) => program.arity(),
            _ => return None,
        })
    }

    pub(crate) fn prints(self) -> bool {
        matches!(
            self,
            Self::Symbol
                | Self::String
                | Self::Join
                | Self::Template
                | Self::Written
                | Self::Culprit
                | Self::GroupTypes
                | Self::TypeGroups
        )
    }

    pub(crate) fn standard(module: &str, name: &str) -> Option<Self> {
        let standard = STANDARD.iter().find(|standard| standard.module == module)?;
        standard.names.iter().find(|(named, _)| *named == name).map(|&(_, builtin)| builtin)
    }

    pub(crate) fn named(name: &str) -> Option<Self> {
        CORE.iter().find(|&&(named, _)| named == name).map(|&(_, builtin)| builtin)
    }
}

pub(crate) const CORE: [(&str, Builtin); 126] = [
    ("call", Builtin::Call),
    ("expand", Builtin::Expand),
    ("error", Builtin::Error),
    ("cons", Builtin::Cons),
    ("first", Builtin::First),
    ("rest", Builtin::Rest),
    ("list", Builtin::List),
    ("append", Builtin::Append),
    ("vector-type", Builtin::VectorType),
    ("nth", Builtin::Nth),
    ("reverse", Builtin::Reverse),
    ("identity", Builtin::Identity),
    ("range", Builtin::Range),
    ("table", Builtin::Table),
    ("set-of", Builtin::SetOf),
    ("union", Builtin::Union),
    ("intersection", Builtin::Intersection),
    ("difference", Builtin::Difference),
    ("subset?", Builtin::Subset),
    ("put", Builtin::Put),
    ("put-nth", Builtin::PutNth),
    ("with", Builtin::With),
    ("without", Builtin::Without),
    ("only", Builtin::Only),
    ("get", Builtin::Get),
    ("get-each", Builtin::GetEach),
    ("has-key?", Builtin::HasKey),
    ("has?", Builtin::Has),
    ("pairs", Builtin::Pairs),
    ("keys", Builtin::Keys),
    ("values", Builtin::Values),
    ("length", Builtin::Length),
    ("not", Builtin::Not),
    ("gensym", Builtin::Gensym),
    ("type", Builtin::Type),
    ("type?", Builtin::IsType),
    ("group-types", Builtin::GroupTypes),
    ("type-groups", Builtin::TypeGroups),
    ("type-group?", Builtin::IsGroup),
    ("keyword", Builtin::Keyword),
    ("symbol", Builtin::Symbol),
    ("number", Builtin::Number),
    ("string", Builtin::String),
    ("split", Builtin::Split),
    ("format", Builtin::Template),
    ("decimals", Builtin::Decimals),
    ("pad", Builtin::Pad),
    ("up-case", Builtin::Recase(str::to_uppercase)),
    ("down-case", Builtin::Recase(str::to_lowercase)),
    ("title-case", Builtin::Recase(titlecase)),
    ("fold-case", Builtin::Recase(fold_case)),
    ("graphemes", Builtin::Segments(graphemes)),
    ("words", Builtin::Segments(words)),
    ("sentences", Builtin::Segments(sentences)),
    ("normalize", Builtin::Normalize),
    ("encode", Builtin::Encode),
    ("decode", Builtin::Decode),
    ("lowercase?", Builtin::Text(|text| cased(text, char::is_lowercase, char::is_uppercase))),
    ("uppercase?", Builtin::Text(|text| cased(text, char::is_uppercase, char::is_lowercase))),
    ("whitespace?", Builtin::Text(|text| every(text, char::is_whitespace))),
    ("alpha?", Builtin::Text(|text| every(text, char::is_alphabetic))),
    ("digit?", Builtin::Text(|text| every(text, |character| character.is_ascii_digit()))),
    ("alphanumeric?", Builtin::Text(|text| every(text, char::is_alphanumeric))),
    ("ascii?", Builtin::Text(str::is_ascii)),
    ("character", Builtin::Character),
    ("code", Builtin::Code),
    ("abs", Builtin::Abs),
    ("sign", Builtin::Signum),
    ("ceiling", Builtin::Ceiling),
    ("floor", Builtin::Floor),
    ("round", Builtin::Round),
    ("int", Builtin::Int),
    ("pow", Builtin::Power),
    ("min", Builtin::Extreme(Comparison::Less)),
    ("max", Builtin::Extreme(Comparison::Greater)),
    ("clamp", Builtin::Clamp),
    ("lerp", Builtin::Lerp),
    ("sqrt", Builtin::Real(f64::sqrt, Domain::FromZero)),
    ("isqrt", Builtin::Isqrt),
    ("uint8", Builtin::Wrap(Element::Uint8)),
    ("uint16", Builtin::Wrap(Element::Uint16)),
    ("uint32", Builtin::Wrap(Element::Uint32)),
    ("uint64", Builtin::Wrap(Element::Uint64)),
    ("int8", Builtin::Wrap(Element::Int8)),
    ("int16", Builtin::Wrap(Element::Int16)),
    ("int32", Builtin::Wrap(Element::Int32)),
    ("int64", Builtin::Wrap(Element::Int64)),
    ("gcd", Builtin::Gcd),
    ("lcm", Builtin::Lcm),
    ("even?", Builtin::Even),
    ("odd?", Builtin::Odd),
    ("float64", Builtin::Float),
    ("float32", Builtin::Float32),
    ("+", Builtin::Arithmetic(Operator::Add)),
    ("-", Builtin::Arithmetic(Operator::Subtract)),
    ("*", Builtin::Arithmetic(Operator::Multiply)),
    ("/", Builtin::Arithmetic(Operator::Divide)),
    ("mod", Builtin::Arithmetic(Operator::Modulo)),
    ("div", Builtin::Div),
    ("rem", Builtin::Arithmetic(Operator::Remainder)),
    ("zero?", Builtin::Sign(Comparison::Equal)),
    ("minus?", Builtin::Sign(Comparison::Less)),
    ("plus?", Builtin::Sign(Comparison::Greater)),
    ("=", Builtin::Compare(Comparison::Equal)),
    ("<", Builtin::Compare(Comparison::Less)),
    (">", Builtin::Compare(Comparison::Greater)),
    ("<=", Builtin::Compare(Comparison::AtMost)),
    (">=", Builtin::Compare(Comparison::AtLeast)),
    ("symbol?", Builtin::Is(|value| matches!(value, Value::Symbol(_) | Value::Keyword(_)))),
    ("number?", Builtin::Is(|value| number(value).is_some())),
    ("int?", Builtin::Is(is_integer)),
    ("float?", Builtin::Is(|value| matches!(value, Value::Float(_) | Value::Float32(_)))),
    ("list?", Builtin::Is(Value::is_list)),
    ("boolean?", Builtin::Is(|value| matches!(value, Value::True | Value::False))),
    ("true?", Builtin::Is(|value| matches!(value, Value::True))),
    ("false?", Builtin::Is(|value| matches!(value, Value::False))),
    ("keyword?", Builtin::Is(|value| matches!(value, Value::Keyword(_)))),
    ("string?", Builtin::Is(|value| matches!(value, Value::String(..)))),
    ("vector?", Builtin::Is(|value| matches!(value, Value::Vector(..)))),
    ("table?", Builtin::Is(|value| matches!(value, Value::Table(..)))),
    ("set?", Builtin::Is(|value| matches!(value, Value::Set(..)))),
    ("alist?", Builtin::Shaped(is_alist)),
    ("plist?", Builtin::Shaped(is_plist)),
    ("fn?", Builtin::Is(|value| matches!(value, Value::Function(function) if !function.generator))),
    ("stream?", Builtin::Is(|value| matches!(value, Value::Function(function) if function.generator))),
    ("empty?", Builtin::Empty),
];

pub(crate) const BITS: [(&str, Builtin); 17] = [
    ("and", Builtin::Logic(Logic::And)),
    ("or", Builtin::Logic(Logic::Or)),
    ("xor", Builtin::Logic(Logic::Xor)),
    ("not", Builtin::BitNot),
    ("<<", Builtin::Shift(Direction::Left)),
    (">>", Builtin::Shift(Direction::Right)),
    ("rotate-left", Builtin::Rotate(Direction::Left)),
    ("rotate-right", Builtin::Rotate(Direction::Right)),
    ("count", Builtin::BitCount),
    ("length", Builtin::BitLength),
    ("set?", Builtin::BitSet),
    ("field", Builtin::BitField),
    ("string", Builtin::BitString),
    ("+", Builtin::Combine(0, i64::wrapping_add)),
    ("-", Builtin::WrapSubtract),
    ("*", Builtin::Combine(1, i64::wrapping_mul)),
    ("wide*", Builtin::Wide),
];

pub(crate) const FILE: [(&str, Builtin); 24] = [
    ("read", Builtin::Outside(Read::Fill)),
    ("byte", Builtin::Outside(Read::Byte)),
    ("size", Builtin::Outside(Read::Size)),
    ("list", Builtin::Outside(Read::List)),
    ("directory?", Builtin::Outside(Read::Directory)),
    ("write", Builtin::Outside(Read::Write)),
    ("append", Builtin::Outside(Read::Append)),
    ("resize", Builtin::Outside(Read::Resize)),
    ("replace", Builtin::Outside(Read::Replace)),
    ("make-directory", Builtin::Outside(Read::MakeDirectory)),
    ("remove", Builtin::Outside(Read::Remove)),
    ("rename", Builtin::Outside(Read::Rename)),
    ("copy", Builtin::Outside(Read::Copy)),
    ("info", Builtin::Outside(Read::Info)),
    ("temporary-file", Builtin::Outside(Read::TemporaryFile)),
    ("temporary-directory", Builtin::Outside(Read::TemporaryDirectory)),
    ("join", Builtin::Pathname(Pathname::Join)),
    ("name", Builtin::Pathname(Pathname::Name)),
    ("parent", Builtin::Pathname(Pathname::Parent)),
    ("stem", Builtin::Pathname(Pathname::Stem)),
    ("extension", Builtin::Pathname(Pathname::Extension)),
    ("normalize", Builtin::Pathname(Pathname::Normalize)),
    ("relative", Builtin::Pathname(Pathname::Relative)),
    ("matches?", Builtin::Pathname(Pathname::Matches)),
];

pub(crate) const NET: [(&str, Builtin); 10] = [
    ("connect", Builtin::Net(Net::Connect)),
    ("listen", Builtin::Net(Net::Listen)),
    ("accept", Builtin::Net(Net::Accept)),
    ("udp", Builtin::Net(Net::Udp)),
    ("send", Builtin::Net(Net::Send)),
    ("receive", Builtin::Net(Net::Receive)),
    ("local", Builtin::Net(Net::Local)),
    ("peer", Builtin::Net(Net::Peer)),
    ("lookup", Builtin::Net(Net::Lookup)),
    ("granted?", Builtin::Net(Net::Granted)),
];

pub(crate) const URL: [(&str, Builtin); 5] = [
    ("parse", Builtin::Url(Url::Parse)),
    ("resolve", Builtin::Url(Url::Resolve)),
    ("encode", Builtin::Url(Url::Encode)),
    ("decode", Builtin::Url(Url::Decode)),
    ("query", Builtin::Url(Url::Query)),
];

pub(crate) const PROCESS: [(&str, Builtin); 4] = [
    ("write", Builtin::Process(Program::Write)),
    ("wait", Builtin::Process(Program::Wait)),
    ("kill", Builtin::Process(Program::Kill)),
    ("granted?", Builtin::Process(Program::Granted)),
];

pub(crate) const MATH: [(&str, Builtin); 16] = [
    ("sin", Builtin::Real(libm::sin, Domain::Every)),
    ("cos", Builtin::Real(libm::cos, Domain::Every)),
    ("tan", Builtin::Real(libm::tan, Domain::Every)),
    ("asin", Builtin::Real(libm::asin, Domain::Unit)),
    ("acos", Builtin::Real(libm::acos, Domain::Unit)),
    ("atan", Builtin::Arctangent),
    ("sinh", Builtin::Real(libm::sinh, Domain::Every)),
    ("cosh", Builtin::Real(libm::cosh, Domain::Every)),
    ("tanh", Builtin::Real(libm::tanh, Domain::Every)),
    ("asinh", Builtin::Real(libm::asinh, Domain::Every)),
    ("acosh", Builtin::Real(libm::acosh, Domain::FromOne)),
    ("atanh", Builtin::Real(libm::atanh, Domain::Unit)),
    ("log", Builtin::Log),
    ("exp", Builtin::Real(libm::exp, Domain::Every)),
    ("hypot", Builtin::Hypot),
    ("fma", Builtin::Fma),
];

pub(crate) struct Standard {
    pub(crate) module: &'static str,
    pub(crate) home: usize,
    pub(crate) names: &'static [(&'static str, Builtin)],
    pub(crate) constants: &'static [(&'static str, f64)],
}

pub(crate) const STANDARD: [Standard; 6] = [
    Standard { module: modules::BITS, home: home(error::BITS), names: &BITS, constants: &[] },
    Standard { module: modules::FILE, home: home(error::FILE), names: &FILE, constants: &[] },
    Standard { module: modules::MATH, home: home(error::MATH), names: &MATH, constants: &[("pi", PI)] },
    Standard { module: modules::NET, home: home(error::NET), names: &NET, constants: &[] },
    Standard { module: modules::URL, home: home(error::URL), names: &URL, constants: &[] },
    Standard { module: modules::PROCESS, home: home(error::PROCESS), names: &PROCESS, constants: &[] },
];

pub(crate) struct Range {
    pub(crate) first: Value,
    pub(crate) last: Value,
    pub(crate) step: Value,
}

impl Range {
    pub(crate) fn of(first: &Value, last: &Value, options: &[Value]) -> Result<Self, Fault> {
        let step = option(options, "by")?.map_or(Ok(&Value::Integer(1)), integer)?;
        if let Value::Integer(0) = step {
            return Err(Fault::ZeroStep);
        }
        Ok(Self { first: integer(first)?.clone(), last: integer(last)?.clone(), step: step.clone() })
    }

    fn list(self) -> Result<Value, Fault> {
        Ok(Value::listed(Walk::counting(self).rest()?))
    }
}

impl Operator {
    pub(crate) fn identity(self) -> i64 {
        match self {
            Self::Add | Self::Subtract => 0,
            Self::Multiply | Self::Divide | Self::Modulo | Self::Remainder => 1,
        }
    }

    pub(crate) fn folds(self) -> bool {
        !matches!(self, Self::Modulo | Self::Remainder)
    }

    #[inline]
    pub(crate) fn integers(self, left: i64, right: i64) -> Option<i64> {
        match self {
            Self::Add => left.checked_add(right),
            Self::Subtract => left.checked_sub(right),
            Self::Multiply => left.checked_mul(right),
            Self::Divide => left.checked_div(right),
            Self::Modulo | Self::Remainder if right == 0 => None,
            Self::Remainder => Some(left.wrapping_rem(right)),
            Self::Modulo => Some(match left.wrapping_rem(right) {
                rest if rest != 0 && (rest < 0) != (right < 0) => rest + right,
                rest => rest,
            }),
        }
    }

    #[inline]
    pub(crate) fn floats(self, left: f64, right: f64) -> f64 {
        match self {
            Self::Add => left + right,
            Self::Subtract => left - right,
            Self::Multiply => left * right,
            Self::Divide => left / right,
            Self::Remainder => left % right,
            Self::Modulo => match left % right {
                rest if rest != 0.0 && (rest < 0.0) != (right < 0.0) => rest + right,
                rest => rest,
            },
        }
    }
}

impl Comparison {
    #[inline]
    pub(crate) fn integers(self, left: i64, right: i64) -> bool {
        match self {
            Self::Equal => left == right,
            Self::Less => left < right,
            Self::Greater => left > right,
            Self::AtMost => left <= right,
            Self::AtLeast => left >= right,
        }
    }

    pub(crate) fn holds(self, order: Ordering) -> bool {
        match self {
            Self::Equal => order.is_eq(),
            Self::Less => order.is_lt(),
            Self::Greater => order.is_gt(),
            Self::AtMost => order.is_le(),
            Self::AtLeast => order.is_ge(),
        }
    }
}

pub(crate) fn compute(
    builtin: Builtin,
    name: &Symbol,
    arguments: &[Value],
    symbols: &mut Symbols,
) -> Result<Value, Fault> {
    match (builtin, arguments) {
        (Builtin::Error, [message, options @ ..]) => Err(signaled(message, options)?),
        (Builtin::Malformed, [Value::Symbol(name)]) => Err(Fault::Malformed(culprit(name))),
        (Builtin::Cons, [first, rest]) if rest.is_list() => Ok(Value::cons(first.clone(), rest.clone(), None)),
        (Builtin::Cons, [_, rest]) => Err(Fault::NotAList(culprit(rest))),
        (Builtin::First, [list]) => Ok(cell(list, name)?.first.clone()),
        (Builtin::Rest, [list]) => Ok(cell(list, name)?.rest.clone()),
        (Builtin::List, elements) => Ok(Value::list(elements)),
        (Builtin::Vector, [name, elements]) => vector(name, elements, symbols),
        (Builtin::Fill, [name, count, value]) => filled(name, count, value, symbols),
        (Builtin::Into, [into]) => empty_into(into),
        (Builtin::Keyable, [value]) => Ok(truth(value.is_key())),
        (Builtin::Special, [Value::Symbol(name)]) => Ok(truth(name.is_core() && RESERVED.contains(&name.name()))),
        (Builtin::Walker, [series, fallback]) => walker(series, fallback),
        (Builtin::Rows, [values]) => rows(values),
        (Builtin::Literal, [numbers]) => made(&stepping::items(numbers).owned()?),
        (Builtin::VectorType, [value]) => Ok(match of(value)?.item() {
            Item::Number(element) => Value::Keyword(symbols.keyword(element.name())),
            Item::Record(made_as) => Value::Symbol(made_as.name.clone()),
            Item::Any => Value::Keyword(symbols.keyword(ANY)),
        }),
        (Builtin::Nth, [list, index]) => nth(list, index),
        (Builtin::Reverse, [collection]) => reverse(collection),
        (Builtin::Distinct, [list]) => distinct(list),
        (Builtin::Range, [first, last, by @ ..]) => Range::of(first, last, by)?.list(),
        (Builtin::Identity, [value]) => Ok(value.clone()),
        (Builtin::Zip, [_, ..]) => zip(arguments),
        (Builtin::Chain, [series]) => chain(series),
        (Builtin::Opened, [item]) => opened(item),
        (Builtin::Flatten, [series]) => flatten(series),
        (Builtin::Whole, [value]) => integer(value).cloned(),
        (Builtin::Take, [series, count]) => take(series, whole(count)?),
        (Builtin::Drop, [series, count]) => drop(series, whole(count)?),
        (Builtin::Sort, [series, keys, reverse]) => sort(series, keys, !matches!(reverse, Value::False)),
        (Builtin::Recase(case), [text]) => recase(text, case),
        (Builtin::Segments(cut), [text]) => segments(text, cut),
        (Builtin::Normalize, [text, options @ ..]) => normalize(text, options),
        (Builtin::Encode, [text]) => encode(text),
        (Builtin::Decode, [bytes]) => decode(bytes),
        (Builtin::Decimals, [value, count]) => decimals(value, natural(count)?),
        (Builtin::Pad, [value, options @ ..]) => pad(value, options),
        (Builtin::Split, [text, options @ ..]) => split(text, options),
        (Builtin::Trim, [text, start, end]) => trim(text, !matches!(start, Value::False), !matches!(end, Value::False)),
        (Builtin::Text(test), [Value::String(stamp, text)]) => {
            let text = text.text(*stamp);
            Ok(truth(test(&text)))
        }
        (Builtin::Text(_), [other]) => Err(Fault::NotAString(culprit(other))),
        (Builtin::Character, [point]) => character(point),
        (Builtin::Code, [text]) => code(text),
        (Builtin::Half, [series]) => half(series),
        (Builtin::Mismatch, [left, right]) => mismatch(left, right),
        (Builtin::Search, [series, part]) => search(series, part),
        (Builtin::Replace, [series, part, new]) => replace(series, part, new),
        (Builtin::Sequence, [series]) => sequence(series),
        (Builtin::Natural, [count]) => natural(count).map(|_| count.clone()),
        (Builtin::Slice, [series, from, to]) => {
            let to = if matches!(to, Value::False) { usize::MAX } else { natural(to)? };
            slice(series, natural(from)?, to)
        }
        (Builtin::Positive, [count]) => positive(count).map(|_| count.clone()),
        (Builtin::Unsigned, [limit]) => unsigned(limit),
        (Builtin::Partition, [series, count, even]) => {
            partition(series, positive(count)?, !matches!(even, Value::False))
        }
        (Builtin::Generator, [Value::Function(function)]) => generator_of(function),
        (Builtin::Gather, [given, backwards]) => {
            let mut series = stepping::items(backwards).owned()?;
            series.reverse();
            gather(given, &series)
        }
        (Builtin::Table, parts) => table(parts),
        (Builtin::SetOf, members) => sets::set_of(members),
        (Builtin::Union, [set, others @ ..]) => sets::changing(sets::unite, set, others),
        (Builtin::Intersection, [set, others @ ..]) => sets::changing(sets::intersect, set, others),
        (Builtin::Difference, [set, others @ ..]) => sets::changing(sets::subtract, set, others),
        (Builtin::Subset, [set, other]) => sets::is_subset(set, other).map(truth),
        (Builtin::With, [_, ..]) => with(arguments),
        (Builtin::Without, [mapping, keys @ ..]) => without(mapping, keys),
        (Builtin::Only, [mapping, keys @ ..]) => only(mapping, keys),
        (Builtin::Get, [Value::Vector(stamp, vector), index]) => element_at(*stamp, vector, index),
        (Builtin::Get, [Value::Record(record), field]) => record.get(field),
        (Builtin::Get, [mapping, key]) => get(mapping, key),
        (Builtin::Get, [holder, keys @ ..]) if !keys.is_empty() => get_along(holder, keys),
        (Builtin::GetEach, [Value::Vector(stamp, vector), indices @ ..]) => {
            let elements: Vec<Value> =
                indices.iter().map(|index| element_at(*stamp, vector, index)).collect::<Result<_, _>>()?;
            Ok(Value::listed(elements))
        }
        (Builtin::GetEach, [Value::Record(record), fields @ ..]) => record.get_each(fields),
        (Builtin::GetEach, [mapping, keys @ ..]) => get_each(mapping, keys),
        (Builtin::HasKey, [holder, key]) => has_key(holder, key).map(truth),
        (Builtin::HasKey, [holder, way @ .., last]) => has_along(holder, way, last).map(truth),
        (Builtin::Has, [collection, value]) => has(collection, value).map(truth),
        (Builtin::Pairs, [mapping]) => pairs(mapping),
        (Builtin::Keys, [mapping]) => each(mapping, |(key, _)| key.clone()),
        (Builtin::Values, [mapping]) => each(mapping, |(_, value)| value.clone()),
        (Builtin::Length, [collection]) => length(collection),
        (Builtin::Not, [value]) => Ok(truth(matches!(value, Value::False))),
        (Builtin::Type, [value]) => Ok(type_value(value, symbols)),
        (Builtin::IsType, [value, name]) => is_of_type(value, name, symbols).map(truth),
        (Builtin::Written, [value]) => Ok(Value::string(whole_text(value)?)),
        (Builtin::Culprit, [value]) => Ok(Value::string(culprit(value).to_string())),
        (Builtin::GroupTypes, [group]) => group_types(group, symbols),
        (Builtin::TypeGroups, [name]) => type_groups(name, symbols),
        (Builtin::IsGroup, [name]) => Ok(truth(is_group(name, symbols))),
        (Builtin::Gensym, given) => gensym(given, symbols),
        (Builtin::Time, []) => Ok(Value::Integer(calls::wall_clock())),
        (Builtin::Clock, []) => Ok(Value::Integer(clock())),
        (Builtin::TimeZones, []) => Ok(Value::vector(Vector::of_bytes(&Item::Number(Element::Uint8), ZONES))),
        (Builtin::ZoneSettings, []) => {
            let setting = |name| {
                calls::variable(name).and_then(|value| value.into_string().ok()).map_or(Value::False, Value::string)
            };
            Ok(Value::listed([setting("TZ"), setting("TZDIR")]))
        }
        (Builtin::Keyword, [value]) => keyword(value, symbols),
        (Builtin::Number, [value]) => read_number(value),
        (Builtin::String, values) => string(values),
        (Builtin::Join, [series, separator]) => join(series, separator),
        (Builtin::Template, [template, values @ ..]) => format(template, values),
        (Builtin::Abs, [value]) => of_kind(value, absolute, f64::abs),
        (Builtin::Ceiling, [value]) => of_kind(value, Value::clone, f64::ceil),
        (Builtin::Signum, [value]) => of_kind(value, sign, float_sign),
        (Builtin::Floor, [value]) => of_kind(value, Value::clone, f64::floor),
        (Builtin::Round, [value]) => of_kind(value, Value::clone, f64::round_ties_even),
        (Builtin::Int, [value]) => int(value),
        (Builtin::Float, [value]) => float(value).map(|float| Value::Float(Float::new(float))),
        (Builtin::Float32, [value]) => single(value).map(|float| Value::Float32(Float32::new(float))),
        (Builtin::Power, [base, exponent]) => power(base, exponent, name),
        (Builtin::Extreme(comparison), [_, ..]) => extreme(comparison, arguments),
        (Builtin::Clamp, [value, low, high]) => clamp(value, low, high),
        (Builtin::Lerp, [from, to, fraction]) => lerp(from, to, fraction, name),
        (Builtin::Div, [dividend, divisor]) => floor_divide(dividend, divisor, name),
        (Builtin::Isqrt, [value]) => integer_root(value),
        (Builtin::Hypot, values @ [_, ..]) => hypot(values, name),
        (Builtin::Fma, [left, right, added]) => fused(left, right, added, name),
        (Builtin::Log, [value, options @ ..]) => log(value, options),
        (Builtin::Real(of, domain), [value]) => real(value, name, of, domain),
        (Builtin::Arctangent, [y, options @ ..]) => arctangent(y, options),
        (Builtin::Near, [x, y, rel, abs]) => near(x, y, rel, abs).map(truth),
        (Builtin::Wrap(element), [value]) => element.wrapped(value),
        (Builtin::BitNot, [value]) => bits::complement(value),
        (Builtin::Combine(first, combined), values) => bits::combine(values, first.into(), combined),
        (Builtin::Logic(logic), values) => bits::logic(logic, values),
        (Builtin::WrapSubtract, [value]) => bits::subtract(&Value::Integer(0), slice::from_ref(value)),
        (Builtin::WrapSubtract, [first, others @ ..]) => bits::subtract(first, others),
        (Builtin::Shift(direction), [value, count, options @ ..]) => {
            bits::shift(value, count, options, name, direction)
        }
        (Builtin::Rotate(direction), [value, count, options @ ..]) => bits::rotate(value, count, options, direction),
        (Builtin::Wide, [left, right, options @ ..]) => bits::wide(left, right, options),
        (Builtin::BitCount, [value]) => bits::count(value),
        (Builtin::BitLength, [value]) => bits::length(value),
        (Builtin::BitSet, [value, index]) => bits::is_set(value, index).map(truth),
        (Builtin::BitField, [value, options @ ..]) => bits::field(value, options, name),
        (Builtin::BitString, [value, options @ ..]) => bits::string(value, options),
        (Builtin::Gcd, integers) => gcd(integers),
        (Builtin::Lcm, integers) => lcm(integers, name),
        (Builtin::Even, [value]) => is_even(value).map(truth),
        (Builtin::Odd, [value]) => is_even(value).map(|even| truth(!even)),
        (Builtin::Arithmetic(Operator::Modulo | Operator::Remainder), [_] | [_, _, _, ..]) => {
            Err(Fault::ArgumentCount(culprit(name)))
        }
        (Builtin::Arithmetic(operator @ (Operator::Add | Operator::Multiply)), _)
        | (Builtin::Arithmetic(operator), [_, ..]) => arithmetic(operator, name, arguments),
        (Builtin::Sign(comparison), [value]) => compare(comparison, &[value.clone(), Value::Integer(0)]),
        (Builtin::Compare(Comparison::Equal), [_, ..]) => {
            for [left, right] in arguments.array_windows() {
                if !equal(left, right)? {
                    return Ok(Value::False);
                }
            }
            Ok(Value::True)
        }
        (Builtin::Compare(comparison), [_, ..]) => ordered(comparison, arguments).map(truth),
        (Builtin::Empty, [collection]) => is_empty(collection).map(truth),
        (Builtin::Is(test), [value]) => Ok(truth(test(value))),
        (Builtin::Shaped(test), [value]) => test(value).map(truth),
        _ => Err(Fault::ArgumentCount(culprit(name))),
    }
}

fn signaled(message: &Value, options: &[Value]) -> Result<Fault, Fault> {
    let Value::String(stamp, message) = message else { return Err(Fault::NotAString(culprit(message))) };
    let message = message.text(*stamp).to_owned();
    let [kind, data] = self::options(options, ["kind", "data"])?;
    let kind = match kind {
        None => ErrorKind::Error,
        Some(given) => {
            let named = if let Value::Keyword(name) = given { ErrorKind::raised(name.name()) } else { None };
            named.ok_or_else(|| Fault::NotAKind(culprit(given)))?
        }
    };
    let data = match data {
        None => None,
        Some(Value::Table(stamp, table)) if table.at(*stamp).length() == 0 => None,
        Some(table @ Value::Table(..)) => Some(table.clone()),
        Some(given) => return Err(Fault::NotATable(culprit(given))),
    };
    Ok(Fault::Signaled(kind, message, data))
}

fn cell<'a>(value: &'a Value, name: &Symbol) -> Result<&'a Cons, Fault> {
    match value {
        Value::Cons(cell) => Ok(cell),
        Value::Empty => Err(Fault::EmptyList(culprit(name))),
        _ => Err(Fault::NotAList(culprit(value))),
    }
}

pub(crate) fn option<'a>(given: &'a [Value], name: &str) -> Result<Option<&'a Value>, Fault> {
    let [value] = options(given, [name])?;
    Ok(value)
}

pub(crate) fn options<'a, const N: usize>(
    given: &'a [Value],
    names: [&str; N],
) -> Result<[Option<&'a Value>; N], Fault> {
    let (pairs, rest) = given.as_chunks();
    let mut found = [None; N];
    for [keyword, value] in pairs {
        let Value::Keyword(known) = keyword else { return Err(Fault::NotAKeyword(culprit(keyword))) };
        let Some(index) = names.iter().position(|name| known.name() == *name) else {
            return Err(Fault::UnknownKeyword(culprit(keyword)));
        };
        if found[index].replace(value).is_some() {
            return Err(Fault::GivenTwice(culprit(keyword)));
        }
    }
    match rest {
        [keyword @ Value::Keyword(_)] => Err(Fault::NoKeywordValue(culprit(keyword))),
        [other, ..] => Err(Fault::NotAKeyword(culprit(other))),
        [] => Ok(found),
    }
}

fn reverse(collection: &Value) -> Result<Value, Fault> {
    match collection {
        Value::String(stamp, text) => {
            let text = text.text(*stamp);
            Ok(Value::string(text.chars().rev().collect::<String>()))
        }
        Value::Cons(_) | Value::Empty => Ok(reversed(collection)?),
        Value::Vector(stamp, vector) => {
            let vector = vector.at(*stamp);
            Ok(Value::vector(vector.picked((0..vector.length()).rev())))
        }
        _ => Err(Fault::NotAListOrString(culprit(collection))),
    }
}

fn unsigned(limit: &Value) -> Result<Value, Fault> {
    if is_negative(integer(limit)?) { Err(Fault::BelowZero(culprit(limit))) } else { Ok(limit.clone()) }
}

fn positive(count: &Value) -> Result<usize, Fault> {
    let positive = usize::try_from(whole(count)?).ok().filter(|&positive| positive > 0);
    positive.ok_or_else(|| Fault::CountBelowOne(culprit(count)))
}

fn empty_into(into: &Value) -> Result<Value, Fault> {
    let empty = match into {
        Value::Empty => true,
        Value::Cons(_) => false,
        Value::Vector(stamp, vector) => vector.at(*stamp).length() == 0,
        Value::Table(stamp, table) | Value::Set(stamp, table) => table.at(*stamp).length() == 0,
        other => return Err(Fault::HoldsNothing(culprit(other))),
    };
    if empty { Ok(into.clone()) } else { Err(Fault::NotEmpty(culprit(into))) }
}

pub(crate) fn reversed(list: &Value) -> Result<Value, Stopped> {
    stepping::items(list).folded(Value::Empty, |rest, element| Value::cons(element.clone(), rest, None))
}

pub(crate) fn natural(count: &Value) -> Result<usize, Fault> {
    usize::try_from(whole(count)?).map_err(|_| Fault::NegativeCount(culprit(count)))
}

fn distinct(sequence: &Value) -> Result<Value, Fault> {
    let elements: Vec<Value> = match sequence {
        Value::Cons(_) | Value::Empty => stepping::items(sequence).owned()?,
        Value::Vector(stamp, vector) => stepping::values(&vector.at(*stamp))?,
        Value::String(stamp, text) => {
            let text = text.text(*stamp);
            return Ok(distinct_characters(&text));
        }
        _ => return Err(Fault::NotA(culprit(":sequence, :string or :stream"), culprit(sequence))),
    };
    let mut kept: Vec<Value> = Vec::new();
    let mut seen = Index::default();
    for element in elements {
        if seen.add(&element, kept.len(), |at| &kept[at])?.is_none() {
            kept.push(element);
        }
    }
    gather(sequence, &kept)
}

fn distinct_characters(text: &str) -> Value {
    let mut seen = HashSet::default();
    Value::string(text.chars().filter(|&character| seen.insert(character)).collect::<String>())
}

fn length(collection: &Value) -> Result<Value, Fault> {
    let length = match collection {
        Value::Table(stamp, table) | Value::Set(stamp, table) => Some(table.at(*stamp).length()),
        Value::Vector(stamp, vector) => Some(vector.at(*stamp).length()),
        Value::String(stamp, string) => Some(string.places(*stamp).count()),
        _ if collection.is_list() => Some(stepping::items(collection).counted()?),
        _ => None,
    };
    let length = length.ok_or_else(|| Fault::NotACollection(culprit(collection)))?;
    Ok(Value::Integer(i64::try_from(length).expect("a length fits in 64 bits")))
}

fn is_empty(collection: &Value) -> Result<bool, Fault> {
    match collection {
        Value::Empty => Ok(true),
        Value::Cons(_) => Ok(false),
        Value::Table(stamp, table) | Value::Set(stamp, table) => Ok(table.at(*stamp).length() == 0),
        Value::Vector(stamp, vector) => Ok(vector.at(*stamp).length() == 0),
        Value::String(stamp, string) => Ok(string.text(*stamp).is_empty()),
        _ => Err(Fault::NotACollection(culprit(collection))),
    }
}

fn nth(list: &Value, index: &Value) -> Result<Value, Fault> {
    match list {
        Value::Vector(stamp, vector) => return element_at(*stamp, vector, index),
        Value::String(stamp, text) => return character_at(&text.places(*stamp), index),
        _ => {}
    }
    let mut left = whole(index)?;
    let (mut rest, mut countdown) = (list, Countdown::new());
    loop {
        match rest {
            Value::Cons(cell) if left == 0 => return Ok(cell.first.clone()),
            Value::Cons(cell) if left > 0 => rest = &cell.rest,
            Value::Cons(_) | Value::Empty => return Err(Fault::NoElement(culprit(index))),
            other => return Err(Fault::NotAListOrString(culprit(other))),
        }
        countdown.turn()?;
        left -= 1;
    }
}

fn character_at(places: &Places<'_>, index: &Value) -> Result<Value, Fault> {
    let start = match usize::try_from(whole(index)?) {
        Ok(at) => places.start(at),
        Err(_) => None,
    };
    let found = start.and_then(|start| places.text()[start..].chars().next());
    let character = found.ok_or_else(|| Fault::NoElement(culprit(index)))?;
    Ok(lone(character))
}

pub(crate) fn put_nth(list: &mut Value, index: &Value, value: &Value) -> Result<(), Fault> {
    if !list.is_list() {
        return Err(Fault::NotAListOrVector(culprit(list)));
    }
    nth(list, index)?;
    let mut place = list;
    for _ in 0..whole(index)? {
        place = &mut cell_of(place).rest;
    }
    cell_of(place).first = value.clone();
    Ok(())
}

pub(crate) fn cell_of(list: &mut Value) -> &mut Cons {
    if let Value::Cons(cell) = list
        && Counted::get_mut(cell).is_none()
    {
        *list = Value::cons(cell.first.clone(), cell.rest.clone(), None);
    }
    let Value::Cons(cell) = list else { unreachable!("an element was found in its cell") };
    cell.unplaced_mut().expect("a cell held once")
}

fn has(collection: &Value, value: &Value) -> Result<bool, Fault> {
    let same = equal_to(value);
    match collection {
        Value::Table(stamp, table) => Ok(stepping::any(stepping::table_values(&table.at(*stamp)), same)?),
        Value::Set(stamp, set) => set.at(*stamp).holds(value),
        Value::Vector(stamp, vector) => Ok(stepping::each(&vector.at(*stamp), same)?),
        Value::Cons(_) | Value::Empty => Ok(stepping::any(stepping::items(collection), same)?),
        Value::String(stamp, text) => {
            let text = text.text(*stamp);
            Ok(text.contains(sole(value)?))
        }
        _ => Err(Fault::NotACollection(culprit(collection))),
    }
}

pub(crate) const WIDTHS: [&str; 9] =
    ["int8", "int16", "int32", "int64", "uint8", "uint16", "uint32", "uint64", "bigint"];

pub(crate) const TYPES: [&str; 27] = [
    "int8",
    "int16",
    "int32",
    "int64",
    "uint8",
    "uint16",
    "uint32",
    "uint64",
    "bigint",
    "float32",
    "float64",
    "string",
    "symbol",
    "keyword",
    "boolean",
    "list",
    "table",
    "set",
    "fn",
    "stream",
    "comma",
    "socket",
    "listener",
    "udp",
    "websocket",
    "process",
    "reader",
];

pub(crate) const GROUPS: [(&str, &[&str]); 7] = [
    ("int", &WIDTHS),
    ("float", &["float32", "float64"]),
    ("number", &["int", "float"]),
    ("vector", &[]),
    ("sequence", &["list", "vector"]),
    ("collection", &["sequence", "table", "set", "string"]),
    ("series", &["collection", "int", "stream"]),
];

fn is_of_type(value: &Value, name: &Value, symbols: &mut Symbols) -> Result<bool, Fault> {
    let written = match name {
        Value::Keyword(written) if symbols.is_width(written) => return Ok(fits(value, written.name())),
        Value::Keyword(written) if symbols.is_core_type(written) => written,
        Value::Symbol(written) if !written.is_core() && symbols.names_type(written) => written,
        Value::Symbol(written) if !written.is_core() => {
            return match value {
                Value::Record(record) if record.made_as.name == *written => Ok(true),
                _ => Err(Fault::NotAType(culprit(name))),
            };
        }
        Value::Cons(_) => &vector_type(name, symbols)?,
        _ => return Err(Fault::NotAType(culprit(name))),
    };
    Ok(is_of(value, written, symbols))
}

fn named_type(name: &Value, symbols: &mut Symbols) -> Result<Symbol, Fault> {
    match name {
        Value::Keyword(written) if symbols.is_core_type(written) => Ok(written.clone()),
        Value::Symbol(written) if !written.is_core() && symbols.names_type(written) => Ok(written.clone()),
        Value::Cons(_) => vector_type(name, symbols),
        _ => Err(Fault::NotAType(culprit(name))),
    }
}

fn group_types(group: &Value, symbols: &mut Symbols) -> Result<Value, Fault> {
    let named = match named_type(group, symbols) {
        Ok(named) if symbols.groups.has(&named) => named,
        _ => return Err(Fault::NotAGroup(culprit(group))),
    };
    let types = if symbols.groups.vector.as_ref() == Some(&named) {
        let numbers = ELEMENTS.into_iter().map(Item::Number).chain([Item::Any]);
        let records: Vec<Item> =
            symbols.record_types().filter(|made_as| made_as.is_of_numbers()).cloned().map(Item::Record).collect();
        numbers.chain(records).map(|item| symbols.vector_type(&item)).collect()
    } else {
        symbols.groups.types(&named)
    };
    Ok(written_types(&types, symbols))
}

fn type_groups(name: &Value, symbols: &mut Symbols) -> Result<Value, Fault> {
    let named = named_type(name, symbols)?;
    let groups = symbols.groups.holding(&named);
    Ok(written_types(&groups, symbols))
}

fn is_group(name: &Value, symbols: &Symbols) -> bool {
    match name {
        Value::Keyword(written) => symbols.groups.has(written),
        Value::Symbol(written) => !written.is_core() && symbols.groups.has(written),
        _ => false,
    }
}

fn written_types(types: &[Symbol], symbols: &Symbols) -> Value {
    let mut written: Vec<Value> = types.iter().map(|name| written_type(name, symbols)).collect();
    written.sort_by_cached_key(ToString::to_string);
    Value::listed(written)
}

pub(crate) fn written_type(name: &Symbol, symbols: &Symbols) -> Value {
    match symbols.written_vector(name) {
        Some(written) => written,
        None if name.is_interned() && name.home().is_none() => Value::Keyword(name.clone()),
        None => Value::Symbol(name.clone()),
    }
}

pub(crate) fn is_of(value: &Value, written: &Symbol, symbols: &mut Symbols) -> bool {
    let own = type_of(value, symbols);
    own == *written || symbols.groups.holds(written, &own)
}

fn fits(value: &Value, width: &str) -> bool {
    let range = |least: i128, most: i128| match value {
        Value::Integer(integer) => (least..=most).contains(&i128::from(*integer)),
        Value::Big(big) => i128::try_from(&**big).is_ok_and(|integer| (least..=most).contains(&integer)),
        _ => false,
    };
    match width {
        "int8" => range(i8::MIN.into(), i8::MAX.into()),
        "int16" => range(i16::MIN.into(), i16::MAX.into()),
        "int32" => range(i32::MIN.into(), i32::MAX.into()),
        "int64" => range(i64::MIN.into(), i64::MAX.into()),
        "uint8" => range(0, u8::MAX.into()),
        "uint16" => range(0, u16::MAX.into()),
        "uint32" => range(0, u32::MAX.into()),
        "uint64" => range(0, u64::MAX.into()),
        _ => matches!(value, Value::Big(_)),
    }
}

pub(crate) fn vector_type(written: &Value, symbols: &mut Symbols) -> Result<Symbol, Fault> {
    match stepping::items(written).take(3).collect::<Result<Vec<_>, _>>()?.as_slice() {
        [Value::Symbol(head), element] if head.is_core_named("vector") => {
            Ok(symbols.vector_type(&Item::of(element, symbols).map_err(|_| not_a_type(written))?))
        }
        _ => Err(not_a_type(written)),
    }
}

fn not_a_type(written: &Value) -> Fault {
    Fault::NotAType(culprit(written))
}

pub(crate) fn type_of(value: &Value, symbols: &mut Symbols) -> Symbol {
    match value {
        Value::Record(record) => record.made_as.name.clone(),
        Value::Vector(stamp, vector) => symbols.vector_type(vector.at(*stamp).item()),
        other => symbols.core_type(type_at(other)).clone(),
    }
}

pub(crate) fn type_value(value: &Value, symbols: &mut Symbols) -> Value {
    match value {
        Value::Record(record) => Value::Symbol(record.made_as.name.clone()),
        Value::Vector(stamp, vector) => {
            let named = symbols.vector_type(vector.at(*stamp).item());
            written_type(&named, symbols)
        }
        other => Value::Keyword(symbols.core_type(type_at(other)).clone()),
    }
}

fn generator_of(function: &Counted<Function>) -> Result<Value, Fault> {
    let one = |code: &Code| code.required == 1 || code.more && code.required == 0;
    let (takes, runs) = match &function.runs {
        Runs::Global(global) => {
            let takes = match &*global.inside.borrow() {
                Inside::Code(code, _) => one(code),
                Inside::Methods(methods) => methods.count() == 1,
                Inside::Builtin(builtin) => builtin.takes(1),
                Inside::Nothing => {
                    return Err(Fault::UndefinedFunction(culprit(
                        function.code.name.as_ref().expect("a global is named"),
                    )));
                }
            };
            (takes, Runs::Through(Counted::clone(function)))
        }
        Runs::Code | Runs::Walk(_) | Runs::Through(_) => (one(&function.code), Runs::Code),
    };
    if !takes {
        return Err(Fault::NotOneArgument(culprit(Value::Function(Counted::clone(function)))));
    }
    made::made(made::Made::Stream);
    Ok(Value::Function(Counted::new(Function {
        code: Counted::clone(&function.code),
        env: function.env.clone(),
        generator: true,
        runs,
    })))
}

fn walker(series: &Value, fallback: &Value) -> Result<Value, Fault> {
    let Value::Function(fallback) = fallback else { unreachable!("core gives a walker its fallback function") };
    let runs = Runs::Walk(Lent::new(start(series.clone())?));
    made::made(made::Made::Stream);
    Ok(Value::Function(Counted::new(Function {
        code: Counted::clone(&fallback.code),
        env: None,
        generator: true,
        runs,
    })))
}

fn type_at(value: &Value) -> usize {
    match value {
        &Value::Integer(integer) => match integer {
            0..=0xff => const { named("uint8") },
            0x100..=0xffff => const { named("uint16") },
            0x1_0000..=0xffff_ffff => const { named("uint32") },
            -0x80..0 => const { named("int8") },
            -0x8000..-0x80 => const { named("int16") },
            -0x8000_0000..-0x8000 => const { named("int32") },
            _ => const { named("int64") },
        },
        Value::Big(_) => const { named("bigint") },
        Value::Float(_) => const { named("float64") },
        Value::Float32(_) => const { named("float32") },
        Value::String(..) => const { named("string") },
        Value::Symbol(_) => const { named("symbol") },
        Value::Keyword(_) => const { named("keyword") },
        Value::False | Value::True => const { named("boolean") },
        Value::Empty | Value::Gone | Value::Cons(_) => const { named("list") },
        Value::Table(..) => const { named("table") },
        Value::Set(..) => const { named("set") },
        Value::Vector(..) | Value::Record(_) => unreachable!("a vector's and a record's types are their own"),
        Value::Function(function) => {
            if function.generator {
                const { named("stream") }
            } else {
                const { named("fn") }
            }
        }
        Value::Comma(_) | Value::CommaAt(_) => const { named("comma") },
        Value::Handle(handle) => match handle.type_name() {
            "socket" => const { named("socket") },
            "listener" => const { named("listener") },
            "udp" => const { named("udp") },
            "reader" => const { named("reader") },
            _ => const { named("websocket") },
        },
        Value::Process(_) => const { named("process") },
    }
}

const fn named(name: &str) -> usize {
    let mut at = 0;
    while at < TYPES.len() {
        if same(TYPES[at].as_bytes(), name.as_bytes()) {
            return at;
        }
        at += 1;
    }
    panic!("a core type is named in TYPES")
}

const fn same(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut at = 0;
    while at < left.len() {
        if left[at] != right[at] {
            return false;
        }
        at += 1;
    }
    true
}

pub(crate) fn keyword(value: &Value, symbols: &mut Symbols) -> Result<Value, Fault> {
    if let Value::Keyword(_) = value {
        return Ok(value.clone());
    }
    Ok(Value::Keyword(symbols.keyword(&name(value, is_keyword)?)))
}

const ZONES: &[u8] = include_bytes!("zones.bin");

fn gensym(given: &[Value], symbols: &mut Symbols) -> Result<Value, Fault> {
    let [prefix] = options(given, ["prefix"])?;
    let prefix = match prefix {
        Some(prefix) => name(prefix, |name| is_symbol(&format!("{name}1")))?,
        None => "g".to_owned(),
    };
    Ok(Value::Symbol(symbols.gensym(&prefix)))
}

fn read_number(value: &Value) -> Result<Value, Fault> {
    match value {
        Value::Integer(_) | Value::Big(_) | Value::Float(_) | Value::Float32(_) => Ok(value.clone()),
        Value::String(stamp, text) => {
            let text = text.text(*stamp);
            Ok(reader::number(text.trim()).and_then(Result::ok).unwrap_or(Value::False))
        }
        _ => Err(Fault::NotANumberOrString(culprit(value))),
    }
}

pub(crate) fn name(value: &Value, reads: impl Fn(&str) -> bool) -> Result<String, Fault> {
    let name = match value {
        Value::Symbol(symbol) | Value::Keyword(symbol) => symbol.name().to_owned(),
        Value::String(stamp, text) => {
            let text = text.text(*stamp);
            text.to_lowercase()
        }
        _ => return Err(Fault::NotASymbolOrString(culprit(value))),
    };
    if reads(&name) { Ok(name) } else { Err(Fault::Unnameable(culprit(value))) }
}

type Made = fn() -> Value;

const VERSION: &str = match option_env!("ASHLY_VERSION") {
    Some(shown) => shown,
    None => env!("CARGO_PKG_VERSION"),
};

pub(crate) const CONSTANTS: [(&str, Made); 21] = [
    ("float64-min", || Value::Float(Float::new(f64::MIN))),
    ("float64-max", || Value::Float(Float::new(f64::MAX))),
    ("float32-min", || Value::Float32(Float32::new(f32::MIN))),
    ("float32-max", || Value::Float32(Float32::new(f32::MAX))),
    ("int64-min", || Value::Integer(i64::MIN)),
    ("int64-max", || Value::Integer(i64::MAX)),
    ("int8-min", || Value::Integer(i8::MIN.into())),
    ("int8-max", || Value::Integer(i8::MAX.into())),
    ("int16-min", || Value::Integer(i16::MIN.into())),
    ("int16-max", || Value::Integer(i16::MAX.into())),
    ("int32-min", || Value::Integer(i32::MIN.into())),
    ("int32-max", || Value::Integer(i32::MAX.into())),
    ("uint8-min", || Value::Integer(0)),
    ("uint16-min", || Value::Integer(0)),
    ("uint32-min", || Value::Integer(0)),
    ("uint64-min", || Value::Integer(0)),
    ("uint8-max", || Value::Integer(u8::MAX.into())),
    ("uint16-max", || Value::Integer(u16::MAX.into())),
    ("uint32-max", || Value::Integer(u32::MAX.into())),
    ("uint64-max", || bits::unsigned(-1)),
    ("version", || Value::string(VERSION)),
];

pub(crate) fn constant(symbol: &Symbol) -> Option<Value> {
    let name = symbol.name();
    if symbol.is_core() {
        return CONSTANTS.iter().find(|&&(named, _)| named == name).map(|&(_, made)| made());
    }
    symbol.home()?;
    let standard = STANDARD.iter().find(|standard| standard.module == symbol.module())?;
    standard.constants.iter().find(|&&(named, _)| named == name).map(|&(_, value)| Value::Float(Float::new(value)))
}

fn log(value: &Value, options: &[Value]) -> Result<Value, Fault> {
    if float(value)? <= 0.0 {
        return Err(Fault::LogarithmOf(culprit(value)));
    }
    let base = option(options, "base")?;
    let kind = widest(iter::once(value).chain(base)).floating();
    let number = kind.of(value)?;
    let log = match base {
        None => libm::log(number),
        Some(value) => match kind.of(value)? {
            base if base <= 0.0 || base == 1.0 => {
                return Err(Fault::LogarithmTo(culprit(value)));
            }
            base => {
                let log = match base {
                    2.0 => libm::log2(number),
                    10.0 => libm::log10(number),
                    _ => libm::log(number) / libm::log(base),
                };
                let whole = log.round();
                if libm::pow(base, whole) == number { whole } else { log }
            }
        },
    };
    Ok(kind.value(kind.round(log)))
}

#[inline]
pub(crate) fn truth(test: bool) -> Value {
    if test { Value::True } else { Value::False }
}

pub(crate) fn equal_to(value: &Value) -> impl Fn(&Value) -> Result<bool, Stopped> {
    let atom = value.is_key();
    move |other| if atom { Ok(equal_atoms(other, value)) } else { equal(other, value) }
}

pub(crate) fn equal(left: &Value, right: &Value) -> Result<bool, Stopped> {
    if left.is_key() || right.is_key() {
        return Ok(equal_atoms(left, right));
    }
    let (mut pending, mut countdown) = (vec![(Cow::Borrowed(left), Cow::Borrowed(right))], Countdown::new());
    while let Some((left, right)) = pending.pop() {
        countdown.turn()?;
        let same = match (&*left, &*right) {
            (Value::Cons(_), Value::Cons(_)) => {
                pending.extend(iter::zip(parts(&left, cell_parts), parts(&right, cell_parts)));
                true
            }
            (Value::Comma(_), Value::Comma(_)) | (Value::CommaAt(_), Value::CommaAt(_)) => {
                pending.extend(iter::zip(parts(&left, marked_part), parts(&right, marked_part)));
                true
            }
            (Value::Set(left_stamp, left), Value::Set(right_stamp, right))
            | (Value::Table(left_stamp, left), Value::Table(right_stamp, right))
                if Stamped::same(*left_stamp, left, *right_stamp, right) =>
            {
                true
            }
            (Value::Set(left_stamp, left), Value::Set(right_stamp, right)) => {
                let (left, right) = (left.at(*left_stamp), right.at(*right_stamp));
                left.length() == right.length() && holds_all(&left, &right)?
            }
            (Value::Table(left_stamp, left), Value::Table(right_stamp, right)) => {
                let (left, right) = (left.at(*left_stamp), right.at(*right_stamp));
                left.length() == right.length() && pairs_alike(&left, &right, &mut pending)?
            }
            (Value::Vector(left_stamp, left), Value::Vector(right_stamp, right)) => {
                let (left, right) = (left.at(*left_stamp), right.at(*right_stamp));
                match left.slots().zip(right.slots()) {
                    Some((lefts, rights)) => {
                        let pairs: Vec<_> = lefts
                            .zip(rights)
                            .map(|(left, right)| (Cow::Owned(left.clone()), Cow::Owned(right.clone())))
                            .collect();
                        pending.extend(pairs);
                        left.length() == right.length()
                    }
                    None => left.equals(&right)?,
                }
            }
            (Value::Record(left_record), Value::Record(right_record)) => {
                pending.extend(iter::zip(parts_of(&left, field_parts), parts_of(&right, field_parts)).rev());
                left_record.is_alike(right_record)
            }
            (left, right) => equal_atoms(left, right),
        };

        if !same {
            return Ok(false);
        }
    }
    Ok(true)
}

pub(crate) fn holds_all(set: &crate::table::Table, other: &crate::table::Table) -> Result<bool, Stopped> {
    for member in stepping::keys(set) {
        if !other.holds(member?).unwrap_or(false) {
            return Ok(false);
        }
    }
    Ok(true)
}

fn pairs_alike<'p>(
    left: &crate::table::Table,
    right: &crate::table::Table,
    pending: &mut Vec<(Cow<'p, Value>, Cow<'p, Value>)>,
) -> Result<bool, Stopped> {
    for entry in stepping::entries(left) {
        let (key, value) = entry?;
        let Ok(Some(other)) = right.get(key) else { return Ok(false) };
        pending.push((Cow::Owned(value.clone()), Cow::Owned(other.clone())));
    }
    Ok(true)
}

pub(crate) fn equal_atoms(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Empty, Value::Empty) | (Value::False, Value::False) | (Value::True, Value::True) => true,
        (Value::Symbol(left), Value::Symbol(right)) | (Value::Keyword(left), Value::Keyword(right)) => left == right,
        (Value::Integer(left), Value::Integer(right)) => left == right,
        (Value::Big(left), Value::Big(right)) => **left == **right,
        (Value::Float(left), Value::Float(right)) => left.get() == right.get(),
        (Value::String(..), Value::String(..)) => same_strings(left, right),
        (Value::Function(left), Value::Function(right)) => Counted::ptr_eq(left, right),
        (Value::Handle(left), Value::Handle(right)) => Counted::ptr_eq(left, right),
        (Value::Process(left), Value::Process(right)) => Counted::ptr_eq(left, right),
        _ => number(left).zip(number(right)).is_some_and(|(left, right)| order(left, right).is_eq()),
    }
}

#[inline(never)]
pub(crate) fn same_strings(left: &Value, right: &Value) -> bool {
    let (Value::String(left_stamp, left), Value::String(right_stamp, right)) = (left, right) else { return false };
    Stamped::same(*left_stamp, left, *right_stamp, right)
        || same_text(&left.text(*left_stamp), &right.text(*right_stamp))
}

fn same_text(left: &str, right: &str) -> bool {
    match (left.as_bytes(), right.as_bytes()) {
        ([left], [right]) => left == right,
        (left, right) => left == right,
    }
}

fn check_numbers(arguments: &[Value]) -> Result<(), Fault> {
    match arguments.iter().find(|argument| number(argument).is_none()) {
        Some(argument) => Err(Fault::NotANumber(culprit(argument))),
        None => Ok(()),
    }
}

fn float_sign(float: f64) -> f64 {
    if float == 0.0 { float } else { float.signum() }
}

fn of_kind(value: &Value, integers: fn(&Value) -> Value, floats: fn(f64) -> f64) -> Result<Value, Fault> {
    match value {
        Value::Integer(_) | Value::Big(_) => Ok(integers(value)),
        Value::Float(float) => Ok(Value::Float(Float::new(floats(float.get())))),
        Value::Float32(float) => Ok(Precision::Single.value(floats(float.get().into()))),
        _ => Err(Fault::NotANumber(culprit(value))),
    }
}

fn arithmetic(operator: Operator, name: &Symbol, arguments: &[Value]) -> Result<Value, Fault> {
    if let Some(result) = folded(operator, arguments) {
        return Ok(result);
    }
    if arguments.iter().any(lanes::is_numbers) {
        return lanes::arithmetic(operator, name, arguments);
    }
    check_numbers(arguments)?;
    let identity = (arguments.len() < 2).then_some(Value::Integer(operator.identity()));
    let mut operands = identity.iter().chain(arguments);
    let first = operands.next().expect(OPERAND);
    if arguments.iter().all(is_integer) {
        return operands.try_fold(first.clone(), |left, right| step(operator, &left, right, name));
    }
    let kind = widest(arguments);
    let floats: Vec<f64> = operands.map(|operand| kind.of(operand)).collect::<Result<_, _>>()?;
    let mut floats = floats.into_iter();
    let fold = floats.try_fold(kind.of(first)?, |left, right| float_step(operator, name, kind, left, right));
    fold.map(|float| kind.value(float))
}

pub(crate) fn float_step(
    operator: Operator,
    name: &Symbol,
    kind: Precision,
    left: f64,
    right: f64,
) -> Result<f64, Fault> {
    match kind.round(operator.floats(left, right)) {
        result if result.is_finite() => Ok(result),
        _ if right == 0.0 => Err(Fault::DivisionByZero),
        _ => Err(Fault::FloatOutOfRange(culprit(name))),
    }
}

fn compare(comparison: Comparison, arguments: &[Value]) -> Result<Value, Fault> {
    check_numbers(arguments)?;
    let mut pairs = arguments.array_windows().filter_map(|[left, right]| number(left).zip(number(right)));
    Ok(truth(pairs.all(|(left, right)| comparison.holds(order(left, right)))))
}

fn cell_parts(value: &Value) -> [&Value; 2] {
    match value {
        Value::Cons(cell) => [&cell.rest, &cell.first],
        _ => unreachable!("a pair of conses"),
    }
}

fn marked_part(value: &Value) -> [&Value; 1] {
    match value {
        Value::Comma(cell) | Value::CommaAt(cell) => [&cell.first],
        _ => unreachable!("a pair of markers"),
    }
}

fn field_parts(value: &Value) -> Vec<&Value> {
    match value {
        Value::Record(record) => record.values().iter().collect(),
        _ => unreachable!("a pair of records"),
    }
}

fn parts<'a, const N: usize>(
    value: &Cow<'a, Value>,
    pick: impl for<'b> Fn(&'b Value) -> [&'b Value; N],
) -> [Cow<'a, Value>; N] {
    match value {
        Cow::Borrowed(value) => pick(value).map(Cow::Borrowed),
        Cow::Owned(value) => pick(value).map(|part| Cow::Owned(part.clone())),
    }
}

fn parts_of<'a>(value: &Cow<'a, Value>, pick: impl for<'b> Fn(&'b Value) -> Vec<&'b Value>) -> Vec<Cow<'a, Value>> {
    match value {
        Cow::Borrowed(value) => pick(value).into_iter().map(Cow::Borrowed).collect(),
        Cow::Owned(value) => pick(value).into_iter().map(|part| Cow::Owned(part.clone())).collect(),
    }
}
