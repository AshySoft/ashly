use std::collections::HashSet;
use std::mem;
use std::rc::Rc;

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
    Comma(Rc<Value>),
    CommaAt(Rc<Value>),
}

#[derive(Clone)]
pub struct Symbol(Rc<str>);

pub struct Cons {
    pub(crate) car: Value,
    pub(crate) cdr: Value,
}

pub struct Function {
    pub(crate) name: Option<Symbol>,
}

#[derive(Default)]
pub(crate) struct Symbols(HashSet<Rc<str>>);

impl Value {
    pub(crate) fn cons(car: Value, cdr: Value) -> Value {
        Value::Cons(Rc::new(Cons { car, cdr }))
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

impl Drop for Cons {
    fn drop(&mut self) {
        let mut owned = Vec::new();
        unshare(&mut self.car, &mut owned);
        unshare(&mut self.cdr, &mut owned);
        while let Some(mut cell) = owned.pop() {
            unshare(&mut cell.car, &mut owned);
            unshare(&mut cell.cdr, &mut owned);
        }
    }
}

fn unshare(value: &mut Value, owned: &mut Vec<Cons>) {
    if let Value::Cons(cell) = mem::replace(value, Value::Empty)
        && let Ok(cell) = Rc::try_unwrap(cell)
    {
        owned.push(cell);
    }
}

impl Symbols {
    pub(crate) fn intern(&mut self, name: &str) -> Symbol {
        if let Some(interned) = self.0.get(name) {
            return Symbol(Rc::clone(interned));
        }
        let interned: Rc<str> = name.into();
        self.0.insert(Rc::clone(&interned));
        Symbol(interned)
    }
}
