use std::borrow::Cow;
use std::rc::Rc;
use std::{iter, mem};

use crate::error::Fault;
use crate::mappings::{changed, lookup, put_entry, put_key};
use crate::printer::culprit;
use crate::record::{Spot, gathered, put_field};
use crate::value::{Symbols, Value};
use crate::vector::{Item, has_place, place, position, put_element};

enum Place<'a> {
    Held(&'a Value),
    Packed(&'a Item, Cow<'a, [u8]>, usize),
}

pub(crate) fn along<'a>(value: &'a Value, keys: impl Iterator<Item = &'a Value>) -> Result<Value, (usize, Fault)> {
    let mut place = Place::Held(value);
    let mut steps = keys.enumerate();
    while let Some((step, key)) = steps.next() {
        let failed = |kind| (step, kind);
        let (made_as, values, bytes, start) = match place {
            Place::Held(Value::Record(record)) => (&*record.made_as, &*record.values, Cow::Borrowed(&*record.bytes), 0),
            Place::Packed(Item::Record(made_as), bytes, start) => (&**made_as, &[][..], bytes, start),
            Place::Held(Value::Vector(vector)) if vector.is_any() => {
                let at = self::place(vector, key).map_err(failed)?;
                place = Place::Held(vector.slot(at).expect("a place is within its vector"));
                continue;
            }
            Place::Held(Value::Vector(vector)) => {
                let at = self::place(vector, key).map_err(failed)?;
                let bytes = vector.bytes(at).expect("a place is within its vector");
                place = Place::Packed(vector.item(), bytes, 0);
                continue;
            }
            Place::Held(other) => {
                let held = lookup(other, key).map_err(failed)?;
                place = Place::Held(held.ok_or_else(|| failed(Fault::NoKey(culprit(key))))?);
                continue;
            }
            Place::Packed(item, bytes, start) => {
                return Err(failed(Fault::NotKeyed(culprit(item.read(&bytes[start..])))));
            }
        };
        let spot = made_as.spot(key).ok_or_else(|| failed(Fault::NoKey(culprit(key))))?;
        place = match spot {
            Spot::Value(at, _) => Place::Held(&values[*at]),
            Spot::One(item, at) => Place::Packed(item, bytes, start + at),
            Spot::Many(item, at, count, _) => {
                let Some((step, index)) = steps.next() else {
                    return Ok(gathered(item, &bytes[start + at..], *count));
                };
                let index = position(index, *count).map_err(|kind| (step, kind))?;
                Place::Packed(item, bytes, start + at + index * item.bytes())
            }
        };
    }
    Ok(match place {
        Place::Held(value) => value.clone(),
        Place::Packed(item, bytes, start) => item.read(&bytes[start..]),
    })
}

pub(crate) fn get_along(holder: &Value, keys: &[Value]) -> Result<Value, Fault> {
    along(holder, keys.iter()).map_err(|(_, kind)| kind)
}

pub(crate) fn has_key(holder: &Value, key: &Value) -> Result<bool, Fault> {
    match holder {
        Value::Record(record) => Ok(record.has(key)),
        Value::Vector(vector) => has_place(vector, key),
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
        Value::Table(table) => put_key(table, key, value),
        Value::Vector(vector) => put_element(vector, key, value),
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
        Value::Vector(vector) => {
            let Item::Record(made_as) = vector.item() else { return None };
            let at = self::place(vector, &keys[0]).ok()?;
            let written = made_as.reach(&keys[1..], value, symbols)?;
            Some(written.map(|written| Rc::make_mut(vector).write(at, &written)))
        }
        _ => None,
    }
}

fn taken(held: &mut Value, key: &Value) -> Result<Value, Fault> {
    let inner = along(held, iter::once(key)).map_err(|(_, kind)| kind)?;
    match held {
        Value::Table(table) => changed(table, 0).insert(key.clone(), Value::Empty)?,
        Value::Record(record) => Rc::make_mut(record).clear(key),
        Value::Vector(vector) if vector.is_any() => {
            let at = place(vector, key)?;
            Rc::make_mut(vector).set(at, Value::Empty);
        }
        _ => {}
    }
    Ok(inner)
}
