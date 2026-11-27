use std::collections::VecDeque;
use std::rc::Rc;
use std::{array, iter, mem};

use crate::analyzer::items;
use crate::builtins::{Range, equal};
use crate::error::ErrorKind;
use crate::mappings::{gather, pairs};
use crate::numbers::{is_integer, is_negative, minus, number, order, plus};
use crate::printer::culprit;
use crate::value::{Function, Symbol, Value};

pub(crate) const PLACE: usize = 3;

const END: &str = "end";

pub(crate) type Place = [Value; PLACE];

thread_local! {
    static ASCII: [Rc<String>; 128] = array::from_fn(|code| Rc::new(char::from_u32(code as u32).into_iter().collect()));
}

pub(crate) fn start(walked: Value) -> Result<Place, ErrorKind> {
    match walked {
        Value::Integer(end) => Ok([end.saturating_sub(1), 0, 1].map(Value::Integer)),
        Value::Big(_) => Ok([minus(&walked, &Value::Integer(1)), Value::Integer(0), Value::Integer(1)]),
        Value::Table(ref table) if table.flat().is_none() => Ok([pairs(&walked)?, Value::Empty, Value::Empty]),
        Value::Cons(_) | Value::Empty => Ok([walked, Value::Empty, Value::Empty]),
        Value::String(_) | Value::Vector(_) | Value::Table(_) => Ok([walked, Value::Integer(0), Value::Empty]),
        Value::Function(ref function) if function.generator => {
            Ok([walked, Value::Symbol(Symbol::fresh(END)), Value::Empty])
        }
        _ => Err(ErrorKind::NotWalkable(culprit(&walked))),
    }
}

pub(crate) fn beside(walked: Value) -> Result<Place, ErrorKind> {
    match walked {
        Value::Cons(_) | Value::Empty | Value::Table(_) | Value::Vector(_) => start(walked),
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
        (last, at, by) if [last, at, by].into_iter().all(is_integer) => {
            let (at, after) = counted(last, at, by)?;
            *next = after;
            Some(at)
        }
        (repeated, Value::Empty, Value::True) => Some(repeated.clone()),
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

pub(crate) fn zip(walked: &[Value]) -> Result<Value, ErrorKind> {
    let (first, others) = walked.split_first().expect("a zip has its first");
    let first = iter::once(start(first.clone()));
    let mut places: Vec<Place> = first.chain(others.iter().cloned().map(beside)).collect::<Result<_, _>>()?;
    let mut rows = Vec::new();
    loop {
        let mut row = Vec::with_capacity(places.len());
        for place in &mut places {
            let Some(value) = advance(place) else { return Ok(Value::listed(rows)) };
            row.push(value);
        }
        rows.push(Value::listed(row));
    }
}

pub(crate) fn partition(things: &Value, count: usize, even: bool) -> Result<Value, ErrorKind> {
    let mut place = start(things.clone())?;
    let (mut groups, mut group) = (Vec::new(), Vec::new());
    while let Some(thing) = advance(&mut place) {
        group.push(thing);
        if group.len() == count {
            groups.push(gather(things, &group)?);
            group.clear();
        }
    }
    if !even && !group.is_empty() {
        groups.push(gather(things, &group)?);
    }
    Ok(Value::listed(groups))
}

pub(crate) fn opened(thing: &Value) -> Result<Value, ErrorKind> {
    match thing {
        Value::Cons(_) | Value::Empty | Value::Vector(_) | Value::Table(_) | Value::String(_) => Ok(thing.clone()),
        Value::Function(function) if function.generator => Ok(thing.clone()),
        _ => Err(ErrorKind::NotOpened(culprit(thing))),
    }
}

pub(crate) fn chain(things: &Value) -> Result<Value, ErrorKind> {
    let mut place = start(things.clone())?;
    let mut chained = Vec::new();
    while let Some(thing) = advance(&mut place) {
        let mut place = start(opened(&thing)?)?;
        while let Some(thing) = advance(&mut place) {
            chained.push(thing);
        }
    }
    Ok(Value::listed(chained))
}

pub(crate) fn flatten(things: &Value) -> Result<Value, ErrorKind> {
    let mut place = start(things.clone())?;
    let mut flat = Vec::new();
    let mut pending = Vec::new();
    while let Some(thing) = advance(&mut place) {
        pending.push(thing);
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

pub(crate) fn slice(things: &Value, from: usize, to: usize) -> Result<Value, ErrorKind> {
    let length = to.saturating_sub(from);
    match things {
        Value::Cons(_) | Value::Empty => {
            let mut rest = things;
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
        Value::Vector(vector) if from == 0 && to >= vector.length() => Ok(things.clone()),
        Value::Vector(vector) => Ok(Value::Vector(Rc::new(vector.sliced(from, to.min(vector.length()))))),
        _ => {
            let mut place = start(things.clone())?;
            let advanced = iter::from_fn(|| advance(&mut place));
            gather(things, &advanced.skip(from).take(length).collect::<Vec<_>>())
        }
    }
}

pub(crate) fn take(things: &Value, count: i64) -> Result<Value, ErrorKind> {
    match size(count) {
        taken if count >= 0 => slice(things, 0, taken),
        taken => slice(things, length(things)?.saturating_sub(taken), usize::MAX),
    }
}

pub(crate) fn drop(things: &Value, count: i64) -> Result<Value, ErrorKind> {
    match size(count) {
        dropped if count >= 0 => slice(things, dropped, usize::MAX),
        dropped => slice(things, 0, length(things)?.saturating_sub(dropped)),
    }
}

pub(crate) fn sequence(things: &Value) -> Result<Value, ErrorKind> {
    match things {
        Value::Cons(_) | Value::Empty | Value::String(_) | Value::Vector(_) | Value::Integer(_) | Value::Big(_) => {
            Ok(things.clone())
        }
        Value::Function(function) if function.generator => Ok(things.clone()),
        _ => Err(ErrorKind::NotASequence(culprit(things))),
    }
}

pub(crate) fn mismatch(left: &Value, right: &Value) -> Result<Value, ErrorKind> {
    let (mut left, mut right) = (start(sequence(left)?)?, start(sequence(right)?)?);
    let mut at = 0;
    loop {
        match (advance(&mut left), advance(&mut right)) {
            (None, None) => return Ok(Value::False),
            (Some(left), Some(right)) if equal(&left, &right) => at += 1,
            _ => return Ok(Value::Integer(at)),
        }
    }
}

pub(crate) fn search(things: &Value, part: &Value) -> Result<Value, ErrorKind> {
    if let (Value::String(text), Value::String(part)) = (things, part) {
        let before = text.find(part.as_str()).map(|end| text[..end].chars().count());
        return Ok(before.map_or(Value::False, position));
    }
    let mut place = start(sequence(things)?)?;
    let part = all(part)?;
    let mut found = VecDeque::with_capacity(part.len());
    let mut at = 0;
    while found.len() < part.len() || !found.iter().zip(&part).all(|(thing, other)| equal(thing, other)) {
        if found.len() == part.len() {
            found.pop_front();
            at += 1;
        }
        let Some(thing) = advance(&mut place) else { return Ok(Value::False) };
        found.push_back(thing);
    }
    Ok(Value::Integer(at))
}

pub(crate) fn replace(things: &Value, part: &Value, new: &Value) -> Result<Value, ErrorKind> {
    let nothing = || ErrorKind::NothingToReplace(culprit(part));
    if let (Value::String(text), Value::String(part), Value::String(new)) = (things, part, new) {
        let part = Some(part.as_str()).filter(|part| !part.is_empty()).ok_or_else(nothing)?;
        return Ok(Value::String(Rc::new(text.replace(part, new))));
    }
    let (walked, sought, put) = (all(things)?, all(part)?, all(new)?);
    if sought.is_empty() {
        return Err(nothing());
    }
    let mut replaced = Vec::with_capacity(walked.len());
    let mut left = walked.as_slice();
    while let [first, rest @ ..] = left {
        if left.len() >= sought.len() && left.iter().zip(&sought).all(|(thing, other)| equal(thing, other)) {
            replaced.extend_from_slice(&put);
            left = &left[sought.len()..];
        } else {
            replaced.push(first.clone());
            left = rest;
        }
    }
    gather(things, &replaced)
}

fn all(things: &Value) -> Result<Vec<Value>, ErrorKind> {
    let mut place = start(sequence(things)?)?;
    Ok(iter::from_fn(|| advance(&mut place)).collect())
}

fn position(at: usize) -> Value {
    Value::Integer(i64::try_from(at).expect("a collection fits in memory"))
}

pub(crate) fn half(things: &Value) -> Result<Value, ErrorKind> {
    length(things).map(|length| position(length.div_ceil(2)))
}

fn size(count: i64) -> usize {
    usize::try_from(count.unsigned_abs()).unwrap_or(usize::MAX)
}

fn length(things: &Value) -> Result<usize, ErrorKind> {
    Ok(match things {
        Value::String(text) => text.chars().count(),
        Value::Table(table) => table.length(),
        Value::Vector(vector) => vector.length(),
        Value::Cons(_) | Value::Empty => items(things).count(),
        _ => {
            let mut place = start(things.clone())?;
            iter::from_fn(|| advance(&mut place)).count()
        }
    })
}
