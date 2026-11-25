use std::mem;

use crate::builtins::{Builtin, compute};
use crate::error::ErrorKind;
use crate::mappings::{put_key, take_all};
use crate::printer::culprit;
use crate::value::{Symbol, Symbols, Value};
use crate::vector::{append_all, put_element};

impl Builtin {
    pub(crate) fn changes(self) -> bool {
        matches!(self, Self::Put | Self::With | Self::Append)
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
        None => compute(builtin, name, arguments, symbols),
    }
}

fn change(builtin: Builtin, arguments: &mut [Value]) -> Option<Result<(), ErrorKind>> {
    Some(match (builtin, arguments) {
        (Builtin::Put, [Value::Table(table), key, value]) => put_key(table, key, value),
        (Builtin::Put, [Value::Vector(vector), index, value]) => put_element(vector, index, value),
        (Builtin::Put, [other, _, _]) => Err(ErrorKind::NotATableOrVector(culprit(other))),
        (Builtin::With, [Value::Table(table), others @ ..]) => take_all(table, others),
        (Builtin::Append, [Value::Vector(vector), others @ ..]) => append_all(vector, others),
        _ => return None,
    })
}
