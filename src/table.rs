use std::rc::Rc;

use num_bigint::Sign;

use crate::builtins::equal_atoms;
use crate::error::{ErrorKind, Position};
use crate::numbers::exact;
use crate::printer::culprit;
use crate::value::{Owned, Value, dismantle, unshare};

const BITS: u32 = 5;
const DEEPEST: u32 = 60;

#[derive(Clone, Default)]
pub struct Table {
    pub(crate) root: Option<Rc<Node>>,
    pub(crate) position: Option<Position>,
    length: usize,
    added: u64,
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

pub(crate) struct Entry {
    pub(crate) key: Value,
    pub(crate) value: Value,
    hash: u64,
    order: u64,
}

impl Table {
    pub(crate) fn placed(at: Position) -> Self {
        Self { position: Some(at), ..Self::default() }
    }

    pub(crate) fn length(&self) -> usize {
        self.length
    }

    pub(crate) fn get(&self, key: &Value) -> Result<Option<&Value>, ErrorKind> {
        let hash = hash(key)?;
        Ok(self.entry(key, hash).map(|entry| &entry.value))
    }

    pub(crate) fn insert(&mut self, key: &Value, value: &Value) -> Result<(), ErrorKind> {
        self.put(key, value, hash(key)?);
        Ok(())
    }

    pub(crate) fn take(&mut self, other: &Self) {
        for entry in other.entries() {
            self.put(&entry.key, &entry.value, entry.hash);
        }
    }

    fn put(&mut self, key: &Value, value: &Value, hash: u64) {
        let (key, order) = self.entry(key, hash).map_or((key, self.added), |entry| (&entry.key, entry.order));
        let key = key.clone();
        if order == self.added {
            self.added += 1;
            self.length += 1;
        }
        let entry = Rc::new(Entry { key, value: value.clone(), hash, order });
        Rc::make_mut(self.root.get_or_insert_default()).insert(entry, 0);
    }

    pub(crate) fn remove(&mut self, key: &Value) -> Result<(), ErrorKind> {
        let hash = hash(key)?;
        if self.entry(key, hash).is_some()
            && let Some(root) = &mut self.root
        {
            Rc::make_mut(root).remove(key, hash, 0);
            self.length -= 1;
        }
        Ok(())
    }

    pub(crate) fn only(&self, keys: &[Value]) -> Result<Self, ErrorKind> {
        let mut entries = Vec::with_capacity(keys.len());
        for key in keys {
            entries.extend(self.entry(key, hash(key)?));
        }
        entries.sort_unstable_by_key(|entry| entry.order);
        let mut only = Self::default();
        for entry in entries {
            only.put(&entry.key, &entry.value, entry.hash);
        }
        Ok(only)
    }

    pub(crate) fn entries(&self) -> Vec<&Entry> {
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

    pub(crate) fn release(&mut self, owned: &mut Vec<Owned>) {
        owned.extend(self.root.take().and_then(Rc::into_inner).map(Owned::Node));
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
        let bit = bit(hash, shift);
        let index = (self.bitmap & (bit - 1)).count_ones() as usize;
        if self.bitmap & bit == 0 { Err(index) } else { Ok(index) }
    }

    fn insert(&mut self, entry: Rc<Entry>, shift: u32) {
        let index = match self.place(&entry.key, entry.hash, shift) {
            Ok(index) => index,
            Err(index) => {
                if shift < DEEPEST {
                    self.bitmap |= bit(entry.hash, shift);
                }
                return self.slots.insert(index, Slot::Entry(entry));
            }
        };
        let slot = &mut self.slots[index];
        match slot {
            Slot::Node(node) => Rc::make_mut(node).insert(entry, shift + BITS),
            Slot::Entry(old) if equal_atoms(&old.key, &entry.key) => *old = entry,
            Slot::Entry(old) => {
                let mut node = Self::default();
                node.insert(Rc::clone(old), shift + BITS);
                node.insert(entry, shift + BITS);
                *slot = Slot::Node(Rc::new(node));
            }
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

    pub(crate) fn release(&mut self, owned: &mut Vec<Owned>) {
        for slot in self.slots.drain(..) {
            match slot {
                Slot::Entry(entry) => owned.extend(Rc::into_inner(entry).map(Owned::Entry)),
                Slot::Node(node) => owned.extend(Rc::into_inner(node).map(Owned::Node)),
            }
        }
    }
}

impl Entry {
    pub(crate) fn release(&mut self, owned: &mut Vec<Owned>) {
        unshare(&mut self.value, owned);
    }
}

impl Drop for Entry {
    fn drop(&mut self) {
        dismantle(|owned| self.release(owned));
    }
}

fn bit(hash: u64, shift: u32) -> u32 {
    1 << ((hash >> shift) & 31)
}

fn hash(key: &Value) -> Result<u64, ErrorKind> {
    Ok(match key {
        Value::Empty => mix(0, 0),
        Value::False => mix(0, 1),
        Value::True => mix(0, 2),
        Value::Integer(integer) => mix(1, integer.cast_unsigned()),
        Value::Big(integer) => match exact(integer) {
            Some(float) => mix(2, float.to_bits()),
            None => integer.iter_u64_digits().fold(mix(6, u64::from(integer.sign() == Sign::Minus)), mix),
        },
        Value::Float(float) => match whole(float.get()) {
            Some(integer) => mix(1, integer.cast_unsigned()),
            None => mix(2, float.get().to_bits()),
        },
        Value::Symbol(symbol) => mix(3, symbol.address()),
        Value::Keyword(symbol) => mix(4, symbol.address()),
        Value::String(string) => string.bytes().fold(mix(5, 0), |hash, byte| mix(hash, u64::from(byte))),
        _ => return Err(ErrorKind::NotAKey(culprit(key))),
    })
}

fn whole(float: f64) -> Option<i64> {
    if float.fract() == 0.0 { i64::try_from(float as i128).ok() } else { None }
}

pub(crate) fn contents(value: &Value) -> u64 {
    let mut hashed = 0;
    let mut pending = vec![value];
    while let Some(value) = pending.pop() {
        let part = match value {
            Value::Cons(cell) => {
                pending.extend([&cell.rest, &cell.first]);
                6
            }
            Value::Comma(cell) | Value::CommaAt(cell) => {
                pending.push(&cell.first);
                7
            }
            Value::Table(table) => table
                .entries()
                .into_iter()
                .fold(8, |sum: u64, entry| sum.wrapping_add(mix(entry.hash, hash(&entry.value).unwrap_or_default()))),
            Value::Function(function) => Rc::as_ptr(function).addr() as u64,
            atom => hash(atom).unwrap_or_default(),
        };
        hashed = mix(hashed, part);
    }
    hashed
}

fn mix(seed: u64, value: u64) -> u64 {
    let mixed = (seed.rotate_left(29) ^ value).wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    let mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    mixed ^ (mixed >> 31)
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use super::{Entry, Node, Slot, Table};
    use crate::value::Value;

    const KEYS: u64 = 400;
    const STEPS: usize = 6000;

    fn held(table: &Table) -> Vec<(i64, i64)> {
        let pair = |entry: &&Entry| match (&entry.key, &entry.value) {
            (Value::Integer(key), Value::Integer(value)) => (*key, *value),
            _ => panic!("integers"),
        };
        table.entries().iter().map(pair).collect()
    }

    #[test]
    fn a_table_holds_what_a_list_of_pairs_would_and_its_copies_keep_what_they_held() {
        let (mut table, mut model) = (Table::default(), Vec::new());
        let mut copies = Vec::new();
        let mut random = 1_u64;
        for step in 0..STEPS {
            random = random.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            let (key, removes) = ((random >> 33) % KEYS, (random >> 20).is_multiple_of(3));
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
                table.insert(&Value::Integer(key), &Value::Integer(value)).unwrap();
            }
            assert_eq!(table.length(), model.len());
            if step % 500 == 0 {
                copies.push((table.clone(), model.clone()));
            }
        }
        copies.push((table, model));
        for (table, model) in copies {
            assert_eq!(held(&table), model);
        }
    }

    #[test]
    fn keys_with_one_hash_are_told_apart() {
        let entry = |key| Rc::new(Entry { key: Value::Integer(key), value: Value::Empty, hash: 7, order: 0 });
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
