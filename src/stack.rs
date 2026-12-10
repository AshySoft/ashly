use std::mem;
use std::ops::{Deref, DerefMut};

use crate::value::Value;

const ROOM: usize = 64;
pub(crate) const WINDOW: usize = 1 << 16;

pub(crate) type Window = [Value; WINDOW];

#[derive(Default)]
pub(crate) struct Stack {
    pub(crate) slots: Vec<Value>,
    pub(crate) top: usize,
    extent: usize,
    pub(crate) ground: usize,
}

pub(crate) struct Raised {
    top: usize,
    extent: usize,
    ground: usize,
}

pub(crate) struct Taken<'a> {
    values: &'a mut [Value],
}

impl Stack {
    #[inline]
    pub(crate) fn place(&mut self, value: Value) {
        mem::forget(mem::replace(&mut self.slots[self.top], value));
        self.top += 1;
    }

    pub(crate) fn push(&mut self, value: Value) {
        let Some(slot) = self.slots.get_mut(self.top) else { return self.push_grown(value) };
        mem::forget(mem::replace(slot, value));
        self.top += 1;
    }

    #[cold]
    #[inline(never)]
    fn push_grown(&mut self, value: Value) {
        self.reserve(1);
        self.place(value);
    }

    #[inline]
    pub(crate) fn pop(&mut self) -> Value {
        self.top -= 1;
        mem::replace(&mut self.slots[self.top], Value::Empty)
    }

    #[inline]
    pub(crate) fn reserve(&mut self, more: usize) {
        if self.slots.len() - self.top < more {
            self.grow(self.top + more);
        }
    }

    #[cold]
    fn grow(&mut self, length: usize) {
        let length = (length + ROOM).max(self.slots.len() * 2);
        self.slots.resize(length, Value::Empty);
    }

    #[inline]
    pub(crate) fn ensure(&mut self, base: usize, used: usize) {
        if self.slots.len() < base + WINDOW {
            self.grow(base + WINDOW);
        }
        self.extent = self.extent.max(base + used);
    }

    #[inline]
    pub(crate) fn window(&mut self, base: usize) -> &mut Window {
        (&mut self.slots[base..base + WINDOW]).try_into().expect("a frame has its window")
    }

    pub(crate) fn raise(&mut self, used: usize) -> Raised {
        let raised = Raised { top: self.top, extent: self.extent, ground: self.ground };
        self.ground = self.top.max(used);
        (self.top, self.extent) = (self.ground, self.ground);
        raised
    }

    pub(crate) fn lower(&mut self, Raised { top, extent, ground }: Raised) {
        (self.top, self.extent, self.ground) = (top, extent, ground);
    }

    pub(crate) fn clear(&mut self) {
        let extent = self.extent.max(self.top).min(self.slots.len());
        for value in self.slots.get_mut(self.ground..extent).into_iter().flatten() {
            mem::replace(value, Value::Empty).release();
        }
        (self.top, self.extent) = (self.ground, self.ground);
    }

    pub(crate) fn clear_above(&mut self, from: usize, used: usize) {
        let extent = self.extent.max(self.top).min(self.slots.len()).min(used.max(self.top));
        for value in self.slots.get_mut(from..extent).into_iter().flatten() {
            mem::replace(value, Value::Empty).release();
        }
        self.top = from;
    }

    #[inline]
    pub(crate) fn truncate(&mut self, length: usize) {
        while self.top > length {
            self.pop().release();
        }
    }

    pub(crate) fn extend(&mut self, values: impl IntoIterator<Item = Value>) {
        for value in values {
            self.push(value);
        }
    }

    pub(crate) fn move_into(&mut self, from: usize, into: &mut Vec<Value>) {
        let top = mem::replace(&mut self.top, from);
        into.extend(self.slots[from..top].iter_mut().map(|value| mem::replace(value, Value::Empty)));
    }

    pub(crate) fn take_from(&mut self, from: usize) -> Taken<'_> {
        let top = mem::replace(&mut self.top, from);
        Taken { values: &mut self.slots[from..top] }
    }
}

impl Iterator for Taken<'_> {
    type Item = Value;

    fn next(&mut self) -> Option<Value> {
        let (first, rest) = mem::take(&mut self.values).split_first_mut()?;
        self.values = rest;
        Some(mem::replace(first, Value::Empty))
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        (self.values.len(), Some(self.values.len()))
    }
}

impl DoubleEndedIterator for Taken<'_> {
    fn next_back(&mut self) -> Option<Value> {
        let (last, rest) = mem::take(&mut self.values).split_last_mut()?;
        self.values = rest;
        Some(mem::replace(last, Value::Empty))
    }
}

impl ExactSizeIterator for Taken<'_> {}

impl Drop for Taken<'_> {
    fn drop(&mut self) {
        self.values.fill(Value::Empty);
    }
}

impl Deref for Stack {
    type Target = [Value];

    #[inline]
    fn deref(&self) -> &[Value] {
        &self.slots[..self.top]
    }
}

impl DerefMut for Stack {
    #[inline]
    fn deref_mut(&mut self) -> &mut [Value] {
        &mut self.slots[..self.top]
    }
}
