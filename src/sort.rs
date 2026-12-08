use std::cell::RefCell;
use std::cmp::Ordering;

use crate::analyzer::items;
use crate::budget;
use crate::builtins::Comparison;
use crate::error::Fault;
use crate::mappings::gather;
use crate::numbers::{number, order};
use crate::printer::{Culprit, culprit};
use crate::value::Value;
use crate::walk::Walk;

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

pub(crate) fn sort(series: &Value, keys: &Value, reverse: bool) -> Result<Value, Fault> {
    let unsorted = Walk::of(series.clone())?.rest()?;
    let keys: Vec<&Value> =
        if matches!(keys, Value::False) { unsorted.iter().collect() } else { items(keys).collect() };
    check(keys.iter().copied())?;
    let mut order: Vec<usize> = (0..keys.len()).collect();
    let odd = RefCell::new(None);
    order.sort_by(|&left, &right| {
        let (left, right) = if reverse { (right, left) } else { (left, right) };
        compare(keys[left], keys[right], &odd)
    });
    match odd.into_inner() {
        Some(odd) => Err(Fault::Unordered(odd)),
        None => gather(series, &order.into_iter().map(|at| unsorted[at].clone()).collect::<Vec<_>>()),
    }
}

pub(crate) fn ordered(comparison: Comparison, values: &[Value]) -> Result<bool, Fault> {
    if let [left, right] = values
        && let (Some(left), Some(right)) = (number(left), number(right))
    {
        return Ok(comparison.holds(order(left, right)));
    }
    check(values)?;
    let mut ordered = true;
    for [left, right] in values.array_windows() {
        ordered &= comparison.holds(compared(left, right)?);
    }
    Ok(ordered)
}

pub(crate) fn extreme(comparison: Comparison, values: &[Value]) -> Result<Value, Fault> {
    check(values)?;
    let mut extreme = &values[0];
    for value in &values[1..] {
        if comparison.holds(compared(value, extreme)?) {
            extreme = value;
        }
    }
    Ok(extreme.clone())
}

pub(crate) fn clamp(value: &Value, low: &Value, high: &Value) -> Result<Value, Fault> {
    check([value, low, high])?;
    if compared(low, high)?.is_gt() {
        return Err(Fault::LowAboveHigh(culprit(low), culprit(high)));
    }
    let clamped = if compared(value, low)?.is_lt() {
        low
    } else if compared(value, high)?.is_gt() {
        high
    } else {
        value
    };
    Ok(clamped.clone())
}

fn check<'a>(values: impl IntoIterator<Item = &'a Value>) -> Result<(), Fault> {
    let mut same = None;
    for value in values {
        let kind = kind(value);
        if kind == Kind::Unordered || *same.get_or_insert(kind) != kind {
            return Err(Fault::Unordered(culprit(value)));
        }
    }
    Ok(())
}

fn compared(left: &Value, right: &Value) -> Result<Ordering, Fault> {
    let odd = Odd::default();
    let order = compare(left, right, &odd);
    odd.into_inner().map_or(Ok(order), |odd| Err(Fault::Unordered(odd)))
}

fn kind(value: &Value) -> Kind {
    match value {
        Value::False | Value::True => Kind::Boolean,
        Value::Integer(_) | Value::Big(_) | Value::Float(_) | Value::Float32(_) => Kind::Number,
        Value::String(..) => Kind::String,
        Value::Symbol(_) => Kind::Symbol,
        Value::Keyword(_) => Kind::Keyword,
        Value::Empty | Value::Cons(_) => Kind::List,
        _ => Kind::Unordered,
    }
}

type Odd = RefCell<Option<Culprit>>;

fn compare(left: &Value, right: &Value, odd: &Odd) -> Ordering {
    if !budget::going() {
        return Ordering::Equal;
    }
    let (Value::Cons(_), Value::Cons(_)) = (left, right) else { return compare_ends(left, right, odd) };
    let mut pending = vec![(left, right)];
    while let Some((left, right)) = pending.pop() {
        if !budget::going() {
            return Ordering::Equal;
        }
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
        (Value::String(left_stamp, left), Value::String(right_stamp, right)) => {
            let (left, right) = (left.text(*left_stamp), right.text(*right_stamp));
            budget::charge_count(left.len().min(right.len()));
            left.cmp(&right)
        }
        (Value::Symbol(left), Value::Symbol(right)) | (Value::Keyword(left), Value::Keyword(right)) => {
            left.name().cmp(right.name()).then_with(|| left.module().cmp(right.module()))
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
