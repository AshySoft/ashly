use std::{iter, mem};

const STRIDE: usize = 64;

#[derive(Clone)]
pub(crate) enum Text {
    Plain(String),
    Indexed(Box<Indexed>),
}

#[derive(Clone)]
pub(crate) struct Indexed {
    string: String,
    count: usize,
    marks: Vec<usize>,
}

const _: () = assert!(size_of::<Text>() == size_of::<String>());

impl Text {
    pub(crate) fn new(string: String) -> Self {
        Self::Plain(string)
    }

    #[inline]
    pub(crate) fn as_str(&self) -> &str {
        match self {
            Self::Plain(string) => string,
            Self::Indexed(indexed) => &indexed.string,
        }
    }

    #[inline]
    pub(crate) fn len(&self) -> usize {
        self.as_str().len()
    }

    #[inline]
    pub(crate) fn wants_index(&self) -> bool {
        matches!(self, Self::Plain(string) if string.len() >= STRIDE)
    }

    pub(crate) fn find(&mut self) {
        if let Self::Plain(string) = self
            && string.len() >= STRIDE
        {
            *self = Self::Indexed(Box::new(Indexed::new(mem::take(string))));
        }
    }

    pub(crate) fn push(&mut self, write: impl FnOnce(&mut String)) {
        match self {
            Self::Plain(string) => write(string),
            Self::Indexed(indexed) => {
                let from = indexed.string.len();
                write(&mut indexed.string);
                indexed.extend(from);
            }
        }
    }

    pub(crate) fn truncate(&mut self, length: usize) {
        match self {
            Self::Plain(string) => string.truncate(length),
            Self::Indexed(indexed) => indexed.truncate(length),
        }
    }

    #[inline]
    pub(crate) fn count(&self, length: usize) -> (usize, usize) {
        match self {
            Self::Plain(string) => (string[..length].chars().count(), length),
            Self::Indexed(indexed) => indexed.count(length),
        }
    }

    #[inline]
    pub(crate) fn start(&self, length: usize, position: usize) -> (Option<usize>, usize) {
        match self {
            Self::Plain(string) => {
                let found = starts(&string[..length]).nth(position);
                (found, found.unwrap_or(length))
            }
            Self::Indexed(indexed) => indexed.start(length, position),
        }
    }
}

impl Default for Text {
    fn default() -> Self {
        Self::new(String::new())
    }
}

impl Indexed {
    fn new(string: String) -> Self {
        let mut indexed = Self { string, count: 0, marks: Vec::new() };
        indexed.extend(0);
        indexed
    }

    fn is_ascii(&self) -> bool {
        self.count == self.string.len()
    }

    fn extend(&mut self, from: usize) {
        if self.count == from {
            if self.string[from..].is_ascii() {
                self.count = self.string.len();
                return;
            }
            self.marks = (STRIDE..from).step_by(STRIDE).collect();
        }
        for (at, &byte) in self.string.as_bytes().iter().enumerate().skip(from) {
            if is_continuation(byte) {
                continue;
            }
            if self.count > 0 && self.count.is_multiple_of(STRIDE) {
                self.marks.push(at);
            }
            self.count += 1;
        }
    }

    fn truncate(&mut self, length: usize) {
        let ascii = self.is_ascii();
        self.string.truncate(length);
        if ascii {
            self.count = length;
            return;
        }
        self.marks.truncate(self.marks.partition_point(|&mark| mark < length));
        let start = self.marks.last().copied().unwrap_or(0);
        self.count = self.marks.len() * STRIDE + self.string[start..].chars().count();
        if self.is_ascii() {
            self.marks = Vec::new();
        }
    }

    fn count(&self, length: usize) -> (usize, usize) {
        if self.is_ascii() {
            return (length, 0);
        }
        let kept = self.marks.partition_point(|&mark| mark <= length);
        let start = if kept == 0 { 0 } else { self.marks[kept - 1] };
        (kept * STRIDE + self.string[start..length].chars().count(), length - start)
    }

    fn start(&self, length: usize, position: usize) -> (Option<usize>, usize) {
        if self.is_ascii() {
            return ((position <= length).then_some(position), 0);
        }
        let kept = position / STRIDE;
        let start = match kept {
            0 => 0,
            _ => match self.marks.get(kept - 1) {
                Some(&mark) if mark <= length => mark,
                _ => return (None, 0),
            },
        };
        let found = starts(&self.string[start..length]).nth(position % STRIDE).map(|at| start + at);
        (found, found.unwrap_or(length) - start)
    }
}

fn starts(text: &str) -> impl Iterator<Item = usize> {
    text.char_indices().map(|(at, _)| at).chain(iter::once(text.len()))
}

fn is_continuation(byte: u8) -> bool {
    byte & 0xC0 == 0x80
}
