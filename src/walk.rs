use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::{array, mem};

use crate::analyzer::items;
use crate::builtins::{Range, equal};
use crate::error::Fault;
use crate::mappings::gather;
use crate::numbers::{is_integer, is_negative, minus, number, order, plus};
use crate::printer::culprit;
use crate::value::{Function, Runs, Symbol, Value};

pub(crate) const PLACE: usize = 3;

const END: &str = "end";

pub(crate) type Place = [Value; PLACE];

const CHECKED: u32 = 1 << 16;

thread_local! {
    static ASCII: [Rc<String>; 128] = array::from_fn(|code| Rc::new(char::from_u32(code as u32).into_iter().collect()));
    static STOP: RefCell<Option<Arc<AtomicBool>>> = const { RefCell::new(None) };
}

pub(crate) struct Watching(Option<Arc<AtomicBool>>);

impl Watching {
    pub(crate) fn new(stop: &Arc<AtomicBool>) -> Self {
        Self(STOP.replace(Some(Arc::clone(stop))))
    }
}

impl Drop for Watching {
    fn drop(&mut self) {
        STOP.set(self.0.take());
    }
}

pub(crate) struct Walk {
    place: Place,
    turns: u32,
}

impl Walk {
    pub(crate) fn of(walked: Value) -> Result<Self, Fault> {
        Ok(Self { place: start(walked)?, turns: 0 })
    }

    pub(crate) fn counting(range: Range) -> Self {
        Self { place: count(range), turns: 0 }
    }

    pub(crate) fn next(&mut self) -> Result<Option<Value>, Fault> {
        self.turns = self.turns.wrapping_add(1);
        if self.turns.is_multiple_of(CHECKED) && is_stopped() {
            return Err(Fault::Stopped);
        }
        Ok(advance(&mut self.place))
    }

    pub(crate) fn rest(mut self) -> Result<Vec<Value>, Fault> {
        let mut items = Vec::new();
        while let Some(item) = self.next()? {
            items.push(item);
        }
        Ok(items)
    }
}

fn is_stopped() -> bool {
    STOP.with_borrow(|stop| stop.as_ref().is_some_and(|stop| stop.swap(false, Ordering::Relaxed)))
}

pub(crate) fn start(walked: Value) -> Result<Place, Fault> {
    match walked {
        Value::Integer(end) => Ok([end.saturating_sub(1), 0, 1].map(Value::Integer)),
        Value::Big(_) => Ok([minus(&walked, &Value::Integer(1)), Value::Integer(0), Value::Integer(1)]),
        Value::Table(ref table) if table.flat().is_none() => {
            Ok([Value::Table(Rc::new(table.ordered())), Value::Integer(0), Value::Empty])
        }
        Value::Set(ref set) if set.flat().is_none() => {
            Ok([Value::Set(Rc::new(set.ordered())), Value::Integer(0), Value::Empty])
        }
        Value::Cons(_) | Value::Empty => Ok([walked, Value::Empty, Value::Empty]),
        Value::String(_) | Value::Vector(_) | Value::Table(_) | Value::Set(_) => {
            Ok([walked, Value::Integer(0), Value::Empty])
        }
        Value::Function(ref function) if function.generator => {
            Ok([walked, Value::Symbol(Symbol::fresh(END)), Value::Empty])
        }
        _ => Err(Fault::NotWalkable(culprit(&walked))),
    }
}

pub(crate) fn beside(walked: Value) -> Result<Place, Fault> {
    match walked {
        Value::Cons(_) | Value::Empty | Value::Table(_) | Value::Set(_) | Value::Vector(_) => start(walked),
        Value::Function(ref function) if function.generator => start(walked),
        _ => Ok([walked, Value::Empty, Value::True]),
    }
}

pub(crate) fn count(range: Range) -> Place {
    [range.last, range.first, range.step]
}

pub(crate) fn generator([function, end, _]: &Place) -> Option<(&Rc<Function>, &Symbol)> {
    match (function, end) {
        (Value::Function(function), Value::Symbol(end)) => Some((function, end)),
        _ => None,
    }
}

#[inline]
pub(crate) fn advance(place: &mut Place) -> Option<Value> {
    match place {
        [Value::Integer(last), Value::Integer(at), Value::Integer(step)] => {
            let within = if *step > 0 { *at <= *last } else { *step < 0 && *at >= *last };
            if !within {
                return None;
            }
            let Some(after) = at.checked_add(*step) else { return advanced(place) };
            Some(Value::Integer(mem::replace(at, after)))
        }
        [rest @ Value::Cons(_), ..] => {
            let Value::Cons(cell) = &*rest else { return None };
            let (first, tail) = (cell.first.clone(), cell.rest.clone());
            *rest = tail;
            Some(first)
        }
        _ => advanced(place),
    }
}

#[inline(never)]
fn advanced(place: &mut Place) -> Option<Value> {
    let [rest, next, step] = place;
    match (&*rest, &*next, &*step) {
        (Value::Vector(vector), &Value::Integer(at), Value::Empty) => {
            let value = vector.get(usize::try_from(at).expect("a vector is gone over from its start"))?;
            *next = Value::Integer(at + 1);
            Some(value)
        }
        (Value::Table(_), ..) => pair(place).map(|(key, value)| Value::listed([key, value])),
        (Value::Set(set), &Value::Integer(at), Value::Empty) => {
            let (member, _) = set.flat()?.get(usize::try_from(at).expect("a set is gone over from its start"))?;
            let member = member.clone();
            *next = Value::Integer(at + 1);
            Some(member)
        }
        (last, at, by) if [last, at, by].into_iter().all(is_integer) => {
            let (at, after) = counted(last, at, by)?;
            *next = after;
            Some(at)
        }
        (repeated, Value::Empty, Value::True) => Some(repeated.clone()),
        (Value::Function(function), Value::Symbol(_), Value::Empty) => {
            let Runs::Walk(walk) = &function.runs else { return None };
            advance(&mut walk.borrow_mut())
        }
        (Value::String(text), &Value::Integer(at), Value::Empty) => {
            let rest = &text[usize::try_from(at).expect("a string is gone over from its start")..];
            let character = rest.chars().next()?;
            *next = Value::Integer(at + i64::try_from(character.len_utf8()).expect("a character is a few bytes"));
            Some(Value::String(lone(character)))
        }
        _ => None,
    }
}

pub(crate) fn pair([table, next, _]: &mut Place) -> Option<(Value, Value)> {
    let (Value::Table(table), &Value::Integer(at)) = (&*table, &*next) else { return None };
    let (key, value) = table.flat()?.get(usize::try_from(at).expect("a table is gone over from its start"))?;
    *next = Value::Integer(at + 1);
    Some((key.clone(), value.clone()))
}

#[inline]
pub(crate) fn lone(character: char) -> Rc<String> {
    let known = ASCII.with(|known| known.get(character as usize).cloned());
    known.unwrap_or_else(|| Rc::new(character.into()))
}

#[cold]
fn counted(last: &Value, at: &Value, by: &Value) -> Option<(Value, Value)> {
    let order = order(number(at)?, number(last)?);
    let within = if is_negative(by) { order.is_ge() } else { order.is_le() };
    within.then(|| (at.clone(), plus(at, by)))
}

pub(crate) fn zip(walked: &[Value]) -> Result<Value, Fault> {
    let (first, others) = walked.split_first().expect("a zip has its first");
    let mut first = Walk::of(first.clone())?;
    let mut others: Vec<Place> = others.iter().cloned().map(beside).collect::<Result<_, _>>()?;
    let mut rows = Vec::new();
    loop {
        let mut row = Vec::with_capacity(others.len() + 1);
        let Some(value) = first.next()? else { return Ok(Value::listed(rows)) };
        row.push(value);
        for place in &mut others {
            let Some(value) = advance(place) else { return Ok(Value::listed(rows)) };
            row.push(value);
        }
        rows.push(Value::listed(row));
    }
}

pub(crate) fn partition(series: &Value, count: usize, even: bool) -> Result<Value, Fault> {
    let mut walk = Walk::of(series.clone())?;
    let (mut groups, mut group) = (Vec::new(), Vec::new());
    while let Some(item) = walk.next()? {
        group.push(item);
        if group.len() == count {
            groups.push(gather(series, &group)?);
            group.clear();
        }
    }
    if !even && !group.is_empty() {
        groups.push(gather(series, &group)?);
    }
    Ok(Value::listed(groups))
}

pub(crate) fn opened(item: &Value) -> Result<Value, Fault> {
    match item {
        Value::Cons(_) | Value::Empty | Value::Vector(_) | Value::Table(_) | Value::Set(_) | Value::String(_) => {
            Ok(item.clone())
        }
        Value::Function(function) if function.generator => Ok(item.clone()),
        _ => Err(Fault::NotOpened(culprit(item))),
    }
}

pub(crate) fn chain(series: &Value) -> Result<Value, Fault> {
    let mut walk = Walk::of(series.clone())?;
    let mut chained = Vec::new();
    while let Some(item) = walk.next()? {
        let mut inside = Walk::of(opened(&item)?)?;
        while let Some(item) = inside.next()? {
            chained.push(item);
        }
    }
    Ok(Value::listed(chained))
}

pub(crate) fn flatten(series: &Value) -> Result<Value, Fault> {
    let mut walk = Walk::of(series.clone())?;
    let mut flat = Vec::new();
    let mut pending = Vec::new();
    while let Some(item) = walk.next()? {
        pending.push(item);
        while let Some(value) = pending.pop() {
            match value {
                Value::Cons(cell) => pending.extend([cell.rest.clone(), cell.first.clone()]),
                Value::Empty => {}
                value => flat.push(value),
            }
        }
    }
    Ok(Value::listed(flat))
}

pub(crate) fn slice(series: &Value, from: usize, to: usize) -> Result<Value, Fault> {
    let length = to.saturating_sub(from);
    match series {
        Value::Cons(_) | Value::Empty => {
            let mut rest = series;
            for _ in 0..from {
                let Value::Cons(cell) = rest else { break };
                rest = &cell.rest;
            }
            if to == usize::MAX {
                return Ok(rest.clone());
            }
            Ok(Value::listed(items(rest).take(length).cloned().collect::<Vec<_>>()))
        }
        Value::String(text) => Ok(Value::String(Rc::new(text.chars().skip(from).take(length).collect()))),
        Value::Vector(vector) if from == 0 && to >= vector.length() => Ok(series.clone()),
        Value::Vector(vector) => Ok(Value::Vector(Rc::new(vector.sliced(from, to.min(vector.length()))))),
        _ => {
            let mut walk = Walk::of(series.clone())?;
            let mut kept = Vec::new();
            let mut at = 0;
            while at < from.saturating_add(length)
                && let Some(item) = walk.next()?
            {
                if at >= from {
                    kept.push(item);
                }
                at += 1;
            }
            gather(series, &kept)
        }
    }
}

pub(crate) fn take(series: &Value, count: i64) -> Result<Value, Fault> {
    match size(count) {
        taken if count >= 0 => slice(series, 0, taken),
        taken => slice(series, length(series)?.saturating_sub(taken), usize::MAX),
    }
}

pub(crate) fn drop(series: &Value, count: i64) -> Result<Value, Fault> {
    match size(count) {
        dropped if count >= 0 => slice(series, dropped, usize::MAX),
        dropped => slice(series, 0, length(series)?.saturating_sub(dropped)),
    }
}

pub(crate) fn sequence(series: &Value) -> Result<Value, Fault> {
    match series {
        Value::Cons(_) | Value::Empty | Value::String(_) | Value::Vector(_) | Value::Integer(_) | Value::Big(_) => {
            Ok(series.clone())
        }
        Value::Function(function) if function.generator => Ok(series.clone()),
        _ => Err(Fault::NotASequence(culprit(series))),
    }
}

pub(crate) fn mismatch(left: &Value, right: &Value) -> Result<Value, Fault> {
    let (mut left, mut right) = (Walk::of(sequence(left)?)?, Walk::of(sequence(right)?)?);
    let mut at = 0;
    loop {
        match (left.next()?, right.next()?) {
            (None, None) => return Ok(Value::False),
            (Some(left), Some(right)) if equal(&left, &right) => at += 1,
            _ => return Ok(Value::Integer(at)),
        }
    }
}

pub(crate) fn search(series: &Value, part: &Value) -> Result<Value, Fault> {
    if let (Value::String(text), Value::String(part)) = (series, part) {
        let before = text.find(part.as_str()).map(|end| text[..end].chars().count());
        return Ok(before.map_or(Value::False, position));
    }
    let mut walk = Walk::of(sequence(series)?)?;
    let part = all(part)?;
    let mut found = VecDeque::with_capacity(part.len());
    let mut at = 0;
    while found.len() < part.len() || !found.iter().zip(&part).all(|(item, other)| equal(item, other)) {
        if found.len() == part.len() {
            found.pop_front();
            at += 1;
        }
        let Some(item) = walk.next()? else { return Ok(Value::False) };
        found.push_back(item);
    }
    Ok(Value::Integer(at))
}

pub(crate) fn replace(series: &Value, part: &Value, new: &Value) -> Result<Value, Fault> {
    let nothing = || Fault::NothingToReplace(culprit(part));
    if let (Value::String(text), Value::String(part), Value::String(new)) = (series, part, new) {
        let part = Some(part.as_str()).filter(|part| !part.is_empty()).ok_or_else(nothing)?;
        return Ok(Value::String(Rc::new(text.replace(part, new))));
    }
    let (walked, sought, put) = (all(series)?, all(part)?, all(new)?);
    if sought.is_empty() {
        return Err(nothing());
    }
    let mut replaced = Vec::with_capacity(walked.len());
    let mut left = walked.as_slice();
    while let [first, rest @ ..] = left {
        if left.len() >= sought.len() && left.iter().zip(&sought).all(|(item, other)| equal(item, other)) {
            replaced.extend_from_slice(&put);
            left = &left[sought.len()..];
        } else {
            replaced.push(first.clone());
            left = rest;
        }
    }
    gather(series, &replaced)
}

fn all(series: &Value) -> Result<Vec<Value>, Fault> {
    Walk::of(sequence(series)?)?.rest()
}

fn position(at: usize) -> Value {
    Value::Integer(i64::try_from(at).expect("a collection fits in memory"))
}

pub(crate) fn half(series: &Value) -> Result<Value, Fault> {
    length(series).map(|length| position(length.div_ceil(2)))
}

fn size(count: i64) -> usize {
    usize::try_from(count.unsigned_abs()).unwrap_or(usize::MAX)
}

fn length(series: &Value) -> Result<usize, Fault> {
    Ok(match series {
        Value::String(text) => text.chars().count(),
        Value::Table(table) | Value::Set(table) => table.length(),
        Value::Vector(vector) => vector.length(),
        Value::Cons(_) | Value::Empty => items(series).count(),
        _ => {
            let mut walk = Walk::of(series.clone())?;
            let mut counted = 0;
            while walk.next()?.is_some() {
                counted += 1;
            }
            counted
        }
    })
}
