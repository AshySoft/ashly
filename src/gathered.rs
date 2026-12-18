use crate::builtins::equal;
use crate::error::Fault;
use crate::layout::Array;
use crate::value::Value;
use crate::writing::data_of;

pub(crate) enum Fail {
    Short,
    Bad(usize),
    Fault(Fault),
}

#[derive(Clone, Copy)]
#[repr(C)]
pub(crate) struct Place {
    pub(crate) line: u64,
    pub(crate) column: u64,
}

pub(crate) enum Next {
    Value(Value),
    End,
    Need,
}

#[repr(C)]
pub(crate) struct Gathered {
    buffer: Array<u8>,
    at: usize,
    ended: bool,
    wanted: usize,
    place: Place,
}

pub(crate) struct Text<'a> {
    pub(crate) bytes: &'a [u8],
    pub(crate) at: usize,
    pub(crate) complete: bool,
    pub(crate) place: Place,
}

impl Place {
    pub(crate) const START: Self = Self { line: 1, column: 0 };

    pub(crate) fn after(self, bytes: &[u8]) -> Self {
        let characters = |bytes: &[u8]| bytes.iter().filter(|&&byte| byte & 0xc0 != 0x80).count() as u64;
        match bytes.iter().rposition(|&byte| byte == b'\n') {
            Some(last) => {
                let lines = bytes.iter().filter(|&&byte| byte == b'\n').count() as u64;
                Self { line: self.line + lines, column: characters(&bytes[last + 1..]) }
            }
            None => Self { line: self.line, column: self.column + characters(bytes) },
        }
    }
}

pub(crate) fn failed(fail: Fail, start: Place, bytes: &[u8], bad: fn(u64, u64) -> Fault) -> Fault {
    match fail {
        Fail::Bad(at) => {
            let place = start.after(&bytes[..at]);
            bad(place.line, place.column + 1)
        }
        Fail::Fault(fault) => fault,
        Fail::Short => unreachable!("a complete text never runs short"),
    }
}

impl Gathered {
    pub(crate) fn new() -> Self {
        Self { buffer: Array::new(), at: 0, ended: false, wanted: 0, place: Place::START }
    }

    pub(crate) fn next(
        &mut self,
        mut step: impl FnMut(&mut Text<'_>) -> Result<Option<Next>, Fail>,
        bad: fn(u64, u64) -> Fault,
    ) -> Result<Next, Fault> {
        let held = self.buffer.len() - self.at;
        if !self.ended && held < self.wanted {
            return Ok(Next::Need);
        }
        loop {
            let mut text = Text { bytes: &self.buffer, at: self.at, complete: self.ended, place: self.place };
            match step(&mut text) {
                Ok(None) => self.at = text.at,
                Ok(Some(next)) => {
                    self.at = text.at;
                    self.wanted = 0;
                    return Ok(next);
                }
                Err(Fail::Short) => {
                    let held = self.buffer.len() - self.at;
                    self.wanted = (2 * held).max(held + 1);
                    return Ok(Next::Need);
                }
                Err(fail) => return Err(failed(fail, self.place, &self.buffer, bad)),
            }
        }
    }

    pub(crate) fn feed(&mut self, chunk: &Value, end: &Value) -> Result<(), Fault> {
        if equal(chunk, end)? {
            self.ended = true;
            return Ok(());
        }
        let held = data_of(chunk)?;
        let pieces = held.pieces();
        if self.at > 0 && self.at >= self.buffer.len() / 2 {
            self.place = self.place.after(&self.buffer[..self.at]);
            self.buffer.edit().drain(..self.at);
            self.at = 0;
        }
        let mut buffer = self.buffer.edit();
        for piece in pieces {
            buffer.extend_from_slice(piece);
        }
        Ok(())
    }
}
