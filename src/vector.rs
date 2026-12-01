use std::borrow::Cow;
use std::iter;
use std::ops::Deref;
use std::rc::Rc;

use crate::bits::unsigned;
use crate::builtins::{equal_atoms, natural};
use crate::error::Fault;
use crate::numbers::{Precision, float, integer, number, precision, single, whole, word};
use crate::printer::{culprit, grouped};
use crate::record::{Record, Type, Written, inlined};
use crate::value::{Float, Float32, Symbols, Value};
use crate::walk::{advance, start};

const LEAF: usize = 8192;
const BITS: u32 = 5;
const BRANCHES: usize = 1 << BITS;

pub(crate) const ELEMENTS: [Element; 10] = [
    Element::Float,
    Element::Float32,
    Element::Int8,
    Element::Int16,
    Element::Int32,
    Element::Int64,
    Element::Uint8,
    Element::Uint16,
    Element::Uint32,
    Element::Uint64,
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Element {
    Float,
    Float32,
    Int8,
    Int16,
    Int32,
    Int64,
    Uint8,
    Uint16,
    Uint32,
    Uint64,
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) enum Item {
    Number(Element),
    Record(Rc<Type>),
}

pub(crate) enum Bytes<'a> {
    Number([u8; 8], usize),
    Record(&'a [u8]),
}

#[derive(Clone)]
pub struct Vector {
    item: Item,
    leaves: usize,
    height: u32,
    root: Option<Node>,
    tail: Vec<u8>,
}

#[derive(Clone)]
enum Node {
    Inner(Rc<Vec<Node>>),
    Leaf(Rc<[u8; LEAF]>),
}

impl Element {
    pub(crate) fn named(name: &str) -> Option<Self> {
        Some(match name {
            "float64" => Self::Float,
            "float32" => Self::Float32,
            "int8" => Self::Int8,
            "int16" => Self::Int16,
            "int32" => Self::Int32,
            "int64" => Self::Int64,
            "uint8" => Self::Uint8,
            "uint16" => Self::Uint16,
            "uint32" => Self::Uint32,
            "uint64" => Self::Uint64,
            _ => return None,
        })
    }

    pub(crate) fn of(keyword: &Value) -> Result<Self, Fault> {
        let named = match keyword {
            Value::Keyword(keyword) => Self::named(keyword.name()),
            _ => None,
        };
        named.ok_or_else(|| Fault::NotAVectorType(culprit(keyword)))
    }

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Float => "float64",
            Self::Float32 => "float32",
            Self::Int8 => "int8",
            Self::Int16 => "int16",
            Self::Int32 => "int32",
            Self::Int64 => "int64",
            Self::Uint8 => "uint8",
            Self::Uint16 => "uint16",
            Self::Uint32 => "uint32",
            Self::Uint64 => "uint64",
        }
    }

    pub(crate) fn precision(self) -> Precision {
        match self {
            Self::Float => Precision::Double,
            Self::Float32 => Precision::Single,
            _ => Precision::Exact,
        }
    }

    pub(crate) fn bytes(self) -> usize {
        match self {
            Self::Int8 | Self::Uint8 => 1,
            Self::Int16 | Self::Uint16 => 2,
            Self::Int32 | Self::Uint32 | Self::Float32 => 4,
            Self::Int64 | Self::Uint64 | Self::Float => 8,
        }
    }

    pub(crate) fn read(self, bytes: &[u8]) -> Value {
        match self {
            Self::Float => Value::Float(Float::new(f64::from_le_bytes(first(bytes)))),
            Self::Float32 => Value::Float32(Float32::new(f32::from_le_bytes(first(bytes)))),
            Self::Int8 => Value::Integer(i8::from_le_bytes(first(bytes)).into()),
            Self::Int16 => Value::Integer(i16::from_le_bytes(first(bytes)).into()),
            Self::Int32 => Value::Integer(i32::from_le_bytes(first(bytes)).into()),
            Self::Int64 => Value::Integer(i64::from_le_bytes(first(bytes))),
            Self::Uint8 => Value::Integer(u8::from_le_bytes(first(bytes)).into()),
            Self::Uint16 => Value::Integer(u16::from_le_bytes(first(bytes)).into()),
            Self::Uint32 => Value::Integer(u32::from_le_bytes(first(bytes)).into()),
            Self::Uint64 => unsigned(i64::from_le_bytes(first(bytes))),
        }
    }

    pub(crate) fn wrapped(self, value: &Value) -> Result<Value, Fault> {
        word(value).map(|word| self.read(&word.to_le_bytes()))
    }

    pub(crate) fn write(self, number: &Value) -> Result<[u8; 8], Fault> {
        if self == Self::Float {
            return Ok(Float::new(float(number)?).get().to_le_bytes());
        }
        if self == Self::Float32 {
            if let Value::Float(_) = number {
                return Err(Fault::NotA(":float32".to_owned(), culprit(number)));
            }
            let mut bytes = [0; 8];
            bytes[..4].copy_from_slice(&Float32::new(single(number)?).get().to_le_bytes());
            return Ok(bytes);
        }
        float(number)?;
        let word = self.word(integer(number)?);
        let word = word.ok_or_else(|| Fault::NoRoom(self.name(), culprit(number)))?;
        Ok(word.to_le_bytes())
    }

    fn word(self, integer: &Value) -> Option<i64> {
        match integer {
            Value::Integer(integer) => self.holds(*integer).then_some(*integer),
            Value::Big(integer) if self == Self::Uint64 => u64::try_from(&**integer).ok().map(u64::cast_signed),
            _ => None,
        }
    }

    fn holds(self, integer: i64) -> bool {
        match self {
            Self::Int8 => i8::try_from(integer).is_ok(),
            Self::Int16 => i16::try_from(integer).is_ok(),
            Self::Int32 => i32::try_from(integer).is_ok(),
            Self::Uint8 => u8::try_from(integer).is_ok(),
            Self::Uint16 => u16::try_from(integer).is_ok(),
            Self::Uint32 => u32::try_from(integer).is_ok(),
            Self::Uint64 => integer >= 0,
            Self::Int64 | Self::Float | Self::Float32 => true,
        }
    }
}

impl Item {
    pub(crate) fn of(name: &Value, symbols: &Symbols) -> Result<Self, Fault> {
        match name {
            Value::Symbol(name) => match symbols.type_named(name) {
                Some(made_as) if made_as.is_of_numbers() => Ok(Self::Record(Rc::clone(made_as))),
                Some(_) => Err(Fault::NotOfNumbers(culprit(name.name()))),
                None => Err(Fault::NotAVectorType(culprit(name.name()))),
            },
            _ => Element::of(name).map(Self::Number),
        }
    }

    pub(crate) fn bytes(&self) -> usize {
        match self {
            Self::Number(element) => element.bytes(),
            Self::Record(made_as) => made_as.bytes(),
        }
    }

    pub(crate) fn read(&self, bytes: &[u8]) -> Value {
        match self {
            Self::Number(element) => element.read(bytes),
            Self::Record(made_as) => Value::Record(Rc::new(Record::of_bytes(made_as, bytes))),
        }
    }

    pub(crate) fn write<'a>(&self, value: &'a Value) -> Result<Bytes<'a>, Fault> {
        match self {
            Self::Number(element) => Ok(Bytes::Number(element.write(value)?, element.bytes())),
            Self::Record(made_as) => Ok(Bytes::Record(&inlined(value, made_as)?.bytes)),
        }
    }
}

impl Deref for Bytes<'_> {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        match self {
            Self::Number(bytes, length) => &bytes[..*length],
            Self::Record(bytes) => bytes,
        }
    }
}

impl Vector {
    pub(crate) fn new(item: Item) -> Self {
        Self { item, leaves: 0, height: 0, root: None, tail: Vec::new() }
    }

    pub(crate) fn of<'a>(item: &Item, values: impl IntoIterator<Item = &'a Value>) -> Result<Self, Fault> {
        let mut vector = Self::new(item.clone());
        for value in values {
            vector.push(value)?;
        }
        Ok(vector)
    }

    pub(crate) fn of_bytes(item: &Item, bytes: &[u8]) -> Self {
        let mut vector = Self::new(item.clone());
        vector.extend(bytes);
        vector
    }

    pub(crate) fn of_floats(floats: &[f64]) -> Self {
        Self::packed(Element::Float, floats, |float| Float::new(float).get().to_le_bytes())
    }

    #[expect(clippy::cast_possible_truncation)]
    pub(crate) fn of_singles(floats: &[f64]) -> Self {
        Self::packed(Element::Float32, floats, |float| Float32::new(float as f32).get().to_le_bytes())
    }

    pub(crate) fn of_integers(element: Element, integers: &[i64]) -> Result<Self, Fault> {
        if let Some(&integer) = integers.iter().find(|&&integer| !element.holds(integer)) {
            return Err(Fault::NoRoom(element.name(), culprit(Value::Integer(integer))));
        }
        Ok(match element.bytes() {
            1 => Self::packed::<_, 1>(element, integers, |integer| first(&integer.to_le_bytes())),
            2 => Self::packed::<_, 2>(element, integers, |integer| first(&integer.to_le_bytes())),
            4 => Self::packed::<_, 4>(element, integers, |integer| first(&integer.to_le_bytes())),
            _ => Self::packed(element, integers, i64::to_le_bytes),
        })
    }

    fn packed<T: Copy, const N: usize>(element: Element, numbers: &[T], bytes: impl Fn(T) -> [u8; N]) -> Self {
        let packed = Self::of_chunks(element, numbers.len(), |index, chunk| {
            for (place, number) in chunk.as_chunks_mut().0.iter_mut().zip(&numbers[index * (LEAF / N)..]) {
                *place = bytes(*number);
            }
            true
        });
        packed.expect("numbers always pack")
    }

    pub(crate) fn of_chunks(
        element: Element,
        length: usize,
        mut fill: impl FnMut(usize, &mut [u8]) -> bool,
    ) -> Option<Self> {
        let bytes = length * element.bytes();
        let leaves = bytes.saturating_sub(1) / LEAF;
        let mut nodes = Vec::with_capacity(leaves);
        for index in 0..leaves {
            let mut leaf = zeros();
            fill(index, Rc::get_mut(&mut leaf).expect("a new leaf is held once")).then_some(())?;
            nodes.push(Node::Leaf(leaf));
        }
        let mut tail = vec![0; bytes - leaves * LEAF];
        fill(leaves, &mut tail).then_some(())?;
        Some(Self::rooted(Item::Number(element), nodes, tail))
    }

    pub(crate) fn repeated(item: Item, bytes: &[u8], count: usize) -> Option<Self> {
        let total = bytes.len().checked_mul(count)?;
        let leaves = total.saturating_sub(1) / LEAF;
        let mut nodes = Vec::new();
        nodes.try_reserve_exact(leaves).ok()?;
        let pattern: Vec<u8> = bytes.iter().copied().cycle().take(LEAF + bytes.len()).collect();
        let at = |index: usize| index * LEAF % bytes.len();
        for index in 0..leaves {
            let leaf: Rc<[u8]> = Rc::from(&pattern[at(index)..at(index) + LEAF]);
            nodes.push(Node::Leaf(leaf.try_into().expect("a leaf's worth of bytes")));
        }
        let tail = pattern[at(leaves)..at(leaves) + total - leaves * LEAF].to_vec();
        Some(Self::rooted(item, nodes, tail))
    }

    pub(crate) fn zeroed(element: Element, length: usize) -> Self {
        Self::of_chunks(element, length, |_, _| true).expect("zeros always fill")
    }

    pub(crate) fn leaves_mut(&mut self) -> Vec<&mut [u8]> {
        let mut leaves = Vec::with_capacity(self.leaves + 1);
        if let Some(root) = &mut self.root {
            root.leaves_mut(&mut leaves);
        }
        leaves.push(&mut self.tail[..]);
        leaves
    }

    fn rooted(item: Item, mut nodes: Vec<Node>, tail: Vec<u8>) -> Self {
        let (leaves, mut height) = (nodes.len(), 0);
        while nodes.len() > 1 {
            let mut below = nodes.into_iter().peekable();
            nodes = Vec::new();
            while below.peek().is_some() {
                nodes.push(Node::Inner(Rc::new(below.by_ref().take(BRANCHES).collect())));
            }
            height += 1;
        }
        Self { item, leaves, height, root: nodes.pop(), tail }
    }

    #[expect(clippy::cast_precision_loss)]
    pub(crate) fn floats(&self) -> Option<Vec<f64>> {
        Some(match self.element()? {
            Element::Float => self.decoded(f64::from_le_bytes),
            Element::Float32 => self.decoded(|bytes| f32::from_le_bytes(bytes).into()),
            Element::Int8 => self.decoded(|bytes| i8::from_le_bytes(bytes).into()),
            Element::Int16 => self.decoded(|bytes| i16::from_le_bytes(bytes).into()),
            Element::Int32 => self.decoded(|bytes| i32::from_le_bytes(bytes).into()),
            Element::Int64 => self.decoded(|bytes| i64::from_le_bytes(bytes) as f64),
            Element::Uint8 => self.decoded(|bytes| u8::from_le_bytes(bytes).into()),
            Element::Uint16 => self.decoded(|bytes| u16::from_le_bytes(bytes).into()),
            Element::Uint32 => self.decoded(|bytes| u32::from_le_bytes(bytes).into()),
            Element::Uint64 => self.decoded(|bytes| u64::from_le_bytes(bytes) as f64),
        })
    }

    pub(crate) fn integers(&self) -> Option<Vec<i64>> {
        Some(match self.element()? {
            Element::Int8 => self.decoded(|bytes| i8::from_le_bytes(bytes).into()),
            Element::Int16 => self.decoded(|bytes| i16::from_le_bytes(bytes).into()),
            Element::Int32 => self.decoded(|bytes| i32::from_le_bytes(bytes).into()),
            Element::Int64 => self.decoded(i64::from_le_bytes),
            Element::Uint8 => self.decoded(|bytes| u8::from_le_bytes(bytes).into()),
            Element::Uint16 => self.decoded(|bytes| u16::from_le_bytes(bytes).into()),
            Element::Uint32 => self.decoded(|bytes| u32::from_le_bytes(bytes).into()),
            Element::Uint64 => {
                Some(self.decoded(i64::from_le_bytes)).filter(|words| words.iter().all(|&word| word >= 0))?
            }
            Element::Float | Element::Float32 => return None,
        })
    }

    #[expect(clippy::cast_precision_loss)]
    pub(crate) fn singles(&self) -> Option<Vec<f32>> {
        Some(match self.element()? {
            Element::Float => return None,
            Element::Float32 => self.decoded(f32::from_le_bytes),
            Element::Int8 => self.decoded(|bytes| i8::from_le_bytes(bytes).into()),
            Element::Int16 => self.decoded(|bytes| i16::from_le_bytes(bytes).into()),
            Element::Int32 => self.decoded(|bytes| i32::from_le_bytes(bytes) as f32),
            Element::Int64 => self.decoded(|bytes| i64::from_le_bytes(bytes) as f32),
            Element::Uint8 => self.decoded(|bytes| u8::from_le_bytes(bytes).into()),
            Element::Uint16 => self.decoded(|bytes| u16::from_le_bytes(bytes).into()),
            Element::Uint32 => self.decoded(|bytes| u32::from_le_bytes(bytes) as f32),
            Element::Uint64 => self.decoded(|bytes| u64::from_le_bytes(bytes) as f32),
        })
    }

    fn decoded<T, const N: usize>(&self, number: impl Fn([u8; N]) -> T) -> Vec<T> {
        let mut numbers = Vec::with_capacity(self.length());
        for chunk in self.chunks() {
            numbers.extend(chunk.as_chunks().0.iter().map(|&bytes| number(bytes)));
        }
        numbers
    }

    pub(crate) fn item(&self) -> &Item {
        &self.item
    }

    pub(crate) fn element(&self) -> Option<Element> {
        match self.item {
            Item::Number(element) => Some(element),
            Item::Record(_) => None,
        }
    }

    pub(crate) fn length(&self) -> usize {
        (self.leaves * LEAF + self.tail.len()) / self.item.bytes()
    }

    pub(crate) fn get(&self, at: usize) -> Option<Value> {
        match &self.item {
            Item::Number(element) => {
                let bytes = element.bytes();
                self.within(at.checked_mul(bytes)?, bytes).map(|bytes| element.read(bytes))
            }
            Item::Record(_) => self.bytes(at).map(|bytes| self.item.read(&bytes)),
        }
    }

    pub(crate) fn push(&mut self, value: &Value) -> Result<(), Fault> {
        match self.item {
            Item::Number(element) => self.add(&element.write(value)?[..element.bytes()]),
            Item::Record(_) => self.add(&self.item.write(value)?),
        }
        Ok(())
    }

    pub(crate) fn sliced(&self, from: usize, to: usize) -> Self {
        let mut vector = Self::new(self.item.clone());
        vector.take(self, from, to);
        vector
    }

    pub(crate) fn append(&mut self, other: &Self) {
        self.take(other, 0, other.length());
    }

    fn take(&mut self, other: &Self, from: usize, to: usize) {
        let size = self.item.bytes();
        let (mut at, end) = (from * size, to * size);
        while at < end {
            let (index, place) = (at / LEAF, at % LEAF);
            let next = end.min((index + 1) * LEAF);
            if place == 0 && next - at == LEAF && next < end && self.tail.len().is_multiple_of(LEAF) {
                self.flush();
                self.grow(Node::Leaf(Rc::clone(other.leaf(index).expect("a whole chunk before another is a leaf"))));
            } else {
                self.extend(&other.chunk(index)[place..place + next - at]);
            }
            at = next;
        }
    }

    fn extend(&mut self, mut bytes: &[u8]) {
        while !bytes.is_empty() {
            self.flush();
            let (now, left) = bytes.split_at(bytes.len().min(LEAF - self.tail.len()));
            self.tail.extend_from_slice(now);
            bytes = left;
        }
    }

    fn put(&mut self, mut start: usize, mut bytes: &[u8]) {
        while !bytes.is_empty() {
            let (index, place) = (start / LEAF, start % LEAF);
            let chunk = match &mut self.root {
                Some(root) if index < self.leaves => root.chunk(self.height * BITS, index),
                _ => &mut self.tail[..],
            };
            let (now, left) = bytes.split_at(bytes.len().min(chunk.len() - place));
            chunk[place..place + now.len()].copy_from_slice(now);
            (start, bytes) = (start + now.len(), left);
        }
    }

    pub(crate) fn write(&mut self, at: usize, written: &Written) {
        let start = at * self.item.bytes();
        written.each(|at, bytes| self.put(start + at, bytes));
    }

    fn put_all(&mut self, at: usize, other: &Self) {
        let mut start = at * self.item.bytes();
        for chunk in other.chunks() {
            self.put(start, chunk);
            start += chunk.len();
        }
    }

    pub(crate) fn picked(&self, places: impl IntoIterator<Item = usize>) -> Self {
        let mut vector = Self::new(self.item.clone());
        for bytes in places.into_iter().map_while(|at| self.bytes(at)) {
            vector.add(&bytes);
        }
        vector
    }

    pub(crate) fn values(&self) -> impl Iterator<Item = Value> {
        let (chunks, records) = match self.item {
            Item::Number(_) => (self.leaves + 1, 0),
            Item::Record(_) => (0, self.length()),
        };
        let element = self.element().unwrap_or(Element::Int8);
        let numbers =
            move |chunk| self.chunk(chunk).chunks_exact(element.bytes()).map(move |bytes| element.read(bytes));
        (0..chunks).flat_map(numbers).chain((0..records).map_while(|at| self.get(at)))
    }

    pub(crate) fn equals(&self, other: &Self) -> bool {
        if self.item == other.item {
            return self.leaves == other.leaves && self.chunks().eq(other.chunks());
        }
        self.length() == other.length()
            && self.values().zip(other.values()).all(|(left, right)| equal_atoms(&left, &right))
    }

    pub(crate) fn bytes(&self, at: usize) -> Option<Cow<'_, [u8]>> {
        let bytes = self.item.bytes();
        let start = at.checked_mul(bytes)?;
        if start.checked_add(bytes)? > self.leaves * LEAF + self.tail.len() {
            return None;
        }
        if let Some(bytes) = self.within(start, bytes) {
            return Some(Cow::Borrowed(bytes));
        }
        let mut held = Vec::with_capacity(bytes);
        while held.len() < bytes {
            let next = start + held.len();
            let chunk = &self.chunk(next / LEAF)[next % LEAF..];
            held.extend_from_slice(&chunk[..chunk.len().min(bytes - held.len())]);
        }
        Some(Cow::Owned(held))
    }

    fn within(&self, start: usize, bytes: usize) -> Option<&[u8]> {
        let chunk = if start / LEAF > self.leaves { None } else { Some(self.chunk(start / LEAF)) };
        chunk?.get(start % LEAF..start % LEAF + bytes)
    }

    pub(crate) fn chunks(&self) -> impl Iterator<Item = &[u8]> {
        (0..=self.leaves).map(|index| self.chunk(index))
    }

    pub(crate) fn chunk(&self, index: usize) -> &[u8] {
        self.leaf(index).map_or(&self.tail, |leaf| &leaf[..])
    }

    fn leaf(&self, index: usize) -> Option<&Rc<[u8; LEAF]>> {
        let (mut node, mut shift) = (self.root.as_ref().filter(|_| index < self.leaves)?, self.height * BITS);
        loop {
            match node {
                Node::Leaf(bytes) => return Some(bytes),
                Node::Inner(nodes) => {
                    shift -= BITS;
                    node = &nodes[(index >> shift) % BRANCHES];
                }
            }
        }
    }

    pub(crate) fn add(&mut self, bytes: &[u8]) {
        self.flush();
        match bytes.as_array::<8>() {
            Some(bytes) => self.tail.extend_from_slice(bytes),
            None if bytes.len() > LEAF - self.tail.len() => self.extend(bytes),
            None => self.tail.extend_from_slice(bytes),
        }
    }

    fn flush(&mut self) {
        if let Ok(full) = <[u8; LEAF]>::try_from(self.tail.as_slice()) {
            self.tail.clear();
            self.grow(Node::Leaf(Rc::new(full)));
        }
    }

    fn grow(&mut self, leaf: Node) {
        let index = self.leaves;
        self.leaves += 1;
        let Some(root) = &mut self.root else {
            self.root = Some(leaf);
            return;
        };
        if index == 1 << (self.height * BITS) {
            *root = Node::Inner(Rc::new(vec![root.clone()]));
            self.height += 1;
        }
        root.grow(leaf, self.height * BITS, index);
    }
}

impl Node {
    fn leaves_mut<'a>(&'a mut self, leaves: &mut Vec<&'a mut [u8]>) {
        match self {
            Self::Leaf(bytes) => {
                if Rc::get_mut(bytes).is_none() {
                    *bytes = zeros();
                }
                leaves.push(&mut Rc::get_mut(bytes).expect("a leaf no other vector holds")[..]);
            }
            Self::Inner(nodes) => Rc::make_mut(nodes).iter_mut().for_each(|node| node.leaves_mut(leaves)),
        }
    }

    fn chunk(&mut self, shift: u32, index: usize) -> &mut [u8] {
        match self {
            Self::Leaf(bytes) => &mut Rc::make_mut(bytes)[..],
            Self::Inner(nodes) => {
                let shift = shift - BITS;
                Rc::make_mut(nodes)[(index >> shift) % BRANCHES].chunk(shift, index)
            }
        }
    }

    fn grow(&mut self, leaf: Self, shift: u32, index: usize) {
        let Self::Inner(nodes) = self else { unreachable!("a leaf is whole") };
        let nodes = Rc::make_mut(nodes);
        let shift = shift - BITS;
        match nodes.get_mut((index >> shift) % BRANCHES) {
            Some(node) => node.grow(leaf, shift, index),
            None => nodes.push((0..shift / BITS).fold(leaf, |node, _| Self::Inner(Rc::new(vec![node])))),
        }
    }
}

pub(crate) fn literal(parts: &[Value]) -> Option<Result<Vector, (usize, Fault)>> {
    let typed = usize::from(matches!(parts, [Value::Keyword(_), ..]));
    let (element, numbers) = parts.split_at(typed);
    numbers.iter().all(|part| number(part).is_some()).then(|| {
        let element = element.first().map(Element::of).transpose().map_err(|kind| (0, kind))?;
        read(element, numbers).map_err(|(at, kind)| (at + typed, kind))
    })
}

pub(crate) fn made(element: &Value, elements: &[Value]) -> Result<Value, Fault> {
    let typed = if matches!(element, Value::False) { None } else { Some(Element::of(element)?) };
    if let (None, [Value::Record(first), ..]) = (typed, elements) {
        return records(&first.made_as, elements);
    }
    if let Some(other) = elements.iter().find(|value| number(value).is_none()) {
        return Err(match (typed, other) {
            (None, Value::Record(_)) => Fault::Mixed(culprit(other)),
            (None, _) if number(&elements[0]).is_none() => Fault::NotANumberOrRecord(culprit(other)),
            _ => Fault::NotANumber(culprit(other)),
        });
    }
    read(typed, elements).map(|vector| Value::Vector(Rc::new(vector))).map_err(|(_, kind)| kind)
}

fn records(made_as: &Rc<Type>, records: &[Value]) -> Result<Value, Fault> {
    if !made_as.is_of_numbers() {
        return Err(Fault::NotOfNumbers(culprit(made_as.name.name())));
    }
    if let Some(other) = records.iter().find(|record| inlined(record, made_as).is_err()) {
        return Err(Fault::Mixed(culprit(other)));
    }
    Vector::of(&Item::Record(Rc::clone(made_as)), records).map(|vector| Value::Vector(Rc::new(vector)))
}

fn read(element: Option<Element>, numbers: &[Value]) -> Result<Vector, (usize, Fault)> {
    let kind = numbers.first().map_or(Precision::Exact, precision);
    let of_first = match kind {
        Precision::Double => Element::Float,
        Precision::Single => Element::Float32,
        Precision::Exact => Element::Int64,
    };
    let mut vector = Vector::new(Item::Number(element.unwrap_or(of_first)));
    for (at, value) in numbers.iter().enumerate() {
        let mixed = match number(value) {
            Some(_) => precision(value) != kind,
            None => kind == Precision::Exact,
        };
        if element.is_none() && mixed {
            return Err((at, Fault::Mixed(culprit(value))));
        }
        vector.push(value).map_err(|kind| (at, kind))?;
    }
    Ok(vector)
}

pub(crate) fn vector(name: &Value, series: &Value, symbols: &Symbols) -> Result<Value, Fault> {
    let item = Item::of(name, symbols)?;
    if let Value::Vector(vector) = series
        && vector.item == item
    {
        return Ok(series.clone());
    }
    let mut place = start(series.clone())?;
    let mut vector = Vector::new(item);
    while let Some(item) = advance(&mut place) {
        vector.push(&item)?;
    }
    Ok(Value::Vector(Rc::new(vector)))
}

pub(crate) fn filled(name: &Value, count: &Value, value: &Value, symbols: &Symbols) -> Result<Value, Fault> {
    let item = Item::of(name, symbols)?;
    let count = natural(count)?;
    let bytes = item.write(value)?;
    let vector = Vector::repeated(item, &bytes, count).ok_or(Fault::VectorTooLong)?;
    Ok(Value::Vector(Rc::new(vector)))
}

pub(crate) fn of_records(name: &Value, records: &[Value], symbols: &Symbols) -> Result<Value, Fault> {
    let mut vector = Vector::new(Item::of(name, symbols)?);
    for record in records {
        vector.push(record)?;
    }
    Ok(Value::Vector(Rc::new(vector)))
}

fn within(index: &Value, length: usize) -> Result<Option<usize>, Fault> {
    Ok(usize::try_from(whole(index)?).ok().filter(|&at| at < length))
}

pub(crate) fn position(index: &Value, length: usize) -> Result<usize, Fault> {
    within(index, length)?.ok_or_else(|| Fault::NoElement(culprit(index)))
}

pub(crate) fn place(vector: &Vector, index: &Value) -> Result<usize, Fault> {
    position(index, vector.length())
}

pub(crate) fn has_place(vector: &Vector, index: &Value) -> Result<bool, Fault> {
    within(index, vector.length()).map(|place| place.is_some())
}

pub(crate) fn element(vector: &Vector, index: &Value) -> Result<Value, Fault> {
    let place = place(vector, index)?;
    Ok(vector.get(place).expect("a place is within its vector"))
}

pub(crate) fn put_element(vector: &mut Rc<Vector>, index: &Value, value: &Value) -> Result<(), Fault> {
    if let Value::Vector(other) = value {
        let other = alike(other, &vector.item)?;
        return put_elements(vector, index, &other);
    }
    let place = place(vector, index)?;
    let bytes = vector.item.write(value)?;
    let start = place * vector.item.bytes();
    Rc::make_mut(vector).put(start, &bytes);
    Ok(())
}

fn put_elements(vector: &mut Rc<Vector>, index: &Value, other: &Vector) -> Result<(), Fault> {
    let length = vector.length();
    let start = usize::try_from(whole(index)?).ok().filter(|&start| start <= length);
    let start = start.ok_or_else(|| Fault::NoElement(culprit(index)))?;
    if other.length() > length - start {
        return Err(Fault::NoElement(culprit(grouped(length))));
    }
    Rc::make_mut(vector).put_all(start, other);
    Ok(())
}

pub(crate) fn alike(other: &Rc<Vector>, item: &Item) -> Result<Rc<Vector>, Fault> {
    if other.item == *item {
        return Ok(Rc::clone(other));
    }
    let mut made = Vector::new(item.clone());
    other.values().try_for_each(|value| made.push(&value))?;
    Ok(Rc::new(made))
}

pub(crate) fn of(value: &Value) -> Result<&Rc<Vector>, Fault> {
    match value {
        Value::Vector(vector) => Ok(vector),
        _ => Err(Fault::NotAVector(culprit(value))),
    }
}

fn zeros() -> Rc<[u8; LEAF]> {
    let zeros: Rc<[u8]> = iter::repeat_n(0, LEAF).collect();
    zeros.try_into().expect("a leaf's worth of bytes")
}

fn first<const N: usize>(bytes: &[u8]) -> [u8; N] {
    *bytes.first_chunk().expect("an element has its bytes")
}

#[cfg(test)]
mod tests {
    use super::{Element, Item, LEAF, Vector};
    use crate::value::Value;

    #[test]
    fn a_vector_holds_what_was_added_and_its_copies_keep_what_they_held() {
        let (mut vector, mut copies) = (Vector::new(Item::Number(Element::Float)), Vec::new());
        let at = |at: usize| Value::Integer((at % 251) as i64);
        for length in 0..=40_000 {
            if length % 8000 == 0 {
                copies.push((length, vector.clone()));
            }
            vector.push(&at(length)).unwrap();
        }
        for (length, vector) in copies {
            assert_eq!(vector.length(), length);
            assert!(vector.get(length).is_none());
            let other = Vector::of(&Item::Number(Element::Uint8), &(0..length).map(at).collect::<Vec<_>>()).unwrap();
            assert!(vector.equals(&other));
        }
    }

    #[test]
    fn a_vector_packed_at_once_is_the_one_built_by_adding() {
        for element in [Element::Int8, Element::Uint16, Element::Int32, Element::Int64, Element::Uint64] {
            let per = LEAF / element.bytes();
            for length in [0, 1, per - 1, per, per + 1, 2 * per, 2 * per + 1, 32 * per, 32 * per + 1, 33 * per + 1] {
                let numbers: Vec<i64> = (0..length as i64).map(|at| at % 100).collect();
                let values: Vec<Value> = numbers.iter().copied().map(Value::Integer).collect();
                let mut packed = Vector::of_integers(element, &numbers).unwrap();
                let mut added = Vector::of(&Item::Number(element), &values).unwrap();
                assert!(packed.equals(&added) && packed.integers().unwrap() == numbers, "{length}");
                for vector in [&mut packed, &mut added] {
                    vector.push(&Value::Integer(7)).unwrap();
                }
                assert!(packed.equals(&added), "{length}");
            }
        }
        assert!(Vector::of_integers(Element::Uint8, &[1, 256]).is_err());
    }

    #[test]
    fn vectors_sliced_appended_and_put_hold_what_lists_of_their_numbers_would() {
        let mut random = 1_u64;
        let mut below = |limit: usize| {
            random = random.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (random >> 33) as usize % limit
        };
        for element in [Element::Uint8, Element::Int32, Element::Int64] {
            let per = LEAF / element.bytes();
            let mut held: Vec<(Vector, Vec<i64>)> = Vec::new();
            for length in [0, 1, per / 4 + 1, 2 * per, 3 * per + 7] {
                let numbers: Vec<i64> = (0..length as i64).map(|at| (at * 7) % 120).collect();
                held.push((Vector::of_integers(element, &numbers).unwrap(), numbers));
            }
            for _ in 0..600 {
                let (vector, numbers) = held[below(held.len())].clone();
                let (other, others) = held[below(held.len())].clone();
                let (mut made, mut model) = (vector.clone(), numbers.clone());
                let from = if below(2) == 0 { below(numbers.len() + 1) } else { below(numbers.len() / per + 1) * per };
                let from = from.min(numbers.len());
                match below(3) {
                    0 => {
                        let to = from + below(numbers.len() - from + 1);
                        (made, model) = (vector.sliced(from, to), numbers[from..to].to_vec());
                    }
                    1 if numbers.len() + others.len() < 8 * per => {
                        made.append(&other);
                        model.extend(&others);
                    }
                    _ => {
                        let count = others.len().min(numbers.len() - from);
                        made.put_all(from, &other.sliced(0, count));
                        model[from..from + count].copy_from_slice(&others[..count]);
                    }
                }
                assert_eq!(made.integers().unwrap(), model);
                assert!(made.equals(&Vector::of_integers(element, &model).unwrap()));
                assert!(vector.integers().unwrap() == numbers && other.integers().unwrap() == others);
                let place = below(40);
                if place < held.len() { held[place] = (made, model) } else { held.push((made, model)) }
            }
        }
    }
}
