use std::collections::{HashMap, VecDeque};
use std::rc::Rc;

use fancy_regex::{Captures, CompileError, Error as Refusal, Regex, RegexBuilder, RuntimeError};

use crate::error::Fault;
use crate::printer::culprit;
use crate::table::Table;
use crate::value::{Symbols, Value};

const KEPT: usize = 64;
const BACKTRACK_LIMIT: usize = 10_000_000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Scan {
    Find,
    FindAll,
    Split,
    Escape,
}

#[derive(Default)]
pub(crate) struct Patterns {
    compiled: HashMap<Rc<str>, Regex>,
    order: VecDeque<Rc<str>>,
}

impl Patterns {
    pub(crate) fn compute(&mut self, scan: Scan, arguments: &[Value], symbols: &mut Symbols) -> Result<Value, Fault> {
        match (scan, arguments) {
            (Scan::Escape, [text]) => Ok(Value::String(Rc::new(fancy_regex::escape(text_of(text)?).into_owned()))),
            (Scan::Find, [text, pattern]) => {
                let text = text_of(text)?;
                let regex = self.compiled(pattern)?;
                match regex.captures(text).map_err(|refusal| refused(&refusal, pattern))? {
                    Some(captures) => {
                        let start = text[..captures.get(0).map_or(0, |whole| whole.start())].chars().count();
                        Ok(matched(&captures, start, symbols))
                    }
                    None => Ok(Value::False),
                }
            }
            (Scan::FindAll, [text, pattern]) => {
                let text = text_of(text)?;
                let regex = self.compiled(pattern)?;
                let (mut byte, mut character, mut matches) = (0, 0, Vec::new());
                for captures in regex.captures_iter(text) {
                    let captures = captures.map_err(|refusal| refused(&refusal, pattern))?;
                    let whole = captures.get(0).expect("a match has its whole text");
                    let start = character + text[byte..whole.start()].chars().count();
                    (byte, character) = (whole.end(), start + whole.as_str().chars().count());
                    matches.push(matched(&captures, start, symbols));
                }
                Ok(Value::listed(matches))
            }
            (Scan::Split, [text, pattern]) => {
                let text = text_of(text)?;
                let regex = self.compiled(pattern)?;
                let parts = regex.split(text).map(|part| {
                    part.map(|part| Value::String(Rc::new(part.to_owned())))
                        .map_err(|refusal| refused(&refusal, pattern))
                });
                Ok(Value::listed(parts.collect::<Result<Vec<_>, _>>()?))
            }
            _ => unreachable!("a regex built-in takes its count"),
        }
    }

    #[cfg(test)]
    pub(crate) fn kept(&self) -> usize {
        self.order.len()
    }

    #[cfg(test)]
    pub(crate) fn keeps(&self, pattern: &str) -> bool {
        self.compiled.contains_key(pattern)
    }

    fn compiled(&mut self, pattern: &Value) -> Result<&Regex, Fault> {
        let text = text_of(pattern)?;
        if !self.compiled.contains_key(text) {
            let regex = RegexBuilder::new(text)
                .backtrack_limit(BACKTRACK_LIMIT)
                .build()
                .map_err(|refusal| refused(&refusal, pattern))?;
            if self.order.len() == KEPT
                && let Some(oldest) = self.order.pop_front()
            {
                self.compiled.remove(&oldest);
            }
            let key: Rc<str> = text.into();
            self.order.push_back(Rc::clone(&key));
            self.compiled.insert(key, regex);
        }
        Ok(&self.compiled[text])
    }
}

fn text_of(value: &Value) -> Result<&str, Fault> {
    match value {
        Value::String(text) => Ok(text),
        _ => Err(Fault::NotAString(culprit(value))),
    }
}

fn matched(captures: &Captures<str>, start: usize, symbols: &mut Symbols) -> Value {
    let whole = captures.get(0).expect("a match has its whole text").as_str();
    let text = |part: &str| Value::String(Rc::new(part.to_owned()));
    let groups = (1..captures.len()).map(|group| captures.get(group).map_or(Value::False, |part| text(part.as_str())));
    let end = start + whole.chars().count();
    let position = |at: usize| Value::Integer(i64::try_from(at).expect("a string's length fits an int64"));
    let mut table = Table::sized(4);
    let entries = [
        ("text", text(whole)),
        ("start", position(start)),
        ("end", position(end)),
        ("groups", Value::listed(groups.collect::<Vec<_>>())),
    ];
    for (key, value) in entries {
        table.insert(Value::Keyword(symbols.keyword(key)), value).expect("a keyword is a key");
    }
    Value::Table(Rc::new(table))
}

fn refused(refusal: &Refusal, pattern: &Value) -> Fault {
    if let Refusal::RuntimeError(RuntimeError::BacktrackLimitExceeded) = refusal {
        return Fault::Backtracks(culprit(pattern));
    }
    let reason = match refusal {
        Refusal::ParseError(_, parse) => parse.to_string(),
        Refusal::CompileError(compile) => match &**compile {
            CompileError::InnerError(inner) => deepest(inner),
            other => other.to_string(),
        },
        other => other.to_string(),
    };
    let last = reason.lines().last().unwrap_or_default().trim();
    let last = last.strip_prefix("error: ").unwrap_or(last);
    let mut characters = last.chars();
    let reason: String = match characters.next() {
        Some(first) if !last.starts_with("Unicode") => first.to_lowercase().chain(characters).collect(),
        _ => last.to_owned(),
    };
    Fault::NotAPattern(culprit(pattern), reason)
}

fn deepest(error: &dyn std::error::Error) -> String {
    let mut at = error;
    while let Some(source) = at.source() {
        at = source;
    }
    at.to_string()
}
