use crate::layout::{Maybe, RefMut};
use std::iter;

use crate::builtins::equal_to;
use crate::error::Fault;
use crate::hash::{HashMap, mix};
use crate::layout::Counted;
use crate::made::Made;
use crate::printer::culprit;
use crate::sets;
use crate::stamps::{Stamped, View};
use crate::stepping::{self, Countdown, Stopped};
use crate::strings::write_text;
use crate::table::{Table, key_hash};
use crate::value::Value;
use crate::vector::Vector;

type Association<'a> = (&'a Value, &'a Value);

#[derive(Default)]
pub(crate) struct Index(HashMap<u64, Vec<usize>>);

impl Index {
    pub(crate) fn add<'a>(
        &mut self,
        value: &Value,
        next: usize,
        held: impl Fn(usize) -> &'a Value,
    ) -> Result<Option<usize>, Fault> {
        let same = equal_to(value);
        let alike = self.0.entry(contents(value)?).or_default();
        for &at in alike.iter() {
            if same(held(at))? {
                return Ok(Some(at));
            }
        }
        alike.push(next);
        Ok(None)
    }

    fn holds<'a>(&self, value: &Value, held: impl Fn(usize) -> &'a Value) -> Result<bool, Fault> {
        let same = equal_to(value);
        for &at in self.0.get(&contents(value)?).into_iter().flatten() {
            if same(held(at))? {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

pub(crate) fn lookup(mapping: &Value, key: &Value) -> Result<Option<Value>, Fault> {
    if let Value::Table(stamp, table) = mapping {
        return table.lookup(*stamp, key);
    }
    Ok(listed(mapping, key)?.cloned())
}

fn listed<'a>(mapping: &'a Value, key: &Value) -> Result<Option<&'a Value>, Fault> {
    if !mapping.is_list() {
        return Err(Fault::NotKeyed(culprit(mapping)));
    }
    let (same, paired) = (equal_to(key), paired(mapping));
    let (mut rest, mut countdown) = (mapping, Countdown::new());
    loop {
        let Value::Cons(cell) = rest else { break Ok(None) };
        let (held, value, after) = if paired {
            let Some((held, value)) = halves(&cell.first) else {
                break Err(Fault::NotAPair(culprit(&cell.first)));
            };
            (held, value, &cell.rest)
        } else if cell.first.is_key() {
            let Value::Cons(next) = &cell.rest else { break Err(Fault::NoKeyValue(culprit(&cell.first))) };
            (&cell.first, &next.first, &next.rest)
        } else {
            break Err(Fault::NotAKey(culprit(&cell.first)));
        };
        match same(held) {
            Ok(true) => break Ok(Some(value)),
            Ok(false) => {}
            Err(stopped) => break Err(stopped.into()),
        }
        countdown.turn()?;
        rest = after;
    }
}

pub(crate) fn get(mapping: &Value, key: &Value) -> Result<Value, Fault> {
    lookup(mapping, key)?.ok_or_else(|| Fault::NoKey(culprit(key)))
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
        Value::Table(stamp, table) => {
            stepping::entries(&table.at(*stamp)).map(|entry| entry.map(part)).collect::<Result<_, _>>()?
        }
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

pub(crate) fn is_alist(value: &Value) -> Result<bool, Fault> {
    if !(paired(value) || matches!(value, Value::Empty)) {
        return Ok(false);
    }
    well_formed(value, true)
}

pub(crate) fn is_plist(value: &Value) -> Result<bool, Fault> {
    if !value.is_list() || paired(value) {
        return Ok(false);
    }
    well_formed(value, false)
}

fn well_formed(value: &Value, paired: bool) -> Result<bool, Fault> {
    for held in associations(value, paired) {
        match held {
            Ok(_) => {}
            Err(Fault::Stopped) => return Err(Fault::Stopped),
            Err(_) => return Ok(false),
        }
    }
    Ok(true)
}

fn read(list: &Value) -> Result<impl Iterator<Item = Result<Association<'_>, Fault>>, Fault> {
    if list.is_list() { Ok(associations(list, paired(list))) } else { Err(Fault::NotAMapping(culprit(list))) }
}

fn paired(list: &Value) -> bool {
    matches!(list, Value::Cons(cell) if matches!(cell.first, Value::Cons(_)))
}

fn associations(list: &Value, paired: bool) -> impl Iterator<Item = Result<Association<'_>, Fault>> {
    let mut parts = stepping::items(list);
    iter::from_fn(move || {
        let held = match parts.next()? {
            Ok(held) => held,
            Err(stopped) => return Some(Err(stopped.into())),
        };
        Some(if paired {
            pair(held)
        } else if held.is_key() {
            match parts.next() {
                Some(value) => value.map(|value| (held, value)).map_err(Fault::from),
                None => Err(Fault::NoKeyValue(culprit(held))),
            }
        } else {
            Err(Fault::NotAKey(culprit(held)))
        })
    })
}

fn pair(list: &Value) -> Result<Association<'_>, Fault> {
    halves(list).ok_or_else(|| Fault::NotAPair(culprit(list)))
}

fn halves(list: &Value) -> Option<Association<'_>> {
    let Value::Cons(key) = list else { return None };
    let Value::Cons(value) = &key.rest else { return None };
    (!matches!(value.rest, Value::Cons(_))).then_some((&key.first, &value.first))
}

pub(crate) fn table(parts: &[Value]) -> Result<Value, Fault> {
    let (pairs, rest) = parts.as_chunks();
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

pub(crate) fn put_key(
    stamp: &mut u32,
    table: &mut Counted<Stamped<Table>>,
    key: &Value,
    value: &Value,
) -> Result<(), Fault> {
    Stamped::<Table>::put(stamp, table, (key, value), Made::Table)
}

pub(crate) fn take_all(stamp: &mut u32, table: &mut Counted<Stamped<Table>>, others: &[Value]) -> Result<(), Fault> {
    let others: Vec<View<Table>> = others.iter().map(of).collect::<Result<_, _>>()?;
    let taken = others.iter().map(|other| other.length()).sum();
    let mut table = changed(stamp, table, taken, Made::Table);
    for other in others {
        table.take(&other);
    }
    Ok(())
}

pub(crate) fn changed<'a>(
    stamp: &mut u32,
    table: &'a mut Counted<Stamped<Table>>,
    room: usize,
    kind: Made,
) -> RefMut<'a, Table> {
    let mut table = Stamped::changed_by(stamp, table, |table| table.copied(room), kind);
    table.position = Maybe::Nothing;
    table.prepare(room);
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
            match index.add(key, merged.len(), |at| merged[at].0)? {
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
    if let Value::Set(..) = mapping {
        return sets::changing(sets::drop_members, mapping, keys);
    }
    let Some(table) = mapping.as_table() else { return split(mapping, keys, false) };
    let mut table = Table::clone(&table);
    table.prepare(keys.len());
    keys.iter().try_for_each(|key| table.remove(key))?;
    Ok(made(table))
}

pub(crate) fn only(mapping: &Value, keys: &[Value]) -> Result<Value, Fault> {
    if let Value::Set(..) = mapping {
        return sets::changing(sets::keep_members, mapping, keys);
    }
    let Some(table) = mapping.as_table() else { return split(mapping, keys, true) };
    table.only(keys).map(made)
}

fn split(mapping: &Value, keys: &[Value], keeps: bool) -> Result<Value, Fault> {
    let mut named = Index::default();
    for (at, key) in keys.iter().enumerate() {
        named.add(key, at, |at| &keys[at])?;
    }
    let mut kept = Vec::new();
    for association in read(mapping)? {
        let (key, value) = association?;
        if named.holds(key, |at| &keys[at])? == keeps {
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
    Ok(match given {
        Value::Table(..) => {
            let mut table = Table::sized(series.len());
            for item in series {
                let (key, value) = pair(item)?;
                table.insert(key.clone(), value.clone())?;
            }
            made(table)
        }
        Value::Set(..) => sets::set_of(series)?,
        Value::String(..) | Value::Short(_) => {
            let mut text = String::new();
            for item in series {
                write_text(&mut text, item)?;
            }
            Value::string(text)
        }
        Value::Vector(stamp, vector) => Value::vector(Vector::of(vector.at(*stamp).item(), series)?),
        _ => Value::list(series),
    })
}

fn made(mut table: Table) -> Value {
    table.position = Maybe::Nothing;
    Value::table(table)
}

fn contents(value: &Value) -> Result<u64, Fault> {
    let (mut hashed, mut pending, mut countdown) = (0, vec![value], Countdown::new());
    while let Some(value) = pending.pop() {
        countdown.turn()?;
        let part = match value {
            Value::Cons(cell) => {
                pending.extend([&cell.rest, &cell.first]);
                6
            }
            Value::Comma(cell) | Value::CommaAt(cell) => {
                pending.push(&cell.first);
                7
            }
            Value::Table(stamp, table) => {
                let mut part: u64 = 8;
                for entry in stepping::entries(&table.at(*stamp)) {
                    let (key, value) = entry?;
                    part = part.wrapping_add(mix(key_hash(key), key_hash(value)));
                }
                part
            }
            Value::Set(stamp, set) => {
                let mut part: u64 = 11;
                for member in stepping::keys(&set.at(*stamp)) {
                    part = part.wrapping_add(key_hash(member?));
                }
                part
            }
            Value::Vector(stamp, vector) => {
                let mut part = 9;
                stepping::each(&vector.at(*stamp), |value| {
                    part = mix(part, key_hash(value));
                    Ok::<_, Stopped>(false)
                })?;
                part
            }
            Value::Record(record) => {
                pending.extend(record.values());
                let named = mix(10, record.made_as.name.address());
                record.packed().iter().fold(named, |hashed, byte| mix(hashed, u64::from(*byte)))
            }
            Value::Function(function) => Counted::as_ptr(function).addr() as u64,
            atom => key_hash(atom),
        };
        hashed = mix(hashed, part);
    }
    Ok(hashed)
}

pub(crate) fn of(value: &Value) -> Result<View<'_, Table>, Fault> {
    value.as_table().ok_or_else(|| Fault::NotATable(culprit(value)))
}
