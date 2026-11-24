use std::iter;
use std::rc::Rc;

use crate::analyzer::items;
use crate::builtins::equal_to;
use crate::error::ErrorKind;
use crate::printer::culprit;
use crate::table::Table;
use crate::value::Value;

type Association<'a> = (&'a Value, &'a Value);

pub(crate) fn lookup<'a>(mapping: &'a Value, key: &Value) -> Result<Option<&'a Value>, ErrorKind> {
    if let Value::Table(table) = mapping {
        return table.get(key);
    }
    let same = equal_to(key);
    for association in associations(mapping)? {
        let (held, value) = association?;
        if same(held) {
            return Ok(Some(value));
        }
    }
    Ok(None)
}

pub(crate) fn pairs(mapping: &Value) -> Result<Value, ErrorKind> {
    each(mapping, |(key, value)| Value::list(&[key.clone(), value.clone()]))
}

pub(crate) fn each(mapping: &Value, part: fn(Association<'_>) -> Value) -> Result<Value, ErrorKind> {
    let parts: Vec<Value> = match mapping {
        Value::Table(table) => table.entries().into_iter().map(|entry| part((&entry.key, &entry.value))).collect(),
        _ => associations(mapping)?.map(|held| held.map(part)).collect::<Result<_, _>>()?,
    };
    Ok(Value::list(&parts))
}

fn associations(list: &Value) -> Result<impl Iterator<Item = Result<Association<'_>, ErrorKind>>, ErrorKind> {
    let paired = match list {
        Value::Cons(cell) => matches!(cell.first, Value::Cons(_)),
        Value::Empty => false,
        _ => return Err(ErrorKind::HoldsNothing(culprit(list))),
    };
    let mut parts = items(list);
    Ok(iter::from_fn(move || {
        let held = parts.next()?;
        Some(if paired {
            pair(held)
        } else if held.is_key() {
            parts.next().map(|value| (held, value)).ok_or_else(|| ErrorKind::NoKeyValue(culprit(held)))
        } else {
            Err(ErrorKind::NotAKey(culprit(held)))
        })
    }))
}

fn pair(list: &Value) -> Result<Association<'_>, ErrorKind> {
    let mut parts = items(list);
    match (parts.next(), parts.next(), parts.next()) {
        (Some(key), Some(value), None) => Ok((key, value)),
        _ => Err(ErrorKind::NotAPair(culprit(list))),
    }
}

pub(crate) fn table(parts: &[Value]) -> Result<Value, ErrorKind> {
    let (pairs, rest) = parts.as_chunks();
    let mut table = Table::default();
    for [key, value] in pairs {
        table.insert(key, value)?;
    }
    match rest {
        [key] => Err(ErrorKind::NoKeyValue(culprit(key))),
        _ => Ok(made(table)),
    }
}

pub(crate) fn with(first: &Value, others: &[Value]) -> Result<Value, ErrorKind> {
    let mut table = Table::clone(of(first)?);
    for other in others {
        table.take(of(other)?);
    }
    Ok(made(table))
}

pub(crate) fn without(mapping: &Value, keys: &[Value]) -> Result<Value, ErrorKind> {
    let mut table = Table::clone(of(mapping)?);
    keys.iter().try_for_each(|key| table.remove(key))?;
    Ok(made(table))
}

fn made(mut table: Table) -> Value {
    table.position = None;
    Value::Table(Rc::new(table))
}

fn of(value: &Value) -> Result<&Table, ErrorKind> {
    match value {
        Value::Table(table) => Ok(table),
        _ => Err(ErrorKind::NotATable(culprit(value))),
    }
}
