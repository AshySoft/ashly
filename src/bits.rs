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

pub(crate) fn subtract(first: &Value, others: &[Value]) -> Result<Value, ErrorKind> {
    combine(others, whole(first)?, i64::wrapping_sub)
}

pub(crate) fn shift(value: &Value, count: &Value) -> Result<Value, ErrorKind> {
    let (bits, count) = (whole(value)?, whole(count)?);
    let by = u32::try_from(count.unsigned_abs()).unwrap_or(u32::MAX);
    Ok(Value::Integer(if count < 0 { bits.unbounded_shr(by) } else { bits.unbounded_shl(by) }))
}

pub(crate) fn rotate(value: &Value, count: &Value, given: &[Value]) -> Result<Value, ErrorKind> {
    let (bits, count) = (whole(value)?.cast_unsigned(), whole(count)?);
    let [length] = options(given, ["length"])?;
    let length = length.map_or(Ok(64), width)?;
    let up = count.rem_euclid(length.into()) as u32;
    let bits = bits & lowest(length);
    let rotated = bits.unbounded_shl(up) | bits.unbounded_shr(length - up);
    Ok(Value::Integer((rotated & lowest(length)).cast_signed()))
}

pub(crate) fn wide(left: &Value, right: &Value, given: &[Value]) -> Result<Value, ErrorKind> {
    let (left, right) = (whole(left)?.cast_unsigned(), whole(right)?.cast_unsigned());
    let [length] = options(given, ["length"])?;
    let length = length.map_or(Ok(64), width)?;
    let mask = lowest(length);
    let product = u128::from(left & mask) * u128::from(right & mask);
    let halves = [product as u64 & mask, (product >> length) as u64];
    Ok(Value::list(&halves.map(|half| Value::Integer(half.cast_signed()))))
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
    Ok(Value::Integer((bits.unbounded_shr(from) & lowest(to.saturating_sub(from))).cast_signed()))
}

pub(crate) fn string(value: &Value, given: &[Value]) -> Result<Value, ErrorKind> {
    let digits = format!("{:b}", whole(value)?);
    let [length] = options(given, ["length"])?;
    let zeros = length.map_or(Ok(0), natural)?.saturating_sub(digits.len());
    Ok(Value::String(Rc::new(iter::repeat_n('0', zeros).chain(digits.chars()).collect())))
}

fn lowest(length: u32) -> u64 {
    !u64::MAX.unbounded_shl(length)
}

fn width(value: &Value) -> Result<u32, ErrorKind> {
    let width = u32::try_from(whole(value)?).ok().filter(|width| (1..=i64::BITS).contains(width));
    width.ok_or_else(|| ErrorKind::NoWidth(culprit(value)))
}

fn position(value: &Value) -> Result<u32, ErrorKind> {
    match whole(value)? {
        ..0 => Err(ErrorKind::BelowZero(culprit(value))),
        position => Ok(u32::try_from(position).unwrap_or(u32::MAX)),
    }
}
