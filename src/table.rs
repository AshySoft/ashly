#![expect(
    clippy::disallowed_methods,
    reason = "a table's own code goes over its entries, and built-ins step through them by stepping"
)]

use std::{mem, slice};

use num_bigint::Sign;

use crate::builtins::equal_atoms;
use crate::error::{Fault, Position};
use crate::hash::{self, mix};
use crate::layout::{Array, Counted, Heap, Kind, Maybe};
use crate::numbers::exact;
use crate::printer::culprit;
use crate::value::{Pending, Value, dismantle, set_aside_pair};

const MOST_FLAT: usize = 16;
const REPLACED: u64 = u64::MAX;
const REMOVED: u64 = u64::MAX - 1;

#[derive(Clone, Default)]
#[repr(C)]
pub struct Table {
    pub(crate) position: Maybe<Position>,
    pub(crate) body: Body,
}

#[derive(Clone)]
#[repr(u8)]
pub(crate) enum Body {
    Flat(Array<Pair>),
    Ordered(Ordered),
}

#[derive(Clone)]
#[repr(C)]
pub(crate) struct Pair {
    pub(crate) key: Value,
    pub(crate) value: Value,
}

#[derive(Clone)]
#[repr(C)]
pub(crate) struct Ordered {
    storage: Counted<Storage>,
    delta: Option<Box<Delta>>,
}

#[derive(Clone, Default)]
#[repr(C)]
pub(crate) struct Storage {
    entries: Array<Entry>,
    index: Index,
    length: usize,
    added: u64,
}

#[derive(Clone)]
#[repr(C)]
pub(crate) struct Entry {
    pair: Pair,
    hash: u64,
    order: u64,
}

#[derive(Clone)]
#[repr(C)]
struct Delta {
    changes: Storage,
    length: usize,
}

#[derive(Clone)]
#[repr(u8)]
enum Index {
    Narrow(Array<u32>),
    Wide(Array<u64>),
}

enum Change<'a> {
    Replaced(&'a Value),
    Added(&'a Value, &'a Value, u64),
    Removed,
}

#[derive(Clone, Copy)]
#[repr(u8)]
pub(crate) enum Order {
    Flat(usize),
    Added(u64),
}

pub(crate) enum Entries<'a> {
    Flat(slice::Iter<'a, Pair>),
    Storage(slice::Iter<'a, Entry>),
    Delta { ordered: &'a Ordered, at: usize, added: usize },
}

trait Width: Copy + PartialEq {
    const FREE: Self;

    fn of(position: usize) -> Self;

    fn position(self) -> usize;
}

#[cfg(test)]
thread_local! {
    static NARROWEST: std::cell::Cell<usize> = const { std::cell::Cell::new(usize::MAX) };
}

impl Heap for Storage {
    const KIND: Kind = Kind::Storage;
    type Part = ();
}

impl Default for Body {
    fn default() -> Self {
        Self::Flat(Array::new())
    }
}

impl Default for Index {
    fn default() -> Self {
        Self::Narrow(Array::new())
    }
}

impl Pair {
    fn of((key, value): (&Value, &Value)) -> Self {
        Self { key: key.clone(), value: value.clone() }
    }

    fn held(&self) -> Option<(&Value, &Value)> {
        (!matches!(self.key, Value::Gone)).then_some((&self.key, &self.value))
    }

    fn take(&mut self) -> Option<(Value, Value)> {
        let key = mem::replace(&mut self.key, Value::Gone);
        let value = mem::replace(&mut self.value, Value::Empty);
        (!matches!(key, Value::Gone)).then_some((key, value))
    }
}

impl Width for u32 {
    const FREE: Self = Self::MAX;

    fn of(position: usize) -> Self {
        Self::try_from(position).expect("a narrow index points below its free mark")
    }

    fn position(self) -> usize {
        self as usize
    }
}

impl Width for u64 {
    const FREE: Self = Self::MAX;

    fn of(position: usize) -> Self {
        position as Self
    }

    fn position(self) -> usize {
        usize::try_from(self).expect("a place fits in memory")
    }
}

impl Table {
    pub(crate) fn placed(at: Position) -> Self {
        Self { position: Maybe::Just(at), body: Body::default() }
    }

    pub(crate) fn sized(length: usize) -> Self {
        Self { position: Maybe::Nothing, body: Body::Flat(Array::with_capacity(length.min(MOST_FLAT))) }
    }

    pub(crate) fn copied(&self, room: usize) -> Self {
        let body = match &self.body {
            Body::Flat(pairs) => {
                let mut copy = Vec::with_capacity((pairs.len() + room).min(MOST_FLAT));
                copy.extend_from_slice(pairs);
                Body::Flat(Array::from(copy))
            }
            Body::Ordered(ordered) => Body::Ordered(ordered.clone()),
        };
        Self { position: Maybe::Nothing, body }
    }

    pub(crate) fn shared(&self) -> Self {
        Self { position: Maybe::Nothing, body: self.body.clone() }
    }

    pub(crate) fn flat(&self) -> Option<&[Pair]> {
        match &self.body {
            Body::Flat(pairs) => Some(pairs),
            Body::Ordered(_) => None,
        }
    }

    pub(crate) fn length(&self) -> usize {
        match &self.body {
            Body::Flat(pairs) => pairs.len(),
            Body::Ordered(ordered) => ordered.length(),
        }
    }

    pub(crate) fn get(&self, key: &Value) -> Result<Option<&Value>, Fault> {
        check(key)?;
        Ok(match &self.body {
            Body::Flat(pairs) => place(pairs, key).map(|at| &pairs[at].value),
            Body::Ordered(ordered) => ordered.value(key, key_hash(key)),
        })
    }

    pub(crate) fn insert(&mut self, key: Value, value: Value) -> Result<(), Fault> {
        check(&key)?;
        self.put(key, value);
        Ok(())
    }

    pub(crate) fn holds(&self, member: &Value) -> Result<bool, Fault> {
        self.get(member).map(|found| found.is_some())
    }

    pub(crate) fn add(&mut self, member: Value) -> Result<(), Fault> {
        self.insert(member, Value::Empty)
    }

    pub(crate) fn admit(&mut self, marker: Value) {
        self.put(marker, Value::Empty);
    }

    pub(crate) fn retain(&mut self, mut kept: impl FnMut(&Value) -> bool) {
        match &mut self.body {
            Body::Flat(pairs) => pairs.edit().retain(|pair| kept(&pair.key)),
            Body::Ordered(ordered) => ordered.retain(kept),
        }
    }

    pub(crate) fn take(&mut self, other: &Self) {
        self.prepare(other.length());
        for (key, value) in other.entries() {
            self.put(key.clone(), value.clone());
        }
    }

    pub(crate) fn prepare(&mut self, changes: usize) {
        if let Body::Ordered(ordered) = &mut self.body {
            ordered.prepare(changes);
        }
    }

    fn put(&mut self, key: Value, value: Value) {
        if let Body::Flat(pairs) = &mut self.body {
            if let Some(at) = place(pairs, &key) {
                pairs[at].value = value;
                return;
            }
            if pairs.len() < MOST_FLAT {
                return pairs.push(Pair { key, value });
            }
            self.body = Body::Ordered(Ordered::of(mem::take(pairs)));
        }
        if let Body::Ordered(ordered) = &mut self.body {
            ordered.put(key, value);
        }
    }

    pub(crate) fn remove(&mut self, key: &Value) -> Result<(), Fault> {
        check(key)?;
        match &mut self.body {
            Body::Flat(pairs) => {
                if let Some(at) = place(pairs, key) {
                    pairs.edit().remove(at);
                }
            }
            Body::Ordered(ordered) => ordered.remove(key),
        }
        Ok(())
    }

    #[inline]
    pub(crate) fn exchange(&mut self, key: &Value, value: Value) -> Result<Option<Value>, Fault> {
        check(key)?;
        Ok(match &mut self.body {
            Body::Flat(pairs) => place(pairs, key).map(|at| mem::replace(&mut pairs[at].value, value)),
            Body::Ordered(ordered) => ordered.exchange(key, value),
        })
    }

    pub(crate) fn held(&self, key: &Value) -> Option<(&Value, &Value, Order)> {
        match &self.body {
            Body::Flat(pairs) => place(pairs, key).map(|at| (&pairs[at].key, &pairs[at].value, Order::Flat(at))),
            Body::Ordered(ordered) => {
                ordered.held(key, key_hash(key)).map(|(key, value, order)| (key, value, Order::Added(order)))
            }
        }
    }

    pub(crate) fn restore(&mut self, key: Value, value: Value, order: Order) {
        match (&mut self.body, order) {
            (Body::Flat(pairs), Order::Flat(at)) => pairs.edit().insert(at, Pair { key, value }),
            (Body::Ordered(ordered), Order::Added(order)) => ordered.restore(key, value, order),
            (Body::Ordered(ordered), Order::Flat(at)) => {
                let mut pairs: Vec<Pair> = ordered.entries().map(Pair::of).collect();
                pairs.insert(at, Pair { key, value });
                self.body = Body::Flat(Array::from(pairs));
            }
            (Body::Flat(_), Order::Added(_)) => {
                unreachable!("a table records nothing as ordered before it grows past its flat size")
            }
        }
    }

    pub(crate) fn only(&self, keys: &[Value]) -> Result<Self, Fault> {
        keys.iter().try_for_each(check)?;
        let mut only = Self::default();
        match &self.body {
            Body::Flat(pairs) => {
                for Pair { key, value } in pairs {
                    if keys.iter().any(|kept| equal_atoms(kept, key)) {
                        only.put(key.clone(), value.clone());
                    }
                }
            }
            Body::Ordered(ordered) => {
                let mut found: Vec<_> = keys.iter().filter_map(|key| ordered.held(key, key_hash(key))).collect();
                found.sort_unstable_by_key(|&(_, _, order)| order);
                for (key, value, _) in found {
                    only.put(key.clone(), value.clone());
                }
            }
        }
        Ok(only)
    }

    pub(crate) fn entries(&self) -> Entries<'_> {
        match &self.body {
            Body::Flat(pairs) => Entries::Flat(pairs.iter()),
            Body::Ordered(ordered) => ordered.entries(),
        }
    }

    pub(crate) fn stepped(&self, at: usize, added: usize) -> Option<(usize, usize, &Value, &Value)> {
        match &self.body {
            Body::Flat(pairs) => pairs.get(at).map(|Pair { key, value }| (at + 1, added, key, value)),
            Body::Ordered(ordered) => ordered.step(at, added),
        }
    }

    pub(crate) fn passed(&self, at: usize, added: usize) -> usize {
        let mut cursor = (0, 0);
        let mut passed = 0;
        while cursor != (at, added)
            && let Some((next, later, ..)) = self.stepped(cursor.0, cursor.1)
        {
            cursor = (next, later);
            passed += 1;
        }
        passed
    }

    pub(crate) fn flat_copy(&self) -> Self {
        Self { position: Maybe::Nothing, body: Body::Flat(self.entries().map(Pair::of).collect()) }
    }

    pub(crate) fn keys(&self) -> impl Iterator<Item = &Value> {
        self.entries().map(|(key, _)| key)
    }

    pub(crate) fn values(&self) -> impl Iterator<Item = &Value> {
        self.entries().map(|(_, value)| value)
    }

    pub(crate) fn release(&mut self, pending: &mut Vec<Pending>) {
        match &mut self.body {
            Body::Flat(pairs) => {
                for pair in pairs {
                    set_aside_pair(pair, pending);
                }
            }
            Body::Ordered(_) => {
                if let Body::Ordered(ordered) = mem::take(&mut self.body) {
                    ordered.release(pending);
                }
            }
        }
    }
}

impl Drop for Table {
    fn drop(&mut self) {
        dismantle(|pending| self.release(pending));
    }
}

impl<'a> Iterator for Entries<'a> {
    type Item = (&'a Value, &'a Value);

    fn next(&mut self) -> Option<Self::Item> {
        match self {
            Self::Flat(pairs) => pairs.next().map(|Pair { key, value }| (key, value)),
            Self::Storage(entries) => entries.find_map(|entry| entry.pair.held()),
            Self::Delta { ordered, at, added } => {
                let (next, later, key, value) = ordered.step(*at, *added)?;
                (*at, *added) = (next, later);
                Some((key, value))
            }
        }
    }
}

impl Ordered {
    #[inline(never)]
    fn of(pairs: Array<Pair>) -> Self {
        let mut storage = Storage::with_room(pairs.len() + 1);
        for pair in pairs {
            let (hash, order) = (key_hash(&pair.key), storage.next());
            storage.push(Entry { pair, hash, order });
        }
        Self { storage: Counted::new(storage), delta: None }
    }

    pub(crate) fn storage(&self) -> &Counted<Storage> {
        &self.storage
    }

    pub(crate) fn changed(&self) -> impl Iterator<Item = &Value> {
        self.delta.iter().flat_map(|delta| delta.changes.values())
    }

    fn length(&self) -> usize {
        self.delta.as_ref().map_or(self.storage.length, |delta| delta.length)
    }

    #[inline(never)]
    fn value(&self, key: &Value, hash: u64) -> Option<&Value> {
        if let Some(delta) = &self.delta
            && let Some(change) = delta.change(key, hash)
        {
            return match change {
                Change::Replaced(value) | Change::Added(_, value, _) => Some(value),
                Change::Removed => None,
            };
        }
        self.storage.value(key, hash)
    }

    #[inline(never)]
    fn held(&self, key: &Value, hash: u64) -> Option<(&Value, &Value, u64)> {
        let based = || self.storage.find(key, hash).map(|at| self.storage.held(at));
        match self.delta.as_ref().and_then(|delta| delta.change(key, hash)) {
            None => based(),
            Some(Change::Replaced(value)) => based().map(|(key, _, order)| (key, value, order)),
            Some(Change::Added(key, value, order)) => Some((key, value, order)),
            Some(Change::Removed) => None,
        }
    }

    fn own(&mut self) -> Option<&mut Storage> {
        let storage = Counted::get_mut(&mut self.storage)?;
        if let Some(delta) = self.delta.take() {
            storage.merge(*delta);
        }
        Some(storage)
    }

    fn delta(&mut self) -> (&Storage, &mut Delta) {
        let delta = self.delta.get_or_insert_with(|| Delta::over(&self.storage));
        (&self.storage, delta)
    }

    fn settle(&mut self) {
        if self.delta.as_ref().is_some_and(|delta| delta.changes.length > most_changes(self.storage.length)) {
            self.copy_whole(0);
        }
    }

    #[inline(never)]
    fn prepare(&mut self, changes: usize) {
        if self.own().is_some() {
            return;
        }
        let held = self.delta.as_ref().map_or(0, |delta| delta.changes.length);
        if held + changes > most_changes(self.storage.length) {
            self.copy_whole(changes);
        }
    }

    fn copy_whole(&mut self, room: usize) {
        let mut whole = Storage::clone(&self.storage);
        whole.entries.edit().reserve(room);
        if let Some(delta) = self.delta.take() {
            whole.merge(*delta);
        }
        self.storage = Counted::new(whole);
    }

    #[inline(never)]
    fn put(&mut self, key: Value, value: Value) {
        if let Some(storage) = self.own() {
            return storage.put(key, value);
        }
        let hash = key_hash(&key);
        let (storage, delta) = self.delta();
        delta.put(storage, key, value, hash);
        self.settle();
    }

    #[inline(never)]
    fn remove(&mut self, key: &Value) {
        if let Some(storage) = self.own() {
            return storage.remove(key);
        }
        let hash = key_hash(key);
        if self.delta.is_none() && self.storage.find(key, hash).is_none() {
            return;
        }
        let (storage, delta) = self.delta();
        delta.remove(storage, key, hash);
        self.settle();
    }

    #[inline(never)]
    fn restore(&mut self, key: Value, value: Value, order: u64) {
        let hash = key_hash(&key);
        if let Some(storage) = self.own() {
            return storage.restore(key, value, hash, order);
        }
        let (storage, delta) = self.delta();
        delta.restore(storage, Pair { key, value }, hash, order);
        self.settle();
    }

    #[inline(never)]
    fn exchange(&mut self, key: &Value, value: Value) -> Option<Value> {
        if let Some(storage) = self.own() {
            return storage.exchange(key, value);
        }
        let old = self.value(key, key_hash(key))?.clone();
        self.put(key.clone(), value);
        Some(old)
    }

    fn retain(&mut self, mut kept: impl FnMut(&Value) -> bool) {
        if let Some(storage) = self.own() {
            return storage.retain(kept);
        }
        let dropped: Vec<Value> = self.entries().filter(|(key, _)| !kept(key)).map(|(key, _)| key.clone()).collect();
        self.prepare(dropped.len());
        for key in &dropped {
            self.remove(key);
        }
    }

    fn entries(&self) -> Entries<'_> {
        match &self.delta {
            None => Entries::Storage(self.storage.entries.iter()),
            Some(_) => Entries::Delta { ordered: self, at: 0, added: 0 },
        }
    }

    fn step(&self, mut at: usize, mut added: usize) -> Option<(usize, usize, &Value, &Value)> {
        let entries = &self.storage.entries;
        let Some(delta) = &self.delta else {
            loop {
                let entry = entries.get(at)?;
                at += 1;
                if let Some((key, value)) = entry.pair.held() {
                    return Some((at, added, key, value));
                }
            }
        };
        let based = loop {
            let Some(entry) = entries.get(at) else { break None };
            if let Some((key, value)) = entry.pair.held() {
                match delta.change(key, entry.hash) {
                    None => break Some((key, value, entry.order)),
                    Some(Change::Replaced(value)) => break Some((key, value, entry.order)),
                    Some(Change::Added(..) | Change::Removed) => {}
                }
            }
            at += 1;
        };
        let fresh = loop {
            let Some(entry) = delta.changes.entries.get(added) else { break None };
            if let Some((key, value)) = entry.pair.held()
                && entry.order < REMOVED
            {
                break Some((key, value, entry.order));
            }
            added += 1;
        };
        match (based, fresh) {
            (Some((key, value, order)), Some((.., later))) if order < later => Some((at + 1, added, key, value)),
            (Some((key, value, _)), None) => Some((at + 1, added, key, value)),
            (_, Some((key, value, _))) => Some((at, added + 1, key, value)),
            (None, None) => None,
        }
    }

    #[inline(never)]
    fn release(self, pending: &mut Vec<Pending>) {
        if let Some(mut delta) = self.delta {
            delta.changes.release(pending);
        }
        if let Some(mut storage) = Counted::into_inner(self.storage) {
            storage.release(pending);
        }
    }
}

impl Storage {
    fn with_room(room: usize) -> Self {
        let mut storage = Self { entries: Array::with_capacity(room), ..Self::default() };
        storage.reindex(room);
        storage
    }

    fn find(&self, key: &Value, hash: u64) -> Option<usize> {
        match &self.index {
            Index::Narrow(slots) => find(slots, &self.entries, key, hash),
            Index::Wide(slots) => find(slots, &self.entries, key, hash),
        }
    }

    fn held(&self, at: usize) -> (&Value, &Value, u64) {
        let entry = &self.entries[at];
        let (key, value) = entry.pair.held().expect("a place found holds an entry");
        (key, value, entry.order)
    }

    fn value(&self, key: &Value, hash: u64) -> Option<&Value> {
        self.find(key, hash).map(|at| self.held(at).1)
    }

    fn value_mut(&mut self, at: usize) -> &mut Value {
        let pair = &mut self.entries[at].pair;
        debug_assert!(pair.held().is_some(), "a place found holds an entry");
        &mut pair.value
    }

    pub(crate) fn places(&self) -> usize {
        self.entries.len()
    }

    pub(crate) fn values(&self) -> impl Iterator<Item = &Value> {
        self.entries.iter().filter_map(|entry| entry.pair.held().map(|(_, value)| value))
    }

    fn next(&mut self) -> u64 {
        let order = self.added;
        self.added += 1;
        order
    }

    fn point(&mut self, hash: u64, position: usize) {
        match &mut self.index {
            Index::Narrow(slots) => point(slots, hash, position),
            Index::Wide(slots) => point(slots, hash, position),
        }
    }

    fn reindex(&mut self, room: usize) {
        let slots = (room.max(8) * 4).next_power_of_two();
        self.index.clear(slots, wide(room));
        for position in 0..self.entries.len() {
            let hash = self.entries[position].hash;
            self.point(hash, position);
        }
    }

    fn push(&mut self, entry: Entry) {
        let places = self.entries.len() + 1;
        if places * 2 > self.index.slots() || (wide(places) && matches!(self.index, Index::Narrow(_))) {
            self.reindex(places);
        }
        self.point(entry.hash, self.entries.len());
        self.entries.push(entry);
        self.length += 1;
    }

    fn put(&mut self, key: Value, value: Value) {
        let hash = key_hash(&key);
        if let Some(at) = self.find(&key, hash) {
            *self.value_mut(at) = value;
            return;
        }
        let order = self.next();
        self.push(Entry { pair: Pair { key, value }, hash, order });
    }

    fn remove(&mut self, key: &Value) {
        self.remove_hashed(key, key_hash(key));
    }

    fn remove_hashed(&mut self, key: &Value, hash: u64) {
        if let Some(at) = self.find(key, hash) {
            self.empty(at);
        }
    }

    fn empty(&mut self, at: usize) {
        self.entries[at].pair.take();
        self.length -= 1;
        if self.length * 2 < self.entries.len() {
            self.close_up();
        }
    }

    fn close_up(&mut self) {
        self.entries.edit().retain(|entry| entry.pair.held().is_some());
        self.reindex(self.entries.len());
    }

    fn restore(&mut self, key: Value, value: Value, hash: u64, order: u64) {
        if order >= self.added {
            self.added = order + 1;
            return self.push(Entry { pair: Pair { key, value }, hash, order });
        }
        let at = self.entries.partition_point(|entry| entry.order < order);
        if let Some(place) = self.entries.get_mut(at)
            && place.order == order
            && place.pair.held().is_none()
        {
            place.pair = Pair { key, value };
            self.length += 1;
            return;
        }
        self.insert(at, Entry { pair: Pair { key, value }, hash, order });
    }

    fn insert(&mut self, at: usize, entry: Entry) {
        self.entries.edit().insert(at, entry);
        self.length += 1;
        self.reindex(self.entries.len());
    }

    fn insert_added(&mut self, entry: Entry) {
        self.added = self.added.max(entry.order + 1);
        let later = self
            .entries
            .iter()
            .position(|held| held.pair.held().is_some() && held.order > entry.order && held.order < REMOVED);
        match later {
            Some(at) => self.insert(at, entry),
            None => self.push(entry),
        }
    }

    fn exchange(&mut self, key: &Value, value: Value) -> Option<Value> {
        let at = self.find(key, key_hash(key))?;
        Some(mem::replace(self.value_mut(at), value))
    }

    fn retain(&mut self, mut kept: impl FnMut(&Value) -> bool) {
        for entry in &mut self.entries {
            if entry.pair.held().is_some_and(|(key, _)| !kept(key)) {
                entry.pair.take();
                self.length -= 1;
            }
        }
        if self.length * 2 < self.entries.len() {
            self.close_up();
        }
    }

    fn merge(&mut self, delta: Delta) {
        let added = delta.changes.added;
        for mut entry in delta.changes.entries {
            let Some((key, value)) = entry.pair.take() else { continue };
            match entry.order {
                REPLACED => {
                    let at = self.find(&key, entry.hash).expect("a replaced key is in the storage");
                    *self.value_mut(at) = value;
                }
                REMOVED => self.remove_hashed(&key, entry.hash),
                order => {
                    self.remove_hashed(&key, entry.hash);
                    self.restore(key, value, entry.hash, order);
                }
            }
        }
        self.added = self.added.max(added);
    }

    fn release(&mut self, pending: &mut Vec<Pending>) {
        for entry in &mut self.entries {
            set_aside_pair(&mut entry.pair, pending);
        }
    }
}

impl Delta {
    fn over(storage: &Storage) -> Box<Self> {
        Box::new(Self { changes: Storage { added: storage.added, ..Storage::default() }, length: storage.length })
    }

    fn change(&self, key: &Value, hash: u64) -> Option<Change<'_>> {
        let (key, value, order) = self.changes.held(self.changes.find(key, hash)?);
        Some(match order {
            REPLACED => Change::Replaced(value),
            REMOVED => Change::Removed,
            order => Change::Added(key, value, order),
        })
    }

    fn add(&mut self, key: Value, value: Value, hash: u64) {
        let order = self.changes.next();
        self.changes.push(Entry { pair: Pair { key, value }, hash, order });
        self.length += 1;
    }

    fn put(&mut self, storage: &Storage, key: Value, value: Value, hash: u64) {
        match self.changes.find(&key, hash) {
            Some(at) if self.changes.entries[at].order == REMOVED => {
                self.changes.empty(at);
                self.add(key, value, hash);
            }
            Some(at) => *self.changes.value_mut(at) = value,
            None if storage.find(&key, hash).is_some() => {
                self.changes.push(Entry { pair: Pair { key, value }, hash, order: REPLACED });
            }
            None => self.add(key, value, hash),
        }
    }

    fn remove(&mut self, storage: &Storage, key: &Value, hash: u64) {
        let Some(at) = self.changes.find(key, hash) else {
            if storage.find(key, hash).is_some() {
                let pair = Pair { key: key.clone(), value: Value::Empty };
                self.changes.push(Entry { pair, hash, order: REMOVED });
                self.length -= 1;
            }
            return;
        };
        let order = self.changes.entries[at].order;
        if order == REMOVED {
            return;
        }
        self.length -= 1;
        if order == REPLACED || storage.find(key, hash).is_some() {
            self.changes.entries[at].order = REMOVED;
            *self.changes.value_mut(at) = Value::Empty;
        } else {
            self.changes.empty(at);
        }
    }

    fn restore(&mut self, storage: &Storage, pair: Pair, hash: u64, order: u64) {
        self.length += 1;
        let Some(at) = self.changes.find(&pair.key, hash) else {
            return self.changes.insert_added(Entry { pair, hash, order });
        };
        if storage.find(&pair.key, hash).is_some_and(|based| storage.entries[based].order == order) {
            let entry = &mut self.changes.entries[at];
            (entry.order, entry.pair) = (REPLACED, pair);
            return;
        }
        self.changes.empty(at);
        self.changes.insert_added(Entry { pair, hash, order });
    }
}

impl Index {
    fn slots(&self) -> usize {
        match self {
            Self::Narrow(slots) => slots.len(),
            Self::Wide(slots) => slots.len(),
        }
    }

    fn clear(&mut self, slots: usize, wide: bool) {
        match self {
            Self::Narrow(held) if !wide && held.len() == slots => held.fill(u32::FREE),
            Self::Wide(held) if wide && held.len() == slots => held.fill(u64::FREE),
            _ if wide => *self = Self::Wide(Array::from(vec![u64::FREE; slots])),
            _ => *self = Self::Narrow(Array::from(vec![u32::FREE; slots])),
        }
    }
}

fn find<W: Width>(slots: &[W], entries: &[Entry], key: &Value, hash: u64) -> Option<usize> {
    let mask = slots.len().checked_sub(1)?;
    let mut at = slot_of(hash) & mask;
    loop {
        let slot = slots[at];
        if slot == W::FREE {
            return None;
        }
        let position = slot.position();
        let entry = &entries[position];
        if entry.hash == hash && entry.pair.held().is_some_and(|(held, _)| equal_atoms(held, key)) {
            return Some(position);
        }
        at = (at + 1) & mask;
    }
}

fn point<W: Width>(slots: &mut [W], hash: u64, position: usize) {
    let mask = slots.len() - 1;
    let mut at = slot_of(hash) & mask;
    while slots[at] != W::FREE {
        at = (at + 1) & mask;
    }
    slots[at] = W::of(position);
}

#[expect(clippy::cast_possible_truncation)]
fn slot_of(hash: u64) -> usize {
    hash as usize
}

fn wide(places: usize) -> bool {
    #[cfg(test)]
    if places > NARROWEST.get() {
        return true;
    }
    u64::try_from(places).is_ok_and(|places| places > u64::from(u32::MAX))
}

fn most_changes(length: usize) -> usize {
    length / 8 + 8
}

fn check(key: &Value) -> Result<(), Fault> {
    if key.is_key() { Ok(()) } else { Err(Fault::NotAKey(culprit(key))) }
}

fn place(pairs: &[Pair], key: &Value) -> Option<usize> {
    let mut held = pairs.iter().map(|pair| &pair.key);
    match key {
        Value::Symbol(key) => held.position(|held| matches!(held, Value::Symbol(held) if held == key)),
        Value::Keyword(key) => held.position(|held| matches!(held, Value::Keyword(held) if held == key)),
        Value::String(stamp, key) => {
            let key = key.text(*stamp);
            held.position(|held| held.as_text().is_some_and(|held| *held == *key))
        }
        Value::Integer(key) => held.position(|held| match held {
            Value::Integer(held) => held == key,
            Value::Float(_) | Value::Float32(_) => equal_atoms(held, &Value::Integer(*key)),
            _ => false,
        }),
        _ => held.position(|held| equal_atoms(held, key)),
    }
}

pub(crate) fn key_hash(key: &Value) -> u64 {
    match key {
        Value::Empty => mix(0, 0),
        Value::False => mix(0, 1),
        Value::True => mix(0, 2),
        Value::Integer(integer) => hash::number(1, integer.cast_unsigned()),
        Value::Big(integer) => {
            if let Some(float) = exact(integer) {
                return hash::number(2, float.to_bits());
            }
            integer.iter_u64_digits().fold(hash::number(6, u64::from(integer.sign() == Sign::Minus)), mix)
        }
        Value::Float(float) => hashed(float.get()),
        Value::Float32(float) => hashed(float.get().into()),
        Value::Symbol(symbol) => mix(3, symbol.address()),
        Value::Keyword(symbol) => mix(4, symbol.address()),
        Value::String(stamp, string) => {
            let string = string.text(*stamp);
            hash::text(string.as_bytes())
        }
        _ => 0,
    }
}

fn hashed(float: f64) -> u64 {
    match whole(float) {
        Some(integer) => hash::number(1, integer.cast_unsigned()),
        None => hash::number(2, float.to_bits()),
    }
}

fn whole(float: f64) -> Option<i64> {
    if float.fract() == 0.0 { i64::try_from(float as i128).ok() } else { None }
}

#[cfg(test)]
mod tests {
    use super::{Body, Entry, MOST_FLAT, NARROWEST, Order, Pair, Storage, Table};
    use crate::layout::Counted;
    use crate::value::Value;

    const STEPS: usize = 6000;

    struct Random(u64);

    enum Undo {
        Put(Value, Option<Value>),
        Removed(Value, Value, Order),
    }

    impl Random {
        fn below(&mut self, bound: u64) -> u64 {
            self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (self.0 >> 33) % bound
        }
    }

    fn integer(value: &Value) -> i64 {
        match value {
            Value::Integer(integer) => *integer,
            _ => panic!("an integer"),
        }
    }

    fn held(table: &Table) -> Vec<(i64, i64)> {
        table.entries().map(|(key, value)| (integer(key), integer(value))).collect()
    }

    fn storage(table: &Table) -> Option<&Counted<Storage>> {
        match &table.body {
            Body::Flat(_) => None,
            Body::Ordered(ordered) => Some(&ordered.storage),
        }
    }

    fn agrees(table: &Table, model: &[(i64, i64)]) {
        assert_eq!(held(table), model);
        assert_eq!(table.length(), model.len());
        let mut cursor = (0, 0);
        for &(key, value) in model {
            let (at, added, held_key, held_value) = table.stepped(cursor.0, cursor.1).expect("a step for each entry");
            assert_eq!((integer(held_key), integer(held_value)), (key, value));
            assert_eq!(table.passed(at, added), table.passed(cursor.0, cursor.1) + 1);
            cursor = (at, added);
        }
        assert!(table.stepped(cursor.0, cursor.1).is_none());
        for &(key, value) in model {
            assert_eq!(table.get(&Value::Integer(key)).unwrap().map(integer), Some(value));
        }
    }

    fn change(table: &mut Table, model: &mut Vec<(i64, i64)>, random: &mut Random, keys: u64) -> Option<Undo> {
        let key = random.below(keys).cast_signed();
        let place = model.iter().position(|&(held, _)| held == key);
        assert_eq!(table.get(&Value::Integer(key)).unwrap().is_some(), place.is_some());
        if random.below(3) == 0 {
            let Some(place) = place else {
                table.remove(&Value::Integer(key)).unwrap();
                return None;
            };
            model.remove(place);
            let (held, value, order) = table.held(&Value::Integer(key)).expect("a held key");
            let undo = Undo::Removed(held.clone(), value.clone(), order);
            table.remove(&Value::Integer(key)).unwrap();
            return Some(undo);
        }
        let value = random.below(1 << 20).cast_signed();
        match place {
            Some(place) => model[place].1 = value,
            None => model.push((key, value)),
        }
        let old = table.get(&Value::Integer(key)).unwrap().cloned();
        table.insert(Value::Integer(key), Value::Integer(value)).unwrap();
        Some(Undo::Put(Value::Integer(key), old))
    }

    fn undo(table: &mut Table, undo: Undo) {
        match undo {
            Undo::Put(key, Some(old)) => table.insert(key, old).unwrap(),
            Undo::Put(key, None) => table.remove(&key).unwrap(),
            Undo::Removed(key, value, order) => table.restore(key, value, order),
        }
    }

    fn follow(keys: u64) -> Table {
        let (mut table, mut model) = (Table::default(), Vec::new());
        let mut copies = Vec::new();
        let mut random = Random(keys);
        for step in 0..STEPS {
            change(&mut table, &mut model, &mut random, keys);
            assert_eq!(table.length(), model.len());
            if step % 500 == 0 {
                copies.push((table.clone(), model.clone()));
            }
        }
        for (table, model) in copies {
            agrees(&table, &model);
        }
        agrees(&table, &model);
        table
    }

    fn follow_versions(keys: u64, seed: u64) {
        let mut random = Random(seed);
        let mut held: Vec<(Table, Vec<(i64, i64)>)> = vec![(Table::default(), Vec::new())];
        for _ in 0..800 {
            let chosen = usize::try_from(random.below(held.len() as u64)).unwrap();
            if random.below(3) == 0 {
                let copy = held[chosen].clone();
                held.push(copy);
            }
            if held.len() > 6 {
                let dropped = usize::try_from(random.below(held.len() as u64)).unwrap();
                held.swap_remove(dropped);
                continue;
            }
            let (table, model) = &mut held[chosen];
            let before = model.clone();
            let mut undos = Vec::new();
            for _ in 0..random.below(24) {
                undos.extend(change(table, model, &mut random, keys));
            }
            agrees(table, model);
            if random.below(2) == 0 {
                for record in undos.into_iter().rev() {
                    undo(table, record);
                }
                *model = before;
                agrees(table, model);
            }
        }
        for (table, model) in &held {
            agrees(table, model);
        }
    }

    #[test]
    fn a_table_holds_what_a_list_of_pairs_would_and_its_copies_keep_what_they_held() {
        follow(400);
    }

    #[test]
    fn a_small_table_holds_what_a_list_of_pairs_would() {
        let table = follow(MOST_FLAT as u64);
        assert!(matches!(table.body, Body::Flat(_)));
    }

    #[test]
    fn a_table_past_its_first_keys_holds_what_a_list_of_pairs_would() {
        let table = follow(MOST_FLAT as u64 + 8);
        assert!(matches!(table.body, Body::Ordered(_)));
    }

    #[test]
    fn versions_changed_and_undone_through_shared_arrays_hold_what_lists_of_pairs_would() {
        for (keys, seed) in [(12, 1), (24, 2), (40, 3), (300, 4), (3000, 5)] {
            follow_versions(keys, seed);
        }
    }

    #[test]
    fn a_table_indexed_by_64_bit_places_holds_what_one_indexed_by_32_would() {
        NARROWEST.set(20);
        follow(400);
        for (keys, seed) in [(40, 6), (300, 7)] {
            follow_versions(keys, seed);
        }
    }

    #[test]
    fn a_copy_shares_its_array_until_its_changes_pass_an_eighth_of_it_and_eight() {
        let mut table = Table::default();
        for key in 0..800 {
            table.insert(Value::Integer(key), Value::Integer(key)).unwrap();
        }
        let mut copy = table.clone();
        for key in 0..108 {
            copy.insert(Value::Integer(key), Value::Integer(-key)).unwrap();
            assert!(Counted::ptr_eq(storage(&table).unwrap(), storage(&copy).unwrap()));
        }
        copy.insert(Value::Integer(108), Value::Integer(-108)).unwrap();
        assert!(!Counted::ptr_eq(storage(&table).unwrap(), storage(&copy).unwrap()));
        let model: Vec<(i64, i64)> = (0..800).map(|key| (key, if key <= 108 { -key } else { key })).collect();
        agrees(&copy, &model);
        agrees(&table, &(0..800).map(|key| (key, key)).collect::<Vec<_>>());
    }

    #[test]
    fn a_copy_taking_more_keys_than_its_bound_allows_copies_its_array_first() {
        let (mut table, mut more) = (Table::default(), Table::default());
        for key in 0..800 {
            table.insert(Value::Integer(key), Value::Integer(key)).unwrap();
        }
        for key in 750..860 {
            more.insert(Value::Integer(key), Value::Integer(-key)).unwrap();
        }
        let mut copy = table.clone();
        copy.prepare(more.length());
        assert!(!Counted::ptr_eq(storage(&table).unwrap(), storage(&copy).unwrap()));
        copy.take(&more);
        assert!(matches!(&copy.body, Body::Ordered(ordered) if ordered.delta.is_none()));
        let model: Vec<(i64, i64)> = (0..860).map(|key| (key, if key < 750 { key } else { -key })).collect();
        agrees(&copy, &model);
    }

    #[test]
    fn a_table_whose_array_nothing_else_shares_takes_its_delta_in_at_its_next_change() {
        let mut table = Table::default();
        for key in 0..100 {
            table.insert(Value::Integer(key), Value::Integer(key)).unwrap();
        }
        let copy = table.clone();
        table.remove(&Value::Integer(3)).unwrap();
        table.insert(Value::Integer(100), Value::Integer(100)).unwrap();
        assert!(matches!(&table.body, Body::Ordered(ordered) if ordered.delta.is_some()));
        drop(copy);
        let shared = Counted::as_ptr(storage(&table).unwrap());
        table.insert(Value::Integer(101), Value::Integer(101)).unwrap();
        assert!(matches!(&table.body, Body::Ordered(ordered) if ordered.delta.is_none()));
        assert_eq!(Counted::as_ptr(storage(&table).unwrap()), shared);
        let model: Vec<(i64, i64)> = (0..102).filter(|&key| key != 3).map(|key| (key, key)).collect();
        agrees(&table, &model);
    }

    #[test]
    fn places_are_closed_up_once_fewer_than_half_hold_an_entry_and_a_key_put_back_keeps_its_place() {
        let mut table = Table::default();
        for key in 0..40 {
            table.insert(Value::Integer(key), Value::Integer(key)).unwrap();
        }
        let (key, value, order) = table.held(&Value::Integer(5)).map(|(k, v, o)| (k.clone(), v.clone(), o)).unwrap();
        for key in 0..20 {
            table.remove(&Value::Integer(key)).unwrap();
        }
        assert_eq!(storage(&table).unwrap().entries.len(), 40);
        table.remove(&Value::Integer(20)).unwrap();
        assert_eq!(storage(&table).unwrap().entries.len(), 19);
        table.restore(key, value, order);
        let model: Vec<(i64, i64)> = (5..6).chain(21..40).map(|key| (key, key)).collect();
        agrees(&table, &model);
    }

    #[test]
    fn keys_with_one_hash_are_told_apart() {
        let mut storage = Storage::default();
        for key in [1, 2, 3] {
            let order = storage.next();
            storage.push(Entry { pair: Pair { key: Value::Integer(key), value: Value::Empty }, hash: 7, order });
        }
        let found = |storage: &Storage, key| storage.find(&Value::Integer(key), 7).is_some();
        assert_eq!([1, 2, 3, 4].map(|key| found(&storage, key)), [true, true, true, false]);
        storage.remove_hashed(&Value::Integer(2), 7);
        storage.remove_hashed(&Value::Integer(4), 7);
        assert_eq!([1, 2, 3].map(|key| found(&storage, key)), [true, false, true]);
    }
}
