use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::rc::Rc;
use std::{mem, ptr};

use num_bigint::BigInt;

use crate::builtins::{GROUPS, TYPES};
use crate::code::{Code, Env, Upvalue};
use crate::error::Position;
use crate::groups::Groups;
use crate::modules::CORE;
use crate::reader::DOTS;
use crate::record::{Constructor, Record, Type};
use crate::table::{Entry, Node, Table};
use crate::vector::Vector;

pub enum Value {
    Empty,
    False,
    True,
    Integer(i64),
    Float(Float),
    Big(Rc<BigInt>),
    Symbol(Symbol),
    Keyword(Symbol),
    Cons(Rc<Cons>),
    Table(Rc<Table>),
    Vector(Rc<Vector>),
    Record(Rc<Record>),
    String(Rc<String>),
    Function(Rc<Function>),
    Comma(Rc<Cons>),
    CommaAt(Rc<Cons>),
}

#[derive(Clone)]
pub struct Symbol(Rc<String>);

#[derive(Clone, Copy)]
pub struct Float(u64);

const _: () = assert!(size_of::<Value>() == 16);

#[derive(Clone)]
pub struct Cons {
    pub(crate) first: Value,
    pub(crate) rest: Value,
    pub(crate) position: Option<Position>,
}

pub struct Function {
    pub(crate) code: Rc<Code>,
    pub(crate) env: Option<Rc<Env>>,
}

#[derive(Default)]
pub(crate) struct Symbols {
    interned: HashMap<String, Symbol>,
    types: HashMap<Symbol, Rc<Type>>,
    constructors: HashMap<Symbol, Rc<Constructor>>,
    cores: HashSet<Symbol>,
    pub(crate) groups: Groups,
    made: u64,
}

pub(crate) enum Owned {
    Cons(Cons),
    Function(Function),
    Env(Env),
    Table(Table),
    Record(Record),
    Node(Node),
    Entry(Entry),
}

impl Clone for Value {
    #[inline]
    fn clone(&self) -> Self {
        match *self {
            Self::Empty => Self::Empty,
            Self::False => Self::False,
            Self::True => Self::True,
            Self::Integer(integer) => Self::Integer(integer),
            Self::Float(float) => Self::Float(float),
            _ => self.share(),
        }
    }
}

impl Value {
    #[inline(never)]
    fn share(&self) -> Self {
        match self {
            Self::Big(integer) => Self::Big(Rc::clone(integer)),
            Self::Symbol(symbol) => Self::Symbol(symbol.clone()),
            Self::Keyword(symbol) => Self::Keyword(symbol.clone()),
            Self::Cons(cell) => Self::Cons(Rc::clone(cell)),
            Self::Table(table) => Self::Table(Rc::clone(table)),
            Self::Vector(vector) => Self::Vector(Rc::clone(vector)),
            Self::Record(record) => Self::Record(Rc::clone(record)),
            Self::String(string) => Self::String(Rc::clone(string)),
            Self::Function(function) => Self::Function(Rc::clone(function)),
            Self::Comma(cell) => Self::Comma(Rc::clone(cell)),
            Self::CommaAt(cell) => Self::CommaAt(Rc::clone(cell)),
            Self::Empty | Self::False | Self::True | Self::Integer(_) | Self::Float(_) => {
                unreachable!("a plain value is copied")
            }
        }
    }

    #[inline]
    pub(crate) fn release(self) {
        if matches!(self, Self::Empty | Self::False | Self::True | Self::Integer(_) | Self::Float(_)) {
            mem::forget(self);
        }
    }

    pub(crate) fn is_list(&self) -> bool {
        matches!(self, Self::Empty | Self::Cons(_))
    }

    pub(crate) fn is_dots(&self) -> bool {
        matches!(self, Self::Symbol(symbol) if symbol.name() == DOTS)
    }

    pub(crate) fn is_key(&self) -> bool {
        !matches!(
            self,
            Self::Cons(_)
                | Self::Table(_)
                | Self::Vector(_)
                | Self::Record(_)
                | Self::Function(_)
                | Self::Comma(_)
                | Self::CommaAt(_)
        )
    }

    pub(crate) fn cons(first: Value, rest: Value, position: Option<Position>) -> Value {
        debug_assert!(rest.is_list(), "a cons ends in a list");
        Value::Cons(Rc::new(Cons { first, rest, position }))
    }

    pub(crate) fn list(values: &[Value]) -> Value {
        values.iter().rfold(Value::Empty, |rest, first| Value::cons(first.clone(), rest, None))
    }

    pub(crate) fn marker(operand: Value, splice: bool) -> Value {
        let cell = Rc::new(Cons { first: operand, rest: Value::Empty, position: None });
        if splice { Value::CommaAt(cell) } else { Value::Comma(cell) }
    }
}

impl Float {
    pub fn new(float: f64) -> Self {
        Self(if float == 0.0 { 0 } else { float.to_bits() })
    }

    pub fn get(self) -> f64 {
        f64::from_bits(self.0)
    }
}

impl Symbol {
    pub(crate) fn fresh(name: &str) -> Self {
        Self(Rc::new(name.to_owned()))
    }

    pub fn name(&self) -> &str {
        &self.0
    }

    pub(crate) fn address(&self) -> u64 {
        Rc::as_ptr(&self.0).addr() as u64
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
        unshare(&mut self.first, owned);
        unshare(&mut self.rest, owned);
    }
}

impl Function {
    fn release(&mut self, owned: &mut Vec<Owned>) {
        owned.extend(self.env.take().and_then(Rc::into_inner).map(Owned::Env));
    }
}

impl Env {
    fn release(&mut self, owned: &mut Vec<Owned>) {
        for upvalue in self.upvalues.drain(..) {
            match upvalue {
                Upvalue::Cell(cell) => {
                    if let Some(cell) = Rc::into_inner(cell) {
                        unshare(&mut cell.into_inner(), owned);
                    }
                }
                Upvalue::Group(env) => owned.extend(Rc::into_inner(env).map(Owned::Env)),
                Upvalue::Tag(_) => {}
            }
        }
    }
}

impl Drop for Cons {
    fn drop(&mut self) {
        dismantle(|owned| self.release(owned));
    }
}

impl Drop for Function {
    fn drop(&mut self) {
        dismantle(|owned| self.release(owned));
    }
}

pub(crate) fn dismantle(release: impl FnOnce(&mut Vec<Owned>)) {
    let mut owned = Vec::new();
    release(&mut owned);
    while let Some(mut next) = owned.pop() {
        match &mut next {
            Owned::Cons(cell) => cell.release(&mut owned),
            Owned::Function(function) => function.release(&mut owned),
            Owned::Env(env) => env.release(&mut owned),
            Owned::Table(table) => table.release(&mut owned),
            Owned::Record(record) => record.release(&mut owned),
            Owned::Node(node) => node.release(&mut owned),
            Owned::Entry(entry) => entry.release(&mut owned),
        }
    }
}

pub(crate) fn unshare(value: &mut Value, owned: &mut Vec<Owned>) {
    match mem::replace(value, Value::Empty) {
        Value::Cons(cell) | Value::Comma(cell) | Value::CommaAt(cell) => {
            owned.extend(Rc::into_inner(cell).map(Owned::Cons));
        }
        Value::Function(function) => owned.extend(Rc::into_inner(function).map(Owned::Function)),
        Value::Table(table) => owned.extend(Rc::into_inner(table).map(Owned::Table)),
        Value::Record(record) => owned.extend(Rc::into_inner(record).map(Owned::Record)),
        _ => {}
    }
}

impl Symbols {
    pub(crate) fn intern(&mut self, name: &str) -> Symbol {
        if let Some(interned) = self.interned.get(name) {
            return interned.clone();
        }
        let interned = Symbol(Rc::new(name.to_owned()));
        self.interned.insert(name.to_owned(), interned.clone());
        interned
    }

    pub(crate) fn find(&self, name: &str) -> Option<&Symbol> {
        self.interned.get(name)
    }

    pub(crate) fn holds(&self, symbol: &Symbol) -> bool {
        self.find(symbol.name()) == Some(symbol)
    }

    pub(crate) fn name_types(&mut self) {
        self.cores = TYPES.map(|name| self.intern(name)).into();
        for (group, types) in GROUPS {
            let group = self.intern(group);
            let types: Vec<Symbol> = types.iter().map(|name| self.intern(name)).collect();
            self.groups.put(&group, &CORE.into(), &types);
        }
    }

    pub(crate) fn names_type(&self, name: &Symbol) -> bool {
        self.cores.contains(name) || self.types.contains_key(name) || self.groups.has(name)
    }

    pub(crate) fn group(&mut self, name: &Symbol, module: &Rc<str>, types: &[Symbol]) -> bool {
        let put = self.groups.put(name, module, types);
        if put {
            self.types.remove(name);
            self.constructors.remove(name);
        }
        put
    }

    pub(crate) fn define(&mut self, made_as: Type) -> Rc<Type> {
        self.groups.remove(&made_as.name);
        if let Some(known) = self.types.get(&made_as.name)
            && **known == made_as
        {
            return Rc::clone(known);
        }
        let made_as = Rc::new(made_as);
        self.types.insert(made_as.name.clone(), Rc::clone(&made_as));
        made_as
    }

    pub(crate) fn construct(&mut self, name: &Symbol, constructor: Constructor) -> Rc<Constructor> {
        if let Some(known) = self.constructors.get(name)
            && known.is(&constructor)
        {
            return Rc::clone(known);
        }
        let constructor = Rc::new(constructor);
        self.constructors.insert(name.clone(), Rc::clone(&constructor));
        constructor
    }

    pub(crate) fn constructor(&self, name: &Symbol) -> Option<&Rc<Constructor>> {
        self.constructors.get(name)
    }

    pub(crate) fn type_named(&self, name: &Symbol) -> Option<&Rc<Type>> {
        self.types.get(name)
    }

    pub(crate) fn recount(&mut self) {
        self.made = 0;
    }

    pub(crate) fn gensym(&mut self) -> Symbol {
        self.made += 1;
        Symbol(Rc::new(format!("g{}", self.made)))
    }
}
