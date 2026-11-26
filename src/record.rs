use std::borrow::Cow;
use std::mem;
use std::rc::Rc;

use crate::builtins::equal;
use crate::error::ErrorKind;
use crate::mappings;
use crate::modules;
use crate::printer::{Culprit, culprit};
use crate::reader::DEPTH_LIMIT;
use crate::value::{Pending, Symbol, Value, dismantle, set_aside};
use crate::vector::{Item, Vector, alike, of, position};
use crate::vm::passed;

const BYTES_LIMIT: usize = 1 << 20;

pub(crate) struct Field {
    pub(crate) name: Symbol,
    pub(crate) held: Held,
}

pub(crate) enum Held {
    Value,
    One(Item),
    Many(Item, usize, Box<[Symbol]>),
}

#[derive(PartialEq, Eq)]
pub(crate) struct Type {
    pub(crate) name: Symbol,
    spots: Box<[(Symbol, Spot)]>,
    fields: usize,
    values: usize,
    bytes: usize,
    align: usize,
    depth: usize,
}

#[derive(PartialEq, Eq)]
pub(crate) enum Spot {
    Value(usize),
    One(Item, usize),
    Many(Item, usize, usize, usize),
}

pub(crate) struct Whole {
    pub(crate) name: Symbol,
    pub(crate) item: Item,
    pub(crate) parts: Box<[Symbol]>,
    pub(crate) defaulted: bool,
}

pub(crate) enum Written {
    Value(usize, Value),
    Number(usize, [u8; 8], usize),
    Record(usize, Rc<Record>),
    Many(usize, Rc<Vector>),
}

#[derive(Clone)]
pub struct Record {
    pub(crate) made_as: Rc<Type>,
    pub(crate) values: Box<[Value]>,
    pub(crate) bytes: Box<[u8]>,
}

impl Type {
    pub(crate) fn new(name: Symbol, fields: &[Field]) -> Result<Self, ErrorKind> {
        let (mut whole, mut parts) = (Vec::with_capacity(fields.len()), Vec::new());
        let mut made =
            Self { name, spots: Box::default(), fields: fields.len(), values: 0, bytes: 0, align: 1, depth: 1 };
        for field in fields {
            let spot = match &field.held {
                Held::Value => {
                    made.values += 1;
                    Spot::Value(made.values - 1)
                }
                Held::One(item) => Spot::One(item.clone(), made.place(item, 1)?),
                Held::Many(item, count, names) => {
                    let at = made.place(item, *count)?;
                    for (index, name) in names.iter().enumerate() {
                        parts.push((name.clone(), Spot::One(item.clone(), at + index * item.bytes())));
                    }
                    Spot::Many(item.clone(), at, *count, names.len())
                }
            };
            whole.push((field.name.clone(), spot));
        }
        whole.append(&mut parts);
        made.bytes = made.bytes.next_multiple_of(made.align);
        made.spots = whole.into();
        Ok(made)
    }

    fn place(&mut self, item: &Item, count: usize) -> Result<usize, ErrorKind> {
        let (align, depth) = match item {
            Item::Number(element) => (element.bytes(), 0),
            Item::Record(made_as) => (made_as.align, made_as.depth),
        };
        let at = self.bytes.next_multiple_of(align);
        self.bytes = count.saturating_mul(item.bytes()).saturating_add(at);
        (self.align, self.depth) = (self.align.max(align), self.depth.max(depth + 1));
        if self.depth > DEPTH_LIMIT || self.bytes > BYTES_LIMIT {
            return Err(ErrorKind::RecordTooLarge(culprit(modules::plain_part(self.name.name()))));
        }
        Ok(at)
    }

    pub(crate) fn path(&self) -> &str {
        self.name.name().trim_start_matches(modules::OWN)
    }

    pub(crate) fn bytes(&self) -> usize {
        self.bytes
    }

    pub(crate) fn is_of_numbers(&self) -> bool {
        self.values == 0 && self.bytes > 0
    }

    pub(crate) fn spot(&self, field: &Value) -> Option<&Spot> {
        let Value::Symbol(name) = field else { return None };
        self.spots.iter().find(|(field, _)| field == name).map(|(_, spot)| spot)
    }

    fn written(&self, field: &Value, value: &Value) -> Result<Written, ErrorKind> {
        self.spot(field).ok_or_else(|| ErrorKind::NoKey(culprit(field)))?.written(value, 0)
    }

    pub(crate) fn reach(&self, keys: &[Value], value: &Value) -> Option<Result<Written, ErrorKind>> {
        let (mut made_as, mut start) = (self, 0);
        let mut left = keys;
        loop {
            let [key, rest @ ..] = left else { return None };
            left = rest;
            let (item, at) = match made_as.spot(key)? {
                Spot::Value(_) if !left.is_empty() => return None,
                Spot::Many(item, at, count, _) if !left.is_empty() => {
                    let at = at + position(&left[0], *count).ok()? * item.bytes();
                    left = &left[1..];
                    if left.is_empty() {
                        let whole = matches!(value, Value::Vector(_));
                        return if whole { None } else { Some(item.written(value, start + at)) };
                    }
                    (item, at)
                }
                Spot::One(item, at) if !left.is_empty() => (item, *at),
                spot => return Some(spot.written(value, start)),
            };
            let Item::Record(inner) = item else { return None };
            (made_as, start) = (inner, start + at);
        }
    }
}

impl Whole {
    pub(crate) fn given(&self, arguments: &[Value]) -> Result<Option<Value>, ErrorKind> {
        let mut parts = self.parts.iter().map(|part| (part, passed(arguments, part)));
        if let Some(value) = passed(arguments, &self.name) {
            return match parts.find(|(_, given)| given.is_some()) {
                Some((part, _)) => Err(ErrorKind::GivenTwice(keyword(part))),
                None => whole(&value, &self.item, self.parts.len()).map(|vector| Some(Value::Vector(vector))),
            };
        }
        let (given, missing): (Vec<_>, Vec<_>) = parts.partition(|(_, given)| given.is_some());
        match missing.first() {
            Some(_) if given.is_empty() || self.defaulted => Ok(None),
            Some((part, _)) => Err(ErrorKind::NotGiven(keyword(part))),
            None => {
                let values: Vec<Value> = given.into_iter().filter_map(|(_, value)| value).collect();
                Vector::of(&self.item, &values).map(|vector| Some(Value::Vector(Rc::new(vector))))
            }
        }
    }

    pub(crate) fn default(&self, value: &Value) -> Result<Rc<Vector>, ErrorKind> {
        whole(value, &self.item, self.parts.len())
    }

    pub(crate) fn filled(&self, default: &Vector, arguments: &[Value]) -> Result<Value, ErrorKind> {
        let part = |(value, part)| passed(arguments, part).unwrap_or(value);
        let values: Vec<Value> = default.values().zip(&self.parts).map(part).collect();
        Vector::of(&self.item, &values).map(|vector| Value::Vector(Rc::new(vector)))
    }
}

impl Spot {
    fn written(&self, value: &Value, start: usize) -> Result<Written, ErrorKind> {
        match self {
            Self::Value(at) => Ok(Written::Value(*at, value.clone())),
            Self::One(item, at) => item.written(value, start + at),
            Self::Many(item, at, count, _) => Ok(Written::Many(start + at, whole(value, item, *count)?)),
        }
    }
}

impl Item {
    fn written(&self, value: &Value, at: usize) -> Result<Written, ErrorKind> {
        Ok(match self {
            Self::Number(element) => Written::Number(at, element.write(value)?, element.bytes()),
            Self::Record(made_as) => Written::Record(at, Rc::clone(inlined(value, made_as)?)),
        })
    }
}

impl Written {
    pub(crate) fn each(&self, mut write: impl FnMut(usize, &[u8])) {
        match self {
            Self::Value(..) => {}
            Self::Number(at, bytes, length) => write(*at, &bytes[..*length]),
            Self::Record(at, record) => write(*at, &record.bytes),
            Self::Many(at, vector) => {
                let mut at = *at;
                for chunk in vector.chunks() {
                    write(at, chunk);
                    at += chunk.len();
                }
            }
        }
    }
}

impl Record {
    pub(crate) fn new(made_as: &Rc<Type>, given: impl Iterator<Item = Value>) -> Result<Self, ErrorKind> {
        let mut record = Self::empty(made_as);
        for ((_, spot), value) in made_as.spots.iter().zip(given) {
            record.write(spot.written(&value, 0)?);
        }
        Ok(record)
    }

    fn empty(made_as: &Rc<Type>) -> Self {
        Self {
            made_as: Rc::clone(made_as),
            values: vec![Value::Empty; made_as.values].into(),
            bytes: vec![0; made_as.bytes].into(),
        }
    }

    pub(crate) fn of_bytes(made_as: &Rc<Type>, bytes: &[u8]) -> Self {
        Self { made_as: Rc::clone(made_as), values: Box::default(), bytes: bytes[..made_as.bytes].into() }
    }

    pub(crate) fn write(&mut self, written: Written) {
        match written {
            Written::Value(at, value) => self.values[at] = value,
            Written::Number(at, bytes, length) => put_number(&mut self.bytes[at..], bytes, length),
            packed => packed.each(|at, bytes| self.bytes[at..at + bytes.len()].copy_from_slice(bytes)),
        }
    }

    fn read(&self, spot: &Spot) -> Cow<'_, Value> {
        match spot {
            Spot::Value(at) => Cow::Borrowed(&self.values[*at]),
            Spot::One(item, at) => Cow::Owned(item.read(&self.bytes[*at..])),
            Spot::Many(item, at, count, _) => Cow::Owned(gathered(item, &self.bytes[*at..], *count)),
        }
    }

    pub(crate) fn clear(&mut self, field: &Value) {
        if let Some(&Spot::Value(at)) = Rc::clone(&self.made_as).spot(field) {
            self.values[at] = Value::Empty;
        }
    }

    pub(crate) fn has(&self, field: &Value) -> bool {
        self.made_as.spot(field).is_some()
    }

    pub(crate) fn get(&self, field: &Value) -> Result<Value, ErrorKind> {
        match self.made_as.spot(field) {
            Some(&Spot::One(Item::Number(element), at)) => Ok(element.read(&self.bytes[at..])),
            Some(spot) => Ok(self.read(spot).into_owned()),
            None => Err(ErrorKind::NoKey(culprit(field))),
        }
    }

    pub(crate) fn get_each(&self, fields: &[Value]) -> Result<Value, ErrorKind> {
        let values: Vec<Value> = fields.iter().map(|field| self.get(field)).collect::<Result<_, _>>()?;
        Ok(Value::listed(values))
    }

    pub(crate) fn entries(&self) -> impl DoubleEndedIterator<Item = (&Symbol, Cow<'_, Value>)> {
        self.made_as.spots[..self.made_as.fields].iter().map(|(field, spot)| (field, self.read(spot)))
    }

    pub(crate) fn is_a(&self, made_as: &Rc<Type>) -> bool {
        Rc::ptr_eq(&self.made_as, made_as) || self.made_as == *made_as
    }

    pub(crate) fn is_alike(&self, other: &Self) -> bool {
        self.is_a(&other.made_as) && self.bytes == other.bytes
    }

    pub(crate) fn release(&mut self, pending: &mut Vec<Pending>) {
        for value in &mut self.values {
            set_aside(mem::replace(value, Value::Empty), pending);
        }
    }
}

impl Drop for Record {
    fn drop(&mut self) {
        if self.values.iter().any(Value::nests) {
            dismantle(|pending| self.release(pending));
        }
    }
}

fn keyword(name: &Symbol) -> Culprit {
    culprit(Value::Keyword(name.clone()))
}

pub(crate) struct Constructor {
    base: Record,
    open: Box<[bool]>,
}

#[derive(Clone)]
pub(crate) struct Plan {
    pub(crate) constructor: Rc<Constructor>,
    writes: Box<[(usize, usize)]>,
}

impl Constructor {
    pub(crate) fn new(made_as: &Rc<Type>, defaults: impl Iterator<Item = Option<Value>>) -> Self {
        let mut base = Record::empty(made_as);
        let mut open = Vec::with_capacity(made_as.fields);
        for ((_, spot), default) in made_as.spots[..made_as.fields].iter().zip(defaults) {
            let written = default.and_then(|default| spot.written(&default, 0).ok());
            open.push(written.is_none());
            if let Some(written) = written {
                base.write(written);
            }
        }
        Self { base, open: open.into() }
    }

    pub(crate) fn is(&self, other: &Self) -> bool {
        let (held, others) = (&self.base, &other.base);
        Rc::ptr_eq(&held.made_as, &others.made_as)
            && self.open == other.open
            && held.bytes == others.bytes
            && held.values.iter().zip(&others.values).all(|(left, right)| identical(left, right))
    }

    pub(crate) fn plan(self: &Rc<Self>, keywords: &[Symbol]) -> Option<Plan> {
        let made_as = &self.base.made_as;
        let given = |name: &Symbol| keywords.iter().position(|keyword| keyword == name);
        let (mut groups, mut writes) = (Vec::new(), Vec::new());
        let mut part = made_as.fields;
        for (field, (name, spot)) in made_as.spots[..made_as.fields].iter().enumerate() {
            let &Spot::Many(_, _, _, count @ 1..) = spot else {
                match given(name) {
                    Some(argument) => writes.push((argument, field)),
                    None if self.open[field] => return None,
                    None => {}
                }
                continue;
            };
            let parts = part..part + count;
            part += count;
            let found = parts.filter_map(|part| Some((given(&made_as.spots[part].0)?, part)));
            let found: Vec<(usize, usize)> = found.collect();
            match given(name) {
                Some(argument) if found.is_empty() => groups.push((argument, field)),
                None if !self.open[field] || found.len() == count => groups.extend(found),
                _ => return None,
            }
        }
        groups.append(&mut writes);
        (groups.len() == keywords.len()).then(|| Plan { constructor: Rc::clone(self), writes: groups.into() })
    }
}

impl Plan {
    pub(crate) fn made(&self, arguments: &[Value]) -> Result<Record, ErrorKind> {
        let mut record = self.constructor.base.clone();
        for &(argument, spot) in &self.writes {
            let written = record.made_as.spots[spot].1.written(&arguments[argument], 0)?;
            record.write(written);
        }
        Ok(record)
    }
}

fn identical(left: &Value, right: &Value) -> bool {
    equal(left, right) && left.to_string() == right.to_string()
}

pub(crate) fn gathered(item: &Item, bytes: &[u8], count: usize) -> Value {
    Value::Vector(Rc::new(Vector::of_bytes(item, &bytes[..count * item.bytes()])))
}

pub(crate) fn inlined<'a>(value: &'a Value, made_as: &Rc<Type>) -> Result<&'a Rc<Record>, ErrorKind> {
    match value {
        Value::Record(record) if record.is_a(made_as) => Ok(record),
        _ => Err(ErrorKind::NotA(made_as.name.name().to_owned(), culprit(value))),
    }
}

fn whole(value: &Value, item: &Item, count: usize) -> Result<Rc<Vector>, ErrorKind> {
    let vector = of(value)?;
    if vector.length() != count {
        return Err(ErrorKind::LengthsDiffer(count, vector.length()));
    }
    alike(vector, item)
}

pub(crate) fn put_field(record: &mut Rc<Record>, field: &Value, value: &Value) -> Result<(), ErrorKind> {
    if let Some(&Spot::One(Item::Number(element), at)) = record.made_as.spot(field) {
        let bytes = element.write(value)?;
        put_number(&mut Rc::make_mut(record).bytes[at..], bytes, element.bytes());
        return Ok(());
    }
    let written = record.made_as.written(field, value)?;
    Rc::make_mut(record).write(written);
    Ok(())
}

fn put_number(into: &mut [u8], bytes: [u8; 8], length: usize) {
    match length {
        8 => into[..8].copy_from_slice(&bytes),
        4 => into[..4].copy_from_slice(&bytes[..4]),
        2 => into[..2].copy_from_slice(&bytes[..2]),
        _ => into[0] = bytes[0],
    }
}

#[inline(never)]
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
