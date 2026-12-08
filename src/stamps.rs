use std::cell::{Cell, Ref, RefCell};
use std::ops::Deref;
use std::rc::Rc;

use crate::table::Table;
use crate::value::{Pending, Value};
use crate::vector::Vector;

pub(crate) trait Contents: Clone {
    fn nests(&self) -> bool;

    fn release(&mut self, pending: &mut Vec<Pending>);
}

impl Contents for Vector {
    fn nests(&self) -> bool {
        self.is_any()
    }

    fn release(&mut self, pending: &mut Vec<Pending>) {
        Vector::release(self, pending);
    }
}

impl Contents for Table {
    fn nests(&self) -> bool {
        true
    }

    fn release(&mut self, pending: &mut Vec<Pending>) {
        Table::release(self, pending);
    }
}

impl Contents for String {
    fn nests(&self) -> bool {
        false
    }

    fn release(&mut self, _: &mut Vec<Pending>) {}
}

pub struct Stamped<T> {
    generation: Cell<u32>,
    contents: RefCell<T>,
}

pub(crate) enum View<'a, T> {
    Newest(Ref<'a, T>),
}

impl<T> Deref for View<'_, T> {
    type Target = T;

    fn deref(&self) -> &T {
        match self {
            Self::Newest(contents) => contents,
        }
    }
}

impl<T: Contents> Stamped<T> {
    pub(crate) fn new(contents: T) -> Rc<Self> {
        Rc::new(Self { generation: Cell::new(0), contents: RefCell::new(contents) })
    }

    pub(crate) fn at(self: &Rc<Self>, stamp: u32) -> View<'_, T> {
        debug_assert_eq!(stamp, self.generation.get(), "a reference sees its structure's generation");
        View::Newest(self.contents.borrow())
    }

    pub(crate) fn changed<'a>(stamp: &mut u32, structure: &'a mut Rc<Self>) -> &'a mut T {
        Self::changed_by(stamp, structure, T::clone)
    }

    pub(crate) fn changed_by<'a>(
        stamp: &mut u32,
        structure: &'a mut Rc<Self>,
        copy: impl FnOnce(&T) -> T,
    ) -> &'a mut T {
        if Rc::get_mut(structure).is_none() {
            let copy = copy(&structure.at(*stamp));
            *structure = Self::new(copy);
            *stamp = 0;
        }
        Rc::get_mut(structure).expect("a structure no other reference holds").contents.get_mut()
    }

    pub(crate) fn alone(structure: &mut Rc<Self>) -> Option<&mut T> {
        Rc::get_mut(structure).map(|alone| alone.contents.get_mut())
    }

    pub(crate) fn same(left_stamp: u32, left: &Rc<Self>, right_stamp: u32, right: &Rc<Self>) -> bool {
        left_stamp == right_stamp && Rc::ptr_eq(left, right)
    }

    pub(crate) fn newest(&self) -> Ref<'_, T> {
        self.contents.borrow()
    }

    pub(crate) fn nests(&self) -> bool {
        self.contents.try_borrow().map_or(true, |contents| contents.nests())
    }

    pub(crate) fn release(&mut self, pending: &mut Vec<Pending>) {
        self.contents.get_mut().release(pending);
    }
}

impl Stamped<String> {
    pub(crate) fn text(self: &Rc<Self>, stamp: u32) -> Ref<'_, str> {
        debug_assert_eq!(stamp, self.generation.get(), "a reference sees its structure's generation");
        Ref::map(self.contents.borrow(), String::as_str)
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
