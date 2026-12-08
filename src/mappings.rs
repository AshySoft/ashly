use std::collections::HashMap;
use std::iter;
use std::rc::Rc;

use crate::analyzer::items;
use crate::budget;
use crate::builtins::equal_to;
use crate::error::Fault;
use crate::printer::culprit;
use crate::sets;
use crate::strings::write_text;
use crate::table::{Table, contents};
use crate::value::Value;
use crate::vector::Vector;

type Association<'a> = (&'a Value, &'a Value);

#[derive(Default)]
pub(crate) struct Index(HashMap<u64, Vec<usize>>);

impl Index {
    pub(crate) fn add<'a>(&mut self, value: &Value, next: usize, held: impl Fn(usize) -> &'a Value) -> Option<usize> {
        let same = equal_to(value);
        let alike = self.0.entry(contents(value)).or_default();
        let found = alike.iter().copied().find(|&at| same(held(at)));
        if found.is_none() {
            alike.push(next);
        }
        found
    }

    fn holds<'a>(&self, value: &Value, held: impl Fn(usize) -> &'a Value) -> bool {
        let same = equal_to(value);
        self.0.get(&contents(value)).is_some_and(|alike| alike.iter().any(|&at| same(held(at))))
    }
}

pub(crate) fn lookup<'a>(mapping: &'a Value, key: &Value) -> Result<Option<&'a Value>, Fault> {
    if let Value::Table(table) = mapping {
        return table.get(key);
    }
    if !mapping.is_list() {
        return Err(Fault::NotKeyed(culprit(mapping)));
    }
    let same = equal_to(key);
    for association in associations(mapping, paired(mapping)) {
        let (held, value) = association?;
        if same(held) {
            return Ok(Some(value));
        }
    }
    Ok(None)
}

pub(crate) fn get(mapping: &Value, key: &Value) -> Result<Value, Fault> {
    lookup(mapping, key)?.cloned().ok_or_else(|| Fault::NoKey(culprit(key)))
}

pub(crate) fn get_each(mapping: &Value, keys: &[Value]) -> Result<Value, Fault> {
    if !mapping.is_list() {
        of(mapping).map_err(|_| Fault::NotKeyed(culprit(mapping)))?;
    }
    let values: Vec<Value> = keys.iter().map(|key| get(mapping, key)).collect::<Result<_, _>>()?;
    Ok(Value::listed(values))
}

pub(crate) fn pairs(mapping: &Value) -> Result<Value, Fault> {
    each(mapping, |(key, value)| Value::listed([key.clone(), value.clone()]))
}

pub(crate) fn each(mapping: &Value, part: fn(Association<'_>) -> Value) -> Result<Value, Fault> {
    let parts: Vec<Value> = match mapping {
        Value::Table(table) => table.entries().map(part).collect(),
        Value::Record(record) => {
            record.entries().map(|(field, value)| part((&Value::Keyword(field.clone()), &value))).collect()
        }
        Value::Cons(_) | Value::Empty => {
            let held = associations(mapping, paired(mapping));
            held.map(|held| held.map(part)).collect::<Result<_, _>>()?
        }
        other => return Err(Fault::NotAMappingOrRecord(culprit(other))),
    };
    Ok(Value::listed(parts))
}

pub(crate) fn is_alist(value: &Value) -> bool {
    (paired(value) || matches!(value, Value::Empty)) && associations(value, true).all(|held| held.is_ok())
}

pub(crate) fn is_plist(value: &Value) -> bool {
    value.is_list() && !paired(value) && associations(value, false).all(|held| held.is_ok())
}

fn read(list: &Value) -> Result<impl Iterator<Item = Result<Association<'_>, Fault>>, Fault> {
    if list.is_list() { Ok(associations(list, paired(list))) } else { Err(Fault::NotAMapping(culprit(list))) }
}

fn paired(list: &Value) -> bool {
    matches!(list, Value::Cons(cell) if matches!(cell.first, Value::Cons(_)))
}

fn associations(list: &Value, paired: bool) -> impl Iterator<Item = Result<Association<'_>, Fault>> {
    let mut parts = items(list);
    iter::from_fn(move || {
        let held = parts.next()?;
        Some(if paired {
            pair(held)
        } else if held.is_key() {
            parts.next().map(|value| (held, value)).ok_or_else(|| Fault::NoKeyValue(culprit(held)))
        } else {
            Err(Fault::NotAKey(culprit(held)))
        })
    })
}

fn pair(list: &Value) -> Result<Association<'_>, Fault> {
    let mut parts = items(list);
    match (parts.next(), parts.next(), parts.next()) {
        (Some(key), Some(value), None) => Ok((key, value)),
        _ => Err(Fault::NotAPair(culprit(list))),
    }
}

pub(crate) fn table(parts: &[Value]) -> Result<Value, Fault> {
    let (pairs, rest) = parts.as_chunks();
    budget::spend_count(pairs.len())?;
    let mut table = Table::sized(pairs.len());
    for [key, value] in pairs {
        table.insert(key.clone(), value.clone())?;
    }
    match rest {
        [key] => Err(Fault::UnpairedKey(culprit(key))),
        _ => Ok(made(table)),
    }
}

pub(crate) fn with(mappings: &[Value]) -> Result<Value, Fault> {
    match &mappings[0] {
        Value::Cons(_) | Value::Empty => merge(mappings),
        other => Err(Fault::NotAMappingOrRecord(culprit(other))),
    }
}

pub(crate) fn put_entry(list: &mut Value, key: &Value, value: &Value) -> Result<(), Fault> {
    if let Value::Empty = list {
        return Err(Fault::Shapeless);
    }
    let entry = self::list(&[(key, value)], paired(list));
    *list = merge(&[list.clone(), entry])?;
    Ok(())
}

pub(crate) fn put_key(table: &mut Rc<Table>, key: &Value, value: &Value) -> Result<(), Fault> {
    if let Some(table) = Rc::get_mut(table) {
        table.insert(key.clone(), value.clone())?;
        table.position = None;
        return Ok(());
    }
    let room = usize::from(table.get(key)?.is_none());
    changed(table, room).insert(key.clone(), value.clone())
}

pub(crate) fn take_all(table: &mut Rc<Table>, others: &[Value]) -> Result<(), Fault> {
    let others: Vec<&Table> = others.iter().map(of).collect::<Result<_, _>>()?;
    let table = changed(table, others.iter().map(|other| other.length()).sum());
    for other in others {
        table.take(other);
    }
    Ok(())
}

pub(crate) fn changed(table: &mut Rc<Table>, room: usize) -> &mut Table {
    if Rc::get_mut(table).is_none() {
        *table = Rc::new(table.copied(room));
    }
    let table = Rc::make_mut(table);
    table.position = None;
    table
}

fn merge(lists: &[Value]) -> Result<Value, Fault> {
    if let Some(other) = lists.iter().find(|list| !list.is_list()) {
        return Err(Fault::NotAList(culprit(other)));
    }
    let paired = lists.iter().find(|list| !matches!(list, Value::Empty)).is_some_and(paired);
    let (mut merged, mut turns): (Vec<Association>, Vec<usize>) = (Vec::new(), Vec::new());
    let mut index = Index::default();
    for (turn, list) in lists.iter().enumerate() {
        for association in associations(list, paired) {
            let (key, value) = association?;
            match index.add(key, merged.len(), |at| merged[at].0) {
                None => {
                    merged.push((key, value));
                    turns.push(turn);
                }
                Some(at) if turns[at] < turn => {
                    merged[at].1 = value;
                    turns[at] = turn;
                }
                Some(_) => {}
            }
        }
    }
    Ok(list(&merged, paired))
}

pub(crate) fn without(mapping: &Value, keys: &[Value]) -> Result<Value, Fault> {
    if let Value::Set(_) = mapping {
        return sets::changing(sets::drop_members, mapping, keys);
    }
    let Value::Table(table) = mapping else { return split(mapping, keys, false) };
    let mut table = Table::clone(table);
    keys.iter().try_for_each(|key| table.remove(key))?;
    Ok(made(table))
}

pub(crate) fn only(mapping: &Value, keys: &[Value]) -> Result<Value, Fault> {
    if let Value::Set(_) = mapping {
        return sets::changing(sets::keep_members, mapping, keys);
    }
    let Value::Table(table) = mapping else { return split(mapping, keys, true) };
    table.only(keys).map(made)
}

fn split(mapping: &Value, keys: &[Value], keeps: bool) -> Result<Value, Fault> {
    let mut named = Index::default();
    for (at, key) in keys.iter().enumerate() {
        named.add(key, at, |at| &keys[at]);
    }
    let mut kept = Vec::new();
    for association in read(mapping)? {
        let (key, value) = association?;
        if named.holds(key, |at| &keys[at]) == keeps {
            kept.push((key, value));
        }
    }
    Ok(list(&kept, paired(mapping)))
}

fn list(associations: &[Association<'_>], paired: bool) -> Value {
    let each = associations.iter().map(|&(key, value)| [key.clone(), value.clone()]);
    if paired {
        Value::listed(each.map(Value::listed).collect::<Vec<_>>())
    } else {
        Value::listed(each.flatten().collect::<Vec<_>>())
    }
}

pub(crate) fn gather(given: &Value, series: &[Value]) -> Result<Value, Fault> {
    if !given.is_list() {
        budget::spend_count(series.len())?;
    }
    Ok(match given {
        Value::Table(_) => {
            let mut table = Table::sized(series.len());
            for item in series {
                let (key, value) = pair(item)?;
                table.insert(key.clone(), value.clone())?;
            }
            made(table)
        }
        Value::Set(_) => sets::set_of(series)?,
        Value::String(_) => {
            let mut text = String::new();
            for item in series {
                write_text(&mut text, item);
            }
            Value::String(Rc::new(text))
        }
        Value::Vector(vector) => Value::Vector(Rc::new(Vector::of(vector.item(), series)?)),
        _ => Value::list(series),
    })
}

fn made(mut table: Table) -> Value {
    table.position = None;
    Value::Table(Rc::new(table))
}

pub(crate) fn of(value: &Value) -> Result<&Table, Fault> {
    match value {
        Value::Table(table) => Ok(table),
        _ => Err(Fault::NotATable(culprit(value))),
    }
}
