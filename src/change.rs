use std::mem;
use std::rc::Rc;

use crate::append::append;
use crate::budget;
use crate::builtins::{Builtin, compute, put_nth};
use crate::error::Fault;
use crate::formats::{self, Binary, Format};
use crate::http;
use crate::lanes::{each, is_numbers};
use crate::mappings::take_all;
use crate::net;
use crate::outside::{Outside, Read};
use crate::path::{put, put_along};
use crate::pathnames;
use crate::readers;
use crate::record::put_fields;
use crate::sets;
use crate::url;
use crate::value::{Spot, Symbol, Symbols, Value};
use crate::vector::put_element;

impl Builtin {
    pub(crate) fn changes(self) -> bool {
        matches!(
            self,
            Self::Put
                | Self::PutNth
                | Self::With
                | Self::Without
                | Self::Only
                | Self::Union
                | Self::Intersection
                | Self::Difference
                | Self::Append
                | Self::AppendAll(_)
                | Self::Reverse
                | Self::List
                | Self::Gather
                | Self::Outside(Read::Fill)
                | Self::Format(Format::Binary(Binary::Write))
        )
    }
}

pub(crate) fn computed(
    builtin: Builtin,
    name: &Symbol,
    arguments: &mut [Value],
    symbols: &mut Symbols,
    outside: &mut Outside,
) -> Result<Value, Fault> {
    let value = computed_whole(builtin, name, arguments, symbols, outside)?;
    budget::owed()?;
    Ok(value)
}

fn computed_whole(
    builtin: Builtin,
    name: &Symbol,
    arguments: &mut [Value],
    symbols: &mut Symbols,
    outside: &mut Outside,
) -> Result<Value, Fault> {
    match builtin {
        Builtin::Outside(read) => outward(arguments, |arguments| outside.compute(read, name, arguments, symbols)),
        Builtin::Hosted(index) => outside.hosts.call(index, name, arguments),
        Builtin::Regex(scan) => outward(arguments, |arguments| outside.patterns.compute(scan, arguments, symbols)),
        Builtin::Pathname(pathname) => outward(arguments, |arguments| pathnames::compute(pathname, name, arguments)),
        Builtin::Net(net) => {
            let (stop, reach) = (&outside.stop, &outside.reach);
            outward(arguments, |arguments| net::compute(net, name, arguments, symbols, stop, reach))
        }
        Builtin::Url(url) => outward(arguments, |arguments| url::compute(url, name, arguments, symbols)),
        Builtin::Http(http) => outward(arguments, |arguments| http::compute(http, name, arguments)),
        Builtin::Reading(reading) => {
            outward(arguments, |arguments| readers::compute(reading, name, arguments, &outside.reach))
        }
        Builtin::Format(format) => outward(arguments, |arguments| formats::compute(format, arguments, symbols)),
        _ => computed_inside(builtin, name, arguments, symbols),
    }
}

#[inline(never)]
fn outward(
    arguments: &mut [Value],
    compute: impl FnOnce(&mut [Value]) -> Result<Value, Fault>,
) -> Result<Value, Fault> {
    budget::spend_sizes(arguments)?;
    let value = compute(arguments)?;
    budget::charge_size(&value);
    Ok(value)
}

fn computed_inside(
    builtin: Builtin,
    name: &Symbol,
    arguments: &mut [Value],
    symbols: &mut Symbols,
) -> Result<Value, Fault> {
    match change(builtin, arguments, symbols) {
        Some(changed) => {
            changed?;
            budget::owed()?;
            Ok(mem::replace(&mut arguments[0], Value::Empty))
        }
        None if arguments.iter().any(is_vector) => match builtin.lanes() {
            Some(lanes) if arguments.iter().any(is_numbers) => each(builtin, lanes, name, arguments, symbols),
            _ => compute(builtin, name, arguments, symbols),
        },
        None => compute(builtin, name, arguments, symbols),
    }
}

fn is_vector(value: &Value) -> bool {
    matches!(value, Value::Vector(..))
}

fn change(builtin: Builtin, arguments: &mut [Value], symbols: &mut Symbols) -> Option<Result<(), Fault>> {
    Some(match (builtin, arguments) {
        (Builtin::Put, [holder, key, value]) => put(holder, key, value, symbols),
        (Builtin::Put, [holder, keys @ .., value]) if keys.len() > 1 => put_along(holder, keys, value, symbols),
        (Builtin::PutNth, [Value::Vector(stamp, vector), index, value]) => put_element(stamp, vector, index, value),
        (Builtin::PutNth, [list, index, value]) => put_nth(list, index, value),
        (Builtin::With, [Value::Table(stamp, table), others @ ..]) => take_all(stamp, table, others),
        (Builtin::With, [Value::Record(record), tables @ ..]) => put_fields(record, tables, symbols),
        (Builtin::Without, [Value::Set(stamp, set), members @ ..]) => sets::drop_members(stamp, set, members),
        (Builtin::Only, [Value::Set(stamp, set), members @ ..]) => sets::keep_members(stamp, set, members),
        (Builtin::Union, [Value::Set(stamp, set), others @ ..]) => sets::unite(stamp, set, others),
        (Builtin::Intersection, [Value::Set(stamp, set), others @ ..]) => sets::intersect(stamp, set, others),
        (Builtin::Difference, [Value::Set(stamp, set), others @ ..]) => sets::subtract(stamp, set, others),
        (Builtin::Append, [collection, values @ ..]) => append(collection, values, 0),
        (Builtin::AppendAll(spread), [collection, values @ ..]) => append(collection, values, spread),
        (Builtin::List, elements @ [_, ..]) => {
            elements[0] = Value::listed(elements.iter_mut().map(|element| mem::replace(element, Value::Empty)));
            Ok(())
        }
        (Builtin::Reverse, [list @ (Value::Cons(_) | Value::Empty)]) => {
            budget::spend_count(cells(list)).map(|()| reverse_cells(list))
        }
        (Builtin::Gather, [given, backwards]) if given.is_list() && backwards.is_list() => {
            reverse_cells(backwards);
            mem::swap(given, backwards);
            Ok(())
        }
        _ => return None,
    })
}

fn cells(list: &Value) -> usize {
    let (mut count, mut rest) = (0, list);
    while let Value::Cons(cell) = rest {
        (count, rest) = (count + 1, &cell.rest);
    }
    count
}

fn reverse_cells(list: &mut Value) {
    let (mut done, mut rest) = (Value::Empty, mem::replace(list, Value::Empty));
    while let Value::Cons(mut cell) = rest {
        let Some(owned) = Rc::get_mut(&mut cell) else {
            let mut shared = Value::Cons(cell);
            while let Value::Cons(cell) = shared {
                done = Value::cons(cell.first.clone(), done, None);
                shared = cell.rest.clone();
            }
            break;
        };
        owned.spot = Spot::Nowhere;
        rest = mem::replace(&mut owned.rest, done);
        done = Value::Cons(cell);
    }
    *list = done;
}
