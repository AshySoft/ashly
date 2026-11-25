use std::borrow::Cow;
use std::rc::Rc;

use crate::builtins::equal;
use crate::error::ErrorKind;
use crate::mappings::{self, lookup};
use crate::modules;
use crate::printer::{Culprit, culprit};
use crate::reader::DEPTH_LIMIT;
use crate::value::{Owned, Symbol, Value, dismantle, unshare};
use crate::vector::{Item, Vector, alike, of, place};
use crate::vm::passed;

const BYTES_LIMIT: usize = 1 << 20;

pub(crate) struct Field {
    pub(crate) name: Symbol,
    pub(crate) held: Held,
}

pub(crate) enum Held {
    Value,
    One(Item),
    Many(Item, Box<[Symbol]>),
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
enum Spot {
    Value(usize),
    One(Item, usize),
    Many(Item, usize, usize),
}

pub(crate) struct Whole {
    pub(crate) name: Symbol,
    pub(crate) item: Item,
    pub(crate) parts: Box<[Symbol]>,
    pub(crate) defaulted: bool,
}

enum Written {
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
                Held::Many(item, names) => {
                    let at = made.place(item, names.len())?;
                    for (index, name) in names.iter().enumerate() {
                        parts.push((name.clone(), Spot::One(item.clone(), at + index * item.bytes())));
                    }
                    Spot::Many(item.clone(), at, names.len())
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
        self.bytes = at + count * item.bytes();
        (self.align, self.depth) = (self.align.max(align), self.depth.max(depth + 1));
        if self.depth > DEPTH_LIMIT || self.bytes > BYTES_LIMIT {
            return Err(ErrorKind::RecordTooLarge(culprit(self.shown())));
        }
        Ok(at)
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

    fn spot(&self, field: &Value) -> Option<&Spot> {
        let Value::Symbol(name) = field else { return None };
        self.spots.iter().find(|(field, _)| field == name).map(|(_, spot)| spot)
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
    fn written(&self, value: &Value) -> Result<Written, ErrorKind> {
        Ok(match self {
            Self::Value(at) => Written::Value(*at, value.clone()),
            Self::One(Item::Number(element), at) => Written::Number(*at, element.write(value)?, element.bytes()),
            Self::One(Item::Record(made_as), at) => Written::Record(*at, Rc::clone(inlined(value, made_as)?)),
            Self::Many(item, at, count) => Written::Many(*at, whole(value, item, *count)?),
        })
    }
}

impl Record {
    pub(crate) fn new(made_as: &Rc<Type>, given: impl Iterator<Item = Value>) -> Result<Self, ErrorKind> {
        let mut record = Self::empty(made_as);
        for ((_, spot), value) in made_as.spots.iter().zip(given) {
            record.write(spot.written(&value)?);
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

    fn write(&mut self, written: Written) {
        match written {
            Written::Value(at, value) => self.values[at] = value,
            Written::Number(at, bytes, length) => self.bytes[at..at + length].copy_from_slice(&bytes[..length]),
            Written::Record(at, record) => {
                self.bytes[at..at + record.bytes.len()].copy_from_slice(&record.bytes);
            }
            Written::Many(mut at, vector) => {
                for chunk in vector.chunks() {
                    self.bytes[at..at + chunk.len()].copy_from_slice(chunk);
                    at += chunk.len();
                }
            }
        }
    }

    fn read(&self, spot: &Spot) -> Cow<'_, Value> {
        match spot {
            Spot::Value(at) => Cow::Borrowed(&self.values[*at]),
            Spot::One(item, at) => Cow::Owned(item.read(&self.bytes[*at..])),
            Spot::Many(item, at, count) => Cow::Owned(gathered(item, &self.bytes[*at..], *count)),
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
        self.made_as.spots[..self.made_as.fields].iter().map(|(field, spot)| (field, self.read(spot)))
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
            let written = default.and_then(|default| spot.written(&default).ok());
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
            let Spot::Many(_, _, count) = spot else {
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
                None if !self.open[field] || found.len() == *count => groups.extend(found),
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
            let written = record.made_as.spots[spot].1.written(&arguments[argument])?;
            record.write(written);
        }
        Ok(record)
    }
}

fn identical(left: &Value, right: &Value) -> bool {
    equal(left, right) && left.to_string() == right.to_string()
}

type Read = Result<Value, (usize, ErrorKind)>;

pub(crate) fn along(value: &Value, keys: &[&Value], step: usize) -> Read {
    let [key, rest @ ..] = keys else { return Ok(value.clone()) };
    let failed = |kind| (step, kind);
    match value {
        Value::Record(record) => into_record(&record.made_as, &record.values, &record.bytes, keys, step),
        Value::Vector(vector) => {
            let at = place(vector, key).map_err(failed)?;
            let bytes = vector.bytes(at).expect("a place is within its vector");
            into_item(vector.item(), &bytes, rest, step + 1)
        }
        _ => match lookup(value, key).map_err(failed)? {
            Some(held) => along(held, rest, step + 1),
            None => Err(failed(ErrorKind::NoKey(culprit(key)))),
        },
    }
}

fn into_record(made_as: &Type, values: &[Value], bytes: &[u8], keys: &[&Value], step: usize) -> Read {
    let (key, rest) = keys.split_first().expect("a record is gone into by a key");
    let spot = made_as.spot(key).ok_or_else(|| (step, ErrorKind::NoKey(culprit(key))))?;
    match spot {
        Spot::Value(at) => along(&values[*at], rest, step + 1),
        Spot::One(item, at) => into_item(item, &bytes[*at..], rest, step + 1),
        Spot::Many(item, at, count) => match rest {
            [Value::Integer(index), more @ ..] if usize::try_from(*index).is_ok_and(|index| index < *count) => {
                let index = usize::try_from(*index).unwrap_or_default();
                into_item(item, &bytes[at + index * item.bytes()..], more, step + 2)
            }
            _ => along(&gathered(item, &bytes[*at..], *count), rest, step + 1),
        },
    }
}

fn into_item(item: &Item, bytes: &[u8], keys: &[&Value], step: usize) -> Read {
    match item {
        Item::Record(made_as) if !keys.is_empty() => into_record(made_as, &[], bytes, keys, step),
        _ => along(&item.read(bytes), keys, step),
    }
}

fn gathered(item: &Item, bytes: &[u8], count: usize) -> Value {
    Value::Vector(Rc::new(Vector::of_bytes(item, &bytes[..count * item.bytes()])))
}

pub(crate) fn inlined<'a>(value: &'a Value, made_as: &Rc<Type>) -> Result<&'a Rc<Record>, ErrorKind> {
    match value {
        Value::Record(record) if record.is_a(made_as) => Ok(record),
        _ => Err(ErrorKind::NotA(made_as.shown().to_owned(), culprit(value))),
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
