use std::cell::Cell;
use std::mem::{self, offset_of};
use std::ops::Deref;
use std::slice;

use crate::builtins::equal_atoms;
use crate::error::Fault;
use crate::layout::{Array, Counted, Heap, Kind, Lent, List, Maybe, Ref, RefMut};
use crate::made::{Made, made};
use crate::printer::culprit;
use crate::table::{Order, Table, key_hash};
use crate::text::{Text, starts};
use crate::value::{Pending, Value, dismantle, set_aside};
#[cfg(any(test, not(feature = "runner")))]
use crate::vector::spare;
use crate::vector::{Item, Vector};

const NONE: u32 = u32::MAX;
const GROWN: u64 = u64::MAX;

pub(crate) const GENERATION: usize = generation::<Table>();

const _: () = assert!(generation::<Vector>() == GENERATION && generation::<Text>() == GENERATION);

pub(crate) trait Contents: Clone + 'static {
    const MADE: Made;
    const KIND: Kind;

    fn nests(&self) -> bool;

    fn release(&mut self, pending: &mut Vec<Pending>);

    fn most(&self) -> usize;

    fn undo(&mut self, undo: Undo);

    fn emptied(&self) -> Self;

    fn copied(&self) -> Self {
        self.clone()
    }

    fn version<'a>(newest: &Self, undos: impl Iterator<Item = &'a Undo>) -> Self {
        let mut copy = newest.copied();
        for undo in undos {
            copy.undo(undo.clone());
        }
        copy
    }
}

#[derive(Clone)]
#[repr(u8)]
pub(crate) enum Old {
    Value(Value),
    Bytes(Array<u8>),
}

#[derive(Clone)]
#[repr(u8)]
pub(crate) enum Undo {
    Element(usize, Old),
    Key(Value, Value),
    Added(Value),
    Removed(Value, Value, Order),
    Grew(usize),
}

#[repr(C)]
struct Record {
    generation: u32,
    previous: u32,
    undo: Undo,
}

#[repr(C)]
struct Newest {
    element: u64,
    at: u32,
}

#[repr(C)]
struct Growth {
    generation: u32,
    length: usize,
}

#[derive(Default)]
#[repr(C)]
struct Records {
    list: Array<Record>,
    newest: Array<Newest>,
    grows: Array<Growth>,
}

#[repr(C)]
pub struct Stamped<T> {
    records: Cell<Option<Counted<Records>>>,
    contents: Lent<T, Cell<u32>>,
}

const fn generation<T: Contents>() -> usize {
    Counted::<Stamped<T>>::BODY + offset_of!(Stamped<T>, contents) + offset_of!(Lent<T, Cell<u32>>, beside)
}

pub(crate) enum View<'a, T> {
    Newest(Ref<'a, T>),
    Copy(T),
}

impl<T> Deref for View<'_, T> {
    type Target = T;

    fn deref(&self) -> &T {
        match self {
            Self::Newest(contents) => contents,
            Self::Copy(contents) => contents,
        }
    }
}

impl Undo {
    fn values(&self) -> impl Iterator<Item = &Value> {
        let (first, second) = match self {
            Self::Element(_, Old::Value(value)) | Self::Added(value) => (Some(value), None),
            Self::Key(key, value) | Self::Removed(key, value, _) => (Some(key), Some(value)),
            Self::Element(_, Old::Bytes(_)) | Self::Grew(_) => (None, None),
        };
        first.into_iter().chain(second)
    }

    fn into_values(self) -> impl Iterator<Item = Value> {
        let (first, second) = match self {
            Self::Element(_, Old::Value(value)) | Self::Added(value) => (Some(value), None),
            Self::Key(key, value) | Self::Removed(key, value, _) => (Some(key), Some(value)),
            Self::Element(_, Old::Bytes(_)) | Self::Grew(_) => (None, None),
        };
        first.into_iter().chain(second)
    }
}

impl Records {
    fn push(&mut self, generation: u32, element: u64, undo: Undo) {
        let at = u32::try_from(self.list.len()).expect("undo records are capped");
        let mut previous = NONE;
        if let Undo::Grew(length) = undo {
            self.grows.push(Growth { generation, length });
        } else {
            match self.newest.binary_search_by_key(&element, |newest| newest.element) {
                Ok(place) => previous = mem::replace(&mut self.newest[place].at, at),
                Err(place) => self.newest.edit().insert(place, Newest { element, at }),
            }
        }
        self.list.push(Record { generation, previous, undo });
    }

    fn since(&self, stamp: u32) -> impl Iterator<Item = &Record> {
        self.list.iter().rev().take_while(move |record| record.generation >= stamp)
    }

    fn length_at(&self, stamp: u32) -> Option<usize> {
        let since = self.grows.partition_point(|growth| growth.generation < stamp);
        self.grows.get(since).map(|growth| growth.length)
    }

    fn oldest(&self, stamp: u32, element: u64, same: impl Fn(&Undo) -> bool) -> Option<&Undo> {
        let Ok(place) = self.newest.binary_search_by_key(&element, |newest| newest.element) else { return None };
        let (mut at, mut found) = (self.newest[place].at, None);
        while at != NONE {
            let record = &self.list[at as usize];
            if record.generation < stamp {
                break;
            }
            if same(&record.undo) {
                found = Some(&record.undo);
            }
            at = record.previous;
        }
        found
    }

    fn release(&mut self, pending: &mut Vec<Pending>) {
        for record in self.list.edit().drain(..) {
            for value in record.undo.into_values() {
                set_aside(value, pending);
            }
        }
    }

    fn empty(&mut self) {
        if self.list.iter().any(|record| record.undo.values().any(Value::nests)) {
            dismantle(|pending| self.release(pending));
        }
        self.list.edit().clear();
        self.newest.edit().clear();
        self.grows.edit().clear();
    }
}

impl Drop for Records {
    fn drop(&mut self) {
        self.empty();
    }
}

impl Heap for Records {
    const KIND: Kind = Kind::Records;
    type Part = ();
}

fn held(records: &mut Counted<Records>) -> &mut Records {
    Counted::get_mut(records).expect("one structure holds its records")
}

impl<T: Contents> Heap for Stamped<T> {
    const KIND: Kind = T::KIND;
    type Part = ();
}

impl<T: Contents> Stamped<T> {
    pub(crate) fn new(contents: T) -> Counted<Self> {
        Counted::new(Self { records: Cell::new(None), contents: Lent::beside(Cell::new(0), contents) })
    }

    #[inline]
    fn generation(&self) -> &Cell<u32> {
        &self.contents.beside
    }

    #[inline]
    pub(crate) fn is_current(&self, stamp: u32) -> bool {
        stamp == self.generation().get()
    }

    pub(crate) fn newest(&self) -> Ref<'_, T> {
        self.contents.borrow()
    }

    pub(crate) fn nests(&self) -> bool {
        self.contents.try_borrow().is_none_or(|contents| contents.nests())
    }

    pub(crate) fn same(left_stamp: u32, left: &Counted<Self>, right_stamp: u32, right: &Counted<Self>) -> bool {
        left_stamp == right_stamp && Counted::ptr_eq(left, right)
    }

    fn roll_back(&self, stamp: u32) -> bool {
        let Some(mut contents) = self.contents.try_borrow_mut() else { return false };
        if let Some(mut records) = self.records.take() {
            let kept = records.list.partition_point(|record| record.generation < stamp);
            for record in held(&mut records).list.edit().drain(kept..).rev() {
                contents.undo(record.undo);
            }
            drop(contents);
            held(&mut records).empty();
            self.records.set(Some(records));
        }
        self.generation().set(stamp);
        true
    }

    fn version(&self, stamp: u32) -> T {
        let contents = self.contents.borrow();
        let records = self.records.take();
        let undos = records.iter().flat_map(|records| records.since(stamp)).map(|record| &record.undo);
        let copy = T::version(&contents, undos);
        self.records.set(records);
        copy
    }

    fn records_held(&self) -> usize {
        let records = self.records.take();
        let held = records.as_ref().map_or(0, |records| records.list.len());
        self.records.set(records);
        held
    }

    #[inline]
    pub(crate) fn alone<'a>(stamp: &mut u32, structure: &'a mut Counted<Self>) -> Option<RefMut<'a, T>> {
        if Counted::count(structure) > 1 {
            return None;
        }
        if *stamp != 0 || structure.generation().get() != 0 {
            structure.forget(*stamp);
            *stamp = 0;
        }
        Some(structure.contents.borrow_mut())
    }

    #[inline(never)]
    fn forget(&self, stamp: u32) {
        if stamp != self.generation().get() {
            self.roll_back(stamp);
        }
        if let Some(mut records) = self.records.take() {
            held(&mut records).empty();
            self.records.set(Some(records));
        }
        self.generation().set(0);
    }

    fn fresh<'a>(stamp: &mut u32, structure: &'a mut Counted<Self>, contents: T, kind: Made) -> RefMut<'a, T> {
        made(kind);
        *structure = Self::new(contents);
        *stamp = 0;
        structure.contents.borrow_mut()
    }

    pub(crate) fn changed<'a>(stamp: &mut u32, structure: &'a mut Counted<Self>) -> RefMut<'a, T> {
        Self::changed_by(stamp, structure, T::copied, T::MADE)
    }

    pub(crate) fn changed_by<'a>(
        stamp: &mut u32,
        structure: &'a mut Counted<Self>,
        copy: impl FnOnce(&T) -> T,
        kind: Made,
    ) -> RefMut<'a, T> {
        if Counted::count(structure) == 1 {
            return Self::alone(stamp, structure).expect("a structure no other reference holds");
        }
        let copy = match structure.at(*stamp) {
            View::Newest(newest) => copy(&newest),
            View::Copy(version) => version,
        };
        Self::fresh(stamp, structure, copy, kind)
    }

    #[inline]
    pub(crate) fn change(
        stamp: &mut u32,
        structure: &mut Counted<Self>,
        (stored, kind): (&[Value], Made),
        undo: impl FnOnce(&T) -> (u64, Undo),
        change: impl FnOnce(&mut T),
    ) {
        if *stamp == 0 && structure.generation().get() == 0 && Counted::count(structure) == 1 {
            return change(&mut structure.contents.borrow_mut());
        }
        Self::change_shared(stamp, structure, (stored, kind), undo, change);
    }

    #[inline(never)]
    fn change_shared(
        stamp: &mut u32,
        structure: &mut Counted<Self>,
        (stored, kind): (&[Value], Made),
        undo: impl FnOnce(&T) -> (u64, Undo),
        change: impl FnOnce(&mut T),
    ) {
        if let Some(mut contents) = Self::alone(stamp, structure) {
            return change(&mut contents);
        }
        if *stamp != structure.generation().get() {
            let copy = structure.version(*stamp);
            return change(&mut Self::fresh(stamp, structure, copy, kind));
        }
        let generation = structure.generation().get();
        let full = generation == NONE
            || structure.records_held() >= structure.contents.try_borrow().map_or(0, |held| held.most());
        if full || structure.contents.is_lent() {
            let copy = structure.contents.borrow().copied();
            return change(&mut Self::fresh(stamp, structure, copy, kind));
        }
        if stored.iter().any(Value::nests) {
            Counted::list(structure, List::Noted);
        }
        let mut contents = structure.contents.borrow_mut();
        let (element, undo) = undo(&contents);
        change(&mut contents);
        drop(contents);
        let mut records = structure.records.take().unwrap_or_else(|| Counted::new(Records::default()));
        held(&mut records).push(generation, element, undo);
        structure.records.set(Some(records));
        structure.generation().set(generation + 1);
        *stamp = generation + 1;
    }

    pub(crate) fn recorded(&self) -> Vec<Value> {
        let _held = self.contents.borrow();
        let records = self.records.take();
        let values = records.iter().flat_map(|records| &records.list).flat_map(|record| record.undo.values().cloned());
        let values = values.collect();
        self.records.set(records);
        values
    }

    pub(crate) fn clear(&self) {
        let records = self.records.take();
        let emptied = self.contents.borrow().emptied();
        let old = self.contents.replace(emptied);
        drop(old);
        drop(records);
    }

    pub(crate) fn release(&mut self, pending: &mut Vec<Pending>) {
        self.contents.get_mut().release(pending);
        if let Some(records) = self.records.get_mut() {
            held(records).release(pending);
        }
    }
}

impl<T: Contents> Counted<Stamped<T>> {
    #[inline]
    pub(crate) fn at(&self, stamp: u32) -> View<'_, T> {
        if stamp == self.generation().get() {
            return View::Newest(self.contents.borrow());
        }
        self.older(stamp)
    }

    #[inline(never)]
    fn older(&self, stamp: u32) -> View<'_, T> {
        if Self::count(self) == 1 && self.roll_back(stamp) {
            return View::Newest(self.contents.borrow());
        }
        View::Copy(self.version(stamp))
    }

    #[inline]
    pub(crate) fn settle(&self, stamp: u32) {
        if stamp != self.generation().get() {
            self.settle_older(stamp);
        }
    }

    #[inline(never)]
    fn settle_older(&self, stamp: u32) {
        if Self::count(self) == 1 {
            self.roll_back(stamp);
        }
    }

    fn sees_newest(&self, stamp: u32) -> bool {
        stamp == self.generation().get() || (Self::count(self) == 1 && self.roll_back(stamp))
    }
}

impl Counted<Stamped<Vector>> {
    #[inline]
    pub(crate) fn element(&self, stamp: u32, at: usize) -> Option<Value> {
        if stamp == self.generation().get() {
            return self.contents.borrow().get(at);
        }
        self.older_element(stamp, at)
    }

    #[inline(never)]
    fn older_element(&self, stamp: u32, at: usize) -> Option<Value> {
        if self.sees_newest(stamp) {
            return self.contents.borrow().get(at);
        }
        let contents = self.contents.borrow();
        let records = self.records.take();
        let found = records.as_deref().map(|records| {
            let past = records.length_at(stamp).is_some_and(|length| at >= length);
            let old = records.oldest(stamp, at as u64, |_| true).map(|undo| match undo {
                Undo::Element(_, Old::Value(value)) => value.clone(),
                Undo::Element(_, Old::Bytes(bytes)) => contents.item().read(bytes),
                Undo::Key(..) | Undo::Added(_) | Undo::Removed(..) | Undo::Grew(_) => {
                    unreachable!("a vector's element records its element")
                }
            });
            (past, old)
        });
        self.records.set(records);
        match found {
            Some((true, _)) => None,
            Some((false, Some(old))) => Some(old),
            _ => contents.get(at),
        }
    }

    pub(crate) fn element_bytes(&self, stamp: u32, at: usize) -> Option<Vec<u8>> {
        if self.sees_newest(stamp) {
            return self.contents.borrow().bytes(at).map(std::borrow::Cow::into_owned);
        }
        let contents = self.contents.borrow();
        let records = self.records.take();
        let found = records.as_deref().map(|records| {
            let past = records.length_at(stamp).is_some_and(|length| at >= length);
            let old = records.oldest(stamp, at as u64, |_| true).map(|undo| match undo {
                Undo::Element(_, Old::Bytes(bytes)) => bytes.to_vec(),
                Undo::Element(_, Old::Value(_))
                | Undo::Key(..)
                | Undo::Added(_)
                | Undo::Removed(..)
                | Undo::Grew(_) => {
                    unreachable!("a packed vector's element records its bytes")
                }
            });
            (past, old)
        });
        self.records.set(records);
        match found {
            Some((true, _)) => None,
            Some((false, Some(old))) => Some(old),
            _ => contents.bytes(at).map(std::borrow::Cow::into_owned),
        }
    }
}

impl Stamped<Vector> {
    pub(crate) fn put(stamp: &mut u32, structure: &mut Counted<Self>, at: usize, value: &Value) {
        let undo = |vector: &Vector| {
            let old = vector.slot(at).expect("a place is within its vector").clone();
            (at as u64, Undo::Element(at, Old::Value(old)))
        };
        Self::change(stamp, structure, (slice::from_ref(value), Made::Vector), undo, |vector| {
            vector.set(at, value.clone());
        });
    }

    pub(crate) fn rewrite(stamp: &mut u32, structure: &mut Counted<Self>, at: usize, change: impl FnOnce(&mut Vector)) {
        let undo = |vector: &Vector| {
            let old = Array::from(vector.bytes(at).expect("a place is within its vector").into_owned());
            (at as u64, Undo::Element(at, Old::Bytes(old)))
        };
        Self::change(stamp, structure, (&[], Made::Vector), undo, change);
    }

    pub(crate) fn grow(
        stamp: &mut u32,
        structure: &mut Counted<Self>,
        stored: &[Value],
        grow: impl FnOnce(&mut Vector),
    ) {
        Self::change(stamp, structure, (stored, Made::Vector), |vector| (GROWN, Undo::Grew(vector.length())), grow);
    }
}

impl Counted<Stamped<Table>> {
    #[inline]
    pub(crate) fn lookup(&self, stamp: u32, key: &Value) -> Result<Option<Value>, Fault> {
        if stamp == self.generation().get() {
            return Ok(self.contents.borrow().get(key)?.cloned());
        }
        self.older_lookup(stamp, key)
    }

    #[inline(never)]
    fn older_lookup(&self, stamp: u32, key: &Value) -> Result<Option<Value>, Fault> {
        if self.sees_newest(stamp) {
            return Ok(self.contents.borrow().get(key)?.cloned());
        }
        let contents = self.contents.borrow();
        let held = contents.get(key)?.cloned();
        let records = self.records.take();
        let same = |undo: &Undo| matches!(undo, Undo::Key(recorded, _) | Undo::Added(recorded) | Undo::Removed(recorded, ..) if equal_atoms(recorded, key));
        let old =
            records.as_deref().and_then(|records| records.oldest(stamp, key_hash(key), same)).map(|undo| match undo {
                Undo::Key(_, old) | Undo::Removed(_, old, _) => Some(old.clone()),
                Undo::Added(_) => None,
                Undo::Element(..) | Undo::Grew(_) => unreachable!("a table's key records its key"),
            });
        self.records.set(records);
        Ok(old.unwrap_or(held))
    }
}

impl Stamped<Table> {
    pub(crate) fn put(
        stamp: &mut u32,
        structure: &mut Counted<Self>,
        (key, value): (&Value, &Value),
        kind: Made,
    ) -> Result<(), Fault> {
        if !key.is_key() {
            return Err(Fault::NotAKey(culprit(key)));
        }
        let undo = |table: &Table| {
            let undo = match table.get(key).expect("a key was checked") {
                Some(old) => Undo::Key(key.clone(), old.clone()),
                None => Undo::Added(key.clone()),
            };
            (key_hash(key), undo)
        };
        let change = |table: &mut Table| {
            table.position = Maybe::Nothing;
            table.insert(key.clone(), value.clone()).expect("a key was checked");
        };
        Self::change(stamp, structure, (slice::from_ref(value), kind), undo, change);
        Ok(())
    }

    pub(crate) fn remove(stamp: &mut u32, structure: &mut Counted<Self>, key: &Value, kind: Made) -> Result<(), Fault> {
        if !key.is_key() {
            return Err(Fault::NotAKey(culprit(key)));
        }
        if structure.lookup(*stamp, key)?.is_none() {
            return Ok(());
        }
        let undo = |table: &Table| {
            let (held, value, order) = table.held(key).expect("a held key");
            (key_hash(key), Undo::Removed(held.clone(), value.clone(), order))
        };
        let change = |table: &mut Table| {
            table.position = Maybe::Nothing;
            table.remove(key).expect("a key was checked");
        };
        Self::change(stamp, structure, (&[], kind), undo, change);
        Ok(())
    }
}

pub(crate) enum Places<'a> {
    Held(Ref<'a, Text>, usize),
    Short(&'a str),
}

impl Places<'_> {
    #[inline]
    pub(crate) fn text(&self) -> &str {
        match self {
            Self::Held(text, length) => &text.as_str()[..*length],
            Self::Short(text) => text,
        }
    }

    #[inline]
    pub(crate) fn count(&self) -> usize {
        match self {
            Self::Held(text, length) => text.count(*length),
            Self::Short(text) => text.chars().count(),
        }
    }

    #[inline]
    pub(crate) fn start(&self, position: usize) -> Option<usize> {
        match self {
            Self::Held(text, length) => text.start(*length, position),
            Self::Short(text) => starts(text).nth(position),
        }
    }
}

impl Counted<Stamped<Text>> {
    #[inline]
    pub(crate) fn text(&self, stamp: u32) -> Ref<'_, str> {
        if stamp == self.generation().get() {
            return Ref::map(self.contents.borrow(), Text::as_str);
        }
        self.older_text(stamp)
    }

    #[inline(never)]
    fn older_text(&self, stamp: u32) -> Ref<'_, str> {
        let length = self.older_length(stamp);
        Ref::map(self.contents.borrow(), |text| &text.as_str()[..length.unwrap_or(text.len())])
    }

    #[inline(never)]
    fn older_length(&self, stamp: u32) -> Option<usize> {
        if self.sees_newest(stamp) {
            return None;
        }
        let records = self.records.take();
        let length = records.as_deref().and_then(|records| records.length_at(stamp));
        self.records.set(records);
        length
    }

    #[inline]
    pub(crate) fn places(&self, stamp: u32) -> Places<'_> {
        if stamp == self.generation().get() {
            let text = self.contents.borrow();
            if !text.wants_index() {
                let length = text.len();
                return Places::Held(text, length);
            }
        }
        self.found_places(stamp)
    }

    #[inline(never)]
    fn found_places(&self, stamp: u32) -> Places<'_> {
        let older = if stamp == self.generation().get() { None } else { self.older_length(stamp) };
        if self.contents.borrow().wants_index()
            && let Some(mut contents) = self.contents.try_borrow_mut()
        {
            contents.find();
        }
        let text = self.contents.borrow();
        let length = older.unwrap_or(text.len());
        Places::Held(text, length)
    }
}

impl Stamped<Text> {
    pub(crate) fn append(stamp: &mut u32, structure: &mut Counted<Self>, write: impl FnOnce(&mut String)) {
        let grew = |text: &Text| (GROWN, Undo::Grew(text.len()));
        Self::change(stamp, structure, (&[], Made::String), grew, |text| text.push(write));
    }
}

impl Contents for Vector {
    const MADE: Made = Made::Vector;
    const KIND: Kind = Kind::Vector;

    fn nests(&self) -> bool {
        self.is_any()
    }

    #[cfg(any(test, not(feature = "runner")))]
    fn copied(&self) -> Self {
        spare::copied(self)
    }

    fn release(&mut self, pending: &mut Vec<Pending>) {
        Vector::release(self, pending);
    }

    fn most(&self) -> usize {
        match self.item() {
            Item::Any => (self.length() / 8).clamp(2, 50),
            Item::Number(_) | Item::Record(_) => (self.length() / 512).clamp(1, 8),
        }
    }

    fn undo(&mut self, undo: Undo) {
        match undo {
            Undo::Element(at, Old::Value(value)) => self.set(at, value),
            Undo::Element(at, Old::Bytes(bytes)) => self.put_element_bytes(at, &bytes),
            Undo::Grew(length) => self.truncate(length),
            Undo::Key(..) | Undo::Added(_) | Undo::Removed(..) => unreachable!("a vector records elements"),
        }
    }

    fn emptied(&self) -> Self {
        Vector::new(self.item().clone())
    }
}

impl Contents for Table {
    const MADE: Made = Made::Table;
    const KIND: Kind = Kind::Table;

    fn nests(&self) -> bool {
        true
    }

    fn release(&mut self, pending: &mut Vec<Pending>) {
        Table::release(self, pending);
    }

    fn most(&self) -> usize {
        6
    }

    fn undo(&mut self, undo: Undo) {
        match undo {
            Undo::Key(key, old) => self.insert(key, old).expect("a recorded key is a key"),
            Undo::Added(key) => self.remove(&key).expect("a recorded key is a key"),
            Undo::Removed(key, value, order) => self.restore(key, value, order),
            Undo::Element(..) | Undo::Grew(_) => unreachable!("a table records keys"),
        }
    }

    fn emptied(&self) -> Self {
        Table::default()
    }
}

impl Contents for Text {
    const MADE: Made = Made::String;
    const KIND: Kind = Kind::String;

    fn nests(&self) -> bool {
        false
    }

    fn release(&mut self, _: &mut Vec<Pending>) {}

    fn most(&self) -> usize {
        (self.len() / 512).max(4)
    }

    fn undo(&mut self, undo: Undo) {
        match undo {
            Undo::Grew(length) => self.truncate(length),
            Undo::Element(..) | Undo::Key(..) | Undo::Added(_) | Undo::Removed(..) => {
                unreachable!("a string only grows")
            }
        }
    }

    fn emptied(&self) -> Self {
        Self::default()
    }

    fn version<'a>(newest: &Self, undos: impl Iterator<Item = &'a Undo>) -> Self {
        let length = undos.fold(newest.len(), |length, undo| match undo {
            Undo::Grew(old) => *old,
            Undo::Element(..) | Undo::Key(..) | Undo::Added(_) | Undo::Removed(..) => length,
        });
        Self::new(newest.as_str()[..length].to_owned())
    }
}

impl Value {
    pub(crate) fn as_text(&self) -> Option<Ref<'_, str>> {
        match self {
            Value::String(stamp, text) => Some(text.text(*stamp)),
            Value::Short(short) => Some(Ref::unmarked(short.as_str())),
            _ => None,
        }
    }

    pub(crate) fn places(&self) -> Option<Places<'_>> {
        match self {
            Value::String(stamp, text) => Some(text.places(*stamp)),
            Value::Short(short) => Some(Places::Short(short.as_str())),
            _ => None,
        }
    }

    pub(crate) fn as_vector(&self) -> Option<View<'_, Vector>> {
        match self {
            Value::Vector(stamp, vector) => Some(vector.at(*stamp)),
            _ => None,
        }
    }

    pub(crate) fn as_table(&self) -> Option<View<'_, Table>> {
        match self {
            Value::Table(stamp, table) => Some(table.at(*stamp)),
            _ => None,
        }
    }

    pub(crate) fn as_set(&self) -> Option<View<'_, Table>> {
        match self {
            Value::Set(stamp, set) => Some(set.at(*stamp)),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Stamped;
    use crate::layout::Counted;
    use crate::made::Made;
    use crate::table::Table;
    use crate::value::Value;

    fn room(table: &Stamped<Table>) -> Option<(usize, usize)> {
        let records = table.records.take();
        let room = records.as_ref().map(|records| (records.list.len(), records.list.capacity()));
        table.records.set(records);
        room
    }

    #[test]
    fn a_table_alone_again_keeps_the_room_of_its_records_for_its_next_shared_change() {
        let (mut stamp, mut table) = (0, Stamped::new(Table::default()));
        let held = Counted::clone(&table);
        Stamped::<Table>::put(&mut stamp, &mut table, (&Value::Integer(1), &Value::Integer(1)), Made::Table).unwrap();
        assert_eq!(room(&table).map(|(length, _)| length), Some(1));
        drop(held);
        Stamped::<Table>::put(&mut stamp, &mut table, (&Value::Integer(1), &Value::Integer(2)), Made::Table).unwrap();
        assert!(matches!(room(&table), Some((0, capacity)) if capacity > 0), "{:?}", room(&table));
    }
}
