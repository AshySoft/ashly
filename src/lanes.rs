use std::iter;

use multiversion::multiversion;

use crate::analyzer::items;
use crate::budget;
use crate::builtins::{Builtin, Lanes, OPERAND, Operator, compute, float_step};
use crate::error::Fault;
use crate::numbers::{Precision, float, number, precision, single, step, word};
use crate::printer::culprit;
use crate::stamps::View;
use crate::value::{Float, Float32, Symbol, Symbols, Value};
use crate::vector::{Element, Item, Vector};

pub(crate) fn arithmetic(operator: Operator, name: &Symbol, arguments: &[Value]) -> Result<Value, Fault> {
    if let Some(other) = arguments.iter().find(|argument| !is_lane(argument)) {
        return Err(Fault::NotANumber(culprit(other)));
    }
    let length = length(arguments)?;
    budget::spend_count(length.saturating_mul(arguments.len()))?;
    let identity = (arguments.len() < 2).then_some(Value::Integer(operator.identity()));
    let operands: Vec<&Value> = identity.iter().chain(arguments).collect();
    let kind = widest(arguments);
    if let Some(fused) = fused(operator, &operands, length, kind) {
        return Ok(Value::vector(fused));
    }
    let result = if kind == Precision::Single {
        Vector::of_singles(&floats(operator, name, kind, &operands, length)?)
    } else if kind == Precision::Double {
        Vector::of_floats(&floats(operator, name, kind, &operands, length)?)
    } else {
        let element = arguments.iter().find_map(held).expect(OPERAND);
        match integers(operator, &operands, length) {
            Some(integers) => Vector::of_integers(element, &integers)?,
            None => exact(operator, name, &operands, length, element)?,
        }
    };
    Ok(Value::vector(result))
}

pub(crate) fn each(
    builtin: Builtin,
    lanes: Lanes,
    name: &Symbol,
    arguments: &[Value],
    symbols: &mut Symbols,
) -> Result<Value, Fault> {
    if let Some(records) = arguments.iter().find(|value| is_records(value)) {
        return Err(Fault::NotANumber(culprit(records)));
    }
    let length = length(arguments)?;
    budget::spend_count(length.saturating_mul(arguments.len()))?;
    let element = element(lanes, arguments);
    let mut row = arguments.to_vec();
    if length == 0 {
        row.iter_mut().filter(|value| matches!(value, Value::Vector(..))).for_each(|value| *value = Value::Integer(1));
        if let Some(kind) = compute(builtin, name, &row, symbols).err().filter(of_call) {
            return Err(kind);
        }
    }
    let mut results = Vector::new(Item::Number(element));
    for at in 0..length {
        for (place, argument) in row.iter_mut().zip(arguments) {
            *place = lane(argument, at);
        }
        let result = compute(builtin, name, &row, symbols)?;
        match lanes {
            Lanes::Bits => results.add(&word(&result)?.to_le_bytes()[..element.bytes()]),
            _ => results.push(&result)?,
        }
    }
    Ok(Value::vector(results))
}

fn of_call(kind: &Fault) -> bool {
    use Fault as Kind;
    matches!(
        kind,
        Kind::ArgumentCount(_)
            | Kind::NotAKeyword(_)
            | Kind::NoKeywordValue(_)
            | Kind::UnknownKeyword(_)
            | Kind::GivenTwice(_)
            | Kind::NotANumber(_)
            | Kind::NotAnInteger(_)
            | Kind::Unordered(_)
    )
}

fn element(lanes: Lanes, arguments: &[Value]) -> Element {
    let first = arguments.iter().find_map(held).expect(OPERAND);
    let floating = || match widest(arguments).floating() {
        Precision::Single => Element::Float32,
        Precision::Exact | Precision::Double => Element::Float,
    };
    match lanes {
        Lanes::Floats => floating(),
        Lanes::OfKind if widest(arguments) != Precision::Exact => floating(),
        Lanes::Integers if matches!(first, Element::Float | Element::Float32) => Element::Int64,
        Lanes::Wrapped(element) => element,
        Lanes::OfKind | Lanes::Integers | Lanes::Bits => first,
    }
}

pub(crate) fn rows(values: &Value) -> Result<Value, Fault> {
    let values: Vec<Value> = items(values).cloned().collect();
    if let Some(any) = values.iter().find(|value| value.as_vector().is_some_and(|vector| vector.is_any())) {
        return Err(Fault::NotANumber(culprit(any)));
    }
    let rows = (0..length(&values)?).map(|at| {
        let row: Vec<Value> = values.iter().map(|value| lane(value, at)).collect();
        Value::listed(row)
    });
    Ok(Value::listed(rows.collect::<Vec<_>>()))
}

fn is_lane(value: &Value) -> bool {
    is_numbers(value) || number(value).is_some()
}

fn held(value: &Value) -> Option<Element> {
    match value {
        Value::Vector(stamp, vector) => vector.at(*stamp).element(),
        _ => None,
    }
}

pub(crate) fn is_numbers(value: &Value) -> bool {
    held(value).is_some()
}

fn is_records(value: &Value) -> bool {
    value.as_vector().is_some_and(|vector| vector.element().is_none())
}

fn widest(values: &[Value]) -> Precision {
    let of = |value: &Value| match held(value) {
        Some(element) => element.precision(),
        None => precision(value),
    };
    values.iter().map(of).max().unwrap_or(Precision::Exact)
}

fn length(values: &[Value]) -> Result<usize, Fault> {
    let mut length = None;
    for value in values {
        let Some(vector) = value.as_vector() else { continue };
        match *length.get_or_insert(vector.length()) {
            length if length != vector.length() => return Err(Fault::LengthsDiffer(length, vector.length())),
            _ => {}
        }
    }
    match (length, values) {
        (None, [first, ..]) => Err(Fault::NotAVector(culprit(first))),
        (length, _) => Ok(length.unwrap_or_default()),
    }
}

fn lane(value: &Value, at: usize) -> Value {
    match value {
        Value::Vector(stamp, vector) => vector.at(*stamp).get(at).expect("vectors of one length have each position"),
        other => other.clone(),
    }
}

fn floats(
    operator: Operator,
    name: &Symbol,
    kind: Precision,
    operands: &[&Value],
    length: usize,
) -> Result<Vec<f64>, Fault> {
    let numbers = |operand: &Value| match operand {
        Value::Vector(stamp, vector) if kind == Precision::Single => {
            Ok(vector.at(*stamp).singles().expect(OPERAND).into_iter().map(f64::from).collect())
        }
        Value::Vector(stamp, vector) => Ok(vector.at(*stamp).floats().expect(OPERAND)),
        other => kind.of(other).map(|float| vec![float; length]),
    };
    let (first, others) = operands.split_first().expect(OPERAND);
    let mut results = numbers(first)?;
    for operand in others {
        for (left, right) in results.iter_mut().zip(numbers(operand)?) {
            *left = float_step(operator, name, kind, *left, right)?;
        }
    }
    Ok(results)
}

fn integers(operator: Operator, operands: &[&Value], length: usize) -> Option<Vec<i64>> {
    let numbers = |operand: &Value| match operand {
        Value::Vector(stamp, vector) => vector.at(*stamp).integers(),
        Value::Integer(integer) => Some(vec![*integer; length]),
        _ => None,
    };
    let (first, others) = operands.split_first().expect(OPERAND);
    let mut results = numbers(first)?;
    for operand in others {
        for (left, right) in results.iter_mut().zip(numbers(operand)?) {
            *left = operator.integers(*left, right)?;
        }
    }
    Some(results)
}

fn exact(
    operator: Operator,
    name: &Symbol,
    operands: &[&Value],
    length: usize,
    element: Element,
) -> Result<Vector, Fault> {
    let (first, others) = operands.split_first().expect(OPERAND);
    let mut results = Vector::new(Item::Number(element));
    for at in 0..length {
        let mut others = others.iter();
        let result = others.try_fold(lane(first, at), |left, right| step(operator, &left, &lane(right, at), name))?;
        results.push(&result)?;
    }
    Ok(results)
}

type Shape<'a> = (Operator, &'a [&'a Value], usize, Element);

fn fused(operator: Operator, operands: &[&Value], length: usize, kind: Precision) -> Option<Vector> {
    let element = operands.iter().find_map(|operand| held(operand)).expect(OPERAND);
    let alike = operands.iter().all(|operand| held(operand).is_none_or(|held| held == element));
    if !alike || kind != element.precision() {
        return None;
    }
    let shape = (operator, operands, length, element);
    match element {
        Element::Float => {
            let write = |float| Float::new(float).get().to_le_bytes();
            let step = |operator: Operator, left, right| {
                let result = operator.floats(left, right);
                (result, -i64::from(!result.is_finite()))
            };
            folded(shape, |value| float(value).ok(), &Kernel { read: f64::from_le_bytes, write, fits: |_| true, step })
        }
        Element::Float32 => {
            let write = |float| Float32::new(float).get().to_le_bytes();
            let step = |operator: Operator, left: f32, right: f32| {
                let result = Precision::Single.round(operator.floats(left.into(), right.into()));
                (narrowed(result), -i64::from(!result.is_finite()))
            };
            let read = f32::from_le_bytes;
            folded(shape, |value| single(value).ok(), &Kernel { read, write, fits: |_| true, step })
        }
        Element::Int64 => folded(
            shape,
            small,
            &Kernel { read: i64::from_le_bytes, write: i64::to_le_bytes, fits: |_| true, step: checked },
        ),
        Element::Int32 => narrow(shape, |bytes| i32::from_le_bytes(bytes).into(), (i32::MIN.into(), i32::MAX.into())),
        Element::Int16 => narrow(shape, |bytes| i16::from_le_bytes(bytes).into(), (i16::MIN.into(), i16::MAX.into())),
        Element::Int8 => narrow(shape, |bytes| i8::from_le_bytes(bytes).into(), (i8::MIN.into(), i8::MAX.into())),
        Element::Uint32 => narrow(shape, |bytes| u32::from_le_bytes(bytes).into(), (0, u32::MAX.into())),
        Element::Uint16 => narrow(shape, |bytes| u16::from_le_bytes(bytes).into(), (0, u16::MAX.into())),
        Element::Uint8 => narrow(shape, |bytes| u8::from_le_bytes(bytes).into(), (0, u8::MAX.into())),
        Element::Uint64 => None,
    }
}

#[expect(clippy::cast_possible_truncation)]
fn narrowed(float: f64) -> f32 {
    float as f32
}

fn small(value: &Value) -> Option<i64> {
    match value {
        Value::Integer(integer) => Some(*integer),
        _ => None,
    }
}

fn narrow<const N: usize>(
    shape: Shape<'_>,
    read: impl Fn([u8; N]) -> i64 + Copy,
    (low, high): (i64, i64),
) -> Option<Vector> {
    let write = |integer: i64| *integer.to_le_bytes().first_chunk().expect("a narrower number");
    folded(shape, small, &Kernel { read, write, fits: move |integer| (low..=high).contains(&integer), step: checked })
}

fn checked(operator: Operator, left: i64, right: i64) -> (i64, i64) {
    match operator {
        Operator::Add => {
            let result = left.wrapping_add(right);
            (result, (left ^ result) & (right ^ result))
        }
        Operator::Subtract => {
            let result = left.wrapping_sub(right);
            (result, (left ^ right) & (left ^ result))
        }
        Operator::Multiply => {
            let (result, over) = left.overflowing_mul(right);
            (result, -i64::from(over))
        }
        _ => operator.integers(left, right).map_or((0, -1), |result| (result, 0)),
    }
}

#[derive(Clone, Copy)]
enum Source<'a, T> {
    Lanes(&'a Vector),
    Scalar(T),
}

#[derive(Clone, Copy)]
enum Run<'a, T> {
    Lanes(&'a [u8]),
    Scalar(T),
}

impl<'a, T> Source<'a, T> {
    fn run(self, at: usize) -> Run<'a, T> {
        match self {
            Self::Lanes(vector) => Run::Lanes(vector.run(at)),
            Self::Scalar(scalar) => Run::Scalar(scalar),
        }
    }
}

impl<T> Run<'_, T> {
    fn length(&self) -> usize {
        match self {
            Self::Lanes(bytes) => bytes.len(),
            Self::Scalar(_) => usize::MAX,
        }
    }
}

#[derive(Clone, Copy)]
struct Kernel<R, W, F, S> {
    read: R,
    write: W,
    fits: F,
    step: S,
}

fn folded<'a, T: Copy, const N: usize, R, W, F, S>(
    (operator, operands, length, element): Shape<'a>,
    scalar: impl Fn(&Value) -> Option<T>,
    kernel: &Kernel<R, W, F, S>,
) -> Option<Vector>
where
    R: Fn([u8; N]) -> T,
    W: Fn(T) -> [u8; N],
    F: Fn(T) -> bool,
    S: Fn(Operator, T, T) -> (T, i64),
{
    let views: Vec<Option<View<'a, Vector>>> = operands.iter().map(|operand| operand.as_vector()).collect();
    let source = |at: usize| match &views[at] {
        Some(vector) => Some(Source::Lanes(vector)),
        None => scalar(operands[at]).map(Source::Scalar),
    };
    let shape = (operator, length, element);
    if operands.len() < 2 {
        return None;
    }
    let mut sum = combined(kernel, shape, (source(0)?, source(1)?))?;
    for at in 2..operands.len() {
        sum = combined(kernel, shape, (Source::Lanes(&sum), source(at)?))?;
    }
    Some(sum)
}

fn combined<T: Copy, const N: usize, R, W, F, S>(
    kernel: &Kernel<R, W, F, S>,
    (operator, length, element): (Operator, usize, Element),
    sources: (Source<'_, T>, Source<'_, T>),
) -> Option<Vector>
where
    R: Fn([u8; N]) -> T,
    W: Fn(T) -> [u8; N],
    F: Fn(T) -> bool,
    S: Fn(Operator, T, T) -> (T, i64),
{
    let start = match sources {
        (Source::Lanes(vector), _) | (_, Source::Lanes(vector)) => vector.start(),
        _ => 0,
    };
    Vector::of_chunks(element, start, length, |mut at, mut chunk| {
        loop {
            let (left, right) = (sources.0.run(at), sources.1.run(at));
            let count = chunk.len().min(left.length()).min(right.length());
            let (now, rest) = chunk.split_at_mut(count);
            if !by_operator(kernel, operator, now.as_chunks_mut().0, (left, right)) {
                return false;
            }
            if rest.is_empty() {
                return true;
            }
            (at, chunk) = (at + count, rest);
        }
    })
}

#[multiversion(targets("x86_64+avx+avx2"))]
fn by_operator<T: Copy, const N: usize, R, W, F, S>(
    kernel: &Kernel<R, W, F, S>,
    operator: Operator,
    out: &mut [[u8; N]],
    runs: (Run<'_, T>, Run<'_, T>),
) -> bool
where
    R: Fn([u8; N]) -> T,
    W: Fn(T) -> [u8; N],
    F: Fn(T) -> bool,
    S: Fn(Operator, T, T) -> (T, i64),
{
    match operator {
        Operator::Add => kernel.chunk(Operator::Add, out, runs),
        Operator::Subtract => kernel.chunk(Operator::Subtract, out, runs),
        Operator::Multiply => kernel.chunk(Operator::Multiply, out, runs),
        Operator::Divide => kernel.chunk(Operator::Divide, out, runs),
        Operator::Modulo | Operator::Remainder => kernel.chunk(operator, out, runs),
    }
}

impl<R, W, F, S> Kernel<R, W, F, S> {
    #[inline(always)]
    fn chunk<'a, T: Copy, const N: usize>(
        &'a self,
        operator: Operator,
        out: &mut [[u8; N]],
        runs: (Run<'a, T>, Run<'a, T>),
    ) -> bool
    where
        R: Fn([u8; N]) -> T,
        W: Fn(T) -> [u8; N],
        F: Fn(T) -> bool,
        S: Fn(Operator, T, T) -> (T, i64),
    {
        let read = &self.read;
        let lanes = |bytes: &'a [u8]| bytes.as_chunks().0.iter().map(move |bytes| read(*bytes));
        match runs {
            (Run::Lanes(left), Run::Lanes(right)) => self.each(operator, out, lanes(left), lanes(right)),
            (Run::Lanes(left), Run::Scalar(right)) => self.each(operator, out, lanes(left), iter::repeat(right)),
            (Run::Scalar(left), Run::Lanes(right)) => self.each(operator, out, iter::repeat(left), lanes(right)),
            (Run::Scalar(_), Run::Scalar(_)) => false,
        }
    }

    #[inline(always)]
    fn each<T: Copy, const N: usize>(
        &self,
        operator: Operator,
        out: &mut [[u8; N]],
        lefts: impl Iterator<Item = T>,
        rights: impl Iterator<Item = T>,
    ) -> bool
    where
        W: Fn(T) -> [u8; N],
        F: Fn(T) -> bool,
        S: Fn(Operator, T, T) -> (T, i64),
    {
        let (mut over, mut outside) = (0, false);
        for ((place, left), right) in out.iter_mut().zip(lefts).zip(rights) {
            let (result, flag) = (self.step)(operator, left, right);
            *place = (self.write)(result);
            over |= flag;
            outside |= !(self.fits)(result);
        }
        over >= 0 && !outside
    }
}
