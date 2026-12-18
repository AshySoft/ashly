use std::{iter, mem};

use crate::error::Fault;
use crate::layout::{Counted, Maybe};
use crate::made::{self, Made};
use crate::mappings::{changed, lookup, put_entry, put_key};
use crate::numbers::whole;
use crate::printer::culprit;
use crate::record::{Spot, Type, gathered, put_field};
use crate::stamps::Stamped;
use crate::value::{Symbols, Value};
use crate::vector::{Item, has_place, place, position, put_element};

enum Place {
    Held(Value),
    Packed(Item, Vec<u8>, usize),
}

enum Step {
    Next(Place),
    Done(Value),
}

const BORROWED: usize = 16;

pub(crate) fn along<'a>(value: &Value, keys: impl Iterator<Item = &'a Value>) -> Result<Value, (usize, Fault)> {
    descend(value, &mut keys.enumerate(), 0)
}

fn descend<'a>(
    value: &Value,
    steps: &mut impl Iterator<Item = (usize, &'a Value)>,
    depth: usize,
) -> Result<Value, (usize, Fault)> {
    if depth < BORROWED
        && let Value::Table(stamp, table) = value
        && table.is_current(*stamp)
    {
        let Some((step, key)) = steps.next() else { return Ok(value.clone()) };
        let table = table.newest();
        let held = table.get(key).map_err(|kind| (step, kind))?;
        return descend(held.ok_or_else(|| (step, Fault::NoKey(culprit(key))))?, steps, depth + 1);
    }
    owned(value.clone(), steps)
}

fn owned<'a>(value: Value, steps: &mut impl Iterator<Item = (usize, &'a Value)>) -> Result<Value, (usize, Fault)> {
    let mut place = Place::Held(value);
    while let Some((step, key)) = steps.next() {
        let failed = |kind| (step, kind);
        let next = match place {
            Place::Held(Value::Record(record)) => {
                field(&record.made_as, record.values(), record.packed(), 0, (step, key), steps)?
            }
            Place::Packed(Item::Record(made_as), bytes, start) => {
                field(&made_as, &[], &bytes, start, (step, key), steps)?
            }
            Place::Held(Value::Vector(stamp, vector)) => {
                let item = vector.newest().item().clone();
                let missing = || failed(Fault::NoElement(culprit(key)));
                let at = usize::try_from(whole(key).map_err(failed)?).map_err(|_| missing())?;
                Step::Next(if let Item::Any = item {
                    Place::Held(vector.element(stamp, at).ok_or_else(missing)?)
                } else {
                    Place::Packed(item, vector.element_bytes(stamp, at).ok_or_else(missing)?, 0)
                })
            }
            Place::Held(other) => {
                let held = lookup(&other, key).map_err(failed)?;
                Step::Next(Place::Held(held.ok_or_else(|| failed(Fault::NoKey(culprit(key))))?))
            }
            Place::Packed(item, bytes, start) => {
                return Err(failed(Fault::NotKeyed(culprit(item.read(&bytes[start..])))));
            }
        };
        place = match next {
            Step::Next(next) => next,
            Step::Done(value) => return Ok(value),
        };
    }
    Ok(match place {
        Place::Held(value) => value,
        Place::Packed(item, bytes, start) => item.read(&bytes[start..]),
    })
}

fn field<'a>(
    made_as: &Counted<Type>,
    values: &[Value],
    bytes: &[u8],
    start: usize,
    (step, key): (usize, &Value),
    steps: &mut impl Iterator<Item = (usize, &'a Value)>,
) -> Result<Step, (usize, Fault)> {
    let spot = made_as.spot(key).ok_or_else(|| (step, Fault::NoKey(culprit(key))))?;
    Ok(Step::Next(match spot {
        Spot::Value(at, _) => Place::Held(values[*at].clone()),
        Spot::One(item, at) => Place::Packed(item.clone(), bytes[start + at..].to_vec(), 0),
        Spot::Many(item, at, count, _) => {
            let Some((step, index)) = steps.next() else {
                return Ok(Step::Done(gathered(item, &bytes[start + at..], *count)));
            };
            let index = position(index, *count).map_err(|kind| (step, kind))?;
            Place::Packed(item.clone(), bytes[start + at + index * item.bytes()..].to_vec(), 0)
        }
    }))
}

pub(crate) fn get_along(holder: &Value, keys: &[Value]) -> Result<Value, Fault> {
    along(holder, keys.iter()).map_err(|(_, kind)| kind)
}

pub(crate) fn has_key(holder: &Value, key: &Value) -> Result<bool, Fault> {
    match holder {
        Value::Record(record) => Ok(record.has(key)),
        Value::Vector(stamp, vector) => has_place(&vector.at(*stamp), key),
        _ => lookup(holder, key).map(|held| held.is_some()),
    }
}

pub(crate) fn has_along(holder: &Value, way: &[Value], last: &Value) -> Result<bool, Fault> {
    match get_along(holder, way) {
        Ok(holder) => has_key(&holder, last),
        Err(Fault::NoKey(_) | Fault::NoElement(_)) => Ok(false),
        Err(kind) => Err(kind),
    }
}

pub(crate) fn put(holder: &mut Value, key: &Value, value: &Value, symbols: &mut Symbols) -> Result<(), Fault> {
    match holder {
        Value::Table(stamp, table) => put_key(stamp, table, key, value),
        Value::Vector(stamp, vector) => put_element(stamp, vector, key, value),
        Value::Record(record) => put_field(record, key, value, symbols),
        Value::Cons(_) | Value::Empty => put_entry(holder, key, value),
        other => Err(Fault::NotKeyed(culprit(other))),
    }
}

#[inline(never)]
pub(crate) fn put_along(holder: &mut Value, keys: &[Value], value: &Value, symbols: &mut Symbols) -> Result<(), Fault> {
    let mut held = mem::replace(holder, Value::Empty);
    let mut holders = Vec::new();
    let mut left = keys;
    let mut done = loop {
        let [key, rest @ ..] = left else { unreachable!("a put has a key") };
        if rest.is_empty() {
            break put(&mut held, key, value, symbols);
        }
        if let Some(put) = put_packed(&mut held, left, value, symbols) {
            break put;
        }
        match taken(&mut held, key) {
            Ok(inner) => holders.push((mem::replace(&mut held, inner), key)),
            Err(kind) => break Err(kind),
        }
        left = rest;
    };
    for (mut outer, key) in holders.into_iter().rev() {
        if done.is_ok() || !outer.is_list() {
            done = put(&mut outer, key, &held, symbols).and(done);
        }
        held = outer;
    }
    *holder = held;
    done
}

fn put_packed(held: &mut Value, keys: &[Value], value: &Value, symbols: &mut Symbols) -> Option<Result<(), Fault>> {
    match held {
        Value::Record(record) => {
            let written = record.made_as.reach(keys, value, symbols)?;
            Some(written.map(|written| made::owned(record, Made::Record).write(written)))
        }
        Value::Vector(stamp, vector) => {
            let (made_as, at) = {
                let held = vector.at(*stamp);
                let Item::Record(made_as) = held.item() else { return None };
                (Counted::clone(made_as), self::place(&held, &keys[0]).ok()?)
            };
            let written = made_as.reach(&keys[1..], value, symbols)?;
            Some(written.map(|written| Stamped::rewrite(stamp, vector, at, |vector| vector.write(at, &written))))
        }
        _ => None,
    }
}

fn taken(held: &mut Value, key: &Value) -> Result<Value, Fault> {
    if let Value::Table(stamp, table) = held
        && let Some(mut table) = Stamped::alone(stamp, table)
    {
        table.position = Maybe::Nothing;
        return table.exchange(key, Value::Empty)?.ok_or_else(|| Fault::NoKey(culprit(key)));
    }
    let inner = along(held, iter::once(key)).map_err(|(_, kind)| kind)?;
    if is_shared(held) {
        return Ok(inner);
    }
    match held {
        Value::Table(stamp, table) => changed(stamp, table, 0, Made::Table).insert(key.clone(), Value::Empty)?,
        Value::Record(record) => made::owned(record, Made::Record).clear(key),
        Value::Vector(stamp, vector) if vector.at(*stamp).is_any() => {
            let at = place(&vector.at(*stamp), key)?;
            Stamped::changed(stamp, vector).set(at, Value::Empty);
        }
        _ => {}
    }
    Ok(inner)
}

fn is_shared(held: &Value) -> bool {
    match held {
        Value::Table(_, table) => Counted::count(table) > 1,
        Value::Vector(_, vector) => Counted::count(vector) > 1,
        Value::Record(record) => Counted::count(record) > 1,
        _ => false,
    }
}
