use std::collections::VecDeque;
use std::{array, mem};

use crate::builtins::{Range, equal};
use crate::error::Fault;
use crate::layout::Counted;
use crate::made::{Made, made};
use crate::mappings::gather;
use crate::numbers::{is_integer, is_negative, minus, number, order, plus};
use crate::printer::culprit;
use crate::stamps::Stamped;
use crate::stepping::{self, Countdown, Stopped};
use crate::table::Pair;
use crate::text::Text;
use crate::value::{Function, Runs, Symbol, Value};

pub(crate) const PLACE: usize = 3;

const END: &str = "end";

pub(crate) type Place = [Value; PLACE];

thread_local! {
    static ASCII: [Counted<Stamped<Text>>; 128] = array::from_fn(|code| Stamped::new(Text::new(char::from_u32(code as u32).into_iter().collect())));
}

pub(crate) struct Walk {
    place: Place,
    countdown: Countdown,
}

impl Walk {
    pub(crate) fn of(walked: Value) -> Result<Self, Fault> {
        Ok(Self { place: start(walked)?, countdown: Countdown::new() })
    }

    pub(crate) fn counting(range: Range) -> Self {
        Self { place: count(range), countdown: Countdown::new() }
    }

    pub(crate) fn next(&mut self) -> Result<Option<Value>, Stopped> {
        self.countdown.turn()?;
        Ok(advance(&mut self.place))
    }

    pub(crate) fn rest(self) -> Result<Vec<Value>, Stopped> {
        let Self { mut place, mut countdown } = self;
        let mut items = Vec::new();
        loop {
            countdown.turn()?;
            let Some(item) = advance(&mut place) else { return Ok(items) };
            items.push(item);
        }
    }
}

pub(crate) fn start(walked: Value) -> Result<Place, Fault> {
    match walked {
        Value::Integer(end) => Ok([end.saturating_sub(1), 0, 1].map(Value::Integer)),
        Value::Big(_) => Ok([minus(&walked, &Value::Integer(1)), Value::Integer(0), Value::Integer(1)]),
        Value::Table(stamp, ref table) if table.at(stamp).flat().is_none() => {
            Ok([Value::table(table.at(stamp).shared()), Value::Integer(0), Value::Integer(0)])
        }
        Value::Set(stamp, ref set) if set.at(stamp).flat().is_none() => {
            Ok([Value::set(set.at(stamp).shared()), Value::Integer(0), Value::Integer(0)])
        }
        Value::Cons(_) | Value::Empty => Ok([walked, Value::Empty, Value::Empty]),
        Value::String(..) | Value::Vector(..) | Value::Table(..) | Value::Set(..) => {
            Ok([walked, Value::Integer(0), Value::Empty])
        }
        Value::Function(ref function) if function.generator => {
            Ok([walked, Value::Symbol(Symbol::fresh(END)), Value::Empty])
        }
        _ => Err(Fault::NotWalkable(culprit(&walked))),
    }
}

pub(crate) fn beside(walked: Value) -> Result<Place, Fault> {
    match walked {
        Value::Cons(_) | Value::Empty | Value::Table(..) | Value::Set(..) | Value::Vector(..) => start(walked),
        Value::Function(ref function) if function.generator => start(walked),
        _ => Ok([walked, Value::Empty, Value::True]),
    }
}

pub(crate) fn count(range: Range) -> Place {
    [range.last, range.first, range.step]
}

pub(crate) fn generator([function, end, _]: &Place) -> Option<(&Counted<Function>, &Symbol)> {
    match (function, end) {
        (Value::Function(function), Value::Symbol(end)) => Some((function, end)),
        _ => None,
    }
}

#[inline(always)]
pub(crate) fn advance(place: &mut Place) -> Option<Value> {
    if let [Value::Integer(last), Value::Integer(at), Value::Integer(step)] = place {
        let within = if *step > 0 { *at <= *last } else { *step < 0 && *at >= *last };
        if !within {
            return None;
        }
        if let Some(after) = at.checked_add(*step) {
            return Some(Value::Integer(mem::replace(at, after)));
        }
    }
    stepped_on(place)
}

#[inline(never)]
fn stepped_on(place: &mut Place) -> Option<Value> {
    match place {
        [Value::Cons(cell), ..] => {
            let first = cell.first.clone();
            if let Value::Cons(tail) = &cell.rest {
                *cell = Counted::clone(tail);
            } else {
                let tail = cell.rest.clone();
                place[0] = tail;
            }
            Some(first)
        }
        _ => advanced(place),
    }
}

#[inline(never)]
fn advanced(place: &mut Place) -> Option<Value> {
    let [rest, next, step] = place;
    if let (Value::Vector(stamp, vector), Value::Integer(at), Value::Empty) = (&*rest, &mut *next, &*step) {
        let value = vector.element(*stamp, usize::try_from(*at).expect("a vector is gone over from its start"))?;
        *at += 1;
        return Some(value);
    }
    if let (Value::String(stamp, text), Value::Integer(at), Value::Empty) = (&*rest, &mut *next, &*step) {
        let text = text.text(*stamp);
        let rest = &text[usize::try_from(*at).expect("a string is gone over from its start")..];
        let character = rest.chars().next()?;
        *at += i64::try_from(character.len_utf8()).expect("a character is a few bytes");
        return Some(lone(character));
    }
    match (&*rest, &*next, &*step) {
        (Value::Table(..), ..) => pair(place).map(|(key, value)| Value::listed([key, value])),
        (Value::Set(..), Value::Integer(_), _) => member(place),
        (last, at, by) if [last, at, by].into_iter().all(is_integer) => {
            let (at, after) = counted(last, at, by)?;
            *next = after;
            Some(at)
        }
        (repeated, Value::Empty, Value::True) => Some(repeated.clone()),
        (Value::Function(function), Value::Symbol(_), Value::Empty) => {
            let Runs::Walk(walk) = &function.runs else { return None };
            advance(&mut walk.borrow_mut())
        }
        _ => None,
    }
}

pub(crate) fn pair(place: &mut Place) -> Option<(Value, Value)> {
    if let [Value::Table(stamp, table), Value::Integer(at), _] = place
        && table.is_current(*stamp)
        && let Some(pairs) = table.newest().flat()
    {
        let Pair { key, value } = pairs.get(usize::try_from(*at).expect("a table is gone over from its start"))?;
        let pair = (key.clone(), value.clone());
        *at += 1;
        return Some(pair);
    }
    match place {
        [Value::Table(..), ..] => stepped(place),
        _ => None,
    }
}

fn member(place: &mut Place) -> Option<Value> {
    if let [Value::Set(stamp, set), Value::Integer(at), _] = place
        && set.is_current(*stamp)
        && let Some(members) = set.newest().flat()
    {
        let member = members.get(usize::try_from(*at).expect("a set is gone over from its start"))?.key.clone();
        *at += 1;
        return Some(member);
    }
    stepped(place).map(|(member, _)| member)
}

#[inline(never)]
fn stepped(place: &mut Place) -> Option<(Value, Value)> {
    if let [Value::Table(stamp, table) | Value::Set(stamp, table), Value::Integer(at), Value::Empty] = place {
        let held = table.at(*stamp);
        if let Some(pairs) = held.flat() {
            let Pair { key, value } = pairs.get(usize::try_from(*at).expect("a table is gone over from its start"))?;
            let pair = (key.clone(), value.clone());
            *at += 1;
            return Some(pair);
        }
        mem::drop(held);
        regathered(place);
    }
    let [Value::Table(stamp, table) | Value::Set(stamp, table), Value::Integer(at), Value::Integer(added)] = place
    else {
        return None;
    };
    let cursor = |at: &i64| usize::try_from(*at).expect("a table is gone over from its start");
    let table = table.at(*stamp);
    let (after, later, key, value) = table.stepped(cursor(at), cursor(added))?;
    let place = |at: usize| i64::try_from(at).expect("a place fits");
    (*at, *added) = (place(after), place(later));
    Some((key.clone(), value.clone()))
}

#[cold]
fn regathered([held, next, added]: &mut Place) {
    let (Value::Table(stamp, table) | Value::Set(stamp, table), Value::Integer(given)) = (&*held, &*next) else {
        return;
    };
    let copy = table.at(*stamp).shared();
    let (mut cursor, mut passed) = ((0, 0), 0);
    while passed < *given
        && let Some((at, later, ..)) = copy.stepped(cursor.0, cursor.1)
    {
        (cursor, passed) = ((at, later), passed + 1);
    }
    let place = |at: usize| Value::Integer(i64::try_from(at).expect("a place fits"));
    *held = if let Value::Set(..) = held { Value::set(copy) } else { Value::table(copy) };
    (*next, *added) = (place(cursor.0), place(cursor.1));
}

#[inline]
pub(crate) fn lone(character: char) -> Value {
    let known = ASCII.with(|known| known.get(character as usize).cloned());
    Value::String(
        0,
        known.unwrap_or_else(|| {
            made(Made::String);
            Stamped::new(Text::new(character.into()))
        }),
    )
}

#[cold]
fn counted(last: &Value, at: &Value, by: &Value) -> Option<(Value, Value)> {
    let order = order(number(at)?, number(last)?);
    let within = if is_negative(by) { order.is_ge() } else { order.is_le() };
    within.then(|| (at.clone(), plus(at, by)))
}

pub(crate) fn zip(walked: &[Value]) -> Result<Value, Fault> {
    let (first, others) = walked.split_first().expect("a zip has its first");
    let mut first = Walk::of(first.clone())?;
    let mut others: Vec<Place> = others.iter().cloned().map(beside).collect::<Result<_, _>>()?;
    let mut rows = Vec::new();
    loop {
        let mut row = Vec::with_capacity(others.len() + 1);
        let Some(value) = first.next()? else { return Ok(Value::listed(rows)) };
        row.push(value);
        for place in &mut others {
            let Some(value) = advance(place) else { return Ok(Value::listed(rows)) };
            row.push(value);
        }
        rows.push(Value::listed(row));
    }
}

pub(crate) fn partition(series: &Value, count: usize, even: bool) -> Result<Value, Fault> {
    let mut walk = Walk::of(series.clone())?;
    let (mut groups, mut group) = (Vec::new(), Vec::new());
    while let Some(item) = walk.next()? {
        group.push(item);
        if group.len() == count {
            groups.push(gather(series, &group)?);
            group.clear();
        }
    }
    if !even && !group.is_empty() {
        groups.push(gather(series, &group)?);
    }
    Ok(Value::listed(groups))
}

pub(crate) fn opened(item: &Value) -> Result<Value, Fault> {
    match item {
        Value::Cons(_) | Value::Empty | Value::Vector(..) | Value::Table(..) | Value::Set(..) | Value::String(..) => {
            Ok(item.clone())
        }
        Value::Function(function) if function.generator => Ok(item.clone()),
        _ => Err(Fault::NotOpened(culprit(item))),
    }
}

pub(crate) fn chain(series: &Value) -> Result<Value, Fault> {
    let mut walk = Walk::of(series.clone())?;
    let mut chained = Vec::new();
    while let Some(item) = walk.next()? {
        let mut inside = Walk::of(opened(&item)?)?;
        while let Some(item) = inside.next()? {
            chained.push(item);
        }
    }
    Ok(Value::listed(chained))
}

pub(crate) fn flatten(series: &Value) -> Result<Value, Fault> {
    let mut walk = Walk::of(series.clone())?;
    let mut flat = Vec::new();
    let (mut pending, mut countdown) = (Vec::new(), Countdown::new());
    while let Some(item) = walk.next()? {
        pending.push(item);
        while let Some(value) = pending.pop() {
            countdown.turn()?;
            match value {
                Value::Cons(cell) => pending.extend([cell.rest.clone(), cell.first.clone()]),
                Value::Empty => {}
                value => flat.push(value),
            }
        }
    }
    Ok(Value::listed(flat))
}

pub(crate) fn slice(series: &Value, from: usize, to: usize) -> Result<Value, Fault> {
    let length = to.saturating_sub(from);
    match series {
        Value::Cons(_) | Value::Empty => {
            let (mut rest, mut countdown) = (series, Countdown::new());
            for _ in 0..from {
                let Value::Cons(cell) = rest else { break };
                countdown.turn()?;
                rest = &cell.rest;
            }
            if to == usize::MAX {
                return Ok(rest.clone());
            }
            let taken = stepping::items(rest).take(length).map(Result::<&Value, Stopped>::cloned);
            Ok(Value::listed(taken.collect::<Result<Vec<_>, _>>()?))
        }
        Value::String(stamp, text) => {
            let places = text.places(*stamp);
            let Some(start) = places.start(from) else { return Ok(Value::string("")) };
            let end = places.start(from.saturating_add(length)).unwrap_or(places.text().len());
            Ok(Value::string(&places.text()[start..end]))
        }
        Value::Vector(stamp, vector) if from == 0 && to >= vector.at(*stamp).length() => Ok(series.clone()),
        Value::Vector(stamp, vector) => {
            let vector = vector.at(*stamp);
            let to = to.min(vector.length());
            let from = from.min(to);
            Ok(Value::vector(vector.sliced(from, to)))
        }
        _ => {
            let mut walk = Walk::of(series.clone())?;
            let mut kept = Vec::new();
            let mut at = 0;
            while at < from.saturating_add(length)
                && let Some(item) = walk.next()?
            {
                if at >= from {
                    kept.push(item);
                }
                at += 1;
            }
            gather(series, &kept)
        }
    }
}

pub(crate) fn take(series: &Value, count: i64) -> Result<Value, Fault> {
    match size(count) {
        taken if count >= 0 => slice(series, 0, taken),
        taken => slice(series, length(series)?.saturating_sub(taken), usize::MAX),
    }
}

pub(crate) fn drop(series: &Value, count: i64) -> Result<Value, Fault> {
    match size(count) {
        dropped if count >= 0 => slice(series, dropped, usize::MAX),
        dropped => slice(series, 0, length(series)?.saturating_sub(dropped)),
    }
}

pub(crate) fn sequence(series: &Value) -> Result<Value, Fault> {
    match series {
        Value::Cons(_) | Value::Empty | Value::String(..) | Value::Vector(..) | Value::Integer(_) | Value::Big(_) => {
            Ok(series.clone())
        }
        Value::Function(function) if function.generator => Ok(series.clone()),
        _ => Err(Fault::NotASequence(culprit(series))),
    }
}

fn alike<'a>(items: impl Iterator<Item = &'a Value>, part: &[Value]) -> Result<bool, Fault> {
    for (item, other) in items.zip(part) {
        if !equal(item, other)? {
            return Ok(false);
        }
    }
    Ok(true)
}

pub(crate) fn mismatch(left: &Value, right: &Value) -> Result<Value, Fault> {
    let (mut left, mut right) = (Walk::of(sequence(left)?)?, Walk::of(sequence(right)?)?);
    let mut at = 0;
    loop {
        match (left.next()?, right.next()?) {
            (None, None) => return Ok(Value::False),
            (Some(left), Some(right)) if equal(&left, &right)? => at += 1,
            _ => return Ok(Value::Integer(at)),
        }
    }
}

pub(crate) fn search(series: &Value, part: &Value) -> Result<Value, Fault> {
    if let (Value::String(text_stamp, text), Value::String(part_stamp, part)) = (series, part) {
        let (text, part) = (text.text(*text_stamp), part.text(*part_stamp));
        let before = text.find(&*part).map(|end| text[..end].chars().count());
        return Ok(before.map_or(Value::False, position));
    }
    let mut walk = Walk::of(sequence(series)?)?;
    let part = all(part)?;
    let mut found = VecDeque::with_capacity(part.len());
    let mut at = 0;
    while found.len() < part.len() || !alike(found.iter(), &part)? {
        if found.len() == part.len() {
            found.pop_front();
            at += 1;
        }
        let Some(item) = walk.next()? else { return Ok(Value::False) };
        found.push_back(item);
    }
    Ok(Value::Integer(at))
}

pub(crate) fn replace(series: &Value, part: &Value, new: &Value) -> Result<Value, Fault> {
    let nothing = || Fault::NothingToReplace(culprit(part));
    if let (Value::String(text_stamp, text), Value::String(part_stamp, part), Value::String(new_stamp, new)) =
        (series, part, new)
    {
        let (text, part, new) = (text.text(*text_stamp), part.text(*part_stamp), new.text(*new_stamp));
        let part = Some(&*part).filter(|part| !part.is_empty()).ok_or_else(nothing)?;
        let replaced = text.replace(part, &new);
        return Ok(Value::string(replaced));
    }
    let (walked, sought, put) = (all(series)?, all(part)?, all(new)?);
    if sought.is_empty() {
        return Err(nothing());
    }
    let mut replaced = Vec::with_capacity(walked.len());
    let mut left = walked.as_slice();
    while let [first, rest @ ..] = left {
        if left.len() >= sought.len() && alike(left.iter(), &sought)? {
            replaced.extend_from_slice(&put);
            left = &left[sought.len()..];
        } else {
            replaced.push(first.clone());
            left = rest;
        }
    }
    gather(series, &replaced)
}

fn all(series: &Value) -> Result<Vec<Value>, Fault> {
    Ok(Walk::of(sequence(series)?)?.rest()?)
}

fn position(at: usize) -> Value {
    Value::Integer(i64::try_from(at).expect("a collection fits in memory"))
}

pub(crate) fn half(series: &Value) -> Result<Value, Fault> {
    length(series).map(|length| position(length.div_ceil(2)))
}

fn size(count: i64) -> usize {
    usize::try_from(count.unsigned_abs()).unwrap_or(usize::MAX)
}

fn length(series: &Value) -> Result<usize, Fault> {
    Ok(match series {
        Value::String(stamp, text) => text.places(*stamp).count(),
        Value::Table(stamp, table) | Value::Set(stamp, table) => table.at(*stamp).length(),
        Value::Vector(stamp, vector) => vector.at(*stamp).length(),
        Value::Cons(_) | Value::Empty => stepping::items(series).counted()?,
        _ => {
            let mut walk = Walk::of(series.clone())?;
            let mut counted = 0;
            while walk.next()?.is_some() {
                counted += 1;
            }
            counted
        }
    })
}
