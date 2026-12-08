use std::mem;

use crate::error::Fault;
use crate::numbers::whole;
use crate::printer::culprit;
use crate::stamps::{Stamped, View};
use crate::value::{Symbols, Value};
use crate::vector::{Element, Item, Vector};

fn of_bytes(bytes: &Value) -> Result<View<'_, Vector>, Fault> {
    match bytes.as_vector() {
        Some(vector) if vector.element() == Some(Element::Uint8) => Ok(vector),
        _ => Err(Fault::NotA(culprit("(vector :uint8)"), culprit(bytes))),
    }
}

fn packed(kind: &Value, symbols: &Symbols) -> Result<Item, Fault> {
    match Item::of(kind, symbols)? {
        Item::Any => Err(Fault::NotOfNumbers(culprit(kind))),
        item => Ok(item),
    }
}

fn big(order: &Value) -> Result<bool, Fault> {
    match order {
        Value::Keyword(name) if name.name() == "little" => Ok(false),
        Value::Keyword(name) if name.name() == "big" => Ok(true),
        _ => Err(Fault::NotAByteOrder(culprit(order))),
    }
}

fn start(vector: &Vector, at: &Value, size: usize) -> Result<usize, Fault> {
    let at = whole(at)?;
    let length = i64::try_from(vector.length()).unwrap_or(i64::MAX);
    let size = i64::try_from(size).unwrap_or(i64::MAX);
    if at < 0 {
        return Err(Fault::NoElement(culprit(at)));
    }
    if at.saturating_add(size) > length {
        return Err(Fault::NoElement(culprit(at.max(length))));
    }
    Ok(usize::try_from(at).expect("a position within a vector fits"))
}

fn numbers(item: &Item) -> Vec<(usize, Element)> {
    match item {
        Item::Number(element) => vec![(0, *element)],
        Item::Record(made_as) => made_as.numbers(),
        Item::Any => unreachable!("a vector of any values packs nothing"),
    }
}

fn ordered(held: &mut [u8], numbers: &[(usize, Element)], big: bool) {
    if big {
        for &(place, element) in numbers {
            held[place..place + element.bytes()].reverse();
        }
    }
}

fn finite(held: &[u8], numbers: &[(usize, Element)]) -> Result<(), Fault> {
    for &(place, element) in numbers {
        let float = match element {
            Element::Float => f64::from_le_bytes(held[place..place + 8].try_into().expect("eight bytes")),
            Element::Float32 => f64::from(f32::from_le_bytes(held[place..place + 4].try_into().expect("four bytes"))),
            _ => continue,
        };
        if !float.is_finite() {
            return Err(Fault::FloatOutOfRange(culprit(float.to_string())));
        }
    }
    Ok(())
}

pub(crate) fn read(bytes: &Value, kind: &Value, at: &Value, order: &Value, symbols: &Symbols) -> Result<Value, Fault> {
    let vector = of_bytes(bytes)?;
    let item = packed(kind, symbols)?;
    let big = big(order)?;
    let start = start(&vector, at, item.bytes())?;
    let mut held = vector.span(start, item.bytes()).expect("the bytes are within the vector").into_owned();
    let numbers = numbers(&item);
    ordered(&mut held, &numbers, big);
    finite(&held, &numbers)?;
    Ok(item.read(&held))
}

pub(crate) fn write(arguments: &mut [Value], symbols: &Symbols) -> Result<Value, Fault> {
    let [bytes, kind, at, value, order] = arguments else { unreachable!("a write takes five arguments") };
    of_bytes(bytes)?;
    let item = packed(kind, symbols)?;
    let big = big(order)?;
    let start = start(&*of_bytes(bytes)?, at, item.bytes())?;
    let mut held = item.write(value)?.to_vec();
    ordered(&mut held, &numbers(&item), big);
    let Value::Vector(stamp, vector) = bytes else { unreachable!("the bytes are a vector") };
    Stamped::changed(stamp, vector).put_bytes(start, &held);
    Ok(mem::replace(bytes, Value::Empty))
}
