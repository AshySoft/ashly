use std::cell::{Cell, Ref, RefCell, RefMut};
use std::mem;
use std::ops::Deref;
use std::rc::{Rc, Weak};
use std::slice;

use crate::builtins::equal_atoms;
use crate::error::Fault;
use crate::made::{Made, made};
use crate::printer::culprit;
use crate::table::{Order, Table, key_hash};
use crate::text::Text;
use crate::value::{Pending, Value, dismantle, set_aside};
#[cfg(any(test, not(feature = "runner")))]
use crate::vector::spare;
use crate::vector::{Item, Vector};

const NONE: u32 = u32::MAX;
const GROWN: u64 = u64::MAX;

pub(crate) trait Contents: Clone {
    const MADE: Made;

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
pub(crate) enum Old {
    Value(Value),
    Bytes(Box<[u8]>),
}

#[derive(Clone)]
pub(crate) enum Undo {
    Element(usize, Old),
    Key(Value, Option<Value>),
    Removed(Value, Value, Order),
    Grew(usize),
}

struct Record {
    generation: u32,
    previous: u32,
    undo: Undo,
}

#[derive(Default)]
struct Records {
    list: Vec<Record>,
    newest: Vec<(u64, u32)>,
    grows: Vec<(u32, usize)>,
}

#[repr(C)]
pub struct Stamped<T> {
    generation: Cell<u32>,
    noted: Cell<bool>,
    records: Cell<Option<Box<Records>>>,
    contents: RefCell<T>,
}

pub(crate) enum View<'a, T> {
    Newest(Ref<'a, T>),
    Copy(T),
}

pub(crate) enum Noted {
    Table(Weak<Stamped<Table>>),
    Vector(Weak<Stamped<Vector>>),
}

pub(crate) enum Candidate {
    Table(Rc<Stamped<Table>>),
    Vector(Rc<Stamped<Vector>>),
}

thread_local! {
    static NOTED: RefCell<Vec<Noted>> = const { RefCell::new(Vec::new()) };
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
            Self::Element(_, Old::Value(value)) => (Some(value), None),
            Self::Key(key, old) => (Some(key), old.as_ref()),
            Self::Removed(key, value, _) => (Some(key), Some(value)),
            Self::Element(_, Old::Bytes(_)) | Self::Grew(_) => (None, None),
        };
        first.into_iter().chain(second)
    }

    fn into_values(self) -> impl Iterator<Item = Value> {
        let (first, second) = match self {
            Self::Element(_, Old::Value(value)) => (Some(value), None),
            Self::Key(key, old) => (Some(key), old),
            Self::Removed(key, value, _) => (Some(key), Some(value)),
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
            self.grows.push((generation, length));
        } else {
            match self.newest.binary_search_by_key(&element, |&(element, _)| element) {
                Ok(place) => previous = mem::replace(&mut self.newest[place].1, at),
                Err(place) => self.newest.insert(place, (element, at)),
            }
        }
        self.list.push(Record { generation, previous, undo });
    }

    fn since(&self, stamp: u32) -> impl Iterator<Item = &Record> {
        self.list.iter().rev().take_while(move |record| record.generation >= stamp)
    }

    fn length_at(&self, stamp: u32) -> Option<usize> {
        let since = self.grows.partition_point(|&(generation, _)| generation < stamp);
        self.grows.get(since).map(|&(_, length)| length)
    }

    fn oldest(&self, stamp: u32, element: u64, same: impl Fn(&Undo) -> bool) -> Option<&Undo> {
        let Ok(place) = self.newest.binary_search_by_key(&element, |&(element, _)| element) else { return None };
        let (mut at, mut found) = (self.newest[place].1, None);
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
        for record in self.list.drain(..) {
            for value in record.undo.into_values() {
                set_aside(value, pending);
            }
        }
    }

    fn empty(&mut self) {
        if self.list.iter().any(|record| record.undo.values().any(Value::nests)) {
            dismantle(|pending| self.release(pending));
        }
        self.list.clear();
        self.newest.clear();
        self.grows.clear();
    }
}

impl Drop for Records {
    fn drop(&mut self) {
        self.empty();
    }
}

impl<T: Contents> Stamped<T> {
    pub(crate) fn new(contents: T) -> Rc<Self> {
        Rc::new(Self {
            generation: Cell::new(0),
            noted: Cell::new(false),
            records: Cell::new(None),
            contents: RefCell::new(contents),
        })
    }

    #[inline]
    pub(crate) fn at(self: &Rc<Self>, stamp: u32) -> View<'_, T> {
        if stamp == self.generation.get() {
            return View::Newest(self.contents.borrow());
        }
        self.older(stamp)
    }

    #[inline(never)]
    fn older(self: &Rc<Self>, stamp: u32) -> View<'_, T> {
        if Rc::strong_count(self) == 1 && self.roll_back(stamp) {
            return View::Newest(self.contents.borrow());
        }
        View::Copy(self.version(stamp))
    }

    #[inline]
    pub(crate) fn is_current(&self, stamp: u32) -> bool {
        stamp == self.generation.get()
    }

    pub(crate) fn newest(&self) -> Ref<'_, T> {
        self.contents.borrow()
    }

    pub(crate) fn nests(&self) -> bool {
        self.contents.try_borrow().map_or(true, |contents| contents.nests())
    }

    pub(crate) fn same(left_stamp: u32, left: &Rc<Self>, right_stamp: u32, right: &Rc<Self>) -> bool {
        left_stamp == right_stamp && Rc::ptr_eq(left, right)
    }

    #[inline]
    pub(crate) fn settle(self: &Rc<Self>, stamp: u32) {
        if stamp != self.generation.get() {
            self.settle_older(stamp);
        }
    }

    #[inline(never)]
    fn settle_older(self: &Rc<Self>, stamp: u32) {
        if Rc::strong_count(self) == 1 {
            self.roll_back(stamp);
        }
    }

    fn sees_newest(self: &Rc<Self>, stamp: u32) -> bool {
        stamp == self.generation.get() || (Rc::strong_count(self) == 1 && self.roll_back(stamp))
    }

    fn roll_back(&self, stamp: u32) -> bool {
        let Ok(mut contents) = self.contents.try_borrow_mut() else { return false };
        if let Some(mut records) = self.records.take() {
            let kept = records.list.partition_point(|record| record.generation < stamp);
            for record in records.list.drain(kept..).rev() {
                contents.undo(record.undo);
            }
            drop(contents);
            records.empty();
            self.records.set(Some(records));
        }
        self.generation.set(stamp);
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
    pub(crate) fn alone<'a>(stamp: &mut u32, structure: &'a mut Rc<Self>) -> Option<RefMut<'a, T>> {
        if Rc::strong_count(structure) > 1 {
            return None;
        }
        if *stamp != 0 || structure.generation.get() != 0 {
            structure.forget(*stamp);
            *stamp = 0;
        }
        Some(structure.contents.borrow_mut())
    }

    #[inline(never)]
    fn forget(&self, stamp: u32) {
        if stamp != self.generation.get() {
            self.roll_back(stamp);
        }
        if let Some(mut records) = self.records.take() {
            records.empty();
            self.records.set(Some(records));
        }
        self.generation.set(0);
    }

    fn fresh<'a>(stamp: &mut u32, structure: &'a mut Rc<Self>, contents: T, kind: Made) -> RefMut<'a, T> {
        made(kind);
        *structure = Self::new(contents);
        *stamp = 0;
        structure.contents.borrow_mut()
    }

    pub(crate) fn changed<'a>(stamp: &mut u32, structure: &'a mut Rc<Self>) -> RefMut<'a, T> {
        Self::changed_by(stamp, structure, T::copied, T::MADE)
    }

    pub(crate) fn changed_by<'a>(
        stamp: &mut u32,
        structure: &'a mut Rc<Self>,
        copy: impl FnOnce(&T) -> T,
        kind: Made,
    ) -> RefMut<'a, T> {
        if Rc::strong_count(structure) == 1 {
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
        structure: &mut Rc<Self>,
        (stored, kind): (&[Value], Made),
        undo: impl FnOnce(&T) -> (u64, Undo),
        change: impl FnOnce(&mut T),
    ) where
        Self: Noting,
    {
        if *stamp == 0 && structure.generation.get() == 0 && Rc::strong_count(structure) == 1 {
            return change(&mut structure.contents.borrow_mut());
        }
        Self::change_shared(stamp, structure, (stored, kind), undo, change);
    }

    #[inline(never)]
    fn change_shared(
        stamp: &mut u32,
        structure: &mut Rc<Self>,
        (stored, kind): (&[Value], Made),
        undo: impl FnOnce(&T) -> (u64, Undo),
        change: impl FnOnce(&mut T),
    ) where
        Self: Noting,
    {
        if let Some(mut contents) = Self::alone(stamp, structure) {
            return change(&mut contents);
        }
        if *stamp != structure.generation.get() {
            let copy = structure.version(*stamp);
            return change(&mut Self::fresh(stamp, structure, copy, kind));
        }
        let generation = structure.generation.get();
        let full = generation == NONE
            || structure.records_held() >= structure.contents.try_borrow().map_or(0, |held| held.most());
        if full || structure.contents.try_borrow_mut().is_err() {
            let copy = structure.contents.borrow().copied();
            return change(&mut Self::fresh(stamp, structure, copy, kind));
        }
        if stored.iter().any(Value::nests) && !structure.noted.replace(true) {
            NOTED.with_borrow_mut(|noted| noted.push(Self::noted(structure)));
        }
        let mut contents = structure.contents.borrow_mut();
        let (element, undo) = undo(&contents);
        change(&mut contents);
        drop(contents);
        let mut records = structure.records.take().unwrap_or_default();
        records.push(generation, element, undo);
        structure.records.set(Some(records));
        structure.generation.set(generation + 1);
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
            records.release(pending);
        }
    }
}

pub(crate) trait Noting {
    fn noted(structure: &Rc<Self>) -> Noted;
}

impl Noting for Stamped<Table> {
    fn noted(structure: &Rc<Self>) -> Noted {
        Noted::Table(Rc::downgrade(structure))
    }
}

impl Noting for Stamped<Vector> {
    fn noted(structure: &Rc<Self>) -> Noted {
        Noted::Vector(Rc::downgrade(structure))
    }
}

impl Noting for Stamped<Text> {
    fn noted(_: &Rc<Self>) -> Noted {
        unreachable!("a string stores no values")
    }
}

pub(crate) fn candidates() -> Vec<Candidate> {
    let candidates = NOTED.try_with(|noted| {
        let mut noted = noted.borrow_mut();
        noted.retain(|noted| match noted {
            Noted::Table(table) => table.strong_count() > 0,
            Noted::Vector(vector) => vector.strong_count() > 0,
        });
        noted
            .iter()
            .filter_map(|noted| match noted {
                Noted::Table(table) => table.upgrade().map(Candidate::Table),
                Noted::Vector(vector) => vector.upgrade().map(Candidate::Vector),
            })
            .collect()
    });
    candidates.unwrap_or_default()
}

impl Stamped<Vector> {
    #[inline]
    pub(crate) fn element(self: &Rc<Self>, stamp: u32, at: usize) -> Option<Value> {
        if stamp == self.generation.get() {
            return self.contents.borrow().get(at);
        }
        self.older_element(stamp, at)
    }

    #[inline(never)]
    fn older_element(self: &Rc<Self>, stamp: u32, at: usize) -> Option<Value> {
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
                Undo::Key(..) | Undo::Removed(..) | Undo::Grew(_) => {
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

    pub(crate) fn element_bytes(self: &Rc<Self>, stamp: u32, at: usize) -> Option<Vec<u8>> {
        if self.sees_newest(stamp) {
            return self.contents.borrow().bytes(at).map(std::borrow::Cow::into_owned);
        }
        let contents = self.contents.borrow();
        let records = self.records.take();
        let found = records.as_deref().map(|records| {
            let past = records.length_at(stamp).is_some_and(|length| at >= length);
            let old = records.oldest(stamp, at as u64, |_| true).map(|undo| match undo {
                Undo::Element(_, Old::Bytes(bytes)) => bytes.to_vec(),
                Undo::Element(_, Old::Value(_)) | Undo::Key(..) | Undo::Removed(..) | Undo::Grew(_) => {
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

    pub(crate) fn put(stamp: &mut u32, structure: &mut Rc<Self>, at: usize, value: &Value) {
        let undo = |vector: &Vector| {
            let old = vector.slot(at).expect("a place is within its vector").clone();
            (at as u64, Undo::Element(at, Old::Value(old)))
        };
        Self::change(stamp, structure, (slice::from_ref(value), Made::Vector), undo, |vector| {
            vector.set(at, value.clone());
        });
    }

    pub(crate) fn rewrite(stamp: &mut u32, structure: &mut Rc<Self>, at: usize, change: impl FnOnce(&mut Vector)) {
        let undo = |vector: &Vector| {
            let old = vector.bytes(at).expect("a place is within its vector").into_owned().into_boxed_slice();
            (at as u64, Undo::Element(at, Old::Bytes(old)))
        };
        Self::change(stamp, structure, (&[], Made::Vector), undo, change);
    }

    pub(crate) fn grow(stamp: &mut u32, structure: &mut Rc<Self>, stored: &[Value], grow: impl FnOnce(&mut Vector)) {
        Self::change(stamp, structure, (stored, Made::Vector), |vector| (GROWN, Undo::Grew(vector.length())), grow);
    }
}

impl Stamped<Table> {
    #[inline]
    pub(crate) fn lookup(self: &Rc<Self>, stamp: u32, key: &Value) -> Result<Option<Value>, Fault> {
        if stamp == self.generation.get() {
            return Ok(self.contents.borrow().get(key)?.cloned());
        }
        self.older_lookup(stamp, key)
    }

    #[inline(never)]
    fn older_lookup(self: &Rc<Self>, stamp: u32, key: &Value) -> Result<Option<Value>, Fault> {
        if self.sees_newest(stamp) {
            return Ok(self.contents.borrow().get(key)?.cloned());
        }
        let contents = self.contents.borrow();
        let held = contents.get(key)?.cloned();
        let records = self.records.take();
        let same = |undo: &Undo| matches!(undo, Undo::Key(recorded, _) | Undo::Removed(recorded, ..) if equal_atoms(recorded, key));
        let old =
            records.as_deref().and_then(|records| records.oldest(stamp, key_hash(key), same)).map(|undo| match undo {
                Undo::Key(_, old) => old.clone(),
                Undo::Removed(_, value, _) => Some(value.clone()),
                Undo::Element(..) | Undo::Grew(_) => unreachable!("a table's key records its key"),
            });
        self.records.set(records);
        Ok(old.unwrap_or(held))
    }

    pub(crate) fn put(
        stamp: &mut u32,
        structure: &mut Rc<Self>,
        (key, value): (&Value, &Value),
        kind: Made,
    ) -> Result<(), Fault> {
        if !key.is_key() {
            return Err(Fault::NotAKey(culprit(key)));
        }
        let undo = |table: &Table| {
            let old = table.get(key).expect("a key was checked").cloned();
            (key_hash(key), Undo::Key(key.clone(), old))
        };
        let change = |table: &mut Table| {
            table.position = None;
            table.insert(key.clone(), value.clone()).expect("a key was checked");
        };
        Self::change(stamp, structure, (slice::from_ref(value), kind), undo, change);
        Ok(())
    }

    pub(crate) fn remove(stamp: &mut u32, structure: &mut Rc<Self>, key: &Value, kind: Made) -> Result<(), Fault> {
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
            table.position = None;
            table.remove(key).expect("a key was checked");
        };
        Self::change(stamp, structure, (&[], kind), undo, change);
        Ok(())
    }
}

pub(crate) struct Places<'a> {
    text: Ref<'a, Text>,
    length: usize,
}

impl Places<'_> {
    #[inline]
    pub(crate) fn text(&self) -> &str {
        &self.text.as_str()[..self.length]
    }

    #[inline]
    pub(crate) fn count(&self) -> usize {
        self.text.count(self.length)
    }

    #[inline]
    pub(crate) fn start(&self, position: usize) -> Option<usize> {
        self.text.start(self.length, position)
    }
}

impl Stamped<Text> {
    #[inline]
    pub(crate) fn text(self: &Rc<Self>, stamp: u32) -> Ref<'_, str> {
        if stamp == self.generation.get() {
            return Ref::map(self.contents.borrow(), Text::as_str);
        }
        self.older_text(stamp)
    }

    #[inline(never)]
    fn older_text(self: &Rc<Self>, stamp: u32) -> Ref<'_, str> {
        let length = self.older_length(stamp);
        Ref::map(self.contents.borrow(), |text| &text.as_str()[..length.unwrap_or(text.len())])
    }

    #[inline(never)]
    fn older_length(self: &Rc<Self>, stamp: u32) -> Option<usize> {
        if self.sees_newest(stamp) {
            return None;
        }
        let records = self.records.take();
        let length = records.as_deref().and_then(|records| records.length_at(stamp));
        self.records.set(records);
        length
    }

    #[inline]
    pub(crate) fn places(self: &Rc<Self>, stamp: u32) -> Places<'_> {
        if stamp == self.generation.get() {
            let text = self.contents.borrow();
            if !text.wants_index() {
                let length = text.len();
                return Places { text, length };
            }
        }
        self.found_places(stamp)
    }

    #[inline(never)]
    fn found_places(self: &Rc<Self>, stamp: u32) -> Places<'_> {
        let older = if stamp == self.generation.get() { None } else { self.older_length(stamp) };
        if self.contents.borrow().wants_index()
            && let Ok(mut contents) = self.contents.try_borrow_mut()
        {
            contents.find();
        }
        let text = self.contents.borrow();
        let length = older.unwrap_or(text.len());
        Places { text, length }
    }

    pub(crate) fn append(stamp: &mut u32, structure: &mut Rc<Self>, write: impl FnOnce(&mut String)) {
        let grew = |text: &Text| (GROWN, Undo::Grew(text.len()));
        Self::change(stamp, structure, (&[], Made::String), grew, |text| text.push(write));
    }
}

impl Contents for Vector {
    const MADE: Made = Made::Vector;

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
            Undo::Key(..) | Undo::Removed(..) => unreachable!("a vector records elements"),
        }
    }

    fn emptied(&self) -> Self {
        Vector::new(self.item().clone())
    }
}

impl Contents for Table {
    const MADE: Made = Made::Table;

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
            Undo::Key(key, Some(old)) => self.insert(key, old).expect("a recorded key is a key"),
            Undo::Key(key, None) => self.remove(&key).expect("a recorded key is a key"),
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
            Undo::Element(..) | Undo::Key(..) | Undo::Removed(..) => unreachable!("a string only grows"),
        }
    }

    fn emptied(&self) -> Self {
        Self::default()
    }

    fn version<'a>(newest: &Self, undos: impl Iterator<Item = &'a Undo>) -> Self {
        let length = undos.fold(newest.len(), |length, undo| match undo {
            Undo::Grew(old) => *old,
            Undo::Element(..) | Undo::Key(..) | Undo::Removed(..) => length,
        });
        Self::new(newest.as_str()[..length].to_owned())
    }
}

impl Value {
    pub(crate) fn as_text(&self) -> Option<Ref<'_, str>> {
        match self {
            Value::String(stamp, text) => Some(text.text(*stamp)),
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
    use std::rc::Rc;

    use super::Stamped;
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
        let held = Rc::clone(&table);
        Stamped::<Table>::put(&mut stamp, &mut table, (&Value::Integer(1), &Value::Integer(1)), Made::Table).unwrap();
        assert_eq!(room(&table).map(|(length, _)| length), Some(1));
        drop(held);
        Stamped::<Table>::put(&mut stamp, &mut table, (&Value::Integer(1), &Value::Integer(2)), Made::Table).unwrap();
        assert!(matches!(room(&table), Some((0, capacity)) if capacity > 0), "{:?}", room(&table));
    }
}
