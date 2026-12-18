use std::cell::Cell;

use crate::layout::{Counted, Heap};

pub(crate) const KINDS: usize = 15;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Made {
    List,
    String,
    Vector,
    Table,
    Set,
    Record,
    Fn,
    Stream,
    Bigint,
    Socket,
    Listener,
    Udp,
    Websocket,
    Reader,
    Process,
}

pub(crate) const NAMES: [&str; KINDS] = [
    "list",
    "string",
    "vector",
    "table",
    "set",
    "record",
    "fn",
    "stream",
    "bigint",
    "socket",
    "listener",
    "udp",
    "websocket",
    "reader",
    "process",
];

pub(crate) type Counts = [u32; 16];

thread_local! {
    static MADE: Cell<Counts> = const { Cell::new([0; 16]) };
}

#[inline(always)]
pub(crate) fn made(kind: Made) {
    MADE.with(|made| {
        let count = &made.as_array_of_cells()[kind as usize];
        count.set(count.get().wrapping_add(1));
    });
}

pub(crate) fn owned<T: Clone + Heap<Part: Clone>>(held: &mut Counted<T>, kind: Made) -> &mut Counted<T> {
    if Counted::get_mut(held).is_none() {
        made(kind);
        Counted::unshare(held);
    }
    held
}

pub(crate) fn counts() -> Counts {
    MADE.get()
}

pub(crate) fn total() -> u64 {
    MADE.get().iter().map(|&count| u64::from(count)).sum()
}

pub(crate) fn restore(counts: Counts) {
    MADE.set(counts);
}

pub(crate) fn since(seen: &mut Counts) -> Option<Counts> {
    let now = MADE.get();
    let (mut fresh, mut any) = ([0; 16], 0);
    for ((fresh, now), held) in fresh.iter_mut().zip(now).zip(*seen) {
        *fresh = now.wrapping_sub(held);
        any |= *fresh;
    }
    *seen = now;
    (any != 0).then_some(fresh)
}
