use std::mem;

use crate::append::append;
use crate::builtins::{Builtin, compute, put_nth, reversed};
use crate::error::Fault;
use crate::formats::{self, Binary, Format};
use crate::http;
use crate::lanes::{each, is_numbers};
use crate::layout::Counted;
use crate::mappings::take_all;
use crate::net;
use crate::outside::{Outside, Read};
use crate::path::{put, put_along};
use crate::pathnames;
use crate::readers;
use crate::record::put_fields;
use crate::sets;
use crate::stepping;
use crate::tls;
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
    match builtin {
        Builtin::Outside(read) => outside.compute(read, name, arguments, symbols),
        Builtin::Hosted(index) => outside.hosts.call(index, name, arguments),
        Builtin::Regex(scan) => outside.patterns.compute(scan, arguments, symbols),
        Builtin::Pathname(pathname) => pathnames::compute(pathname, name, arguments),
        Builtin::Net(net) => net::compute(net, name, arguments, symbols, &outside.stop, &outside.reach),
        Builtin::Url(url) => url::compute(url, name, arguments, symbols),
        Builtin::Http(http) => http::compute(http, name, arguments),
        Builtin::Tls(tls) => tls::compute(tls, name, arguments),
        Builtin::Reading(reading) => readers::compute(reading, name, arguments, &outside.reach),
        Builtin::Format(format) => formats::compute(format, arguments, symbols),
        _ => computed_inside(builtin, name, arguments, symbols),
    }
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
        (Builtin::Reverse, [list @ (Value::Cons(_) | Value::Empty)]) => reverse_cells(list),
        (Builtin::Gather, [given, backwards]) if given.is_list() && backwards.is_list() => {
            reverse_cells(backwards).map(|()| mem::swap(given, backwards))
        }
        _ => return None,
    })
}

#[expect(clippy::disallowed_methods, reason = "the list was gone over first, so a stop leaves it as it was")]
fn reverse_cells(list: &mut Value) -> Result<(), Fault> {
    let alone = match list {
        Value::Cons(cell) => Counted::get_mut(cell).is_some(),
        _ => false,
    };
    if !alone {
        *list = reversed(list)?;
        return Ok(());
    }
    for item in stepping::items(list) {
        item?;
    }
    let (mut done, mut rest) = (Value::Empty, mem::replace(list, Value::Empty));
    while let Value::Cons(mut cell) = rest {
        let Some(owned) = Counted::get_mut(&mut cell) else {
            let shared = Value::Cons(cell);
            done = crate::analyzer::items(&shared).fold(done, |rest, element| Value::cons(element.clone(), rest, None));
            break;
        };
        owned.spot = Spot::Nowhere;
        rest = mem::replace(&mut owned.rest, done);
        done = Value::Cons(cell);
    }
    *list = done;
    Ok(())
}
