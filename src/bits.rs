use std::iter;
use std::rc::Rc;

use crate::builtins::{natural, options, whole};
use crate::error::ErrorKind;
use crate::printer::culprit;
use crate::value::Value;

pub(crate) fn complement(value: &Value) -> Result<Value, ErrorKind> {
    Ok(Value::Integer(!whole(value)?))
}

pub(crate) fn combine(values: &[Value], first: i64, combined: fn(i64, i64) -> i64) -> Result<Value, ErrorKind> {
    values.iter().try_fold(first, |bits, value| Ok(combined(bits, whole(value)?))).map(Value::Integer)
}

pub(crate) fn shift(value: &Value, count: &Value) -> Result<Value, ErrorKind> {
    let (bits, count) = (whole(value)?, whole(count)?);
    let by = u32::try_from(count.unsigned_abs()).unwrap_or(u32::MAX);
    Ok(Value::Integer(if count < 0 { bits.unbounded_shr(by) } else { bits.unbounded_shl(by) }))
}

pub(crate) fn count(value: &Value) -> Result<Value, ErrorKind> {
    Ok(Value::Integer(whole(value)?.count_ones().into()))
}

pub(crate) fn length(value: &Value) -> Result<Value, ErrorKind> {
    Ok(Value::Integer((i64::BITS - whole(value)?.leading_zeros()).into()))
}

pub(crate) fn is_set(value: &Value, index: &Value) -> Result<bool, ErrorKind> {
    let bits = whole(value)?.cast_unsigned();
    Ok(bits.unbounded_shr(position(index)?) & 1 == 1)
}

pub(crate) fn field(value: &Value, given: &[Value]) -> Result<Value, ErrorKind> {
    let bits = whole(value)?.cast_unsigned();
    let [from, to] = options(given, ["from", "to"])?;
    let from = from.map_or(Ok(0), position)?;
    let to = to.map_or(Ok(i64::BITS), position)?;
    let above = u64::MAX.unbounded_shl(to.saturating_sub(from));
    Ok(Value::Integer((bits.unbounded_shr(from) & !above).cast_signed()))
}

pub(crate) fn string(value: &Value, given: &[Value]) -> Result<Value, ErrorKind> {
    let digits = format!("{:b}", whole(value)?);
    let [length] = options(given, ["length"])?;
    let zeros = length.map_or(Ok(0), natural)?.saturating_sub(digits.len());
    Ok(Value::String(Rc::new(iter::repeat_n('0', zeros).chain(digits.chars()).collect())))
}

fn position(value: &Value) -> Result<u32, ErrorKind> {
    match whole(value)? {
        ..0 => Err(ErrorKind::BelowZero(culprit(value))),
        position => Ok(u32::try_from(position).unwrap_or(u32::MAX)),
    }
}
