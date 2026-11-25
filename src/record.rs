use std::borrow::Cow;
use std::rc::Rc;

use crate::error::ErrorKind;
use crate::mappings;
use crate::modules;
use crate::printer::{Culprit, culprit};
use crate::value::{Owned, Symbol, Value, dismantle, unshare};
use crate::vector::{Element, Item, Vector, alike, of};
use crate::vm::passed;

pub(crate) struct Field {
    pub(crate) name: Symbol,
    pub(crate) held: Held,
}

pub(crate) enum Held {
    Value,
    One(Element),
    Many(Element, Box<[Symbol]>),
}

#[derive(PartialEq, Eq)]
pub(crate) struct Type {
    pub(crate) name: Symbol,
    spots: Box<[(Symbol, Spot)]>,
    fields: usize,
    values: usize,
    bytes: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Spot {
    Value(usize),
    One(Element, usize),
    Many(Element, usize, usize),
}

pub(crate) struct Whole {
    pub(crate) name: Symbol,
    pub(crate) element: Element,
    pub(crate) parts: Box<[Symbol]>,
    pub(crate) defaulted: bool,
}

enum Written {
    Value(usize, Value),
    One(usize, [u8; 8], usize),
    Many(usize, Rc<Vector>),
}

#[derive(Clone)]
pub struct Record {
    pub(crate) made_as: Rc<Type>,
    pub(crate) values: Box<[Value]>,
    pub(crate) bytes: Box<[u8]>,
}

impl Type {
    pub(crate) fn new(name: Symbol, fields: &[Field]) -> Self {
        let (mut whole, mut parts) = (Vec::with_capacity(fields.len()), Vec::new());
        let (mut values, mut bytes, mut widest) = (0, 0_usize, 1);
        for field in fields {
            let mut place = |element: Element, count: usize| {
                let at = bytes.next_multiple_of(element.bytes());
                bytes = at + count * element.bytes();
                widest = widest.max(element.bytes());
                at
            };
            let spot = match &field.held {
                Held::Value => {
                    values += 1;
                    Spot::Value(values - 1)
                }
                Held::One(element) => Spot::One(*element, place(*element, 1)),
                Held::Many(element, names) => {
                    let at = place(*element, names.len());
                    let part = |(index, name): (usize, &Symbol)| {
                        (name.clone(), Spot::One(*element, at + index * element.bytes()))
                    };
                    parts.extend(names.iter().enumerate().map(part));
                    Spot::Many(*element, at, names.len())
                }
            };
            whole.push((field.name.clone(), spot));
        }
        whole.append(&mut parts);
        Self { name, spots: whole.into(), fields: fields.len(), values, bytes: bytes.next_multiple_of(widest) }
    }

    pub(crate) fn shown(&self) -> &str {
        modules::plain_part(self.name.name())
    }

    pub(crate) fn bytes(&self) -> usize {
        self.bytes
    }

    pub(crate) fn is_of_numbers(&self) -> bool {
        self.values == 0 && self.bytes > 0
    }

    fn spot(&self, field: &Value) -> Option<Spot> {
        let Value::Symbol(name) = field else { return None };
        self.spots.iter().find(|(field, _)| field == name).map(|&(_, spot)| spot)
    }

    fn written(&self, field: &Value, value: &Value) -> Result<Written, ErrorKind> {
        self.spot(field).ok_or_else(|| ErrorKind::NoKey(culprit(field)))?.written(value)
    }
}

impl Whole {
    pub(crate) fn given(&self, arguments: &[Value]) -> Result<Option<Value>, ErrorKind> {
        let mut parts = self.parts.iter().map(|part| (part, passed(arguments, part)));
        if let Some(value) = passed(arguments, &self.name) {
            return match parts.find(|(_, given)| given.is_some()) {
                Some((part, _)) => Err(ErrorKind::GivenTwice(keyword(part))),
                None => whole(&value, self.element, self.parts.len()).map(|vector| Some(Value::Vector(vector))),
            };
        }
        let (given, missing): (Vec<_>, Vec<_>) = parts.partition(|(_, given)| given.is_some());
        match missing.first() {
            Some(_) if given.is_empty() || self.defaulted => Ok(None),
            Some((part, _)) => Err(ErrorKind::NotGiven(keyword(part))),
            None => {
                let values: Vec<Value> = given.into_iter().filter_map(|(_, value)| value).collect();
                Vector::of(&Item::Number(self.element), &values).map(|vector| Some(Value::Vector(Rc::new(vector))))
            }
        }
    }

    pub(crate) fn default(&self, value: &Value) -> Result<Rc<Vector>, ErrorKind> {
        whole(value, self.element, self.parts.len())
    }

    pub(crate) fn filled(&self, default: &Vector, arguments: &[Value]) -> Result<Value, ErrorKind> {
        let part = |(value, part)| passed(arguments, part).unwrap_or(value);
        let values: Vec<Value> = default.values().zip(&self.parts).map(part).collect();
        Vector::of(&Item::Number(self.element), &values).map(|vector| Value::Vector(Rc::new(vector)))
    }
}

impl Spot {
    fn written(self, value: &Value) -> Result<Written, ErrorKind> {
        Ok(match self {
            Self::Value(at) => Written::Value(at, value.clone()),
            Self::One(element, at) => Written::One(at, element.write(value)?, element.bytes()),
            Self::Many(element, at, count) => Written::Many(at, whole(value, element, count)?),
        })
    }
}

impl Record {
    pub(crate) fn new(made_as: &Rc<Type>, given: impl Iterator<Item = Value>) -> Result<Self, ErrorKind> {
        let mut record = Self {
            made_as: Rc::clone(made_as),
            values: vec![Value::Empty; made_as.values].into(),
            bytes: vec![0; made_as.bytes].into(),
        };
        for ((_, spot), value) in made_as.spots.iter().zip(given) {
            record.write(spot.written(&value)?);
        }
        Ok(record)
    }

    pub(crate) fn of_bytes(made_as: &Rc<Type>, bytes: &[u8]) -> Self {
        Self { made_as: Rc::clone(made_as), values: Box::default(), bytes: bytes[..made_as.bytes].into() }
    }

    fn write(&mut self, written: Written) {
        match written {
            Written::Value(at, value) => self.values[at] = value,
            Written::One(at, bytes, length) => self.bytes[at..at + length].copy_from_slice(&bytes[..length]),
            Written::Many(mut at, vector) => {
                for chunk in vector.chunks() {
                    self.bytes[at..at + chunk.len()].copy_from_slice(chunk);
                    at += chunk.len();
                }
            }
        }
    }

    fn read(&self, spot: Spot) -> Cow<'_, Value> {
        match spot {
            Spot::Value(at) => Cow::Borrowed(&self.values[at]),
            Spot::One(element, at) => Cow::Owned(element.read(&self.bytes[at..])),
            Spot::Many(element, at, count) => {
                let vector = Vector::of_bytes(&Item::Number(element), &self.bytes[at..at + count * element.bytes()]);
                Cow::Owned(Value::Vector(Rc::new(vector)))
            }
        }
    }

    pub(crate) fn has(&self, field: &Value) -> bool {
        self.made_as.spot(field).is_some()
    }

    pub(crate) fn get(&self, field: &Value) -> Result<Value, ErrorKind> {
        let spot = self.made_as.spot(field).ok_or_else(|| ErrorKind::NoKey(culprit(field)))?;
        Ok(self.read(spot).into_owned())
    }

    pub(crate) fn get_each(&self, fields: &[Value]) -> Result<Value, ErrorKind> {
        let values: Vec<Value> = fields.iter().map(|field| self.get(field)).collect::<Result<_, _>>()?;
        Ok(Value::list(&values))
    }

    pub(crate) fn entries(&self) -> impl DoubleEndedIterator<Item = (&Symbol, Cow<'_, Value>)> {
        self.made_as.spots[..self.made_as.fields].iter().map(|(field, spot)| (field, self.read(*spot)))
    }

    pub(crate) fn is_a(&self, made_as: &Rc<Type>) -> bool {
        Rc::ptr_eq(&self.made_as, made_as) || self.made_as == *made_as
    }

    pub(crate) fn is_alike(&self, other: &Self) -> bool {
        self.is_a(&other.made_as) && self.bytes == other.bytes
    }

    pub(crate) fn release(&mut self, owned: &mut Vec<Owned>) {
        for value in &mut self.values {
            unshare(value, owned);
        }
    }
}

impl Drop for Record {
    fn drop(&mut self) {
        dismantle(|owned| self.release(owned));
    }
}

fn keyword(name: &Symbol) -> Culprit {
    culprit(Value::Keyword(name.clone()))
}

fn whole(value: &Value, element: Element, count: usize) -> Result<Rc<Vector>, ErrorKind> {
    let vector = of(value)?;
    if vector.length() != count {
        return Err(ErrorKind::LengthsDiffer(count, vector.length()));
    }
    alike(vector, &Item::Number(element))
}

pub(crate) fn put_field(record: &mut Rc<Record>, field: &Value, value: &Value) -> Result<(), ErrorKind> {
    let written = record.made_as.written(field, value)?;
    Rc::make_mut(record).write(written);
    Ok(())
}

pub(crate) fn put_fields(record: &mut Rc<Record>, tables: &[Value]) -> Result<(), ErrorKind> {
    let mut put = Vec::new();
    for table in tables {
        for (field, value) in mappings::of(table)?.entries() {
            put.push(record.made_as.written(field, value)?);
        }
    }
    let record = Rc::make_mut(record);
    for written in put {
        record.write(written);
    }
    Ok(())
}
