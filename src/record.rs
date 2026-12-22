use std::borrow::Cow;
use std::mem;
use std::rc::Rc;

use crate::builtins::{equal, is_of, written_type};
use crate::error::Fault;
use crate::made::{Made, made};
use crate::mappings;
use crate::printer::{Culprit, culprit};
use crate::reader::DEPTH_LIMIT;
use crate::stepping;
use crate::value::{Pending, Symbol, Symbols, Value, dismantle, set_aside};
use crate::vector::{Element, Item, Vector, alike, of, position};
use crate::vm::passed;

pub(crate) const BYTES_LIMIT: usize = 1 << 20;

pub(crate) struct Field {
    pub(crate) name: Symbol,
    pub(crate) held: Held,
}

pub(crate) enum Held {
    Value(Option<Symbol>),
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
    Value(usize, Option<Symbol>),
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
    Many(usize, Box<Vector>),
}

#[derive(Clone)]
pub struct Record {
    pub(crate) made_as: Rc<Type>,
    pub(crate) values: Box<[Value]>,
    pub(crate) bytes: Box<[u8]>,
}

impl Type {
    pub(crate) fn new(name: Symbol, fields: &[Field]) -> Result<Self, Fault> {
        let (mut whole, mut parts) = (Vec::with_capacity(fields.len()), Vec::new());
        let mut made =
            Self { name, spots: Box::default(), fields: fields.len(), values: 0, bytes: 0, align: 1, depth: 1 };
        for field in fields {
            let spot = match &field.held {
                Held::Value(kind) => {
                    made.values += 1;
                    Spot::Value(made.values - 1, kind.clone())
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

    fn place(&mut self, item: &Item, count: usize) -> Result<usize, Fault> {
        let (align, depth) = match item {
            Item::Number(element) => (element.bytes(), 0),
            Item::Record(made_as) => (made_as.align, made_as.depth),
            Item::Any => unreachable!("a field packs no vector of any values"),
        };
        let at = self.bytes.next_multiple_of(align);
        self.bytes = count.saturating_mul(item.bytes()).saturating_add(at);
        (self.align, self.depth) = (self.align.max(align), self.depth.max(depth + 1));
        if self.depth > DEPTH_LIMIT || self.bytes > BYTES_LIMIT {
            return Err(Fault::RecordTooLarge(culprit(&self.name)));
        }
        Ok(at)
    }

    pub(crate) fn bytes(&self) -> usize {
        self.bytes
    }

    pub(crate) fn numbers(&self) -> Vec<(usize, Element)> {
        let mut found = Vec::new();
        let mut pending = vec![(self, 0)];
        while let Some((made_as, base)) = pending.pop() {
            for (_, spot) in &made_as.spots[..made_as.fields] {
                let (item, at, count) = match spot {
                    Spot::One(item, at) => (item, *at, 1),
                    Spot::Many(item, at, count, _) => (item, *at, *count),
                    Spot::Value(..) => continue,
                };
                for index in 0..count {
                    let place = base + at + index * item.bytes();
                    match item {
                        Item::Number(element) => found.push((place, *element)),
                        Item::Record(inner) => pending.push((&**inner, place)),
                        Item::Any => {}
                    }
                }
            }
        }
        found
    }

    pub(crate) fn is_of_numbers(&self) -> bool {
        self.values == 0 && self.bytes > 0
    }

    pub(crate) fn spot(&self, field: &Value) -> Option<&Spot> {
        let Value::Keyword(name) = field else { return None };
        self.spots.iter().find(|(field, _)| field == name).map(|(_, spot)| spot)
    }

    fn written(&self, field: &Value, value: &Value, symbols: &mut Symbols) -> Result<Written, Fault> {
        self.spot(field).ok_or_else(|| Fault::NoKey(culprit(field)))?.written(value, 0, symbols)
    }

    pub(crate) fn field_written(&self, field: usize, value: &Value, symbols: &mut Symbols) -> Result<Written, Fault> {
        let (name, spot) = &self.spots[field];
        spot.written(value, 0, symbols).map_err(|kind| in_field(kind, name))
    }

    pub(crate) fn reach(&self, keys: &[Value], value: &Value, symbols: &mut Symbols) -> Option<Result<Written, Fault>> {
        let (mut made_as, mut start) = (self, 0);
        let mut left = keys;
        loop {
            let [key, rest @ ..] = left else { return None };
            left = rest;
            let (item, at) = match made_as.spot(key)? {
                Spot::Value(..) if !left.is_empty() => return None,
                Spot::Many(item, at, count, _) if !left.is_empty() => {
                    let at = at + position(&left[0], *count).ok()? * item.bytes();
                    left = &left[1..];
                    if left.is_empty() {
                        let whole = matches!(value, Value::Vector(..));
                        return if whole { None } else { Some(item.written(value, start + at)) };
                    }
                    (item, at)
                }
                Spot::One(item, at) if !left.is_empty() => (item, *at),
                spot => return Some(spot.written(value, start, symbols)),
            };
            let Item::Record(inner) = item else { return None };
            (made_as, start) = (inner, start + at);
        }
    }
}

impl Whole {
    pub(crate) fn given(&self, arguments: &[Value]) -> Result<Option<Value>, Fault> {
        let mut parts = self.parts.iter().map(|part| (part, passed(arguments, part)));
        if let Some(value) = passed(arguments, &self.name) {
            if let Some((part, _)) = parts.find(|(_, given)| given.is_some()) {
                return Err(Fault::GivenTwice(keyword(part)));
            }
            let vector = whole(&value, &self.item, self.parts.len()).map_err(|kind| in_field(kind, &self.name))?;
            return Ok(Some(Value::vector(vector)));
        }
        let (given, missing): (Vec<_>, Vec<_>) = parts.partition(|(_, given)| given.is_some());
        match missing.first() {
            Some(_) if given.is_empty() || self.defaulted => Ok(None),
            Some((part, _)) => Err(Fault::NotGiven(keyword(part))),
            None => {
                let given = given.into_iter().filter_map(|(part, value)| Some((part, value?)));
                self.of_parts(given.collect()).map(Some)
            }
        }
    }

    pub(crate) fn default(&self, value: &Value) -> Result<Vector, Fault> {
        whole(value, &self.item, self.parts.len()).map_err(|kind| in_field(kind, &self.name))
    }

    #[expect(clippy::disallowed_methods, reason = "a record's defaults are one per field")]
    pub(crate) fn filled(&self, default: &Vector, arguments: &[Value]) -> Result<Value, Fault> {
        let part = |(value, part)| (part, passed(arguments, part).unwrap_or(value));
        self.of_parts(default.values().zip(&self.parts).map(part).collect())
    }

    fn of_parts(&self, parts: Vec<(&Symbol, Value)>) -> Result<Value, Fault> {
        for (part, value) in &parts {
            self.item.written(value, 0).map_err(|kind| in_field(kind, part))?;
        }
        let values: Vec<Value> = parts.into_iter().map(|(_, value)| value).collect();
        Vector::of(&self.item, &values).map(Value::vector)
    }
}

impl Spot {
    fn written(&self, value: &Value, start: usize, symbols: &mut Symbols) -> Result<Written, Fault> {
        match self {
            Self::Value(at, Some(kind)) if !is_of(value, kind, symbols) => {
                Err(Fault::NotA(culprit(written_type(kind, symbols)), culprit(value)))
            }
            Self::Value(at, _) => Ok(Written::Value(*at, value.clone())),
            Self::One(item, at) => item.written(value, start + at),
            Self::Many(item, at, count, _) => Ok(Written::Many(start + at, Box::new(whole(value, item, *count)?))),
        }
    }
}

impl Item {
    fn written(&self, value: &Value, at: usize) -> Result<Written, Fault> {
        Ok(match self {
            Self::Number(element) => Written::Number(at, element.write(value)?, element.bytes()),
            Self::Record(made_as) => Written::Record(at, Rc::clone(inlined(value, made_as)?)),
            Self::Any => unreachable!("a field packs no vector of any values"),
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
    pub(crate) fn new(
        made_as: &Rc<Type>,
        given: impl Iterator<Item = Value>,
        symbols: &mut Symbols,
    ) -> Result<Self, Fault> {
        let mut record = Self::empty(made_as);
        for (field, value) in given.enumerate() {
            record.write(made_as.field_written(field, &value, symbols)?);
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
            Spot::Value(at, _) => Cow::Borrowed(&self.values[*at]),
            Spot::One(item, at) => Cow::Owned(item.read(&self.bytes[*at..])),
            Spot::Many(item, at, count, _) => Cow::Owned(gathered(item, &self.bytes[*at..], *count)),
        }
    }

    pub(crate) fn clear(&mut self, field: &Value) {
        if let Some(&Spot::Value(at, _)) = Rc::clone(&self.made_as).spot(field) {
            self.values[at] = Value::Empty;
        }
    }

    pub(crate) fn has(&self, field: &Value) -> bool {
        self.made_as.spot(field).is_some()
    }

    pub(crate) fn get(&self, field: &Value) -> Result<Value, Fault> {
        match self.made_as.spot(field) {
            Some(&Spot::One(Item::Number(element), at)) => Ok(element.read(&self.bytes[at..])),
            Some(spot) => Ok(self.read(spot).into_owned()),
            None => Err(Fault::NoKey(culprit(field))),
        }
    }

    pub(crate) fn get_each(&self, fields: &[Value]) -> Result<Value, Fault> {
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

fn in_field(kind: Fault, field: &Symbol) -> Fault {
    Fault::InField(Box::new(kind), keyword(field))
}

pub(crate) enum Fallback {
    Required,
    Computed,
    Made(Value),
}

pub(crate) struct Constructor {
    pub(crate) base: Record,
    pub(crate) maker: Symbol,
    open: Box<[bool]>,
    required: bool,
}

#[derive(Clone)]
pub(crate) struct Plan {
    pub(crate) constructor: Rc<Constructor>,
    writes: Box<[(usize, usize)]>,
}

impl Constructor {
    pub(crate) fn new(
        made_as: &Rc<Type>,
        maker: Symbol,
        defaults: impl Iterator<Item = Option<Value>>,
        required: bool,
        symbols: &mut Symbols,
    ) -> Self {
        let mut base = Record::empty(made_as);
        let mut open = Vec::with_capacity(made_as.fields);
        for ((_, spot), default) in made_as.spots[..made_as.fields].iter().zip(defaults) {
            let written = default.and_then(|default| spot.written(&default, 0, symbols).ok());
            open.push(written.is_none());
            if let Some(written) = written {
                base.write(written);
            }
        }
        Self { base, maker, open: open.into(), required }
    }

    pub(crate) fn zero(&self) -> Fallback {
        match (self.required, self.open.contains(&true)) {
            (true, _) => Fallback::Required,
            (false, true) => Fallback::Computed,
            (false, false) => {
                made(Made::Record);
                Fallback::Made(Value::Record(Rc::new(self.base.clone())))
            }
        }
    }

    pub(crate) fn is(&self, other: &Self) -> bool {
        let (held, others) = (&self.base, &other.base);
        Rc::ptr_eq(&held.made_as, &others.made_as)
            && self.maker == other.maker
            && self.open == other.open
            && self.required == other.required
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
    pub(crate) fn made(&self, arguments: &[Value], symbols: &mut Symbols) -> Result<Record, Fault> {
        let mut record = self.constructor.base.clone();
        for &(argument, spot) in &self.writes {
            let written = record.made_as.field_written(spot, &arguments[argument], symbols)?;
            record.write(written);
        }
        Ok(record)
    }
}

fn identical(left: &Value, right: &Value) -> bool {
    equal(left, right).unwrap_or(false) && left.to_string() == right.to_string()
}

pub(crate) fn gathered(item: &Item, bytes: &[u8], count: usize) -> Value {
    Value::vector(Vector::of_bytes(item, &bytes[..count * item.bytes()]))
}

pub(crate) fn inlined<'a>(value: &'a Value, made_as: &Rc<Type>) -> Result<&'a Rc<Record>, Fault> {
    match value {
        Value::Record(record) if record.is_a(made_as) => Ok(record),
        _ => Err(Fault::NotA(culprit(&made_as.name), culprit(value))),
    }
}

fn whole(value: &Value, item: &Item, count: usize) -> Result<Vector, Fault> {
    let vector = of(value)?;
    if vector.length() != count {
        return Err(Fault::LengthsDiffer(count, vector.length()));
    }
    alike(&vector, item)
}

#[inline(never)]
pub(crate) fn put_field(
    record: &mut Rc<Record>,
    field: &Value,
    value: &Value,
    symbols: &mut Symbols,
) -> Result<(), Fault> {
    if let Some(&Spot::One(Item::Number(element), at)) = record.made_as.spot(field) {
        let bytes = element.write(value)?;
        put_number(&mut Rc::make_mut(record).bytes[at..], bytes, element.bytes());
        return Ok(());
    }
    let written = record.made_as.written(field, value, symbols)?;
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
pub(crate) fn put_fields(record: &mut Rc<Record>, tables: &[Value], symbols: &mut Symbols) -> Result<(), Fault> {
    let mut put = Vec::new();
    for table in tables {
        let table = mappings::of(table)?;
        for entry in stepping::entries(&table) {
            let (field, value) = entry?;
            put.push(record.made_as.written(field, value, symbols)?);
        }
    }
    let record = Rc::make_mut(record);
    for written in put {
        record.write(written);
    }
    Ok(())
}
