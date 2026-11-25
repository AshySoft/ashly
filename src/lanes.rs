use std::rc::Rc;

use crate::analyzer::items;
use crate::builtins::{Builtin, Lanes, OPERAND, Operator, compute, float_step};
use crate::error::ErrorKind;
use crate::numbers::{float, number, step, word};
use crate::printer::culprit;
use crate::value::{Symbol, Symbols, Value};
use crate::vector::{Element, Item, Vector};

pub(crate) fn arithmetic(operator: Operator, name: &Symbol, arguments: &[Value]) -> Result<Value, ErrorKind> {
    if let Some(other) = arguments.iter().find(|argument| !is_lane(argument)) {
        return Err(ErrorKind::NotANumber(culprit(other)));
    }
    let length = length(arguments)?;
    let identity = (arguments.len() < 2).then_some(Value::Integer(operator.identity()));
    let operands: Vec<&Value> = identity.iter().chain(arguments).collect();
    let result = if arguments.iter().any(is_floating) {
        Vector::of_floats(&floats(operator, name, &operands, length)?)
    } else {
        let element = arguments.iter().find_map(held).expect(OPERAND);
        match integers(operator, &operands, length) {
            Some(integers) => Vector::of_integers(element, &integers)?,
            None => exact(operator, name, &operands, length, element)?,
        }
    };
    Ok(Value::Vector(Rc::new(result)))
}

pub(crate) fn each(
    builtin: Builtin,
    lanes: Lanes,
    name: &Symbol,
    arguments: &[Value],
    symbols: &mut Symbols,
) -> Result<Value, ErrorKind> {
    if let Some(records) = arguments.iter().find(|value| is_records(value)) {
        return Err(ErrorKind::NotANumber(culprit(records)));
    }
    let length = length(arguments)?;
    let element = element(lanes, arguments);
    let mut row = arguments.to_vec();
    if length == 0 {
        row.iter_mut().filter(|value| matches!(value, Value::Vector(_))).for_each(|value| *value = Value::Integer(1));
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
    Ok(Value::Vector(Rc::new(results)))
}

fn of_call(kind: &ErrorKind) -> bool {
    use ErrorKind as Kind;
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
    match lanes {
        Lanes::Floats => Element::Float,
        Lanes::OfKind if arguments.iter().any(is_floating) => Element::Float,
        Lanes::Integers if first == Element::Float => Element::Int64,
        Lanes::Wrapped(element) => element,
        Lanes::OfKind | Lanes::Integers | Lanes::Bits => first,
    }
}

pub(crate) fn rows(values: &Value) -> Result<Value, ErrorKind> {
    let values: Vec<Value> = items(values).cloned().collect();
    let rows = (0..length(&values)?).map(|at| {
        let row: Vec<Value> = values.iter().map(|value| lane(value, at)).collect();
        Value::list(&row)
    });
    Ok(Value::list(&rows.collect::<Vec<_>>()))
}

fn is_lane(value: &Value) -> bool {
    is_numbers(value) || number(value).is_some()
}

fn held(value: &Value) -> Option<Element> {
    match value {
        Value::Vector(vector) => vector.element(),
        _ => None,
    }
}

pub(crate) fn is_numbers(value: &Value) -> bool {
    held(value).is_some()
}

fn is_records(value: &Value) -> bool {
    matches!(value, Value::Vector(vector) if vector.element().is_none())
}

fn is_floating(value: &Value) -> bool {
    match value {
        Value::Vector(vector) => vector.element() == Some(Element::Float),
        _ => matches!(value, Value::Float(_)),
    }
}

fn length(values: &[Value]) -> Result<usize, ErrorKind> {
    let mut length = None;
    for value in values {
        let Value::Vector(vector) = value else { continue };
        match *length.get_or_insert(vector.length()) {
            length if length != vector.length() => return Err(ErrorKind::LengthsDiffer(length, vector.length())),
            _ => {}
        }
    }
    match (length, values) {
        (None, [first, ..]) => Err(ErrorKind::NotAVector(culprit(first))),
        (length, _) => Ok(length.unwrap_or_default()),
    }
}

fn lane(value: &Value, at: usize) -> Value {
    match value {
        Value::Vector(vector) => vector.get(at).expect("vectors of one length have each position"),
        other => other.clone(),
    }
}

fn floats(operator: Operator, name: &Symbol, operands: &[&Value], length: usize) -> Result<Vec<f64>, ErrorKind> {
    let numbers = |operand: &Value| match operand {
        Value::Vector(vector) => Ok(vector.floats().expect(OPERAND)),
        other => float(other).map(|float| vec![float; length]),
    };
    let (first, others) = operands.split_first().expect(OPERAND);
    let mut results = numbers(first)?;
    for operand in others {
        for (left, right) in results.iter_mut().zip(numbers(operand)?) {
            *left = float_step(operator, name, *left, right)?;
        }
    }
    Ok(results)
}

fn integers(operator: Operator, operands: &[&Value], length: usize) -> Option<Vec<i64>> {
    let numbers = |operand: &Value| match operand {
        Value::Vector(vector) => vector.integers(),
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
) -> Result<Vector, ErrorKind> {
    let (first, others) = operands.split_first().expect(OPERAND);
    let mut results = Vector::new(Item::Number(element));
    for at in 0..length {
        let mut others = others.iter();
        let result = others.try_fold(lane(first, at), |left, right| step(operator, &left, &lane(right, at), name))?;
        results.push(&result)?;
    }
    Ok(results)
}
