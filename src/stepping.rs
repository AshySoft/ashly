#![expect(clippy::disallowed_methods, reason = "the checked ways of stepping wrap the unchecked ones")]

use std::cell::{Cell, RefCell};
use std::ops::ControlFlow;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::analyzer;
use crate::error::Fault;
use crate::printer::culprit;
use crate::table::{Entries, Table};
use crate::value::Value;
use crate::vector::Vector;

const INTERVAL: u32 = 1_024;

thread_local! {
    static STOP: RefCell<Option<Arc<AtomicBool>>> = const { RefCell::new(None) };
    static LEFT: Cell<u32> = const { Cell::new(INTERVAL) };
}

#[derive(Debug)]
pub(crate) struct Stopped;

impl From<Stopped> for Fault {
    fn from(_: Stopped) -> Self {
        Self::Stopped
    }
}

pub(crate) struct Watching {
    outer: Option<Arc<AtomicBool>>,
}

impl Watching {
    pub(crate) fn new(stop: &Arc<AtomicBool>) -> Self {
        Self { outer: STOP.replace(Some(Arc::clone(stop))) }
    }
}

impl Drop for Watching {
    fn drop(&mut self) {
        STOP.set(self.outer.take());
    }
}

pub(crate) struct Countdown(u32);

impl Countdown {
    #[inline]
    pub(crate) fn new() -> Self {
        Self(LEFT.get())
    }

    #[inline]
    pub(crate) fn turn(&mut self) -> Result<(), Stopped> {
        if self.0 > 0 {
            self.0 -= 1;
            return Ok(());
        }
        self.0 = INTERVAL;
        looked()
    }
}

impl Drop for Countdown {
    #[inline]
    fn drop(&mut self) {
        LEFT.set(self.0);
    }
}

#[cold]
#[inline(never)]
fn looked() -> Result<(), Stopped> {
    let stopped = STOP.with_borrow(|stop| stop.as_ref().is_some_and(|stop| stop.load(Ordering::Relaxed)));
    if stopped { Err(Stopped) } else { Ok(()) }
}

pub(crate) struct Stepped<I> {
    items: I,
    countdown: Countdown,
}

impl<I> Stepped<I> {
    fn new(items: I) -> Self {
        Self { items, countdown: Countdown::new() }
    }
}

impl<I: Iterator> Iterator for Stepped<I> {
    type Item = Result<I::Item, Stopped>;

    #[inline(always)]
    fn next(&mut self) -> Option<Self::Item> {
        if let Err(stopped) = self.countdown.turn() {
            return Some(Err(stopped));
        }
        self.items.next().map(Ok)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.items.size_hint()
    }
}

impl<I: Iterator> Stepped<I> {
    pub(crate) fn folded<B>(self, start: B, fold: impl FnMut(B, I::Item) -> B) -> Result<B, Stopped> {
        let Self { items, mut countdown } = self;
        let mut going = Ok(());
        let folded = items
            .take_while(|_| {
                going = countdown.turn();
                going.is_ok()
            })
            .fold(start, fold);
        going.map(|()| folded)
    }

    pub(crate) fn counted(self) -> Result<usize, Stopped> {
        self.folded(0, |counted, _| counted + 1)
    }
}

impl<'a, I: Iterator<Item = &'a Value>> Stepped<I> {
    pub(crate) fn owned(self) -> Result<Vec<Value>, Stopped> {
        self.folded(Vec::new(), |mut owned, item| {
            owned.push(item.clone());
            owned
        })
    }
}

pub(crate) fn any<'a, E: From<Stopped>>(
    items: impl Iterator<Item = Result<&'a Value, Stopped>>,
    test: impl Fn(&Value) -> Result<bool, E>,
) -> Result<bool, E> {
    for item in items {
        if test(item?)? {
            return Ok(true);
        }
    }
    Ok(false)
}

pub(crate) fn items(list: &Value) -> Stepped<impl Iterator<Item = &Value>> {
    Stepped::new(analyzer::items(list))
}

pub(crate) fn each<E: From<Stopped>>(
    vector: &Vector,
    mut found: impl FnMut(&Value) -> Result<bool, E>,
) -> Result<bool, E> {
    let mut countdown = Countdown::new();
    let mut step = |value: &Value| {
        if let Err(stopped) = countdown.turn() {
            return ControlFlow::Break(Err(stopped.into()));
        }
        match found(value) {
            Ok(false) => ControlFlow::Continue(()),
            Ok(true) => ControlFlow::Break(Ok(())),
            Err(fault) => ControlFlow::Break(Err(fault)),
        }
    };
    let flow = match vector.slots() {
        Some(mut slots) => slots.try_for_each(&mut step),
        None => vector.values().try_for_each(|value| step(&value)),
    };
    match flow {
        ControlFlow::Continue(()) => Ok(false),
        ControlFlow::Break(Ok(())) => Ok(true),
        ControlFlow::Break(Err(fault)) => Err(fault),
    }
}

pub(crate) fn values(vector: &Vector) -> Result<Vec<Value>, Stopped> {
    let mut values = Vec::with_capacity(vector.length());
    each(vector, |value| {
        values.push(value.clone());
        Ok::<_, Stopped>(false)
    })?;
    Ok(values)
}

pub(crate) fn entries(table: &Table) -> Stepped<Entries<'_>> {
    Stepped::new(table.entries())
}

pub(crate) fn keys(table: &Table) -> Stepped<impl Iterator<Item = &Value>> {
    Stepped::new(table.keys())
}

pub(crate) fn table_values(table: &Table) -> Stepped<impl Iterator<Item = &Value>> {
    Stepped::new(table.values())
}

pub(crate) fn flattened(table: &Table) -> Result<Vec<Value>, Stopped> {
    let mut flat = Vec::with_capacity(table.length() * 2);
    for entry in entries(table) {
        let (key, value) = entry?;
        flat.extend([key.clone(), value.clone()]);
    }
    Ok(flat)
}

pub(crate) fn spread(value: &Value) -> Result<Vec<Value>, Fault> {
    match value {
        Value::Cons(_) | Value::Empty => Ok(items(value).owned()?),
        Value::Vector(stamp, vector) => Ok(values(&vector.at(*stamp))?),
        Value::Table(stamp, table) => Ok(flattened(&table.at(*stamp))?),
        Value::Set(stamp, set) => Ok(keys(&set.at(*stamp)).owned()?),
        other => Err(Fault::HoldsNothing(culprit(other))),
    }
}
