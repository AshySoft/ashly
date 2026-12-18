use std::cmp::Ordering;

use num_bigint::{BigInt, BigUint, Sign};
use num_traits::{FromPrimitive, ToPrimitive};

use crate::builtins::Operator;
use crate::error::Fault;
use crate::gcd;
use crate::layout::{Counted, Heap, Kind};
use crate::made::{Made, made};
use crate::printer::culprit;
use crate::value::{Float, Float32, Symbol, Value};

pub(crate) const MOST_BITS: u64 = 1_000_000;
const FLOAT_BITS: u64 = 1024;
const FLOAT_DIGITS: u64 = 53;
const EXACT: u64 = 1 << FLOAT_DIGITS;
const LIMB: f64 = 18_446_744_073_709_551_616.0;
const INTEGER: &str = "only integers are computed with as such";

#[derive(Clone, Copy)]
pub(crate) enum Number<'a> {
    Integer(i64),
    Big(&'a Counted<Big>),
    Float(f64),
    Float32(f32),
}

#[repr(C)]
pub(crate) struct Big {
    negative: bool,
}

impl Heap for Big {
    const KIND: Kind = Kind::Big;
    type Part = u64;
}

impl Counted<Big> {
    pub(crate) fn bits(&self) -> u64 {
        let limbs = Counted::parts(self);
        u64::from(u64::BITS) * limbs.len() as u64 - limbs.last().map_or(0, |last| u64::from(last.leading_zeros()))
    }

    fn bigint(&self) -> BigInt {
        BigInt::from_biguint(if self.negative { Sign::Minus } else { Sign::Plus }, magnitude(Counted::parts(self)))
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Precision {
    Exact,
    Single,
    Double,
}

impl Precision {
    pub(crate) fn of(self, value: &Value) -> Result<f64, Fault> {
        match self {
            Self::Single => single(value).map(f64::from),
            Self::Exact | Self::Double => float(value),
        }
    }

    #[expect(clippy::cast_possible_truncation)]
    pub(crate) fn round(self, float: f64) -> f64 {
        match self {
            Self::Single => f64::from(float as f32),
            Self::Exact | Self::Double => float,
        }
    }

    #[expect(clippy::cast_possible_truncation)]
    pub(crate) fn value(self, float: f64) -> Value {
        match self {
            Self::Single => Value::Float32(Float32::new(float as f32)),
            Self::Exact | Self::Double => Value::Float(Float::new(float)),
        }
    }

    pub(crate) fn floating(self) -> Self {
        if self == Self::Exact { Self::Double } else { self }
    }
}

pub(crate) fn precision(value: &Value) -> Precision {
    match value {
        Value::Float(_) => Precision::Double,
        Value::Float32(_) => Precision::Single,
        _ => Precision::Exact,
    }
}

pub(crate) fn widest<'a>(values: impl IntoIterator<Item = &'a Value>) -> Precision {
    values.into_iter().map(precision).max().unwrap_or(Precision::Exact)
}

impl Number<'_> {
    #[expect(clippy::cast_precision_loss)]
    pub(crate) fn float(self) -> Result<f64, Fault> {
        match self {
            Self::Integer(integer) => Ok(integer as f64),
            Self::Big(big) => {
                let float = big.bigint().to_f64().filter(|float| float.is_finite());
                float.ok_or_else(|| Fault::FloatOutOfRange(culprit(Value::Big(Counted::clone(big)))))
            }
            Self::Float(float) => Ok(float),
            Self::Float32(float) => Ok(float.into()),
        }
    }

    #[expect(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
    pub(crate) fn single(self) -> Result<f32, Fault> {
        let out = |value: Value| Fault::FloatOutOfRange(culprit(value));
        match self {
            Self::Integer(integer) => Ok(integer as f32),
            Self::Big(big) => big
                .bigint()
                .to_f32()
                .filter(|float| float.is_finite())
                .ok_or_else(|| out(Value::Big(Counted::clone(big)))),
            Self::Float(float) => Some(float as f32)
                .filter(|single| single.is_finite())
                .ok_or_else(|| out(Value::Float(Float::new(float)))),
            Self::Float32(float) => Ok(float),
        }
    }

    fn widened(self) -> Self {
        match self {
            Self::Float32(float) => Self::Float(float.into()),
            other => other,
        }
    }
}

#[inline]
pub(crate) fn number(value: &Value) -> Option<Number<'_>> {
    match value {
        Value::Integer(integer) => Some(Number::Integer(*integer)),
        Value::Big(big) => Some(Number::Big(big)),
        Value::Float(float) => Some(Number::Float(float.get())),
        Value::Float32(float) => Some(Number::Float32(float.get())),
        _ => None,
    }
}

pub(crate) fn float(value: &Value) -> Result<f64, Fault> {
    number(value).ok_or_else(|| Fault::NotANumber(culprit(value)))?.float()
}

pub(crate) fn single(value: &Value) -> Result<f32, Fault> {
    number(value).ok_or_else(|| Fault::NotANumber(culprit(value)))?.single()
}

#[inline]
#[expect(clippy::cast_precision_loss)]
pub(crate) fn exact_float(value: &Value) -> Option<f64> {
    match value {
        Value::Float(float) => Some(float.get()),
        Value::Integer(integer) if integer.unsigned_abs() <= EXACT => Some(*integer as f64),
        _ => None,
    }
}

#[inline]
pub(crate) fn is_integer(value: &Value) -> bool {
    matches!(value, Value::Integer(_) | Value::Big(_))
}

pub(crate) fn integer(value: &Value) -> Result<&Value, Fault> {
    if is_integer(value) { Ok(value) } else { Err(Fault::NotAnInteger(culprit(value))) }
}

pub(crate) fn whole(value: &Value) -> Result<i64, Fault> {
    match integer(value)? {
        Value::Integer(integer) => Ok(*integer),
        other => Ok(if is_negative(other) { i64::MIN } else { i64::MAX }),
    }
}

pub(crate) fn word(value: &Value) -> Result<i64, Fault> {
    match integer(value)? {
        Value::Integer(integer) => Ok(*integer),
        Value::Big(big) => {
            let low = Counted::parts(big)[0].cast_signed();
            Ok(if big.negative { low.wrapping_neg() } else { low })
        }
        _ => unreachable!("{INTEGER}"),
    }
}

pub(crate) fn is_negative(integer: &Value) -> bool {
    match integer {
        Value::Integer(integer) => *integer < 0,
        Value::Big(big) => big.negative,
        _ => unreachable!("{INTEGER}"),
    }
}

pub(crate) fn is_even(value: &Value) -> Result<bool, Fault> {
    Ok(word(value)? % 2 == 0)
}

pub(crate) fn big(integer: &Value) -> BigInt {
    match integer {
        Value::Integer(integer) => (*integer).into(),
        Value::Big(big) => big.bigint(),
        _ => unreachable!("{INTEGER}"),
    }
}

pub(crate) fn magnitude(limbs: &[u64]) -> BigUint {
    BigUint::new(limbs.iter().flat_map(|&limb| [limb as u32, (limb >> 32) as u32]).collect())
}

pub(crate) fn value(integer: BigInt) -> Value {
    match i64::try_from(integer) {
        Ok(integer) => Value::Integer(integer),
        Err(large) => {
            let large = large.into_original();
            made(Made::Bigint);
            let big = Big { negative: large.sign() == Sign::Minus };
            Value::Big(Counted::made(big, large.iter_u64_digits(), &[]))
        }
    }
}

pub(crate) fn sized(integer: BigInt, name: &Symbol) -> Result<Value, Fault> {
    if integer.bits() > MOST_BITS { Err(Fault::IntegerTooLarge(culprit(name))) } else { Ok(value(integer)) }
}

pub(crate) fn folded(operator: Operator, arguments: &[Value]) -> Option<Value> {
    let identity = (arguments.len() == 1).then(|| Value::Integer(operator.identity()));
    let mut operands = identity.iter().chain(arguments);
    let first = operands.next()?;
    if let Value::Integer(first) = first
        && arguments.iter().all(|argument| matches!(argument, Value::Integer(_)))
    {
        let mut integers = operands.filter_map(|operand| match operand {
            Value::Integer(integer) => Some(*integer),
            _ => None,
        });
        return integers.try_fold(*first, |left, right| operator.integers(left, right)).map(Value::Integer);
    }
    let kind = if arguments.iter().any(|argument| matches!(argument, Value::Float(_))) {
        Precision::Double
    } else {
        Precision::Single
    };
    let float = operands.try_fold(operand(first, kind)?, |left, right| {
        Some(kind.round(operator.floats(left, operand(right, kind)?))).filter(|result| result.is_finite())
    })?;
    Some(kind.value(float))
}

#[inline]
pub(crate) fn widened(value: &Value) -> Option<f64> {
    exact_float(value).or_else(|| match value {
        Value::Float32(float) => Some(float.get().into()),
        _ => None,
    })
}

#[inline]
#[expect(clippy::cast_precision_loss)]
fn operand(value: &Value, kind: Precision) -> Option<f64> {
    match (value, kind) {
        (Value::Integer(integer), Precision::Single) => Some(f64::from(*integer as f32)),
        (Value::Float(_), Precision::Single) => None,
        _ => widened(value),
    }
}

#[inline]
pub(crate) fn reckoned(left: &Value, right: &Value) -> Option<(f64, f64, Precision)> {
    match (left, right) {
        (Value::Float(left), Value::Float(right)) => Some((left.get(), right.get(), Precision::Double)),
        (Value::Float(left), right) => Some((left.get(), widened(right)?, Precision::Double)),
        (left, Value::Float(right)) => Some((widened(left)?, right.get(), Precision::Double)),
        (Value::Float32(_), _) | (_, Value::Float32(_)) => {
            Some((operand(left, Precision::Single)?, operand(right, Precision::Single)?, Precision::Single))
        }
        _ => None,
    }
}

pub(crate) fn step(operator: Operator, left: &Value, right: &Value, name: &Symbol) -> Result<Value, Fault> {
    if let (&Value::Integer(left), &Value::Integer(right)) = (left, right)
        && let Some(result) = operator.integers(left, right)
    {
        return Ok(Value::Integer(result));
    }
    let result = combined(operator, left, right).ok_or(Fault::DivisionByZero)?;
    sized(result, name)
}

pub(crate) fn plus(left: &Value, right: &Value) -> Value {
    value(big(left) + big(right))
}

pub(crate) fn minus(left: &Value, right: &Value) -> Value {
    value(big(left) - big(right))
}

pub(crate) fn within(integer: &Value, length: usize) -> usize {
    let length = BigInt::from(length);
    let place = modulo(&big(integer), &length);
    place.to_usize().expect("a position is below the length")
}

fn combined(operator: Operator, left: &Value, right: &Value) -> Option<BigInt> {
    if let Operator::Multiply = operator
        && let (Value::Big(large), &Value::Integer(small)) | (&Value::Integer(small), Value::Big(large)) = (left, right)
    {
        return Some(large.bigint() * small);
    }
    let (left, right) = (&big(left), &big(right));
    Some(match operator {
        Operator::Add => left + right,
        Operator::Subtract => left - right,
        Operator::Multiply => left * right,
        Operator::Divide => left.checked_div(right)?,
        Operator::Remainder if right.sign() != Sign::NoSign => left % right,
        Operator::Modulo if right.sign() != Sign::NoSign => modulo(left, right),
        Operator::Remainder | Operator::Modulo => return None,
    })
}

fn modulo(left: &BigInt, right: &BigInt) -> BigInt {
    let rest = left % right;
    if rest.sign() == Sign::NoSign || rest.sign() == right.sign() { rest } else { rest + right }
}

pub(crate) fn absolute(integer: &Value) -> Value {
    match integer {
        Value::Integer(small) if *small != i64::MIN => Value::Integer(small.abs()),
        other => value(big(other).into_parts().1.into()),
    }
}

pub(crate) fn sign(integer: &Value) -> Value {
    Value::Integer(match integer {
        Value::Integer(integer) => integer.signum(),
        other if is_negative(other) => -1,
        _ => 1,
    })
}

pub(crate) fn gcd(integers: &[Value]) -> Result<Value, Fault> {
    integers.iter().try_fold(Value::Integer(0), |divisor, value| Ok(common(&divisor, integer(value)?)))
}

pub(crate) fn lcm(integers: &[Value], name: &Symbol) -> Result<Value, Fault> {
    for value in integers {
        integer(value)?;
    }
    if integers.iter().any(|integer| matches!(integer, Value::Integer(0))) {
        return Ok(Value::Integer(0));
    }
    integers.iter().try_fold(Value::Integer(1), |multiple, integer| {
        let divisor = common(&multiple, integer);
        let part = step(Operator::Divide, integer, &divisor, name)?;
        Ok(absolute(&step(Operator::Multiply, &multiple, &part, name)?))
    })
}

fn common(left: &Value, right: &Value) -> Value {
    if let (&Value::Integer(left), &Value::Integer(right)) = (left, right) {
        return value(gcd::words(left.unsigned_abs(), right.unsigned_abs()).into());
    }
    value(gcd::gcd(big(left).magnitude(), big(right).magnitude()).into())
}

pub(crate) fn power(base: &Value, exponent: &Value, name: &Symbol) -> Result<Value, Fault> {
    if let Some(unfit) = [base, exponent].into_iter().find(|value| number(value).is_none()) {
        return Err(Fault::NotANumber(culprit(unfit)));
    }
    if is_integer(base) && is_integer(exponent) {
        return integer_power(base, exponent, name);
    }
    let zero = number(exponent).is_some_and(|power| matches!(power, Number::Float(0.0) | Number::Float32(0.0)));
    let kind = widest([base, exponent]);
    let (base, exponent) = (kind.of(base)?, kind.of(exponent)?);
    if zero && base == 0.0 {
        return Err(Fault::ZeroToZero);
    }
    match kind.round(libm::pow(base, exponent)) {
        result if result.is_finite() => Ok(kind.value(result)),
        result if result.is_nan() => Err(Fault::NoRealResult(culprit(name))),
        _ if base == 0.0 => Err(Fault::DivisionByZero),
        _ => Err(Fault::FloatOutOfRange(culprit(name))),
    }
}

fn integer_power(base: &Value, exponent: &Value, name: &Symbol) -> Result<Value, Fault> {
    if is_negative(exponent) {
        return Err(Fault::NegativePower(culprit(exponent)));
    }
    if let Value::Integer(base @ -1..=1) = *base {
        let exponent = if whole(exponent)? == 0 { 0 } else { 1 + u32::from(is_even(exponent)?) };
        return Ok(Value::Integer(base.pow(exponent)));
    }
    let too_large = || Fault::IntegerTooLarge(culprit(name));
    let exponent = u32::try_from(whole(exponent)?).map_err(|_| too_large())?;
    if let Value::Integer(base) = base
        && let Some(result) = base.checked_pow(exponent)
    {
        return Ok(Value::Integer(result));
    }
    let base = big(base);
    if (base.bits() - 1) * u64::from(exponent) >= MOST_BITS {
        return Err(too_large());
    }
    sized(base.pow(exponent), name)
}

fn numbers_only<'a>(values: impl IntoIterator<Item = &'a Value>) -> Result<(), Fault> {
    match values.into_iter().find(|value| number(value).is_none()) {
        Some(unfit) => Err(Fault::NotANumber(culprit(unfit))),
        None => Ok(()),
    }
}

fn finite(kind: Precision, float: f64, name: &Symbol) -> Result<Value, Fault> {
    if float.is_finite() { Ok(kind.value(float)) } else { Err(Fault::FloatOutOfRange(culprit(name))) }
}

pub(crate) fn lerp(from: &Value, to: &Value, fraction: &Value, name: &Symbol) -> Result<Value, Fault> {
    let given = [from, to, fraction];
    numbers_only(given)?;
    if given.into_iter().all(is_integer) {
        let along = step(Operator::Multiply, fraction, &step(Operator::Subtract, to, from, name)?, name)?;
        return step(Operator::Add, from, &along, name);
    }
    let kind = widest(given);
    let (a, b, t) = (kind.of(from)?, kind.of(to)?, kind.of(fraction)?);
    let round = |float| kind.round(float);
    let result = if (a <= 0.0 && b >= 0.0) || (a >= 0.0 && b <= 0.0) {
        round(round(t * b) + round(round(1.0 - t) * a))
    } else if t == 1.0 {
        b
    } else {
        let x = round(a + round(t * round(b - a)));
        let past = if (t > 1.0) == (b > a) { b < x } else { b > x };
        if past { x } else { b }
    };
    finite(kind, result, name)
}

pub(crate) fn floor_divide(dividend: &Value, divisor: &Value, name: &Symbol) -> Result<Value, Fault> {
    numbers_only([dividend, divisor])?;
    if is_integer(dividend) && is_integer(divisor) {
        if let (&Value::Integer(left), &Value::Integer(right)) = (dividend, divisor)
            && let Some(quotient) = left.checked_div(right)
        {
            let rest = left % right;
            return Ok(Value::Integer(quotient - i64::from(rest != 0 && (rest < 0) != (right < 0))));
        }
        let (left, right) = (&big(dividend), &big(divisor));
        if right.sign() == Sign::NoSign {
            return Err(Fault::DivisionByZero);
        }
        let rest = left % right;
        let quotient = left / right;
        let low = rest.sign() != Sign::NoSign && rest.sign() != right.sign();
        return sized(if low { quotient - 1 } else { quotient }, name);
    }
    let kind = widest([dividend, divisor]);
    let (x, y) = (kind.of(dividend)?, kind.of(divisor)?);
    if y == 0.0 {
        return Err(Fault::DivisionByZero);
    }
    let rest = x % y;
    let mut quotient = (x - rest) / y;
    if rest != 0.0 && (y < 0.0) != (rest < 0.0) {
        quotient -= 1.0;
    }
    let whole = quotient.floor();
    finite(kind, kind.round(if quotient - whole > 0.5 { whole + 1.0 } else { whole }), name)
}

pub(crate) fn integer_root(given: &Value) -> Result<Value, Fault> {
    if is_negative(integer(given)?) {
        return Err(Fault::RootOfNegative(culprit(given)));
    }
    Ok(match given {
        Value::Integer(small) => Value::Integer(small.isqrt()),
        large => value(big(large).sqrt()),
    })
}

pub(crate) fn fused(left: &Value, right: &Value, added: &Value, name: &Symbol) -> Result<Value, Fault> {
    let given = [left, right, added];
    numbers_only(given)?;
    if given.into_iter().all(is_integer) {
        return step(Operator::Add, &step(Operator::Multiply, left, right, name)?, added, name);
    }
    let kind = widest(given);
    let result = match kind {
        Precision::Single => f64::from(libm::fmaf(single(left)?, single(right)?, single(added)?)),
        Precision::Exact | Precision::Double => libm::fma(float(left)?, float(right)?, float(added)?),
    };
    finite(kind, result, name)
}

pub(crate) fn int(value: &Value) -> Result<Value, Fault> {
    match number(value) {
        Some(Number::Float(float)) => Ok(truncated(float)),
        Some(Number::Float32(float)) => Ok(truncated(float.into())),
        Some(_) => Ok(value.clone()),
        None => Err(Fault::NotANumber(culprit(value))),
    }
}

fn truncated(float: f64) -> Value {
    match i64::try_from(float as i128) {
        Ok(integer) => Value::Integer(integer),
        Err(_) => value(BigInt::from_f64(float).expect("a float is finite")),
    }
}

#[expect(clippy::cast_precision_loss)]
pub(crate) fn exact(integer: &Counted<Big>) -> Option<f64> {
    let (limbs, bits) = (Counted::parts(integer), integer.bits());
    let low = limbs.iter().position(|&limb| limb != 0)?;
    let trailing = u64::from(u64::BITS) * low as u64 + u64::from(limbs[low].trailing_zeros());
    if bits > FLOAT_BITS || bits - trailing > FLOAT_DIGITS {
        return None;
    }
    let float = limbs.iter().rev().fold(0.0, |high, &limb| high * LIMB + limb as f64);
    Some(if integer.negative { -float } else { float })
}

pub(crate) fn order(left: Number<'_>, right: Number<'_>) -> Ordering {
    match (left.widened(), right.widened()) {
        (Number::Integer(left), Number::Integer(right)) => left.cmp(&right),
        (Number::Float(left), Number::Float(right)) => left.total_cmp(&right),
        (Number::Integer(left), Number::Float(right)) => mixed(left, right),
        (Number::Float(left), Number::Integer(right)) => mixed(right, left).reverse(),
        (Number::Big(left), Number::Big(right)) => limbs_order(left, right.negative, Counted::parts(right)),
        (Number::Big(left), Number::Integer(right)) => limbs_order(left, right < 0, &[right.unsigned_abs()]),
        (Number::Integer(left), Number::Big(right)) => limbs_order(right, left < 0, &[left.unsigned_abs()]).reverse(),
        (Number::Big(left), Number::Float(right)) => against(left, right),
        (Number::Float(left), Number::Big(right)) => against(right, left).reverse(),
        (Number::Float32(_), _) | (_, Number::Float32(_)) => unreachable!("a float32 is widened before it is ordered"),
    }
}

fn mixed(integer: i64, float: f64) -> Ordering {
    let whole = float.trunc();
    i128::from(integer).cmp(&(whole as i128)).then(whole.total_cmp(&float))
}

fn against(integer: &Counted<Big>, float: f64) -> Ordering {
    let (sign, limbs) = BigInt::from_f64(float).expect("a float is finite").to_u64_digits();
    limbs_order(integer, sign == Sign::Minus, &limbs)
}

fn limbs_order(integer: &Counted<Big>, negative: bool, limbs: &[u64]) -> Ordering {
    negative.cmp(&integer.negative).then_with(|| {
        let own = Counted::parts(integer);
        let magnitude = own.len().cmp(&limbs.len()).then_with(|| own.iter().rev().cmp(limbs.iter().rev()));
        if integer.negative { magnitude.reverse() } else { magnitude }
    })
}

pub(crate) fn read(digits: &str, radix: u32) -> Option<Value> {
    let significant = digits.trim_start_matches(['-', '+', '0']).len() as u64;
    if significant.saturating_sub(1) * u64::from(radix.ilog2()) >= MOST_BITS {
        return None;
    }
    let integer = BigInt::parse_bytes(digits.as_bytes(), radix)?;
    if integer.bits() > MOST_BITS { None } else { Some(value(integer)) }
}
