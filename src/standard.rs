use std::io::{self, BufRead};
use std::sync::atomic::{AtomicBool, Ordering};

use crate::builtins::truth;
use crate::error::Fault;
use crate::numbers::whole;
use crate::printer::culprit;
use crate::value::Value;
use crate::vector::{Element, Item, Vector};

const INPUT: &str = "standard input";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StandardStream {
    Input,
    Output,
    Error,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Terminal {
    pub width: Option<usize>,
}

pub trait Input {
    fn line(&mut self, into: &mut Vec<u8>) -> io::Result<usize>;

    fn rest(&mut self, into: &mut Vec<u8>) -> io::Result<usize>;
}

impl<R: BufRead> Input for R {
    fn line(&mut self, into: &mut Vec<u8>) -> io::Result<usize> {
        self.read_until(b'\n', into)
    }

    fn rest(&mut self, into: &mut Vec<u8>) -> io::Result<usize> {
        self.read_to_end(into)
    }
}

pub(crate) type Terminals = Box<dyn Fn(StandardStream) -> Option<Terminal>>;

pub(crate) fn line(input: Option<&mut Box<dyn Input>>, end: &Value, stop: &AtomicBool) -> Result<Value, Fault> {
    let input = input.ok_or(Fault::NoInput)?;
    let mut bytes = Vec::new();
    if input.line(&mut bytes).map_err(|error| cannot_read(error, stop))? == 0 {
        return Ok(end.clone());
    }
    if bytes.pop_if(|last| *last == b'\n').is_some() {
        bytes.pop_if(|last| *last == b'\r');
    }
    match String::from_utf8(bytes) {
        Ok(line) => Ok(Value::string(line)),
        Err(error) => Err(Fault::NotText(culprit(bytes_of(&error.into_bytes())))),
    }
}

pub(crate) fn rest(input: Option<&mut Box<dyn Input>>, stop: &AtomicBool) -> Result<Value, Fault> {
    let input = input.ok_or(Fault::NoInput)?;
    let mut bytes = Vec::new();
    input.rest(&mut bytes).map_err(|error| cannot_read(error, stop))?;
    Ok(bytes_of(&bytes))
}

pub(crate) fn is_terminal(terminals: Option<&Terminals>, stream: &Value) -> Result<Value, Fault> {
    let standard = match stream {
        Value::Keyword(name) if name.name() == "input" => StandardStream::Input,
        Value::Keyword(name) if name.name() == "output" => StandardStream::Output,
        Value::Keyword(name) if name.name() == "error" => StandardStream::Error,
        _ => return Err(Fault::NotAStandardStream(culprit(stream))),
    };
    Ok(truth(terminals.and_then(|answer| answer(standard)).is_some()))
}

pub(crate) fn width(terminals: Option<&Terminals>, stream: &Value) -> Result<Value, Fault> {
    let standard = match stream {
        Value::Keyword(name) if name.name() == "output" => StandardStream::Output,
        Value::Keyword(name) if name.name() == "error" => StandardStream::Error,
        _ => return Err(Fault::NotAWrittenStream(culprit(stream))),
    };
    let width = terminals.and_then(|answer| answer(standard)).and_then(|terminal| terminal.width);
    Ok(width
        .filter(|&width| width > 0)
        .map_or(Value::False, |width| Value::Integer(width.try_into().unwrap_or(i64::MAX))))
}

pub(crate) fn exit(status: &Value) -> Fault {
    match whole(status).map(u8::try_from) {
        Ok(Ok(status)) => Fault::Exit(status),
        Ok(Err(_)) => Fault::NotAStatus(culprit(status)),
        Err(fault) => fault,
    }
}

fn bytes_of(bytes: &[u8]) -> Value {
    Value::vector(Vector::of_bytes(&Item::Number(Element::Uint8), bytes))
}

fn cannot_read(error: io::Error, stop: &AtomicBool) -> Fault {
    if stop.swap(false, Ordering::Relaxed) {
        return Fault::Stopped;
    }
    Fault::CannotRead(INPUT.to_owned(), error)
}
