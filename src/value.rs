use std::collections::HashSet;
use std::hash::{Hash, Hasher};
use std::rc::Rc;
use std::{mem, ptr};

use crate::analyzer::Lambda;
use crate::env::{Env, Frame};
use crate::error::Position;

#[derive(Clone)]
pub enum Value {
    Empty,
    False,
    True,
    Symbol(Symbol),
    Keyword(Symbol),
    Cons(Rc<Cons>),
    Integer(i64),
    Float(f64),
    String(Rc<str>),
    Function(Rc<Function>),
    Comma(Rc<Cons>),
    CommaAt(Rc<Cons>),
}

#[derive(Clone)]
pub struct Symbol(Rc<str>);

pub struct Cons {
    pub(crate) car: Value,
    pub(crate) cdr: Value,
    pub(crate) position: Option<Position>,
}

pub struct Function {
    pub(crate) lambda: Rc<Lambda>,
    pub(crate) env: Env,
}

#[derive(Default)]
pub(crate) struct Symbols {
    interned: HashSet<Rc<str>>,
    made: u64,
}

pub(crate) enum Owned {
    Cons(Cons),
    Function(Function),
    Frame(Frame),
}

impl Value {
    pub(crate) fn cons(car: Value, cdr: Value, position: Option<Position>) -> Value {
        Value::Cons(Rc::new(Cons { car, cdr, position }))
    }

    pub(crate) fn list(values: &[Value]) -> Value {
        values.iter().rfold(Value::Empty, |cdr, car| Value::cons(car.clone(), cdr, None))
    }

    pub(crate) fn marker(operand: Value, splice: bool) -> Value {
        let cell = Rc::new(Cons { car: operand, cdr: Value::Empty, position: None });
        if splice { Value::CommaAt(cell) } else { Value::Comma(cell) }
    }
}

impl Symbol {
    pub fn name(&self) -> &str {
        &self.0
    }
}

impl PartialEq for Symbol {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for Symbol {}

impl Hash for Symbol {
    fn hash<H: Hasher>(&self, state: &mut H) {
        ptr::hash(Rc::as_ptr(&self.0), state);
    }
}

impl Cons {
    fn release(&mut self, owned: &mut Vec<Owned>) {
        unshare(&mut self.car, owned);
        unshare(&mut self.cdr, owned);
    }
}

impl Drop for Cons {
    fn drop(&mut self) {
        dismantle(|owned| self.release(owned));
    }
}

impl Drop for Function {
    fn drop(&mut self) {
        dismantle(|owned| self.env.release(owned));
    }
}

pub(crate) fn dismantle(release: impl FnOnce(&mut Vec<Owned>)) {
    let mut owned = Vec::new();
    release(&mut owned);
    while let Some(mut next) = owned.pop() {
        match &mut next {
            Owned::Cons(cell) => cell.release(&mut owned),
            Owned::Function(function) => function.env.release(&mut owned),
            Owned::Frame(frame) => frame.release(&mut owned),
        }
    }
}

pub(crate) fn unshare(value: &mut Value, owned: &mut Vec<Owned>) {
    match mem::replace(value, Value::Empty) {
        Value::Cons(cell) | Value::Comma(cell) | Value::CommaAt(cell) => {
            owned.extend(Rc::try_unwrap(cell).ok().map(Owned::Cons));
        }
        Value::Function(function) => owned.extend(Rc::try_unwrap(function).ok().map(Owned::Function)),
        _ => {}
    }
}

impl Symbols {
    pub(crate) fn intern(&mut self, name: &str) -> Symbol {
        if let Some(interned) = self.interned.get(name) {
            return Symbol(Rc::clone(interned));
        }
        let interned: Rc<str> = name.into();
        self.interned.insert(Rc::clone(&interned));
        Symbol(interned)
    }

    pub(crate) fn gensym(&mut self) -> Symbol {
        self.made += 1;
        Symbol(format!("g{}", self.made).into())
    }
}
