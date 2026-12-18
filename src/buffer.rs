use std::mem;
use std::ops::Deref;

use crate::builtins::equal;
use crate::error::Fault;
use crate::layout::Array;
use crate::value::Value;
use crate::writing::data_of;

#[derive(Default)]
#[repr(C)]
pub struct Buffer {
    bytes: Array<u8>,
    passed: usize,
    searched: usize,
}

impl Deref for Buffer {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        &self.bytes[self.passed..]
    }
}

impl Buffer {
    #[must_use]
    pub const fn new() -> Self {
        Self { bytes: Array::new(), passed: 0, searched: 0 }
    }

    fn room(&mut self) {
        if self.passed >= self.len() {
            self.bytes.edit().drain(..mem::take(&mut self.passed));
        }
    }

    pub fn add(&mut self, piece: &[u8]) {
        self.room();
        self.bytes.edit().extend_from_slice(piece);
    }

    pub(crate) fn feed(&mut self, chunk: &Value, end: &Value) -> Result<bool, Fault> {
        let ended = equal(chunk, end)?;
        if !ended {
            for piece in data_of(chunk)?.pieces() {
                self.add(piece);
            }
        }
        Ok(ended)
    }

    pub fn fill<E>(&mut self, most: usize, read: impl FnOnce(&mut [u8]) -> Result<usize, E>) -> Result<usize, E> {
        self.room();
        let start = self.bytes.len();
        self.bytes.edit().resize(start + most, 0);
        let read = read(&mut self.bytes[start..]);
        self.bytes.edit().truncate(start + read.as_ref().copied().unwrap_or_default());
        read
    }

    pub fn line(&mut self, most: usize, ends: impl Fn(&[u8]) -> bool) -> Option<usize> {
        let within = &self[..self.len().min(most)];
        let end = (self.searched..within.len()).find(|&at| within[at] == b'\n' && ends(&within[..at]));
        self.searched = end.unwrap_or(within.len());
        end.map(|end| end + 1)
    }

    pub fn read_line<E>(
        &mut self,
        piece: usize,
        mut read: impl FnMut(&mut [u8]) -> Result<usize, E>,
    ) -> Result<Vec<u8>, E> {
        loop {
            if let Some(end) = self.line(usize::MAX, |_| true) {
                return Ok(self.take(end));
            }
            if self.fill(piece, &mut read)? == 0 {
                return Ok(self.rest());
            }
        }
    }

    pub fn pass(&mut self, count: usize) {
        self.passed += count;
        self.searched = 0;
    }

    pub fn take(&mut self, count: usize) -> Vec<u8> {
        let taken = self[..count].to_vec();
        self.pass(count);
        taken
    }

    pub fn rest(&mut self) -> Vec<u8> {
        let Self { bytes, passed, .. } = mem::take(self);
        let mut bytes = bytes.into_vec();
        bytes.drain(..passed);
        bytes
    }
}

pub(crate) fn unended(mut line: Vec<u8>) -> Vec<u8> {
    if line.pop_if(|last| *last == b'\n').is_some() {
        line.pop_if(|last| *last == b'\r');
    }
    line
}

#[cfg(test)]
mod tests {
    use super::Buffer;

    fn line(buffer: &mut Buffer) -> Option<Vec<u8>> {
        buffer.line(usize::MAX, |_| true).map(|end| buffer.take(end))
    }

    #[test]
    fn a_piece_is_given_without_moving_the_bytes_after_it() {
        let mut buffer = Buffer::default();
        buffer.add(b"one\ntwo\nthree\nfour");
        let start = buffer.as_ptr() as usize;
        assert_eq!(line(&mut buffer).unwrap(), b"one\n");
        assert_eq!(buffer.take(2), b"tw");
        buffer.pass(2);
        assert_eq!(buffer.as_ptr() as usize - start, 8);
        assert_eq!(&buffer[..], b"three\nfour");
        assert_eq!(buffer.rest(), b"three\nfour");
        assert!(buffer.is_empty());
    }

    #[test]
    fn bytes_given_make_room_only_once_they_are_as_many_as_those_held() {
        let mut buffer = Buffer::default();
        buffer.add(&[1; 109]);
        for given in 1..10 {
            buffer.pass(1);
            buffer.add(b"");
            assert_eq!(buffer.passed, given);
        }
        for round in 0..1000 {
            buffer.add(&[2; 10]);
            buffer.pass(10);
            assert_eq!(buffer.len(), 100);
            assert!(buffer.bytes.len() <= 210, "{round} {}", buffer.bytes.len());
        }
    }

    #[test]
    fn a_line_is_searched_for_on_from_where_the_bytes_ran_out_and_anew_once_some_are_given() {
        let mut buffer = Buffer::default();
        buffer.add(b"past");
        assert_eq!(line(&mut buffer), None);
        buffer.bytes[0] = b'\n';
        buffer.add(b" it\nnow\nnext");
        assert_eq!(buffer.line(usize::MAX, |_| true), Some(8));
        assert_eq!(line(&mut buffer).unwrap(), b"\nast it\n");
        assert_eq!(line(&mut buffer).unwrap(), b"now\n");
        assert_eq!(line(&mut buffer), None);
        buffer.pass(3);
        buffer.add(b"\n");
        assert_eq!(line(&mut buffer).unwrap(), b"t\n");
    }

    #[test]
    fn a_read_that_fails_leaves_the_bytes_held_and_one_that_works_adds_its_count() {
        let mut buffer = Buffer::default();
        buffer.add(b"held");
        assert_eq!(buffer.fill(8, |_| Err::<usize, _>("cut")), Err("cut"));
        assert_eq!(&buffer[..], b"held");
        let more = |room: &mut [u8]| {
            assert_eq!(room.len(), 8);
            room[..3].copy_from_slice(b"+me");
            Ok::<_, ()>(3)
        };
        assert_eq!(buffer.fill(8, more), Ok(3));
        assert_eq!(&buffer[..], b"held+me");
    }
}
