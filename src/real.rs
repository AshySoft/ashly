use crate::builtins::option;
use crate::error::Fault;
use crate::numbers::float;
use crate::printer::culprit;
use crate::value::{Float, Symbol, Value};

#[derive(Clone, Copy)]
pub(crate) enum Domain {
    Every,
    Unit,
    FromOne,
    FromZero,
}

pub(crate) fn real(value: &Value, name: &Symbol, of: fn(f64) -> f64, domain: Domain) -> Result<Value, Fault> {
    let number = float(value)?;
    match domain {
        Domain::Unit if number.abs() > 1.0 => return Err(Fault::NotInUnit(culprit(value))),
        Domain::FromZero if number < 0.0 => return Err(Fault::RootOfNegative(culprit(value))),
        Domain::FromOne if number < 1.0 => return Err(Fault::AcoshBelowOne(culprit(value))),
        _ => {}
    }
    match of(number) {
        result if result.is_finite() => Ok(Value::Float(Float::new(result))),
        _ => Err(Fault::FloatOutOfRange(culprit(name.name()))),
    }
}

pub(crate) fn arctangent(y: &Value, options: &[Value]) -> Result<Value, Fault> {
    let y = float(y)?;
    let x = option(options, "x")?.map_or(Ok(1.0), float)?;
    Ok(Value::Float(Float::new(y.atan2(x))))
}

pub(crate) fn near(x: &Value, y: &Value, rel: &Value, abs: &Value) -> Result<bool, Fault> {
    let (rel, abs) = (tolerance(rel)?, tolerance(abs)?);
    let near = |x: f64, y: f64| (x - y).abs() <= abs.max(rel * x.abs().max(y.abs()));
    if let (Value::Vector(x), Value::Vector(y)) = (x, y)
        && let (Some(xs), Some(ys)) = (x.floats(), y.floats())
    {
        return Ok(xs.len() == ys.len() && xs.into_iter().zip(ys).all(|(x, y)| near(x, y)));
    }
    Ok(near(float(x)?, float(y)?))
}

fn tolerance(value: &Value) -> Result<f64, Fault> {
    match float(value)? {
        ..0.0 => Err(Fault::BelowZero(culprit(value))),
        tolerance => Ok(tolerance),
    }
}
