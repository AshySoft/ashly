use std::borrow::Cow;
use std::ops::Deref;
use std::rc::Rc;
use std::{iter, mem};

use crate::analyzer::items;
use crate::bits::unsigned;
use crate::budget;
use crate::builtins::{equal, natural};
use crate::error::{Fault, Position};
use crate::made::{self, Made};
use crate::numbers::{Precision, float, integer, number, precision, single, whole, word};
use crate::printer::{culprit, grouped};
use crate::record::{Record, Type, Written, inlined};
use crate::stamps::{Stamped, View};
use crate::value::{Float, Float32, Pending, Symbols, Value, dismantle, set_aside};

const LEAF: usize = 8192;
pub(crate) const SLOTS: usize = 32;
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

pub(crate) const ANY: &str = "any";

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
    Any,
}

pub(crate) enum Bytes<'a> {
    Number([u8; 8], usize),
    Record(&'a [u8]),
}

#[derive(Clone)]
pub struct Vector {
    item: Item,
    store: Store,
    pub(crate) position: Option<Position>,
}

#[derive(Clone)]
enum Store {
    Bytes(Tree<u8, LEAF>),
    Values(Tree<Value, SLOTS>),
}

#[derive(Clone)]
struct Tree<T, const N: usize> {
    leaves: usize,
    height: u32,
    root: Option<Node<T, N>>,
    tail: Vec<T>,
}

pub(crate) enum Node<T, const N: usize> {
    Inner(Rc<Vec<Node<T, N>>>),
    Leaf(Rc<[T; N]>),
}

pub(crate) trait Unit: Clone + Sized {
    fn full<const N: usize>(tail: &mut Vec<Self>) -> Rc<[Self; N]>;
}

impl Unit for u8 {
    fn full<const N: usize>(tail: &mut Vec<Self>) -> Rc<[Self; N]> {
        let full = <[u8; N]>::try_from(tail.as_slice()).expect("a full tail is a leaf");
        tail.clear();
        Rc::new(full)
    }
}

impl Unit for Value {
    fn full<const N: usize>(tail: &mut Vec<Self>) -> Rc<[Self; N]> {
        let full: Box<[Value; N]> =
            mem::replace(tail, Vec::with_capacity(N)).into_boxed_slice().try_into().expect("a full tail is a leaf");
        Rc::from(full)
    }
}

impl<T, const N: usize> Clone for Node<T, N> {
    fn clone(&self) -> Self {
        match self {
            Self::Inner(nodes) => Self::Inner(Rc::clone(nodes)),
            Self::Leaf(leaf) => Self::Leaf(Rc::clone(leaf)),
        }
    }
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
                return Err(Fault::NotA(culprit(":float32"), culprit(number)));
            }
            let mut bytes = [0; 8];
            bytes[..4].copy_from_slice(&Float32::new(single(number)?).get().to_le_bytes());
            return Ok(bytes);
        }
        if let Value::Integer(integer) = number
            && self.holds(*integer)
        {
            return Ok(integer.to_le_bytes());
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
                Some(_) => Err(Fault::NotOfNumbers(culprit(name))),
                None => Err(Fault::NotAVectorType(culprit(name))),
            },
            Value::Keyword(keyword) if keyword.name() == ANY => Ok(Self::Any),
            _ => Element::of(name).map(Self::Number),
        }
    }

    pub(crate) fn bytes(&self) -> usize {
        match self {
            Self::Number(element) => element.bytes(),
            Self::Record(made_as) => made_as.bytes(),
            Self::Any => unreachable!("a vector of any values packs nothing"),
        }
    }

    pub(crate) fn read(&self, bytes: &[u8]) -> Value {
        match self {
            Self::Number(element) => element.read(bytes),
            Self::Record(made_as) => {
                made::made(Made::Record);
                Value::Record(Rc::new(Record::of_bytes(made_as, bytes)))
            }
            Self::Any => unreachable!("a vector of any values packs nothing"),
        }
    }

    pub(crate) fn write<'a>(&self, value: &'a Value) -> Result<Bytes<'a>, Fault> {
        match self {
            Self::Number(element) => Ok(Bytes::Number(element.write(value)?, element.bytes())),
            Self::Record(made_as) => Ok(Bytes::Record(&inlined(value, made_as)?.bytes)),
            Self::Any => unreachable!("a vector of any values packs nothing"),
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

impl<T: Unit, const N: usize> Tree<T, N> {
    fn new() -> Self {
        Self { leaves: 0, height: 0, root: None, tail: Vec::new() }
    }

    fn units(&self) -> usize {
        self.leaves * N + self.tail.len()
    }

    fn cut_tail(&mut self, units: usize) -> bool {
        let Some(kept) = units.checked_sub(self.leaves * N) else { return false };
        self.tail.truncate(kept);
        true
    }

    fn rooted(mut nodes: Vec<Node<T, N>>, tail: Vec<T>) -> Self {
        let (leaves, mut height) = (nodes.len(), 0);
        while nodes.len() > 1 {
            let mut below = nodes.into_iter().peekable();
            nodes = Vec::new();
            while below.peek().is_some() {
                nodes.push(Node::Inner(Rc::new(below.by_ref().take(BRANCHES).collect())));
            }
            height += 1;
        }
        Self { leaves, height, root: nodes.pop(), tail }
    }

    fn take(&mut self, other: &Self, from: usize, to: usize) {
        let mut at = from;
        while at < to {
            let (index, place) = (at / N, at % N);
            let next = to.min((index + 1) * N);
            if place == 0 && next - at == N && next < to && self.tail.len().is_multiple_of(N) {
                self.flush();
                self.grow(Node::Leaf(Rc::clone(other.leaf(index).expect("a whole chunk before another is a leaf"))));
            } else {
                self.extend(&other.chunk(index)[place..place + next - at]);
            }
            at = next;
        }
    }

    fn extend(&mut self, mut units: &[T]) {
        while !units.is_empty() {
            self.flush();
            let (now, left) = units.split_at(units.len().min(N - self.tail.len()));
            self.tail.extend_from_slice(now);
            units = left;
        }
    }

    fn push(&mut self, unit: T) {
        self.flush();
        self.tail.push(unit);
    }

    fn put(&mut self, mut start: usize, mut units: &[T]) {
        while !units.is_empty() {
            let (index, place) = (start / N, start % N);
            let chunk = match &mut self.root {
                Some(root) if index < self.leaves => root.chunk(self.height * BITS, index),
                _ => &mut self.tail[..],
            };
            let (now, left) = units.split_at(units.len().min(chunk.len() - place));
            chunk[place..place + now.len()].clone_from_slice(now);
            (start, units) = (start + now.len(), left);
        }
    }

    fn unit_mut(&mut self, at: usize) -> &mut T {
        let (index, place) = (at / N, at % N);
        match &mut self.root {
            Some(root) if index < self.leaves => &mut root.chunk(self.height * BITS, index)[place],
            _ => &mut self.tail[place],
        }
    }

    fn within(&self, start: usize, length: usize) -> Option<&[T]> {
        let chunk = if start / N > self.leaves { None } else { Some(self.chunk(start / N)) };
        chunk?.get(start % N..start % N + length)
    }

    fn chunks(&self) -> impl DoubleEndedIterator<Item = &[T]> {
        (0..=self.leaves).map(|index| self.chunk(index))
    }

    fn chunk(&self, index: usize) -> &[T] {
        self.leaf(index).map_or(&self.tail, |leaf| &leaf[..])
    }

    fn leaf(&self, index: usize) -> Option<&Rc<[T; N]>> {
        let (mut node, mut shift) = (self.root.as_ref().filter(|_| index < self.leaves)?, self.height * BITS);
        loop {
            match node {
                Node::Leaf(units) => return Some(units),
                Node::Inner(nodes) => {
                    shift -= BITS;
                    node = &nodes[(index >> shift) % BRANCHES];
                }
            }
        }
    }

    fn flush(&mut self) {
        if self.tail.len() == N {
            let full = T::full(&mut self.tail);
            self.grow(Node::Leaf(full));
        }
    }

    fn grow(&mut self, leaf: Node<T, N>) {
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

impl Tree<u8, LEAF> {
    fn add(&mut self, bytes: &[u8]) {
        self.flush();
        match bytes.as_array::<8>() {
            Some(bytes) => self.tail.extend_from_slice(bytes),
            None if bytes.len() > LEAF - self.tail.len() => self.extend(bytes),
            None => self.tail.extend_from_slice(bytes),
        }
    }

    fn leaves_mut(&mut self) -> Vec<&mut [u8]> {
        let mut leaves = Vec::with_capacity(self.leaves + 1);
        if let Some(root) = &mut self.root {
            root.leaves_mut(&mut leaves);
        }
        leaves.push(&mut self.tail[..]);
        leaves
    }
}

impl<T: Unit, const N: usize> Node<T, N> {
    fn chunk(&mut self, shift: u32, index: usize) -> &mut [T] {
        match self {
            Self::Leaf(units) => &mut Rc::make_mut(units)[..],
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

impl Node<u8, LEAF> {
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
}

impl Vector {
    pub(crate) fn new(item: Item) -> Self {
        let store = match item {
            Item::Any => Store::Values(Tree::new()),
            Item::Number(_) | Item::Record(_) => Store::Bytes(Tree::new()),
        };
        Self { item, store, position: None }
    }

    fn packed(item: Item, tree: Tree<u8, LEAF>) -> Self {
        Self { item, store: Store::Bytes(tree), position: None }
    }

    pub(crate) fn of<'a>(item: &Item, values: impl IntoIterator<Item = &'a Value>) -> Result<Self, Fault> {
        let mut vector = Self::new(item.clone());
        for value in values {
            vector.push(value)?;
        }
        Ok(vector)
    }

    pub(crate) fn of_any(values: impl IntoIterator<Item = Value>) -> Self {
        let mut tree = Tree::new();
        for value in values {
            tree.push(value);
        }
        Self { item: Item::Any, store: Store::Values(tree), position: None }
    }

    pub(crate) fn of_bytes(item: &Item, bytes: &[u8]) -> Self {
        let mut tree = Tree::new();
        tree.extend(bytes);
        Self::packed(item.clone(), tree)
    }

    pub(crate) fn of_floats(floats: &[f64]) -> Self {
        Self::packed_numbers(Element::Float, floats, |float| Float::new(float).get().to_le_bytes())
    }

    #[expect(clippy::cast_possible_truncation)]
    pub(crate) fn of_singles(floats: &[f64]) -> Self {
        Self::packed_numbers(Element::Float32, floats, |float| Float32::new(float as f32).get().to_le_bytes())
    }

    pub(crate) fn of_integers(element: Element, integers: &[i64]) -> Result<Self, Fault> {
        if let Some(&integer) = integers.iter().find(|&&integer| !element.holds(integer)) {
            return Err(Fault::NoRoom(element.name(), culprit(Value::Integer(integer))));
        }
        Ok(match element.bytes() {
            1 => Self::packed_numbers::<_, 1>(element, integers, |integer| first(&integer.to_le_bytes())),
            2 => Self::packed_numbers::<_, 2>(element, integers, |integer| first(&integer.to_le_bytes())),
            4 => Self::packed_numbers::<_, 4>(element, integers, |integer| first(&integer.to_le_bytes())),
            _ => Self::packed_numbers(element, integers, i64::to_le_bytes),
        })
    }

    fn packed_numbers<T: Copy, const N: usize>(element: Element, numbers: &[T], bytes: impl Fn(T) -> [u8; N]) -> Self {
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
        Some(Self::packed(Item::Number(element), Tree::rooted(nodes, tail)))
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
        Some(Self::packed(item, Tree::rooted(nodes, tail)))
    }

    fn repeated_value(value: &Value, count: usize) -> Option<Self> {
        let leaves = count.saturating_sub(1) / SLOTS;
        let mut nodes = Vec::new();
        nodes.try_reserve_exact(leaves).ok()?;
        let leaf: Rc<[Value; SLOTS]> = Rc::new(std::array::from_fn(|_| value.clone()));
        nodes.extend(iter::repeat_n(Node::Leaf(leaf), leaves));
        let tail = vec![value.clone(); count - leaves * SLOTS];
        Some(Self { item: Item::Any, store: Store::Values(Tree::rooted(nodes, tail)), position: None })
    }

    pub(crate) fn zeroed(element: Element, length: usize) -> Self {
        Self::of_chunks(element, length, |_, _| true).expect("zeros always fill")
    }

    fn bytes_tree(&self) -> &Tree<u8, LEAF> {
        match &self.store {
            Store::Bytes(tree) => tree,
            Store::Values(_) => unreachable!("a vector of any values packs nothing"),
        }
    }

    fn bytes_tree_mut(&mut self) -> &mut Tree<u8, LEAF> {
        match &mut self.store {
            Store::Bytes(tree) => tree,
            Store::Values(_) => unreachable!("a vector of any values packs nothing"),
        }
    }

    pub(crate) fn truncate(&mut self, length: usize) {
        if length >= self.length() {
            return;
        }
        let cut = match &mut self.store {
            Store::Bytes(tree) => tree.cut_tail(length * self.item.bytes()),
            Store::Values(tree) => tree.cut_tail(length),
        };
        if !cut {
            let position = self.position;
            *self = self.sliced(0, length);
            self.position = position;
        }
    }

    pub(crate) fn put_element_bytes(&mut self, at: usize, bytes: &[u8]) {
        let start = at * self.item.bytes();
        self.bytes_tree_mut().put(start, bytes);
    }

    pub(crate) fn leaves_mut(&mut self) -> Vec<&mut [u8]> {
        self.bytes_tree_mut().leaves_mut()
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
            Item::Record(_) | Item::Any => None,
        }
    }

    pub(crate) fn is_records(&self) -> bool {
        matches!(self.item, Item::Record(_))
    }

    pub(crate) fn is_any(&self) -> bool {
        matches!(self.item, Item::Any)
    }

    pub(crate) fn length(&self) -> usize {
        match &self.store {
            Store::Bytes(tree) => tree.units() / self.item.bytes(),
            Store::Values(tree) => tree.units(),
        }
    }

    pub(crate) fn get(&self, at: usize) -> Option<Value> {
        match (&self.item, &self.store) {
            (_, Store::Values(_)) => self.slot(at).cloned(),
            (Item::Number(element), Store::Bytes(tree)) => {
                let bytes = element.bytes();
                tree.within(at.checked_mul(bytes)?, bytes).map(|bytes| element.read(bytes))
            }
            (_, Store::Bytes(_)) => self.bytes(at).map(|bytes| self.item.read(&bytes)),
        }
    }

    pub(crate) fn slot(&self, at: usize) -> Option<&Value> {
        let Store::Values(tree) = &self.store else { return None };
        tree.within(at, 1).map(|slots| &slots[0])
    }

    pub(crate) fn slots(&self) -> Option<impl DoubleEndedIterator<Item = &Value>> {
        let Store::Values(tree) = &self.store else { return None };
        Some(tree.chunks().flatten().inspect(|_| budget::charge(1)))
    }

    pub(crate) fn push(&mut self, value: &Value) -> Result<(), Fault> {
        match (&self.item, &mut self.store) {
            (_, Store::Values(tree)) => tree.push(value.clone()),
            (Item::Number(element), Store::Bytes(tree)) => tree.add(&element.write(value)?[..element.bytes()]),
            (item, Store::Bytes(tree)) => tree.add(&item.write(value)?),
        }
        Ok(())
    }

    pub(crate) fn push_value(&mut self, value: Value) {
        match &mut self.store {
            Store::Values(tree) => tree.push(value),
            Store::Bytes(_) => unreachable!("only a vector of any values takes any value"),
        }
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
        match (&mut self.store, &other.store) {
            (Store::Values(tree), Store::Values(others)) => tree.take(others, from, to),
            (Store::Bytes(tree), Store::Bytes(others)) => {
                let size = self.item.bytes();
                tree.take(others, from * size, to * size);
            }
            _ => unreachable!("a vector takes from one of its own kind"),
        }
    }

    pub(crate) fn set(&mut self, at: usize, value: Value) {
        match &mut self.store {
            Store::Values(tree) => *tree.unit_mut(at) = value,
            Store::Bytes(_) => unreachable!("only a vector of any values takes any value"),
        }
    }

    pub(crate) fn write(&mut self, at: usize, written: &Written) {
        let start = at * self.item.bytes();
        let tree = self.bytes_tree_mut();
        written.each(|at, bytes| tree.put(start + at, bytes));
    }

    fn put_all(&mut self, at: usize, other: &Self) {
        let mut start = at * self.item.bytes();
        let tree = match &mut self.store {
            Store::Bytes(tree) => tree,
            Store::Values(_) => unreachable!("a vector of any values packs nothing"),
        };
        for chunk in other.chunks() {
            tree.put(start, chunk);
            start += chunk.len();
        }
    }

    pub(crate) fn picked(&self, places: impl IntoIterator<Item = usize>) -> Self {
        let mut vector = Self::new(self.item.clone());
        match &mut vector.store {
            Store::Values(tree) => {
                for value in places.into_iter().map_while(|at| self.slot(at)) {
                    tree.push(value.clone());
                }
            }
            Store::Bytes(tree) => {
                for bytes in places.into_iter().map_while(|at| self.bytes(at)) {
                    tree.add(&bytes);
                }
            }
        }
        vector
    }

    pub(crate) fn values(&self) -> impl Iterator<Item = Value> {
        let (chunks, records) = match self.item {
            Item::Number(_) => (self.bytes_tree().leaves + 1, 0),
            Item::Record(_) => (0, self.length()),
            Item::Any => (0, 0),
        };
        let element = self.element().unwrap_or(Element::Int8);
        let numbers =
            move |chunk| self.chunk(chunk).chunks_exact(element.bytes()).map(move |bytes| element.read(bytes));
        let slots = self.slots().into_iter().flatten().cloned();
        let made = (0..chunks).flat_map(numbers).chain((0..records).map_while(|at| self.get(at)));
        made.inspect(|_| budget::charge(1)).chain(slots)
    }

    pub(crate) fn equals(&self, other: &Self) -> bool {
        if self.item == other.item && !self.is_any() {
            let mut start = 0;
            return self.bytes_tree().units() == other.bytes_tree().units()
                && self.chunks().all(|chunk| {
                    let alike = other.span(start, chunk.len()).is_some_and(|others| *others == *chunk);
                    start += chunk.len();
                    alike
                });
        }
        self.length() == other.length() && self.values().zip(other.values()).all(|(left, right)| equal(&left, &right))
    }

    pub(crate) fn bytes(&self, at: usize) -> Option<Cow<'_, [u8]>> {
        let bytes = self.item.bytes();
        self.span(at.checked_mul(bytes)?, bytes)
    }

    pub(crate) fn put_bytes(&mut self, start: usize, bytes: &[u8]) {
        self.bytes_tree_mut().put(start, bytes);
    }

    pub(crate) fn span(&self, start: usize, bytes: usize) -> Option<Cow<'_, [u8]>> {
        let tree = self.bytes_tree();
        if start.checked_add(bytes)? > tree.units() {
            return None;
        }
        if let Some(bytes) = tree.within(start, bytes) {
            return Some(Cow::Borrowed(bytes));
        }
        let mut held = Vec::with_capacity(bytes);
        while held.len() < bytes {
            let next = start + held.len();
            let chunk = &tree.chunk(next / LEAF)[next % LEAF..];
            held.extend_from_slice(&chunk[..chunk.len().min(bytes - held.len())]);
        }
        Some(Cow::Owned(held))
    }

    pub(crate) fn chunks(&self) -> impl Iterator<Item = &[u8]> {
        self.bytes_tree().chunks()
    }

    pub(crate) fn chunk(&self, index: usize) -> &[u8] {
        self.bytes_tree().chunk(index)
    }

    pub(crate) fn add(&mut self, bytes: &[u8]) {
        self.bytes_tree_mut().add(bytes);
    }
}

impl Vector {
    pub(crate) fn root(&self) -> Option<&Node<Value, SLOTS>> {
        match &self.store {
            Store::Values(tree) => tree.root.as_ref(),
            Store::Bytes(_) => None,
        }
    }

    pub(crate) fn tail(&self) -> &[Value] {
        match &self.store {
            Store::Values(tree) => &tree.tail,
            Store::Bytes(_) => &[],
        }
    }

    pub(crate) fn release(&mut self, pending: &mut Vec<Pending>) {
        let Store::Values(tree) = &mut self.store else { return };
        for value in tree.tail.drain(..) {
            set_aside(value, pending);
        }
        if let Some(root) = tree.root.take() {
            root.release(pending);
        }
    }
}

impl Node<Value, SLOTS> {
    fn release(self, pending: &mut Vec<Pending>) {
        match self {
            Self::Inner(nodes) => {
                for node in Rc::into_inner(nodes).into_iter().flatten() {
                    node.release(pending);
                }
            }
            Self::Leaf(slots) => {
                for value in Rc::into_inner(slots).into_iter().flatten() {
                    set_aside(value, pending);
                }
            }
        }
    }
}

impl Drop for Vector {
    fn drop(&mut self) {
        if self.is_any() {
            dismantle(|pending| self.release(pending));
        }
    }
}

pub(crate) fn literal(parts: Vec<Value>, at: Position) -> Vector {
    let of_kind = |kind: fn(&Value) -> bool| !parts.is_empty() && parts.iter().all(kind);
    let mut vector = if of_kind(|part| matches!(part, Value::Integer(_))) {
        Vector::of(&Item::Number(Element::Int64), &parts).expect("integers fit int64")
    } else if of_kind(|part| matches!(part, Value::Float(_))) {
        Vector::of(&Item::Number(Element::Float), &parts).expect("floats fit float64")
    } else if of_kind(|part| matches!(part, Value::Float32(_))) {
        Vector::of(&Item::Number(Element::Float32), &parts).expect("float32s fit float32")
    } else {
        Vector::of_any(parts)
    };
    vector.position = Some(at);
    vector
}

pub(crate) fn made(elements: &[Value]) -> Result<Value, Fault> {
    if let [Value::Record(first), ..] = elements {
        return records(&first.made_as, elements);
    }
    if let Some(other) = elements.iter().find(|value| number(value).is_none()) {
        return Err(match other {
            Value::Record(_) => Fault::Mixed(culprit(other)),
            _ if number(&elements[0]).is_none() => Fault::NotANumberOrRecord(culprit(other)),
            _ => Fault::NotANumber(culprit(other)),
        });
    }
    let kind = elements.first().map_or(Precision::Exact, precision);
    let element = match kind {
        Precision::Double => Element::Float,
        Precision::Single => Element::Float32,
        Precision::Exact => Element::Int64,
    };
    let mut vector = Vector::new(Item::Number(element));
    for value in elements {
        if precision(value) != kind {
            return Err(Fault::Mixed(culprit(value)));
        }
        vector.push(value)?;
    }
    Ok(Value::vector(vector))
}

fn records(made_as: &Rc<Type>, records: &[Value]) -> Result<Value, Fault> {
    if !made_as.is_of_numbers() {
        return Err(Fault::NotOfNumbers(culprit(&made_as.name)));
    }
    if let Some(other) = records.iter().find(|record| inlined(record, made_as).is_err()) {
        return Err(Fault::Mixed(culprit(other)));
    }
    Vector::of(&Item::Record(Rc::clone(made_as)), records).map(Value::vector)
}

pub(crate) fn vector(name: &Value, elements: &Value, symbols: &Symbols) -> Result<Value, Fault> {
    let item = Item::of(name, symbols)?;
    let mut vector = Vector::new(item);
    for element in items(elements) {
        vector.push(element)?;
    }
    Ok(Value::vector(vector))
}

pub(crate) fn filled(name: &Value, count: &Value, value: &Value, symbols: &Symbols) -> Result<Value, Fault> {
    let item = Item::of(name, symbols)?;
    let count = natural(count)?;
    budget::spend_count(count)?;
    let vector = match item {
        Item::Any => Vector::repeated_value(value, count),
        item => {
            let bytes = item.write(value)?;
            Vector::repeated(item, &bytes, count)
        }
    };
    Ok(Value::vector(vector.ok_or(Fault::VectorTooLong)?))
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

pub(crate) fn put_element(
    stamp: &mut u32,
    vector: &mut Rc<Stamped<Vector>>,
    index: &Value,
    value: &Value,
) -> Result<(), Fault> {
    let (item, length) = {
        let held = vector.at(*stamp);
        (held.item.clone(), held.length())
    };
    if let Item::Any = item {
        let place = position(index, length)?;
        Stamped::<Vector>::put(stamp, vector, place, value);
        return Ok(());
    }
    if let Some(other) = value.as_vector() {
        let other = alike(&other, &item)?;
        return put_elements(stamp, vector, index, &other);
    }
    let place = position(index, length)?;
    let bytes = item.write(value)?;
    Stamped::rewrite(stamp, vector, place, |vector| vector.put_element_bytes(place, &bytes));
    Ok(())
}

pub(crate) fn element_at(stamp: u32, vector: &Rc<Stamped<Vector>>, index: &Value) -> Result<Value, Fault> {
    let place = usize::try_from(whole(index)?).ok();
    place.and_then(|place| vector.element(stamp, place)).ok_or_else(|| Fault::NoElement(culprit(index)))
}

fn put_elements(stamp: &mut u32, vector: &mut Rc<Stamped<Vector>>, index: &Value, other: &Vector) -> Result<(), Fault> {
    let length = vector.at(*stamp).length();
    let start = usize::try_from(whole(index)?).ok().filter(|&start| start <= length);
    let start = start.ok_or_else(|| Fault::NoElement(culprit(index)))?;
    if other.length() > length - start {
        return Err(Fault::NoElement(culprit(grouped(length))));
    }
    budget::spend_count(other.length())?;
    Stamped::changed(stamp, vector).put_all(start, other);
    Ok(())
}

pub(crate) fn alike(other: &Vector, item: &Item) -> Result<Vector, Fault> {
    if other.item == *item {
        return Ok(other.clone());
    }
    let mut made = Vector::new(item.clone());
    other.values().try_for_each(|value| made.push(&value))?;
    Ok(made)
}

pub(crate) fn of(value: &Value) -> Result<View<'_, Vector>, Fault> {
    value.as_vector().ok_or_else(|| Fault::NotAVector(culprit(value)))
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
    use super::{Element, Item, LEAF, SLOTS, Vector};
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

    fn below(random: &mut u64, limit: usize) -> usize {
        *random = random.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (*random >> 33) as usize % limit
    }

    #[test]
    fn vectors_sliced_appended_and_put_hold_what_lists_of_their_numbers_would() {
        let mut random = 1_u64;
        for element in [Element::Uint8, Element::Int32, Element::Int64] {
            let per = LEAF / element.bytes();
            let mut held: Vec<(Vector, Vec<i64>)> = Vec::new();
            for length in [0, 1, per / 4 + 1, 2 * per, 3 * per + 7] {
                let numbers: Vec<i64> = (0..length as i64).map(|at| (at * 7) % 120).collect();
                held.push((Vector::of_integers(element, &numbers).unwrap(), numbers));
            }
            for _ in 0..600 {
                let (vector, numbers) = held[below(&mut random, held.len())].clone();
                let (other, others) = held[below(&mut random, held.len())].clone();
                let (mut made, mut model) = (vector.clone(), numbers.clone());
                let from = if below(&mut random, 2) == 0 {
                    below(&mut random, numbers.len() + 1)
                } else {
                    below(&mut random, numbers.len() / per + 1) * per
                };
                let from = from.min(numbers.len());
                match below(&mut random, 3) {
                    0 => {
                        let to = from + below(&mut random, numbers.len() - from + 1);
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
                let place = below(&mut random, 40);
                if place < held.len() { held[place] = (made, model) } else { held.push((made, model)) }
            }
        }
    }

    #[test]
    fn vectors_of_any_values_sliced_appended_set_and_filled_hold_what_lists_would() {
        let mut random = 7_u64;
        let mut held: Vec<(Vector, Vec<i64>)> = Vec::new();
        for length in [0, 1, SLOTS - 1, SLOTS, SLOTS + 1, 33 * SLOTS + 5, 1100 * SLOTS + 3] {
            let numbers: Vec<i64> = (0..length as i64).map(|at| (at * 13) % 1000).collect();
            held.push((Vector::of_any(numbers.iter().copied().map(Value::Integer)), numbers));
        }
        let listed = |vector: &Vector| -> Vec<i64> {
            vector.values().map(|value| if let Value::Integer(n) = value { n } else { panic!("an integer") }).collect()
        };
        for _ in 0..800 {
            let (vector, numbers) = held[below(&mut random, held.len())].clone();
            let (other, others) = held[below(&mut random, held.len())].clone();
            let (mut made, mut model) = (vector.clone(), numbers.clone());
            let from = if below(&mut random, 2) == 0 {
                below(&mut random, numbers.len() + 1)
            } else {
                below(&mut random, numbers.len() / SLOTS + 1) * SLOTS
            }
            .min(numbers.len());
            match below(&mut random, 4) {
                0 => {
                    let to = from + below(&mut random, numbers.len() - from + 1);
                    (made, model) = (vector.sliced(from, to), numbers[from..to].to_vec());
                }
                1 if numbers.len() + others.len() < 3000 * SLOTS => {
                    made.append(&other);
                    model.extend(&others);
                }
                2 if from < numbers.len() => {
                    made.set(from, Value::Integer(-1));
                    model[from] = -1;
                }
                _ => {
                    let count = below(&mut random, 3 * SLOTS + 2);
                    made = Vector::repeated_value(&Value::Integer(5), count).unwrap();
                    model = vec![5; count];
                }
            }
            assert_eq!(made.length(), model.len());
            assert_eq!(listed(&made), model);
            assert!((0..model.len()).all(|at| made.get(at).is_some()) && made.get(model.len()).is_none());
            assert!(listed(&vector) == numbers && listed(&other) == others);
            let place = below(&mut random, 30);
            if place < held.len() { held[place] = (made, model) } else { held.push((made, model)) }
        }
    }
}
