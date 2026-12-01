use std::ops::{BitAnd, BitOr, BitXor, Not};
use std::rc::Rc;

use num_bigint::BigInt;

use crate::builtins::{natural, option, options};
use crate::error::Fault;
use crate::numbers::{MOST_BITS, big, integer, is_negative, sized, value, whole, within, word};
use crate::printer::culprit;
use crate::strings::filled;
use crate::value::{Symbol, Value};

#[derive(Clone, Copy)]
pub(crate) enum Direction {
    Left,
    Right,
}

#[derive(Clone, Copy)]
pub(crate) enum Logic {
    And,
    Or,
    Xor,
}

impl Logic {
    fn apply<T: BitAnd<Output = T> + BitOr<Output = T> + BitXor<Output = T>>(self, left: T, right: T) -> T {
        match self {
            Self::And => left & right,
            Self::Or => left | right,
            Self::Xor => left ^ right,
        }
    }
}

pub(crate) fn logic(logic: Logic, values: &[Value]) -> Result<Value, Fault> {
    let first = Value::Integer(if matches!(logic, Logic::And) { -1 } else { 0 });
    values.iter().try_fold(first, |bits, other| {
        Ok(match (&bits, integer(other)?) {
            (&Value::Integer(left), &Value::Integer(right)) => Value::Integer(logic.apply(left, right)),
            (left, right) => value(logic.apply(big(left).into_owned(), big(right).into_owned())),
        })
    })
}

pub(crate) fn complement(bits: &Value) -> Result<Value, Fault> {
    Ok(match integer(bits)? {
        Value::Integer(bits) => Value::Integer(!bits),
        other => value(!big(other).into_owned()),
    })
}

pub(crate) fn combine(values: &[Value], first: i64, combined: fn(i64, i64) -> i64) -> Result<Value, Fault> {
    values.iter().try_fold(first, |bits, value| Ok(combined(bits, word(value)?))).map(Value::Integer)
}

pub(crate) fn subtract(first: &Value, others: &[Value]) -> Result<Value, Fault> {
    combine(others, word(first)?, i64::wrapping_sub)
}

pub(crate) fn shift(
    bits: &Value,
    count: &Value,
    given: &[Value],
    name: &Symbol,
    direction: Direction,
) -> Result<Value, Fault> {
    let (bits, by) = (integer(bits)?, position(count)?);
    let length = option(given, "length")?.filter(|length| !matches!(length, Value::False));
    let length = length.map(width).transpose()?;
    let kept = |word: i64, length| Value::Integer((word.cast_unsigned() & lowest(length)).cast_signed());
    match (direction, length) {
        (Direction::Left, Some(length)) => Ok(kept(word(bits)?.unbounded_shl(steps(by)), length)),
        (Direction::Right, Some(length)) => {
            let unsigned = word(bits)?.cast_unsigned() & lowest(length);
            Ok(Value::Integer(unsigned.unbounded_shr(steps(by)).cast_signed()))
        }
        (Direction::Right, None) => Ok(down(bits, by)),
        (Direction::Left, None) => up(bits, by, name),
    }
}

fn down(bits: &Value, by: u64) -> Value {
    match bits {
        Value::Integer(bits) => Value::Integer(bits.unbounded_shr(steps(by))),
        other => value(&*big(other) >> by),
    }
}

fn up(bits: &Value, by: u64, name: &Symbol) -> Result<Value, Fault> {
    if let Value::Integer(small) = *bits {
        let shifted = small.unbounded_shl(steps(by));
        if shifted.unbounded_shr(steps(by)) == small {
            return Ok(Value::Integer(shifted));
        }
    }
    if by > MOST_BITS {
        return Err(Fault::IntegerTooLarge(culprit(name.name())));
    }
    sized(&*big(bits) << by, name.name())
}

fn steps(by: u64) -> u32 {
    u32::try_from(by).unwrap_or(u32::MAX)
}

pub(crate) fn rotate(bits: &Value, count: &Value, given: &[Value], direction: Direction) -> Result<Value, Fault> {
    let (bits, count) = (word(bits)?.cast_unsigned(), integer(count)?);
    if is_negative(count) {
        return Err(Fault::BelowZero(culprit(count)));
    }
    let [length] = options(given, ["length"])?;
    let length = length.map_or(Ok(64), width)?;
    let by = within(count, length as usize) as u32;
    let up = match direction {
        Direction::Left => by,
        Direction::Right => (length - by) % length,
    };
    let bits = bits & lowest(length);
    let rotated = bits.unbounded_shl(up) | bits.unbounded_shr(length - up);
    Ok(Value::Integer((rotated & lowest(length)).cast_signed()))
}

pub(crate) fn wide(left: &Value, right: &Value, given: &[Value]) -> Result<Value, Fault> {
    let (left, right) = (word(left)?.cast_unsigned(), word(right)?.cast_unsigned());
    let [length] = options(given, ["length"])?;
    let length = length.map_or(Ok(64), width)?;
    let mask = lowest(length);
    let product = u128::from(left & mask) * u128::from(right & mask);
    let halves = [product as u64 & mask, (product >> length) as u64];
    Ok(Value::listed(halves.map(|half| Value::Integer(half.cast_signed()))))
}

pub(crate) fn count(bits: &Value) -> Result<Value, Fault> {
    Ok(Value::Integer(match magnitude(integer(bits)?) {
        Value::Integer(bits) => bits.count_ones().into(),
        other => big(&other).iter_u64_digits().map(|digit| i64::from(digit.count_ones())).sum(),
    }))
}

pub(crate) fn length(bits: &Value) -> Result<Value, Fault> {
    Ok(Value::Integer(match magnitude(integer(bits)?) {
        Value::Integer(bits) => (i64::BITS - bits.leading_zeros()).into(),
        other => big(&other).bits().cast_signed(),
    }))
}

fn magnitude(integer: &Value) -> Value {
    match integer {
        Value::Integer(integer) => Value::Integer(integer ^ (integer >> (i64::BITS - 1))),
        other if is_negative(other) => value(big(other).into_owned().not()),
        other => other.clone(),
    }
}

pub(crate) fn is_set(bits: &Value, index: &Value) -> Result<bool, Fault> {
    let (bits, index) = (integer(bits)?, position(index)?);
    Ok(match bits {
        Value::Integer(bits) => bits >> index.min(u64::from(i64::BITS - 1)) & 1 == 1,
        other => big(other).bit(index),
    })
}

pub(crate) fn field(bits: &Value, given: &[Value], name: &Symbol) -> Result<Value, Fault> {
    let bits = integer(bits)?;
    let [from, to] = options(given, ["from", "to"])?;
    let from = from.map_or(Ok(0), position)?;
    let length = to.map_or(Ok(u64::from(i64::BITS)), position)?.saturating_sub(from);
    let moved = down(bits, from);
    if let Value::Integer(moved) = moved
        && (moved >= 0 || length < u64::from(i64::BITS))
    {
        return Ok(Value::Integer((moved.cast_unsigned() & lowest(steps(length))).cast_signed()));
    }
    if is_negative(&moved) && length > MOST_BITS {
        return Err(Fault::IntegerTooLarge(culprit(name.name())));
    }
    let length = length.min(MOST_BITS);
    let mask = (BigInt::from(1) << length) - 1;
    Ok(value(&*big(&moved) & mask))
}

pub(crate) fn string(bits: &Value, given: &[Value]) -> Result<Value, Fault> {
    if is_negative(integer(bits)?) {
        return Err(Fault::BelowZero(culprit(bits)));
    }
    let digits = big(bits).to_str_radix(2);
    let [length] = options(given, ["length"])?;
    let mut text = String::new();
    filled(&mut text, '0', length.map_or(Ok(0), natural)?.saturating_sub(digits.len()))?;
    text.push_str(&digits);
    Ok(Value::String(Rc::new(text)))
}

pub(crate) fn unsigned(word: i64) -> Value {
    value(word.cast_unsigned().into())
}

fn lowest(length: u32) -> u64 {
    !u64::MAX.unbounded_shl(length)
}

fn width(value: &Value) -> Result<u32, Fault> {
    let width = u32::try_from(whole(value)?).ok().filter(|width| (1..=i64::BITS).contains(width));
    width.ok_or_else(|| Fault::NoWidth(culprit(value)))
}

fn position(value: &Value) -> Result<u64, Fault> {
    u64::try_from(whole(value)?).map_err(|_| Fault::BelowZero(culprit(value)))
}
