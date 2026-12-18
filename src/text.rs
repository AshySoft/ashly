use std::iter;

use crate::layout::{Counted, Heap, Kind, Words};

const STRIDE: usize = 64;

#[derive(Clone, Default)]
#[repr(C)]
pub(crate) struct Text {
    words: Words,
    index: Option<Counted<Index>>,
}

#[derive(Clone, Copy)]
#[repr(C)]
struct Index {
    count: usize,
    marked: usize,
}

impl Heap for Index {
    const KIND: Kind = Kind::Index;
    type Part = usize;
}

impl Text {
    pub(crate) fn new(string: String) -> Self {
        Self { words: Words::from(string), index: None }
    }

    #[inline]
    pub(crate) fn as_str(&self) -> &str {
        &self.words
    }

    #[inline]
    pub(crate) fn len(&self) -> usize {
        self.words.len()
    }

    #[inline]
    pub(crate) fn wants_index(&self) -> bool {
        self.index.is_none() && self.len() >= STRIDE
    }

    pub(crate) fn find(&mut self) {
        if self.wants_index() {
            let mut index = Counted::made(Index { count: 0, marked: 0 }, [], &[]);
            index.extend(&self.words, 0);
            self.index = Some(index);
        }
    }

    pub(crate) fn push(&mut self, write: impl FnOnce(&mut String)) {
        let from = self.len();
        write(&mut self.words.edit());
        if let Some(index) = &mut self.index {
            index.extend(&self.words, from);
        }
    }

    pub(crate) fn truncate(&mut self, length: usize) {
        if let Some(index) = &mut self.index {
            index.truncate(&self.words, length);
        }
        self.words.edit().truncate(length);
    }

    #[inline]
    pub(crate) fn count(&self, length: usize) -> usize {
        match &self.index {
            None => self.words[..length].chars().count(),
            Some(index) => index.chars(&self.words, length),
        }
    }

    #[inline]
    pub(crate) fn start(&self, length: usize, position: usize) -> Option<usize> {
        match &self.index {
            None => starts(&self.words[..length]).nth(position),
            Some(index) => index.start(&self.words, length, position),
        }
    }
}

impl Counted<Index> {
    fn marks(&self) -> &[usize] {
        &Self::parts(self)[..self.marked]
    }

    fn extend(&mut self, text: &str, from: usize) {
        let mut count = self.count;
        let mut added = Vec::new();
        if count == from {
            if text[from..].is_ascii() {
                Self::make_mut(self).count = text.len();
                return;
            }
            added.extend((STRIDE..from).step_by(STRIDE));
        }
        for (at, &byte) in text.as_bytes().iter().enumerate().skip(from) {
            if is_continuation(byte) {
                continue;
            }
            if count > 0 && count.is_multiple_of(STRIDE) {
                added.push(at);
            }
            count += 1;
        }
        let (kept, marked) = (self.marked, self.marked + added.len());
        let room = Self::parts(self).len();
        if marked > room {
            let mut marks = Vec::with_capacity(marked.max(2 * room));
            marks.extend(self.marks().iter().chain(&added));
            marks.resize(marks.capacity(), 0);
            *self = Self::made(Index { count, marked }, marks, &[]);
            return;
        }
        Self::unshare(self);
        Self::parts_mut(self).expect("an index held once")[kept..marked].copy_from_slice(&added);
        *Self::get_mut(self).expect("an index held once") = Index { count, marked };
    }

    fn truncate(&mut self, text: &str, length: usize) {
        if self.count == text.len() {
            Self::make_mut(self).count = length;
            return;
        }
        let kept = self.marks().partition_point(|&mark| mark < length);
        let start = if kept == 0 { 0 } else { self.marks()[kept - 1] };
        let count = kept * STRIDE + text[start..length].chars().count();
        *Self::make_mut(self) = Index { count, marked: if count == length { 0 } else { kept } };
    }

    fn chars(&self, text: &str, length: usize) -> usize {
        if self.count == text.len() {
            return length;
        }
        let kept = self.marks().partition_point(|&mark| mark <= length);
        let start = if kept == 0 { 0 } else { self.marks()[kept - 1] };
        kept * STRIDE + text[start..length].chars().count()
    }

    fn start(&self, text: &str, length: usize, position: usize) -> Option<usize> {
        if self.count == text.len() {
            return (position <= length).then_some(position);
        }
        let kept = position / STRIDE;
        let start = match kept {
            0 => 0,
            _ => match self.marks().get(kept - 1) {
                Some(&mark) if mark <= length => mark,
                _ => return None,
            },
        };
        starts(&text[start..length]).nth(position % STRIDE).map(|at| start + at)
    }
}

pub(crate) fn starts(text: &str) -> impl Iterator<Item = usize> {
    text.char_indices().map(|(at, _)| at).chain(iter::once(text.len()))
}

fn is_continuation(byte: u8) -> bool {
    byte & 0xC0 == 0x80
}
