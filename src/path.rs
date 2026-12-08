use std::rc::Rc;
use std::{iter, mem};

use crate::error::Fault;
use crate::mappings::{changed, lookup, put_entry, put_key};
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

pub(crate) fn along<'a>(value: &Value, keys: impl Iterator<Item = &'a Value>) -> Result<Value, (usize, Fault)> {
    let mut place = Place::Held(value.clone());
    let mut steps = keys.enumerate();
    while let Some((step, key)) = steps.next() {
        let failed = |kind| (step, kind);
        let next = match place {
            Place::Held(Value::Record(record)) => {
                field(&record.made_as, &record.values, &record.bytes, 0, (step, key), &mut steps)?
            }
            Place::Packed(Item::Record(made_as), bytes, start) => {
                field(&made_as, &[], &bytes, start, (step, key), &mut steps)?
            }
            Place::Held(Value::Vector(stamp, vector)) => {
                let vector = vector.at(stamp);
                let at = self::place(&vector, key).map_err(failed)?;
                Step::Next(if vector.is_any() {
                    Place::Held(vector.slot(at).expect("a place is within its vector").clone())
                } else {
                    let bytes = vector.bytes(at).expect("a place is within its vector").into_owned();
                    Place::Packed(vector.item().clone(), bytes, 0)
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
    made_as: &Type,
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
            Some(written.map(|written| Rc::make_mut(record).write(written)))
        }
        Value::Vector(stamp, vector) => {
            let (made_as, at) = {
                let held = vector.at(*stamp);
                let Item::Record(made_as) = held.item() else { return None };
                (Rc::clone(made_as), self::place(&held, &keys[0]).ok()?)
            };
            let written = made_as.reach(&keys[1..], value, symbols)?;
            Some(written.map(|written| Stamped::changed(stamp, vector).write(at, &written)))
        }
        _ => None,
    }
}

fn taken(held: &mut Value, key: &Value) -> Result<Value, Fault> {
    let inner = along(held, iter::once(key)).map_err(|(_, kind)| kind)?;
    match held {
        Value::Table(stamp, table) => changed(stamp, table, 0).insert(key.clone(), Value::Empty)?,
        Value::Record(record) => Rc::make_mut(record).clear(key),
        Value::Vector(stamp, vector) if vector.at(*stamp).is_any() => {
            let at = place(&vector.at(*stamp), key)?;
            Stamped::changed(stamp, vector).set(at, Value::Empty);
        }
        _ => {}
    }
    Ok(inner)
}
