use crate::bytes;
use crate::compression;
use crate::encodings;
use crate::error::Fault;
use crate::toml;
use crate::value::{Symbols, Value};
use crate::yaml;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Format {
    Toml(Toml),
    Yaml(Yaml),
    Encoding(Encoding),
    Binary(Binary),
    Joined,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Binary {
    Read,
    Write,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Encoding {
    Base64Encode,
    Base64Decode,
    HexEncode,
    HexDecode,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Yaml {
    Parse,
    String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Toml {
    Parse,
    Dated,
    Times,
    String,
}

impl Format {
    pub(crate) fn named(name: &str) -> Option<Self> {
        Some(match name {
            "toml-parse" => Self::Toml(Toml::Parse),
            "toml-dated" => Self::Toml(Toml::Dated),
            "toml-times" => Self::Toml(Toml::Times),
            "toml-string" => Self::Toml(Toml::String),
            "yaml-parse" => Self::Yaml(Yaml::Parse),
            "yaml-string" => Self::Yaml(Yaml::String),
            "base64-encode" => Self::Encoding(Encoding::Base64Encode),
            "base64-decode" => Self::Encoding(Encoding::Base64Decode),
            "hex-encode" => Self::Encoding(Encoding::HexEncode),
            "hex-decode" => Self::Encoding(Encoding::HexDecode),
            "bytes-read" => Self::Binary(Binary::Read),
            "bytes-write" => Self::Binary(Binary::Write),
            "bytes-joined" => Self::Joined,
            _ => return None,
        })
    }

    pub(crate) fn arity(self) -> (usize, Option<usize>) {
        match self {
            Self::Toml(Toml::Parse | Toml::Times)
            | Self::Yaml(_)
            | Self::Joined
            | Self::Encoding(Encoding::HexEncode | Encoding::HexDecode) => (1, Some(1)),
            Self::Encoding(Encoding::Base64Encode) => (2, Some(2)),
            Self::Binary(Binary::Read) => (4, Some(4)),
            Self::Binary(Binary::Write) => (5, Some(5)),
            Self::Toml(Toml::Dated | Toml::String) | Self::Encoding(Encoding::Base64Decode) => (3, Some(3)),
        }
    }
}

pub(crate) fn compute(format: Format, arguments: &mut [Value], symbols: &Symbols) -> Result<Value, Fault> {
    if format == Format::Binary(Binary::Write) {
        return bytes::write(arguments, symbols);
    }
    match (format, &*arguments) {
        (Format::Toml(Toml::Parse), [text]) => toml::parse(text),
        (Format::Toml(Toml::Dated), [document, stamps, records]) => toml::dated(document, stamps, records),
        (Format::Toml(Toml::Times), [value]) => toml::times(value),
        (Format::Toml(Toml::String), [value, times, texts]) => toml::string(value, times, texts),
        (Format::Yaml(Yaml::Parse), [text]) => yaml::parse(text),
        (Format::Yaml(Yaml::String), [value]) => yaml::string(value),
        (Format::Encoding(Encoding::Base64Encode), [data, url]) => encodings::base64_encode(data, url),
        (Format::Encoding(Encoding::Base64Decode), [text, url, loose]) => encodings::base64_decode(text, url, loose),
        (Format::Encoding(Encoding::HexEncode), [data]) => encodings::hex_encode(data),
        (Format::Encoding(Encoding::HexDecode), [text]) => encodings::hex_decode(text),
        (Format::Binary(Binary::Read), [data, kind, at, order]) => bytes::read(data, kind, at, order, symbols),
        (Format::Joined, [chunks]) => compression::joined(chunks),
        _ => unreachable!("a format's arguments are counted before it is called"),
    }
}
