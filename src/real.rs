use std::cmp::Ordering;
use std::iter;

use num_bigint::BigInt;
use num_traits::{Float as _, Signed as _};

use crate::builtins::option;
use crate::error::Fault;
use crate::numbers::{Number, float, number, order, precision, widest};
use crate::printer::culprit;
use crate::value::{Float, Symbol, Value};

const SCALE: usize = 1075;

#[derive(Clone, Copy)]
#[repr(u8)]
pub(crate) enum Domain {
    Every,
    Unit,
    FromOne,
    FromZero,
}

pub(crate) fn real(value: &Value, name: &Symbol, of: fn(f64) -> f64, domain: Domain) -> Result<Value, Fault> {
    let number = float(value)?;
    let kind = precision(value).floating();
    match domain {
        Domain::Unit if number.abs() > 1.0 => return Err(Fault::NotInUnit(culprit(value))),
        Domain::FromZero if number < 0.0 => return Err(Fault::RootOfNegative(culprit(value))),
        Domain::FromOne if number < 1.0 => return Err(Fault::AcoshBelowOne(culprit(value))),
        _ => {}
    }
    match kind.round(of(number)) {
        result if result.is_finite() => Ok(kind.value(result)),
        _ => Err(Fault::FloatOutOfRange(culprit(name))),
    }
}

pub(crate) fn arctangent(y: &Value, options: &[Value]) -> Result<Value, Fault> {
    let x = option(options, "x")?;
    let kind = widest(iter::once(y).chain(x)).floating();
    let (y, x) = (kind.of(y)?, x.map_or(Ok(1.0), |x| kind.of(x))?);
    Ok(kind.value(kind.round(libm::atan2(y, x))))
}

pub(crate) fn hypot(values: &[Value], name: &Symbol) -> Result<Value, Fault> {
    let kind = widest(values).floating();
    let (first, others) = values.split_first().expect("hypot takes at least one number");
    let start = kind.of(first)?.abs();
    let length = others
        .iter()
        .try_fold(start, |length, value| Ok::<_, Fault>(kind.round(libm::hypot(length, kind.of(value)?))))?;
    if length.is_finite() { Ok(kind.value(length)) } else { Err(Fault::FloatOutOfRange(culprit(name))) }
}

pub(crate) fn near(x: &Value, y: &Value, rel: &Value, abs: &Value) -> Result<bool, Fault> {
    tolerance(rel)?;
    tolerance(abs)?;
    if let (Some(x), Some(y)) = (x.as_vector(), y.as_vector())
        && let (Some(xs), Some(ys)) = (x.floats(), y.floats())
    {
        if xs.len() != ys.len() {
            return Ok(false);
        }
        if let (Ok(rel), Ok(abs)) = (float(rel), float(abs)) {
            return Ok(xs.into_iter().zip(ys).all(|(x, y)| close(x, y, rel, abs)));
        }
        let float = |float| Value::Float(Float::new(float));
        return xs
            .into_iter()
            .zip(ys)
            .try_fold(true, |near, (x, y)| Ok(near && exactly_near(&float(x), &float(y), rel, abs)?));
    }
    match (float(x), float(y), float(rel), float(abs)) {
        (Ok(x), Ok(y), Ok(rel), Ok(abs)) => Ok(close(x, y, rel, abs)),
        _ => exactly_near(x, y, rel, abs),
    }
}

fn close(x: f64, y: f64, rel: f64, abs: f64) -> bool {
    (x - y).abs() <= abs.max(rel * x.abs().max(y.abs()))
}

fn exactly_near(x: &Value, y: &Value, rel: &Value, abs: &Value) -> Result<bool, Fault> {
    let (x, y, rel, abs) = (scaled(x)?, scaled(y)?, scaled(rel)?, scaled(abs)?);
    let apart = (&x - &y).abs() << SCALE;
    Ok(apart <= (abs << SCALE).max(rel * x.abs().max(y.abs())))
}

fn scaled(value: &Value) -> Result<BigInt, Fault> {
    match number(value).ok_or_else(|| Fault::NotANumber(culprit(value)))? {
        Number::Integer(integer) => Ok(BigInt::from(integer) << SCALE),
        Number::Big(integer) => Ok(integer << SCALE),
        Number::Float32(float) => scaled(&Value::Float(Float::new(float.into()))),
        Number::Float(float) => {
            let (mantissa, exponent, sign) = float.integer_decode();
            let magnitude = BigInt::from(mantissa)
                << usize::try_from(i32::from(exponent) + 1075).expect("a float's exponent is above -1075");
            Ok(if sign < 0 { -magnitude } else { magnitude })
        }
    }
}

fn tolerance(value: &Value) -> Result<(), Fault> {
    let tolerance = number(value).ok_or_else(|| Fault::NotANumber(culprit(value)))?;
    match order(tolerance, Number::Integer(0)) {
        Ordering::Less => Err(Fault::BelowZero(culprit(value))),
        _ => Ok(()),
    }
}
