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

pub(crate) const FORMATS: [(&str, Format); 13] = [
    ("toml-parse", Format::Toml(Toml::Parse)),
    ("toml-dated", Format::Toml(Toml::Dated)),
    ("toml-times", Format::Toml(Toml::Times)),
    ("toml-string", Format::Toml(Toml::String)),
    ("yaml-parse", Format::Yaml(Yaml::Parse)),
    ("yaml-string", Format::Yaml(Yaml::String)),
    ("base64-encode", Format::Encoding(Encoding::Base64Encode)),
    ("base64-decode", Format::Encoding(Encoding::Base64Decode)),
    ("hex-encode", Format::Encoding(Encoding::HexEncode)),
    ("hex-decode", Format::Encoding(Encoding::HexDecode)),
    ("bytes-read", Format::Binary(Binary::Read)),
    ("bytes-write", Format::Binary(Binary::Write)),
    ("bytes-joined", Format::Joined),
];

impl Format {
    pub(crate) fn arity(self) -> (usize, Option<usize>) {
        match self {
            Self::Toml(Toml::Parse | Toml::Times)
            | Self::Yaml(_)
            | Self::Joined
            | Self::Encoding(Encoding::HexEncode | Encoding::HexDecode) => (1, Some(1)),
            Self::Toml(Toml::Dated) | Self::Encoding(Encoding::Base64Encode) => (2, Some(2)),
            Self::Binary(Binary::Read) => (4, Some(4)),
            Self::Binary(Binary::Write) => (5, Some(5)),
            Self::Toml(Toml::String) | Self::Encoding(Encoding::Base64Decode) => (3, Some(3)),
        }
    }
}

pub(crate) fn compute(format: Format, arguments: &mut [Value], symbols: &Symbols) -> Result<Value, Fault> {
    if format == Format::Binary(Binary::Write) {
        return bytes::write(arguments, symbols);
    }
    match (format, &*arguments) {
        (Format::Toml(Toml::Parse), [text]) => toml::parse(text),
        (Format::Toml(Toml::Dated), [document, records]) => toml::dated(document, records),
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
