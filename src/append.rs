use std::rc::Rc;

use crate::analyzer::items;
use crate::builtins::cell_of;
use crate::error::Fault;
use crate::made::Made;
use crate::printer::culprit;
use crate::sets::add_all;
use crate::stamps::Stamped;
use crate::strings::{bound, room, write_text};
use crate::table::Table;
use crate::table::flattened;
use crate::text::Text;
use crate::value::Value;
use crate::vector::{Bytes, Item, Vector, alike};

enum Added {
    One(Value),
    Many(Vector),
}

enum Part<'a> {
    Number(Bytes<'a>),
    Numbers(Vector),
}

pub(crate) fn append(collection: &mut Value, values: &[Value], spread: u32) -> Result<(), Fault> {
    match collection {
        Value::Vector(stamp, vector) if vector.at(*stamp).is_any() => append_values(stamp, vector, values, spread),
        Value::Vector(stamp, vector) => append_numbers(stamp, vector, values, spread),
        Value::Cons(_) | Value::Empty => append_elements(collection, values, spread),
        Value::Set(stamp, set) => append_members(stamp, set, values, spread),
        Value::String(stamp, text) => append_text(stamp, text, values, spread),
        other => Err(Fault::NotA(culprit(":sequence, :set or :string"), culprit(other))),
    }
}

fn is_spread(spread: u32, at: usize) -> bool {
    u32::try_from(at).is_ok_and(|at| spread.unbounded_shr(at) & 1 == 1)
}

fn append_numbers(
    stamp: &mut u32,
    vector: &mut Rc<Stamped<Vector>>,
    values: &[Value],
    spread: u32,
) -> Result<(), Fault> {
    let item = vector.at(*stamp).item().clone();
    if let [value] = values
        && !is_spread(spread, 0)
    {
        let bytes = item.write(value)?;
        Stamped::grow(stamp, vector, &[], |vector| vector.add(&bytes));
        return Ok(());
    }
    let part = |(at, value)| if is_spread(spread, at) { numbers(value, &item) } else { number(value, &item) };
    let parts: Vec<Part> = values.iter().enumerate().map(part).collect::<Result<_, _>>()?;
    Stamped::grow(stamp, vector, &[], |vector| {
        for part in parts {
            match part {
                Part::Number(bytes) => vector.add(&bytes),
                Part::Numbers(numbers) => vector.append(&numbers),
            }
        }
    });
    Ok(())
}

fn append_values(
    stamp: &mut u32,
    vector: &mut Rc<Stamped<Vector>>,
    values: &[Value],
    spread: u32,
) -> Result<(), Fault> {
    unopened(values, spread)?;
    let mut added = Vec::new();
    for (at, value) in values.iter().enumerate() {
        match value {
            _ if !is_spread(spread, at) => added.push(Added::One(value.clone())),
            Value::Vector(other_stamp, other) => {
                let other = other.at(*other_stamp);
                if other.is_any() {
                    added.push(Added::Many(other.clone()));
                } else {
                    added.extend(other.values().map(Added::One));
                }
            }
            Value::Table(table_stamp, table) => {
                added.extend(flattened(&table.at(*table_stamp)).into_iter().map(Added::One));
            }
            Value::Set(set_stamp, set) => added.extend(set.at(*set_stamp).keys().cloned().map(Added::One)),
            list => added.extend(items(list).cloned().map(Added::One)),
        }
    }
    Stamped::grow(stamp, vector, values, |vector| {
        for part in added {
            match part {
                Added::One(value) => vector.push_value(value),
                Added::Many(other) => vector.append(&other),
            }
        }
    });
    Ok(())
}

fn unopened(values: &[Value], spread: u32) -> Result<(), Fault> {
    let odd = values.iter().enumerate().find(|&(at, value)| is_spread(spread, at) && !opens(value));
    odd.map_or(Ok(()), |(_, odd)| Err(Fault::HoldsNothing(culprit(odd))))
}

fn opens(value: &Value) -> bool {
    matches!(value, Value::Cons(_) | Value::Empty | Value::Vector(..) | Value::Table(..) | Value::Set(..))
}

fn number<'a>(value: &'a Value, item: &Item) -> Result<Part<'a>, Fault> {
    item.write(value).map(Part::Number)
}

fn numbers<'a>(value: &'a Value, item: &Item) -> Result<Part<'a>, Fault> {
    Ok(Part::Numbers(match value {
        Value::Vector(stamp, vector) => alike(&vector.at(*stamp), item)?,
        Value::Cons(_) | Value::Empty => Vector::of(item, items(value))?,
        Value::Table(stamp, table) => Vector::of(item, &flattened(&table.at(*stamp)))?,
        Value::Set(stamp, set) => Vector::of(item, set.at(*stamp).keys())?,
        other => return Err(Fault::HoldsNothing(culprit(other))),
    }))
}

fn append_elements(list: &mut Value, values: &[Value], spread: u32) -> Result<(), Fault> {
    unopened(values, spread)?;
    let mut added = Value::Empty;
    for (at, value) in values.iter().enumerate().rev() {
        added = match value {
            _ if !is_spread(spread, at) => Value::cons(value.clone(), added, None),
            Value::Vector(stamp, vector) => onto(vector.at(*stamp).values().collect(), added),
            Value::Table(stamp, table) => onto(flattened(&table.at(*stamp)), added),
            Value::Set(stamp, set) => onto(set.at(*stamp).keys().cloned().collect(), added),
            list if matches!(added, Value::Empty) => list.clone(),
            list => onto(items(list).cloned().collect(), added),
        };
    }
    if matches!(added, Value::Empty) {
        return Ok(());
    }
    let mut end = list;
    while !matches!(end, Value::Empty) {
        end = &mut cell_of(end).rest;
    }
    *end = added;
    Ok(())
}

fn append_members(stamp: &mut u32, set: &mut Rc<Stamped<Table>>, values: &[Value], spread: u32) -> Result<(), Fault> {
    unopened(values, spread)?;
    let mut members = Vec::with_capacity(values.len());
    for (at, value) in values.iter().enumerate() {
        match value {
            _ if !is_spread(spread, at) => members.push(value.clone()),
            Value::Vector(other_stamp, vector) => members.extend(vector.at(*other_stamp).values()),
            Value::Table(other_stamp, table) => members.extend(flattened(&table.at(*other_stamp))),
            Value::Set(other_stamp, other) => members.extend(other.at(*other_stamp).keys().cloned()),
            list => members.extend(items(list).cloned()),
        }
    }
    if let [member] = members.as_slice() {
        return Stamped::<Table>::put(stamp, set, (member, &Value::Empty), Made::Set);
    }
    add_all(stamp, set, &members)
}

fn onto(elements: Vec<Value>, list: Value) -> Value {
    elements.into_iter().rfold(list, |rest, first| Value::cons(first, rest, None))
}

fn append_text(stamp: &mut u32, text: &mut Rc<Stamped<Text>>, values: &[Value], spread: u32) -> Result<(), Fault> {
    unopened(values, spread)?;
    let known = if spread == 0 {
        values.iter().map(bound).try_fold(0, |sum: usize, bound| Some(sum.saturating_add(bound?)))
    } else {
        None
    };
    let itself = values.iter().any(|value| matches!(value, Value::String(_, other) if Rc::ptr_eq(other, text)));
    if let Some(need) = known {
        let mut done = Ok(());
        let written = |held: &mut String| {
            done = room(held, need).and_then(|()| values.iter().try_for_each(|value| write_text(held, value)));
        };
        if let Some(mut held) = Stamped::alone(stamp, text) {
            held.push(written);
            return done;
        }
        if !itself {
            Stamped::append(stamp, text, written);
            return done;
        }
    }
    let mut added = String::new();
    write_appended(&mut added, values, spread)?;
    let mut done = Ok(());
    let pushed = |held: &mut String| done = room(held, added.len()).map(|()| held.push_str(&added));
    if let Some(mut held) = Stamped::alone(stamp, text) {
        held.push(pushed);
        return done;
    }
    Stamped::append(stamp, text, pushed);
    done
}

fn write_appended(out: &mut String, values: &[Value], spread: u32) -> Result<(), Fault> {
    for (at, value) in values.iter().enumerate() {
        match value {
            _ if !is_spread(spread, at) => write_text(out, value)?,
            Value::Vector(stamp, vector) => vector.at(*stamp).values().try_for_each(|value| write_text(out, &value))?,
            Value::Table(stamp, table) => {
                for value in &flattened(&table.at(*stamp)) {
                    write_text(out, value)?;
                }
            }
            Value::Set(stamp, set) => set.at(*stamp).keys().try_for_each(|value| write_text(out, value))?,
            list => items(list).try_for_each(|value| write_text(out, value))?,
        }
    }
    Ok(())
}
