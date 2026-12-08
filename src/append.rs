use std::rc::Rc;

use crate::analyzer::items;
use crate::budget;
use crate::builtins::cell_of;
use crate::error::Fault;
use crate::printer::culprit;
use crate::sets::add_all;
use crate::strings::write_text;
use crate::table::Table;
use crate::table::flattened;
use crate::value::Value;
use crate::vector::{Bytes, Item, Vector, alike};

enum Part<'a> {
    Number(Bytes<'a>),
    Numbers(Rc<Vector>),
}

pub(crate) fn append(collection: &mut Value, values: &[Value], spread: u32) -> Result<(), Fault> {
    match collection {
        Value::Vector(vector) if vector.is_any() => append_values(vector, values, spread),
        Value::Vector(vector) => append_numbers(vector, values, spread),
        Value::Cons(_) | Value::Empty => append_elements(collection, values, spread),
        Value::Set(set) => append_members(set, values, spread),
        Value::String(text) => append_text(text, values, spread),
        other => Err(Fault::NotA(culprit(":sequence, :set or :string"), culprit(other))),
    }
}

fn is_spread(spread: u32, at: usize) -> bool {
    u32::try_from(at).is_ok_and(|at| spread.unbounded_shr(at) & 1 == 1)
}

fn append_numbers(vector: &mut Rc<Vector>, values: &[Value], spread: u32) -> Result<(), Fault> {
    if let [value] = values
        && !is_spread(spread, 0)
    {
        let bytes = vector.item().write(value)?;
        Rc::make_mut(vector).add(&bytes);
        return Ok(());
    }
    let item = vector.item().clone();
    let part = |(at, value)| if is_spread(spread, at) { numbers(value, &item) } else { number(value, &item) };
    let parts: Vec<Part> = values.iter().enumerate().map(part).collect::<Result<_, _>>()?;
    for part in &parts {
        if let Part::Numbers(numbers) = part {
            budget::spend_count(numbers.length())?;
        }
    }
    let vector = Rc::make_mut(vector);
    for part in parts {
        match part {
            Part::Number(bytes) => vector.add(&bytes),
            Part::Numbers(numbers) => vector.append(&numbers),
        }
    }
    Ok(())
}

fn append_values(vector: &mut Rc<Vector>, values: &[Value], spread: u32) -> Result<(), Fault> {
    unopened(values, spread)?;
    for (at, value) in values.iter().enumerate() {
        if let Value::Vector(other) = value
            && is_spread(spread, at)
        {
            budget::spend_count(other.length())?;
        }
    }
    let vector = Rc::make_mut(vector);
    for (at, value) in values.iter().enumerate() {
        match value {
            _ if !is_spread(spread, at) => vector.push_value(value.clone()),
            Value::Vector(other) if other.is_any() => vector.append(other),
            Value::Vector(other) => other.values().for_each(|value| vector.push_value(value)),
            Value::Table(table) => flattened(table).into_iter().for_each(|value| vector.push_value(value)),
            Value::Set(set) => set.keys().for_each(|value| vector.push_value(value.clone())),
            list => items(list).for_each(|value| vector.push_value(value.clone())),
        }
    }
    Ok(())
}

fn unopened(values: &[Value], spread: u32) -> Result<(), Fault> {
    let odd = values.iter().enumerate().find(|&(at, value)| is_spread(spread, at) && !opens(value));
    odd.map_or(Ok(()), |(_, odd)| Err(Fault::HoldsNothing(culprit(odd))))
}

fn opens(value: &Value) -> bool {
    matches!(value, Value::Cons(_) | Value::Empty | Value::Vector(_) | Value::Table(_) | Value::Set(_))
}

fn number<'a>(value: &'a Value, item: &Item) -> Result<Part<'a>, Fault> {
    item.write(value).map(Part::Number)
}

fn numbers<'a>(value: &'a Value, item: &Item) -> Result<Part<'a>, Fault> {
    Ok(Part::Numbers(match value {
        Value::Vector(vector) => alike(vector, item)?,
        Value::Cons(_) | Value::Empty => Rc::new(Vector::of(item, items(value))?),
        Value::Table(table) => Rc::new(Vector::of(item, &flattened(table))?),
        Value::Set(set) => Rc::new(Vector::of(item, set.keys())?),
        other => return Err(Fault::HoldsNothing(culprit(other))),
    }))
}

fn append_elements(list: &mut Value, values: &[Value], spread: u32) -> Result<(), Fault> {
    unopened(values, spread)?;
    let mut added = Value::Empty;
    for (at, value) in values.iter().enumerate().rev() {
        added = match value {
            _ if !is_spread(spread, at) => Value::cons(value.clone(), added, None),
            Value::Vector(vector) => onto(vector.values().collect(), added),
            Value::Table(table) => onto(flattened(table), added),
            Value::Set(set) => onto(set.keys().cloned().collect(), added),
            list if matches!(added, Value::Empty) => list.clone(),
            list => onto(items(list).cloned().collect(), added),
        };
    }
    if matches!(added, Value::Empty) {
        return Ok(());
    }
    let mut end = list;
    while !matches!(end, Value::Empty) {
        budget::tick()?;
        end = &mut cell_of(end).rest;
    }
    *end = added;
    Ok(())
}

fn append_members(set: &mut Rc<Table>, values: &[Value], spread: u32) -> Result<(), Fault> {
    unopened(values, spread)?;
    let mut members = Vec::with_capacity(values.len());
    for (at, value) in values.iter().enumerate() {
        match value {
            _ if !is_spread(spread, at) => members.push(value.clone()),
            Value::Vector(vector) => members.extend(vector.values()),
            Value::Table(table) => members.extend(flattened(table)),
            Value::Set(other) => members.extend(other.keys().cloned()),
            list => members.extend(items(list).cloned()),
        }
    }
    add_all(set, &members)
}

fn onto(elements: Vec<Value>, list: Value) -> Value {
    elements.into_iter().rfold(list, |rest, first| Value::cons(first, rest, None))
}

fn append_text(text: &mut Rc<String>, values: &[Value], spread: u32) -> Result<(), Fault> {
    unopened(values, spread)?;
    if Rc::get_mut(text).is_none() {
        budget::spend_count(text.len())?;
    }
    let text = Rc::make_mut(text);
    for (at, value) in values.iter().enumerate() {
        match value {
            _ if !is_spread(spread, at) => write_text(text, value),
            Value::Vector(vector) => vector.values().for_each(|value| write_text(text, &value)),
            Value::Table(table) => flattened(table).iter().for_each(|value| write_text(text, value)),
            Value::Set(set) => set.keys().for_each(|value| write_text(text, value)),
            list => items(list).for_each(|value| write_text(text, value)),
        }
    }
    Ok(())
}
