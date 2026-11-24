use std::cell::RefCell;
use std::cmp::Ordering;
use std::iter;

use crate::analyzer::items;
use crate::builtins::{number, order};
use crate::error::ErrorKind;
use crate::mappings::gather;
use crate::printer::{Culprit, culprit};
use crate::value::Value;
use crate::walk::{advance, start};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    Boolean,
    Number,
    String,
    Symbol,
    Keyword,
    List,
    Unordered,
}

pub(crate) fn sort(things: &Value, keys: &Value, reverse: bool) -> Result<Value, ErrorKind> {
    let mut place = start(things.clone())?;
    let unsorted: Vec<Value> = iter::from_fn(|| advance(&mut place)).collect();
    let keys: Vec<&Value> =
        if matches!(keys, Value::False) { unsorted.iter().collect() } else { items(keys).collect() };
    let same = keys.first().map(|key| kind(key));
    let odd = |key: &&&Value| kind(key) == Kind::Unordered || Some(kind(key)) != same;
    if let Some(odd) = keys.iter().find(odd) {
        return Err(ErrorKind::Unordered(culprit(*odd)));
    }
    let mut order: Vec<usize> = (0..keys.len()).collect();
    let odd = RefCell::new(None);
    order.sort_by(|&left, &right| {
        let (left, right) = if reverse { (right, left) } else { (left, right) };
        compare(keys[left], keys[right], &odd)
    });
    match odd.into_inner() {
        Some(odd) => Err(ErrorKind::Unordered(odd)),
        None => gather(things, &order.into_iter().map(|at| unsorted[at].clone()).collect::<Vec<_>>()),
    }
}

fn kind(value: &Value) -> Kind {
    match value {
        Value::False | Value::True => Kind::Boolean,
        Value::Integer(_) | Value::Float(_) => Kind::Number,
        Value::String(_) => Kind::String,
        Value::Symbol(_) => Kind::Symbol,
        Value::Keyword(_) => Kind::Keyword,
        Value::Empty | Value::Cons(_) => Kind::List,
        _ => Kind::Unordered,
    }
}

type Odd = RefCell<Option<Culprit>>;

fn compare(left: &Value, right: &Value, odd: &Odd) -> Ordering {
    let (Value::Cons(_), Value::Cons(_)) = (left, right) else { return compare_ends(left, right, odd) };
    let mut pending = vec![(left, right)];
    while let Some((left, right)) = pending.pop() {
        if let (Value::Cons(left), Value::Cons(right)) = (left, right) {
            pending.extend([(&left.rest, &right.rest), (&left.first, &right.first)]);
            continue;
        }
        let order = compare_ends(left, right, odd);
        if order.is_ne() {
            return order;
        }
    }
    Ordering::Equal
}

fn compare_ends(left: &Value, right: &Value, odd: &Odd) -> Ordering {
    match (left, right) {
        (Value::Integer(left), Value::Integer(right)) => left.cmp(right),
        (Value::Empty, Value::Empty) => Ordering::Equal,
        (Value::Empty, Value::Cons(_)) => Ordering::Less,
        (Value::Cons(_), Value::Empty) => Ordering::Greater,
        (Value::String(left), Value::String(right)) => left.cmp(right),
        (Value::Symbol(left), Value::Symbol(right)) | (Value::Keyword(left), Value::Keyword(right)) => {
            left.name().cmp(right.name())
        }
        (Value::False | Value::True, Value::False | Value::True) => {
            matches!(left, Value::True).cmp(&matches!(right, Value::True))
        }
        _ => {
            if let (Some(left), Some(right)) = (number(left), number(right)) {
                return order(left, right);
            }
            let further = if kind(left) > kind(right) { left } else { right };
            odd.borrow_mut().get_or_insert_with(|| culprit(further));
            kind(left).cmp(&kind(right))
        }
    }
}
