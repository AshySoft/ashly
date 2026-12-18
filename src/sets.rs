use crate::builtins::holds_all;
use crate::error::Fault;
use crate::layout::{Counted, Maybe};
use crate::made::Made;
use crate::mappings::changed;
use crate::printer::culprit;
use crate::stamps::{Stamped, View};
use crate::stepping;
use crate::table::Table;
use crate::value::Value;

pub(crate) fn of(value: &Value) -> Result<View<'_, Table>, Fault> {
    value.as_set().ok_or_else(|| Fault::NotASet(culprit(value)))
}

pub(crate) fn made(mut set: Table) -> Value {
    set.position = Maybe::Nothing;
    Value::set(set)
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

type Set = Counted<Stamped<Table>>;

pub(crate) fn add_all(stamp: &mut u32, set: &mut Set, members: &[Value]) -> Result<(), Fault> {
    check(members)?;
    let mut set = changed(stamp, set, members.len(), Made::Set);
    members.iter().try_for_each(|member| set.add(member.clone()))
}

#[expect(
    clippy::disallowed_methods,
    reason = "a change in place runs to its end, so a stop never leaves a set half changed"
)]
pub(crate) fn unite(stamp: &mut u32, set: &mut Set, others: &[Value]) -> Result<(), Fault> {
    let others = all(others)?;
    let added = others.iter().map(|other| other.length()).sum();
    let mut set = changed(stamp, set, added, Made::Set);
    for other in others {
        for member in other.keys() {
            set.add(member.clone())?;
        }
    }
    Ok(())
}

pub(crate) fn intersect(stamp: &mut u32, set: &mut Set, others: &[Value]) -> Result<(), Fault> {
    let others = all(others)?;
    let Some(fewest) = others.iter().min_by_key(|other| other.length()) else { return Ok(()) };
    let held = |member: &Value| others.iter().all(|other| other.holds(member).unwrap_or(false));
    if fewest.length() < set.at(*stamp).length() {
        let mut found = Vec::new();
        for member in stepping::keys(fewest) {
            let member = member?;
            if held(member) {
                found.push(member.clone());
            }
        }
        let kept = set.at(*stamp).only(&found)?;
        *Stamped::changed_by(stamp, set, |_| Table::default(), Made::Set) = kept;
        return Ok(());
    }
    changed(stamp, set, 0, Made::Set).retain(held);
    Ok(())
}

#[expect(
    clippy::disallowed_methods,
    reason = "a change in place runs to its end, so a stop never leaves a set half changed"
)]
pub(crate) fn subtract(stamp: &mut u32, set: &mut Set, others: &[Value]) -> Result<(), Fault> {
    let others = all(others)?;
    if others.is_empty() {
        return Ok(());
    }
    let dropped: usize = others.iter().map(|other| other.length()).sum();
    let length = set.at(*stamp).length();
    if dropped < length {
        let mut set = changed(stamp, set, dropped, Made::Set);
        return others.iter().flat_map(|other| other.keys()).try_for_each(|member| set.remove(member));
    }
    changed(stamp, set, 0, Made::Set).retain(|member| !others.iter().any(|other| other.holds(member).unwrap_or(false)));
    Ok(())
}

pub(crate) fn drop_members(stamp: &mut u32, set: &mut Set, members: &[Value]) -> Result<(), Fault> {
    check(members)?;
    if let [member] = members {
        return Stamped::<Table>::remove(stamp, set, member, Made::Set);
    }
    let mut set = changed(stamp, set, members.len(), Made::Set);
    members.iter().try_for_each(|member| set.remove(member))
}

pub(crate) fn keep_members(stamp: &mut u32, set: &mut Set, members: &[Value]) -> Result<(), Fault> {
    check(members)?;
    let kept = set.at(*stamp).only(members)?;
    *Stamped::changed_by(stamp, set, |_| Table::default(), Made::Set) = kept;
    Ok(())
}

pub(crate) fn changing(
    change: fn(&mut u32, &mut Set, &[Value]) -> Result<(), Fault>,
    set: &Value,
    others: &[Value],
) -> Result<Value, Fault> {
    let Value::Set(stamp, set) = set else { return Err(Fault::NotASet(culprit(set))) };
    let (mut stamp, mut set) = (*stamp, Counted::clone(set));
    change(&mut stamp, &mut set, others)?;
    Ok(Value::Set(stamp, set))
}

pub(crate) fn is_subset(set: &Value, other: &Value) -> Result<bool, Fault> {
    if let (Value::Set(stamp, held), Value::Set(other_stamp, other_held)) = (set, other)
        && Stamped::same(*stamp, held, *other_stamp, other_held)
    {
        return Ok(true);
    }
    let (set, other) = (of(set)?, of(other)?);
    if set.length() > other.length() {
        return Ok(false);
    }
    Ok(holds_all(&set, &other)?)
}

fn all(others: &[Value]) -> Result<Vec<View<'_, Table>>, Fault> {
    others.iter().map(of).collect()
}

fn check(members: &[Value]) -> Result<(), Fault> {
    match members.iter().find(|member| !member.is_key()) {
        Some(odd) => Err(Fault::NotAKey(culprit(odd))),
        None => Ok(()),
    }
}
