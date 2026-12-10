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

const SHORT: usize = 16;
const LONG: usize = 64;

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
    let keys: Vec<(&Value, usize)> =
        if matches!(keys, Value::False) { unsorted.iter().zip(0..).collect() } else { items(keys).zip(0..).collect() };
    check(keys.iter().map(|&(key, _)| key))?;
    let odd = RefCell::new(None);
    let order = arranged(keys, &mut |(one, _), (other, _)| {
        let (left, right) = if reverse { (other, one) } else { (one, other) };
        budget::tick()?;
        Ok(contrast(left, right, &odd).is_lt())
    })?;
    match odd.into_inner() {
        Some(odd) => Err(Fault::Unordered(odd)),
        None => gather(series, &order.into_iter().map(|(_, at)| unsorted[at].clone()).collect::<Vec<_>>()),
    }
}

pub(crate) fn arranged<T: Copy>(
    mut order: Vec<T>,
    below: &mut impl FnMut(T, T) -> Result<bool, Fault>,
) -> Result<Vec<T>, Fault> {
    if order.len() <= SHORT {
        insert(&mut order, below)?;
        return Ok(order);
    }
    let long = order.len().isqrt().max(LONG).min(order.len());
    let mut stretches: Vec<(usize, bool)> = Vec::new();
    let mut at = 0;
    while at < order.len() {
        let run = run(&mut order[at..], long, below)?;
        at = order.len().min(at + run.max(long));
        match stretches.last_mut() {
            Some((end, false)) if run < long => *end = at,
            _ => stretches.push((at, run >= long)),
        }
    }
    if let [(_, true)] = *stretches {
        return Ok(order);
    }
    let (mut held, mut bounds) = (order.clone(), vec![0]);
    let mut start = 0;
    for (end, sorted) in stretches {
        if !sorted {
            quick(&mut order[start..end], &mut held, None, most_splits(end - start), below)?;
        }
        bounds.push(end);
        start = end;
    }
    merge(&mut order, &bounds, &mut held, below)?;
    Ok(order)
}

fn run<T: Copy>(
    order: &mut [T],
    long: usize,
    below: &mut impl FnMut(T, T) -> Result<bool, Fault>,
) -> Result<usize, Fault> {
    let [first, second, ..] = *order else { return Ok(order.len()) };
    let falling = below(second, first)?;
    let mut end = 2;
    while end < order.len() && below(order[end], order[end - 1])? == falling {
        end += 1;
    }
    if falling && end >= long {
        order[..end].reverse();
    }
    Ok(end)
}

fn insert<T: Copy>(order: &mut [T], below: &mut impl FnMut(T, T) -> Result<bool, Fault>) -> Result<(), Fault> {
    for end in 1..order.len() {
        let (item, mut at) = (order[end], end);
        while at > 0 && below(item, order[at - 1])? {
            order[at] = order[at - 1];
            at -= 1;
        }
        order[at] = item;
    }
    Ok(())
}

fn most_splits(length: usize) -> u32 {
    2 * length.ilog2()
}

fn quick<T: Copy>(
    mut order: &mut [T],
    held: &mut [T],
    mut least: Option<T>,
    mut splits: u32,
    below: &mut impl FnMut(T, T) -> Result<bool, Fault>,
) -> Result<(), Fault> {
    while order.len() > SHORT {
        if splits == 0 {
            let half = order.len() / 2;
            quick(&mut order[..half], held, least, most_splits(half), below)?;
            quick(&mut order[half..], held, least, most_splits(half), below)?;
            return merge(order, &[0, half, order.len()], held, below);
        }
        splits -= 1;
        let pivot = pivot(order, below)?;
        if let Some(value) = least
            && !below(value, pivot)?
        {
            let same = split(order, held, &mut |item| Ok(!below(pivot, item)?))?;
            (order, least) = (&mut order[same..], None);
            continue;
        }
        let less = split(order, held, &mut |item| below(item, pivot))?;
        let (low, high) = order.split_at_mut(less);
        quick(high, held, Some(pivot), splits, below)?;
        order = low;
    }
    insert(order, below)
}

fn pivot<T: Copy>(order: &[T], below: &mut impl FnMut(T, T) -> Result<bool, Fault>) -> Result<T, Fault> {
    let part = order.len() / 8;
    let [one, other, third] = if order.len() < LONG {
        [order[0], order[part * 4], order[part * 7]]
    } else {
        [pivot(&order[..part], below)?, pivot(&order[part * 4..part * 5], below)?, pivot(&order[part * 7..], below)?]
    };
    let least = below(one, other)?;
    if least != below(one, third)? {
        return Ok(one);
    }
    Ok(if below(other, third)? == least { other } else { third })
}

fn split<T: Copy>(
    order: &mut [T],
    held: &mut [T],
    goes_first: &mut impl FnMut(T) -> Result<bool, Fault>,
) -> Result<usize, Fault> {
    let mut first = 0;
    for at in 0..order.len() {
        let item = order[at];
        let goes = goes_first(item)?;
        order[first] = item;
        held[at - first] = item;
        first += usize::from(goes);
    }
    let rest = order.len() - first;
    order[first..].copy_from_slice(&held[..rest]);
    Ok(first)
}

fn merge<T: Copy>(
    order: &mut [T],
    bounds: &[usize],
    held: &mut [T],
    below: &mut impl FnMut(T, T) -> Result<bool, Fault>,
) -> Result<(), Fault> {
    let &[start, ref between @ .., end] = bounds else { return Ok(()) };
    if between.is_empty() {
        return Ok(());
    }
    let half = between.partition_point(|&bound| bound - start < end - bound).clamp(1, between.len());
    merge(order, &bounds[..=half], held, below)?;
    merge(order, &bounds[half..], held, below)?;
    let held = &mut held[..bounds[half] - start];
    held.copy_from_slice(&order[start..bounds[half]]);
    let (mut left, mut right, mut to) = (0, bounds[half], start);
    while left < held.len() && right < end {
        let later = below(order[right], held[left])?;
        order[to] = if later { order[right] } else { held[left] };
        left += usize::from(!later);
        right += usize::from(later);
        to += 1;
    }
    let rest = &held[left..];
    order[to..to + rest.len()].copy_from_slice(rest);
    Ok(())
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
    if budget::going() { contrast(left, right, odd) } else { Ordering::Equal }
}

fn contrast(mut left: &Value, mut right: &Value, odd: &Odd) -> Ordering {
    let (Value::Cons(_), Value::Cons(_)) = (left, right) else { return compare_ends(left, right, odd) };
    let mut pending = Vec::new();
    while budget::going() {
        if let (Value::Cons(one), Value::Cons(other)) = (left, right) {
            pending.push((&one.rest, &other.rest));
            (left, right) = (&one.first, &other.first);
            continue;
        }
        let order = compare_ends(left, right, odd);
        if order.is_ne() {
            return order;
        }
        let Some(next) = pending.pop() else { break };
        (left, right) = next;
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
