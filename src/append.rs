use std::rc::Rc;

use crate::analyzer::items;
use crate::builtins::cell_of;
use crate::error::ErrorKind;
use crate::printer::culprit;
use crate::value::Value;
use crate::vector::{Element, Vector, alike};

enum Part {
    Number([u8; 8]),
    Numbers(Rc<Vector>),
}

pub(crate) fn append(collection: &mut Value, values: &[Value], spread: u32) -> Result<(), ErrorKind> {
    match collection {
        Value::Vector(vector) => append_numbers(vector, values, spread),
        Value::Cons(_) | Value::Empty => append_elements(collection, values, spread),
        other => Err(ErrorKind::NotAListOrVector(culprit(other))),
    }
}

fn is_spread(spread: u32, at: usize) -> bool {
    u32::try_from(at).is_ok_and(|at| spread.unbounded_shr(at) & 1 == 1)
}

fn append_numbers(vector: &mut Rc<Vector>, values: &[Value], spread: u32) -> Result<(), ErrorKind> {
    let element = vector.element();
    let part = |(at, value)| if is_spread(spread, at) { numbers(value, element) } else { number(value, element) };
    let parts: Vec<Part> = values.iter().enumerate().map(part).collect::<Result<_, _>>()?;
    let vector = Rc::make_mut(vector);
    for part in parts {
        match part {
            Part::Number(bytes) => vector.add(&bytes[..element.bytes()]),
            Part::Numbers(numbers) => vector.append(&numbers),
        }
    }
    Ok(())
}

fn number(value: &Value, element: Element) -> Result<Part, ErrorKind> {
    element.write(value).map(Part::Number)
}

fn numbers(value: &Value, element: Element) -> Result<Part, ErrorKind> {
    Ok(Part::Numbers(match value {
        Value::Vector(vector) => alike(vector, element)?,
        Value::Cons(_) | Value::Empty => Rc::new(Vector::of(element, items(value))?),
        other => return Err(ErrorKind::NotAListOrVector(culprit(other))),
    }))
}

fn append_elements(list: &mut Value, values: &[Value], spread: u32) -> Result<(), ErrorKind> {
    let opens = |value: &Value| matches!(value, Value::Cons(_) | Value::Empty | Value::Vector(_));
    let odd = values.iter().enumerate().find(|&(at, value)| is_spread(spread, at) && !opens(value));
    if let Some((_, odd)) = odd {
        return Err(ErrorKind::NotAListOrVector(culprit(odd)));
    }
    let mut added = Value::Empty;
    for (at, value) in values.iter().enumerate().rev() {
        added = match value {
            _ if !is_spread(spread, at) => Value::cons(value.clone(), added, None),
            Value::Vector(vector) => onto(vector.values().collect(), added),
            list if matches!(added, Value::Empty) => list.clone(),
            list => onto(items(list).cloned().collect(), added),
        };
    }
    if matches!(added, Value::Empty) {
        return Ok(());
    }
    let mut end = list;
    while !matches!(end, Value::Empty) {
        end = &mut cell_of(end).rest;
    }
    *end = added;
    Ok(())
}

fn onto(elements: Vec<Value>, list: Value) -> Value {
    elements.into_iter().rfold(list, |rest, first| Value::cons(first, rest, None))
}
