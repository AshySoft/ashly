use std::rc::Rc;

use crate::builtins::equal_atoms;
use crate::error::Fault;
use crate::mappings::changed;
use crate::printer::culprit;
use crate::table::Table;
use crate::value::Value;

pub(crate) fn of(value: &Value) -> Result<&Rc<Table>, Fault> {
    match value {
        Value::Set(set) => Ok(set),
        _ => Err(Fault::NotASet(culprit(value))),
    }
}

pub(crate) fn made(mut set: Table) -> Value {
    set.position = None;
    Value::Set(Rc::new(set))
}

pub(crate) fn set_of<'a>(members: impl IntoIterator<Item = &'a Value>) -> Result<Value, Fault> {
    let mut set = Table::default();
    for member in members {
        set.add(member.clone())?;
    }
    Ok(made(set))
}

pub(crate) fn filled(parts: Vec<Value>) -> Result<Value, Fault> {
    let mut set = Table::default();
    for part in parts {
        match part {
            Value::Comma(_) | Value::CommaAt(_) => set.admit(part),
            member => set.add(member)?,
        }
    }
    Ok(made(set))
}

pub(crate) fn add_all(set: &mut Rc<Table>, members: &[Value]) -> Result<(), Fault> {
    check(members)?;
    let set = changed(set, members.len());
    members.iter().try_for_each(|member| set.add(member.clone()))
}

pub(crate) fn unite(set: &mut Rc<Table>, others: &[Value]) -> Result<(), Fault> {
    let others = all(others)?;
    let set = changed(set, others.iter().map(|other| other.length()).sum());
    for other in others {
        for member in other.keys() {
            set.add(member.clone())?;
        }
    }
    Ok(())
}

pub(crate) fn intersect(set: &mut Rc<Table>, others: &[Value]) -> Result<(), Fault> {
    let others = all(others)?;
    if others.is_empty() {
        return Ok(());
    }
    changed(set, 0).retain(|member| others.iter().all(|other| other.holds(member).unwrap_or(false)));
    Ok(())
}

pub(crate) fn subtract(set: &mut Rc<Table>, others: &[Value]) -> Result<(), Fault> {
    let others = all(others)?;
    if others.is_empty() {
        return Ok(());
    }
    changed(set, 0).retain(|member| !others.iter().any(|other| other.holds(member).unwrap_or(false)));
    Ok(())
}

pub(crate) fn drop_members(set: &mut Rc<Table>, members: &[Value]) -> Result<(), Fault> {
    check(members)?;
    let set = changed(set, 0);
    members.iter().try_for_each(|member| set.remove(member))
}

pub(crate) fn keep_members(set: &mut Rc<Table>, members: &[Value]) -> Result<(), Fault> {
    check(members)?;
    changed(set, 0).retain(|member| members.iter().any(|kept| equal_atoms(kept, member)));
    Ok(())
}

pub(crate) fn changing(
    change: fn(&mut Rc<Table>, &[Value]) -> Result<(), Fault>,
    set: &Value,
    others: &[Value],
) -> Result<Value, Fault> {
    let mut set = Rc::clone(of(set)?);
    change(&mut set, others)?;
    Ok(Value::Set(set))
}

pub(crate) fn is_subset(set: &Value, other: &Value) -> Result<bool, Fault> {
    let (set, other) = (of(set)?, of(other)?);
    Ok(set.length() <= other.length() && set.keys().all(|member| other.holds(member).unwrap_or(false)))
}

fn all(others: &[Value]) -> Result<Vec<&Table>, Fault> {
    others.iter().map(|other| of(other).map(|set| &**set)).collect()
}

fn check(members: &[Value]) -> Result<(), Fault> {
    match members.iter().find(|member| !member.is_key()) {
        Some(odd) => Err(Fault::NotAKey(culprit(odd))),
        None => Ok(()),
    }
}
