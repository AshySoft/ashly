use std::mem;
use std::rc::Rc;

use num_bigint::Sign;

use crate::budget;
use crate::builtins::equal_atoms;
use crate::error::{Fault, Position};
use crate::hash::{self, mix};
use crate::numbers::exact;
use crate::printer::culprit;
use crate::value::{Pending, Value, dismantle, set_aside};

const BITS: u32 = 5;
const DEEPEST: u32 = 60;
const MOST_FLAT: usize = 16;

#[derive(Clone, Default)]
pub struct Table {
    pub(crate) position: Option<Position>,
    pub(crate) body: Body,
}

#[derive(Clone)]
pub(crate) enum Body {
    Flat(Vec<(Value, Value)>),
    Trie(Trie),
}

#[derive(Clone, Default)]
pub(crate) struct Trie {
    pub(crate) root: Option<Rc<Node>>,
    length: usize,
    added: u64,
}

impl Default for Body {
    fn default() -> Self {
        Self::Flat(Vec::new())
    }
}

#[derive(Clone, Default)]
pub(crate) struct Node {
    bitmap: u32,
    pub(crate) slots: Vec<Slot>,
}

#[derive(Clone)]
pub(crate) enum Slot {
    Entry(Rc<Entry>),
    Node(Rc<Node>),
}

#[derive(Clone, Copy)]
pub(crate) enum Order {
    Flat(usize),
    Added(u64),
}

#[derive(Clone)]
pub(crate) struct Entry {
    pub(crate) key: Value,
    pub(crate) value: Value,
    hash: u64,
    order: u64,
}

impl Table {
    pub(crate) fn placed(at: Position) -> Self {
        Self { position: Some(at), body: Body::default() }
    }

    pub(crate) fn sized(length: usize) -> Self {
        let body = if length > MOST_FLAT { Body::default() } else { Body::Flat(Vec::with_capacity(length)) };
        Self { position: None, body }
    }

    pub(crate) fn copied(&self, room: usize) -> Self {
        let body = match &self.body {
            Body::Flat(pairs) => {
                let mut copy = Vec::with_capacity((pairs.len() + room).min(MOST_FLAT));
                copy.extend_from_slice(pairs);
                Body::Flat(copy)
            }
            Body::Trie(trie) => Body::Trie(trie.clone()),
        };
        Self { position: None, body }
    }

    pub(crate) fn flat(&self) -> Option<&[(Value, Value)]> {
        match &self.body {
            Body::Flat(pairs) => Some(pairs),
            Body::Trie(_) => None,
        }
    }

    pub(crate) fn length(&self) -> usize {
        match &self.body {
            Body::Flat(pairs) => pairs.len(),
            Body::Trie(trie) => trie.length,
        }
    }

    pub(crate) fn get(&self, key: &Value) -> Result<Option<&Value>, Fault> {
        check(key)?;
        Ok(match &self.body {
            Body::Flat(pairs) => place(pairs, key).map(|at| &pairs[at].1),
            Body::Trie(trie) => trie.entry(key, key_hash(key)).map(|entry| &entry.value),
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
            Body::Flat(pairs) => pairs.retain(|(key, _)| kept(key)),
            Body::Trie(trie) => {
                let dropped: Vec<(Value, u64)> = trie
                    .entries()
                    .into_iter()
                    .filter(|entry| !kept(&entry.key))
                    .map(|entry| (entry.key.clone(), entry.hash))
                    .collect();
                for (key, hash) in dropped {
                    if let Some(root) = &mut trie.root {
                        Rc::make_mut(root).remove(&key, hash, 0);
                        trie.length -= 1;
                    }
                }
            }
        }
    }

    pub(crate) fn take(&mut self, other: &Self) {
        for (key, value) in other.entries() {
            self.put(key.clone(), value.clone());
        }
    }

    fn put(&mut self, key: Value, value: Value) {
        if let Body::Flat(pairs) = &mut self.body {
            if let Some(at) = place(pairs, &key) {
                pairs[at].1 = value;
                return;
            }
            if pairs.len() < MOST_FLAT {
                return pairs.push((key, value));
            }
            self.body = Body::Trie(Trie::of(mem::take(pairs)));
        }
        if let Body::Trie(trie) = &mut self.body {
            trie.put(key, value);
        }
    }

    pub(crate) fn remove(&mut self, key: &Value) -> Result<(), Fault> {
        check(key)?;
        match &mut self.body {
            Body::Flat(pairs) => {
                if let Some(at) = place(pairs, key) {
                    pairs.remove(at);
                }
            }
            Body::Trie(trie) => trie.remove(key),
        }
        Ok(())
    }

    pub(crate) fn exchange(&mut self, key: &Value, value: Value) -> Result<Option<Value>, Fault> {
        check(key)?;
        Ok(match &mut self.body {
            Body::Flat(pairs) => place(pairs, key).map(|at| mem::replace(&mut pairs[at].1, value)),
            Body::Trie(trie) => {
                trie.root.as_mut().and_then(|root| Rc::make_mut(root).exchange(key, key_hash(key), 0, value))
            }
        })
    }

    pub(crate) fn held(&self, key: &Value) -> Option<(&Value, &Value, Order)> {
        match &self.body {
            Body::Flat(pairs) => place(pairs, key).map(|at| (&pairs[at].0, &pairs[at].1, Order::Flat(at))),
            Body::Trie(trie) => {
                trie.entry(key, key_hash(key)).map(|entry| (&entry.key, &entry.value, Order::Added(entry.order)))
            }
        }
    }

    pub(crate) fn restore(&mut self, key: Value, value: Value, order: Order) {
        match (&mut self.body, order) {
            (Body::Flat(pairs), Order::Flat(at)) => pairs.insert(at, (key, value)),
            (Body::Trie(trie), Order::Added(order)) => trie.restore(key, value, order),
            (Body::Trie(trie), Order::Flat(at)) => {
                let mut pairs: Vec<(Value, Value)> =
                    trie.entries().into_iter().map(|entry| (entry.key.clone(), entry.value.clone())).collect();
                pairs.insert(at, (key, value));
                self.body = Body::Flat(pairs);
            }
            (Body::Flat(_), Order::Added(_)) => unreachable!("a table records nothing as a trie before it grows one"),
        }
    }

    pub(crate) fn only(&self, keys: &[Value]) -> Result<Self, Fault> {
        keys.iter().try_for_each(check)?;
        let mut only = Self::default();
        match &self.body {
            Body::Flat(pairs) => {
                for (key, value) in pairs {
                    if keys.iter().any(|kept| equal_atoms(kept, key)) {
                        only.put(key.clone(), value.clone());
                    }
                }
            }
            Body::Trie(trie) => {
                let mut entries: Vec<&Entry> = keys.iter().filter_map(|key| trie.entry(key, key_hash(key))).collect();
                entries.sort_unstable_by_key(|entry| entry.order);
                for entry in entries {
                    only.put(entry.key.clone(), entry.value.clone());
                }
            }
        }
        Ok(only)
    }

    pub(crate) fn entries(&self) -> impl DoubleEndedIterator<Item = (&Value, &Value)> {
        let (pairs, entries) = match &self.body {
            Body::Flat(pairs) => (pairs.as_slice(), Vec::new()),
            Body::Trie(trie) => (Default::default(), trie.entries()),
        };
        let pairs = pairs.iter().map(|(key, value)| (key, value));
        pairs.chain(entries.into_iter().map(|entry| (&entry.key, &entry.value))).inspect(|_| budget::charge(1))
    }

    pub(crate) fn ordered(&self) -> Self {
        let pairs = self.entries().map(|(key, value)| (key.clone(), value.clone())).collect();
        Self { position: None, body: Body::Flat(pairs) }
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
                for (_, value) in pairs {
                    set_aside(mem::replace(value, Value::Empty), pending);
                }
            }
            Body::Trie(trie) => {
                if let Some(mut root) = trie.root.take().and_then(Rc::into_inner) {
                    root.release(pending);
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

impl Trie {
    fn of(pairs: Vec<(Value, Value)>) -> Self {
        let mut root = Node { bitmap: 0, slots: Vec::with_capacity(pairs.len() + 1) };
        let length = pairs.len();
        for ((key, value), order) in pairs.into_iter().zip(0..) {
            let hash = key_hash(&key);
            root.insert(Entry { key, value, hash, order }, 0);
        }
        Self { root: Some(Rc::new(root)), length, added: length as u64 }
    }

    fn put(&mut self, key: Value, value: Value) {
        let hash = key_hash(&key);
        let entry = Entry { key, value, hash, order: self.added };
        if Rc::make_mut(self.root.get_or_insert_default()).insert(entry, 0) {
            self.added += 1;
            self.length += 1;
        }
    }

    fn restore(&mut self, key: Value, value: Value, order: u64) {
        let hash = key_hash(&key);
        if Rc::make_mut(self.root.get_or_insert_default()).insert(Entry { key, value, hash, order }, 0) {
            self.length += 1;
        }
    }

    fn remove(&mut self, key: &Value) {
        let hash = key_hash(key);
        if self.entry(key, hash).is_some()
            && let Some(root) = &mut self.root
        {
            Rc::make_mut(root).remove(key, hash, 0);
            self.length -= 1;
        }
    }

    fn entries(&self) -> Vec<&Entry> {
        let mut entries = Vec::with_capacity(self.length);
        let mut pending: Vec<&Node> = self.root.as_deref().into_iter().collect();
        while let Some(node) = pending.pop() {
            for slot in &node.slots {
                match slot {
                    Slot::Entry(entry) => entries.push(&**entry),
                    Slot::Node(node) => pending.push(node),
                }
            }
        }
        entries.sort_unstable_by_key(|entry| entry.order);
        entries
    }

    fn entry(&self, key: &Value, hash: u64) -> Option<&Entry> {
        let mut node = self.root.as_deref()?;
        let mut shift = 0;
        loop {
            match node.slot(key, hash, shift)? {
                Slot::Entry(entry) => return equal_atoms(&entry.key, key).then_some(entry),
                Slot::Node(next) => node = next,
            }
            shift += BITS;
        }
    }
}

impl Node {
    fn slot(&self, key: &Value, hash: u64, shift: u32) -> Option<&Slot> {
        match self.place(key, hash, shift) {
            Ok(index) => self.slots.get(index),
            Err(_) => None,
        }
    }

    fn place(&self, key: &Value, hash: u64, shift: u32) -> Result<usize, usize> {
        if shift >= DEEPEST {
            let same = |slot: &Slot| matches!(slot, Slot::Entry(entry) if equal_atoms(&entry.key, key));
            return self.slots.iter().position(same).ok_or(self.slots.len());
        }
        if self.bitmap == u32::MAX {
            return Ok(((hash >> shift) & 31) as usize);
        }
        let bit = bit(hash, shift);
        let index = (self.bitmap & (bit - 1)).count_ones() as usize;
        if self.bitmap & bit == 0 { Err(index) } else { Ok(index) }
    }

    fn insert(&mut self, mut entry: Entry, shift: u32) -> bool {
        let index = match self.place(&entry.key, entry.hash, shift) {
            Ok(index) => index,
            Err(index) => {
                if shift < DEEPEST {
                    self.bitmap |= bit(entry.hash, shift);
                }
                self.slots.insert(index, Slot::Entry(Rc::new(entry)));
                return true;
            }
        };
        let slot = &mut self.slots[index];
        match slot {
            Slot::Node(node) => Rc::make_mut(node).insert(entry, shift + BITS),
            Slot::Entry(old) if equal_atoms(&old.key, &entry.key) => {
                mem::swap(&mut Rc::make_mut(old).value, &mut entry.value);
                false
            }
            Slot::Entry(old) => {
                let bitmap = if shift + BITS < DEEPEST { bit(old.hash, shift + BITS) } else { 0 };
                let mut node = Self { bitmap, slots: vec![Slot::Entry(Rc::clone(old))] };
                node.insert(entry, shift + BITS);
                *slot = Slot::Node(Rc::new(node));
                true
            }
        }
    }

    fn exchange(&mut self, key: &Value, hash: u64, shift: u32, value: Value) -> Option<Value> {
        let index = self.place(key, hash, shift).ok()?;
        match &mut self.slots[index] {
            Slot::Node(node) => Rc::make_mut(node).exchange(key, hash, shift + BITS, value),
            Slot::Entry(old) if equal_atoms(&old.key, key) => Some(mem::replace(&mut Rc::make_mut(old).value, value)),
            Slot::Entry(_) => None,
        }
    }

    fn remove(&mut self, key: &Value, hash: u64, shift: u32) {
        let Ok(index) = self.place(key, hash, shift) else { return };
        let slot = &mut self.slots[index];
        match slot {
            Slot::Node(node) => {
                let node = Rc::make_mut(node);
                node.remove(key, hash, shift + BITS);
                if let [Slot::Entry(only)] = node.slots.as_slice() {
                    *slot = Slot::Entry(Rc::clone(only));
                }
            }
            Slot::Entry(_) => {
                if shift < DEEPEST {
                    self.bitmap &= !bit(hash, shift);
                }
                self.slots.remove(index);
            }
        }
    }

    pub(crate) fn release(&mut self, pending: &mut Vec<Pending>) {
        for slot in self.slots.drain(..) {
            match slot {
                Slot::Entry(entry) if Rc::strong_count(&entry) == 1 && entry.value.nests() => {
                    pending.push(Pending::Entry(entry));
                }
                Slot::Node(node) if Rc::strong_count(&node) == 1 => pending.push(Pending::Node(node)),
                Slot::Entry(_) | Slot::Node(_) => {}
            }
        }
    }
}

impl Entry {
    pub(crate) fn release(&mut self, pending: &mut Vec<Pending>) {
        set_aside(mem::replace(&mut self.value, Value::Empty), pending);
    }
}

impl Drop for Entry {
    fn drop(&mut self) {
        if self.value.nests() {
            dismantle(|pending| self.release(pending));
        }
    }
}

fn bit(hash: u64, shift: u32) -> u32 {
    1 << ((hash >> shift) & 31)
}

fn check(key: &Value) -> Result<(), Fault> {
    if key.is_key() { Ok(()) } else { Err(Fault::NotAKey(culprit(key))) }
}

fn place(pairs: &[(Value, Value)], key: &Value) -> Option<usize> {
    let mut held = pairs.iter().map(|(held, _)| held);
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
        Value::Integer(integer) => mix(1, integer.cast_unsigned()),
        Value::Big(integer) => {
            if let Some(float) = exact(integer) {
                return mix(2, float.to_bits());
            }
            budget::charge(crate::numbers::words(integer));
            integer.iter_u64_digits().fold(mix(6, u64::from(integer.sign() == Sign::Minus)), mix)
        }
        Value::Float(float) => hashed(float.get()),
        Value::Float32(float) => hashed(float.get().into()),
        Value::Symbol(symbol) => mix(3, symbol.address()),
        Value::Keyword(symbol) => mix(4, symbol.address()),
        Value::String(stamp, string) => {
            let string = string.text(*stamp);
            budget::charge_count(string.len());
            hash::text(string.as_bytes())
        }
        _ => 0,
    }
}

fn hashed(float: f64) -> u64 {
    match whole(float) {
        Some(integer) => mix(1, integer.cast_unsigned()),
        None => mix(2, float.to_bits()),
    }
}

fn whole(float: f64) -> Option<i64> {
    if float.fract() == 0.0 { i64::try_from(float as i128).ok() } else { None }
}

pub(crate) fn contents(value: &Value) -> u64 {
    let mut hashed = 0;
    let mut pending = vec![value];
    while let Some(value) = pending.pop() {
        if !budget::going() {
            return hashed;
        }
        let part = match value {
            Value::Cons(cell) => {
                pending.extend([&cell.rest, &cell.first]);
                6
            }
            Value::Comma(cell) | Value::CommaAt(cell) => {
                pending.push(&cell.first);
                7
            }
            Value::Table(stamp, table) => {
                let entry = |(key, value)| mix(key_hash(key), key_hash(value));
                table.at(*stamp).entries().map(entry).fold(8, u64::wrapping_add)
            }
            Value::Set(stamp, set) => set.at(*stamp).keys().map(key_hash).fold(11, u64::wrapping_add),
            Value::Vector(stamp, vector) => {
                vector.at(*stamp).values().fold(9, |hashed, value| mix(hashed, key_hash(&value)))
            }
            Value::Record(record) => {
                pending.extend(&record.values);
                let named = mix(10, record.made_as.name.address());
                record.bytes.iter().fold(named, |hashed, byte| mix(hashed, u64::from(*byte)))
            }
            Value::Function(function) => Rc::as_ptr(function).addr() as u64,
            atom => key_hash(atom),
        };
        hashed = mix(hashed, part);
    }
    hashed
}

pub(crate) fn flattened(table: &Table) -> Vec<Value> {
    table.entries().flat_map(|(key, value)| [key.clone(), value.clone()]).collect()
}

#[cfg(test)]
mod tests {
    use super::{Body, Entry, MOST_FLAT, Node, Slot, Table};
    use crate::value::Value;

    const STEPS: usize = 6000;

    fn held(table: &Table) -> Vec<(i64, i64)> {
        let pair = |pair| match pair {
            (&Value::Integer(key), &Value::Integer(value)) => (key, value),
            _ => panic!("integers"),
        };
        table.entries().map(pair).collect()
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
        assert!(matches!(table.body, Body::Trie(_)));
    }

    fn follow(keys: u64) -> Table {
        let (mut table, mut model) = (Table::default(), Vec::new());
        let mut copies = Vec::new();
        let mut random = 1_u64;
        for step in 0..STEPS {
            random = random.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            let (key, removes) = ((random >> 33) % keys, (random >> 20).is_multiple_of(3));
            let key = key.cast_signed();
            let value = random.cast_signed();
            let place = model.iter().position(|&(held, _)| held == key);
            assert_eq!(table.get(&Value::Integer(key)).unwrap().is_some(), place.is_some());
            match (place, removes) {
                (Some(place), true) => drop(model.remove(place)),
                (Some(place), false) => model[place].1 = value,
                (None, true) => {}
                (None, false) => model.push((key, value)),
            }
            if removes {
                table.remove(&Value::Integer(key)).unwrap();
            } else {
                table.insert(Value::Integer(key), Value::Integer(value)).unwrap();
            }
            assert_eq!(table.length(), model.len());
            if step % 500 == 0 {
                copies.push((table.clone(), model.clone()));
            }
        }
        for (table, model) in copies {
            assert_eq!(held(&table), model);
        }
        assert_eq!(held(&table), model);
        table
    }

    #[test]
    fn keys_with_one_hash_are_told_apart() {
        let entry = |key| Entry { key: Value::Integer(key), value: Value::Empty, hash: 7, order: 0 };
        let mut node = Node::default();
        for key in [1, 2, 3, 2] {
            node.insert(entry(key), 0);
        }
        let found = |node: &Node, key| {
            let (mut node, mut shift) = (node.clone(), 0);
            while let Some(Slot::Node(next)) = node.slot(&Value::Integer(key), 7, shift).cloned() {
                (node, shift) = ((*next).clone(), shift + super::BITS);
            }
            node.slot(&Value::Integer(key), 7, shift).is_some_and(
                |slot| matches!(slot, Slot::Entry(entry) if matches!(entry.key, Value::Integer(held) if held == key)),
            )
        };
        assert_eq!([1, 2, 3, 4].map(|key| found(&node, key)), [true, true, true, false]);
        node.remove(&Value::Integer(2), 7, 0);
        node.remove(&Value::Integer(4), 7, 0);
        assert_eq!([1, 2, 3].map(|key| found(&node, key)), [true, false, true]);
        node.remove(&Value::Integer(1), 7, 0);
        assert!(matches!(node.slots.as_slice(), [Slot::Entry(_)]));
    }
}
