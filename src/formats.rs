use crate::error::Fault;
use crate::toml;
use crate::value::Value;
use crate::yaml;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Format {
    Toml(Toml),
    Yaml(Yaml),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Yaml {
    Parse,
    String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
            _ => return None,
        })
    }

    pub(crate) fn arity(self) -> (usize, Option<usize>) {
        match self {
            Self::Toml(Toml::Parse | Toml::Times) | Self::Yaml(_) => (1, Some(1)),
            Self::Toml(Toml::Dated | Toml::String) => (3, Some(3)),
        }
    }
}

pub(crate) fn compute(format: Format, arguments: &[Value]) -> Result<Value, Fault> {
    match (format, arguments) {
        (Format::Toml(Toml::Parse), [text]) => toml::parse(text),
        (Format::Toml(Toml::Dated), [document, stamps, records]) => toml::dated(document, stamps, records),
        (Format::Toml(Toml::Times), [value]) => Ok(toml::times(value)),
        (Format::Toml(Toml::String), [value, times, texts]) => toml::string(value, times, texts),
        (Format::Yaml(Yaml::Parse), [text]) => yaml::parse(text),
        (Format::Yaml(Yaml::String), [value]) => yaml::string(value),
        _ => unreachable!("a format's arguments are counted before it is called"),
    }
}
