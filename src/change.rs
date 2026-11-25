use std::mem;

use crate::append::append;
use crate::builtins::{Builtin, compute, put_nth};
use crate::error::ErrorKind;
use crate::lanes::each;
use crate::mappings::{put_entry, put_key, take_all};
use crate::printer::culprit;
use crate::record::{put_field, put_fields};
use crate::value::{Symbol, Symbols, Value};
use crate::vector::put_element;

impl Builtin {
    pub(crate) fn changes(self) -> bool {
        matches!(self, Self::Put | Self::PutNth | Self::With | Self::Append | Self::AppendAll(_))
    }
}

pub(crate) fn computed(
    builtin: Builtin,
    name: &Symbol,
    arguments: &mut [Value],
    symbols: &mut Symbols,
) -> Result<Value, ErrorKind> {
    match change(builtin, arguments) {
        Some(changed) => changed.map(|()| mem::replace(&mut arguments[0], Value::Empty)),
        None => compute(builtin, name, arguments, symbols).or_else(|kind| match builtin.lanes() {
            Some(lanes) if arguments.iter().any(|argument| matches!(argument, Value::Vector(_))) => {
                each(builtin, lanes, name, arguments, symbols)
            }
            _ => Err(kind),
        }),
    }
}

fn change(builtin: Builtin, arguments: &mut [Value]) -> Option<Result<(), ErrorKind>> {
    Some(match (builtin, arguments) {
        (Builtin::Put, [Value::Table(table), key, value]) => put_key(table, key, value),
        (Builtin::Put | Builtin::PutNth, [Value::Vector(vector), index, value]) => put_element(vector, index, value),
        (Builtin::PutNth, [list, index, value]) => put_nth(list, index, value),
        (Builtin::Put, [list @ (Value::Cons(_) | Value::Empty), key, value]) => put_entry(list, key, value),
        (Builtin::Put, [Value::Record(record), field, value]) => put_field(record, field, value),
        (Builtin::Put, [other, _, _]) => Err(ErrorKind::NotKeyed(culprit(other))),
        (Builtin::With, [Value::Table(table), others @ ..]) => take_all(table, others),
        (Builtin::With, [Value::Record(record), tables @ ..]) => put_fields(record, tables),
        (Builtin::Append, [collection, values @ ..]) => append(collection, values, 0),
        (Builtin::AppendAll(spread), [collection, values @ ..]) => append(collection, values, spread),
        _ => return None,
    })
}
