use std::mem;
use std::ops::Deref;

#[derive(Default)]
pub(crate) struct Buffer {
    bytes: Vec<u8>,
    passed: usize,
}

impl Deref for Buffer {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        &self.bytes[self.passed..]
    }
}

impl Buffer {
    pub(crate) fn add(&mut self, piece: &[u8]) {
        self.bytes.drain(..mem::take(&mut self.passed));
        self.bytes.extend_from_slice(piece);
    }

    pub(crate) fn pass(&mut self, count: usize) {
        self.passed += count;
    }
}

pub(crate) fn unended(mut line: Vec<u8>) -> Vec<u8> {
    if line.pop_if(|last| *last == b'\n').is_some() {
        line.pop_if(|last| *last == b'\r');
    }
    line
}
