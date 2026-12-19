use crate::hash::HashMap;
use crate::net::Handle;
use crate::process::Process;
use std::cell::Cell;
use std::hash::{Hash, Hasher};
use std::rc::Rc;
use std::{mem, ptr};

use crate::builtins::{Builtin, GROUPS, TYPES, WIDTHS};
use crate::code::{Code, Env, Upvalue};
use crate::error::{CORE_SOURCE, Position, home};
use crate::groups::Groups;
use crate::layout::{Counted, Heap, Kind, Lent, Maybe, Short};
use crate::made::{Made, made};
use crate::methods::Methods;
use crate::modules::CORE;
use crate::numbers::Big;
use crate::reader::{COLON, DOTS};
use crate::record::{self, Constructor, Record, Type};
use crate::stamps::Stamped;
use crate::table::{Pair, Table};
use crate::text::Text;
use crate::vector::{ANY, ELEMENTS, Element, Item, Vector};
use crate::walk::Place;

#[repr(u8)]
pub enum Value {
    Empty,
    Gone,
    False,
    True,
    Integer(i64),
    Float(Float),
    Float32(Float32),
    Big(Counted<Big>),
    Symbol(Symbol),
    Keyword(Symbol),
    Cons(Counted<Cons>),
    Table(u32, Counted<Stamped<Table>>),
    Set(u32, Counted<Stamped<Table>>),
    Vector(u32, Counted<Stamped<Vector>>),
    Record(Counted<Record>),
    String(u32, Counted<Stamped<Text>>),
    Short(Short),
    Function(Counted<Function>),
    Handle(Counted<Handle>),
    Process(Counted<Process>),
    Comma(Counted<Cons>),
    CommaAt(Counted<Cons>),
}

#[derive(Clone)]
#[repr(transparent)]
pub struct Symbol(Counted<Name>);

#[repr(C)]
pub(crate) struct Name {
    home: usize,
    builtin: Cell<Maybe<Builtin>>,
    split: usize,
}

const GENSYM: usize = usize::MAX;
const KEYWORD: usize = usize::MAX - 1;
pub(crate) const CORE_HOME: usize = home(CORE_SOURCE);

#[derive(Clone, Copy)]
#[repr(transparent)]
pub struct Float(u64);

#[derive(Clone, Copy)]
#[repr(C, align(8))]
pub struct Float32(u32);

const _: () = assert!(size_of::<Value>() == 16);

#[repr(C)]
pub struct Cons {
    pub(crate) first: Value,
    pub(crate) rest: Value,
}

const PLACED: u8 = 1;
const SHORTHAND: u8 = 2;

impl Heap for Name {
    const KIND: Kind = Kind::Symbol;
    const BYTES: bool = true;
    const TEXT: bool = true;
    type Part = ();
}

impl Heap for Cons {
    const KIND: Kind = Kind::Cons;
    const ONE_PART: bool = true;
    type Part = Position;
}

impl Heap for Function {
    const KIND: Kind = Kind::Function;
    type Part = ();
}

#[repr(C)]
pub struct Function {
    pub(crate) code: Counted<Code>,
    pub(crate) env: Option<Counted<Env>>,
    pub(crate) generator: bool,
    pub(crate) runs: Runs,
    pub(crate) entry: Cell<usize>,
}

#[repr(u8)]
pub(crate) enum Runs {
    Code,
    Walk(Lent<Place>),
    Global(Global),
    Through(Counted<Function>),
}

#[repr(C)]
pub(crate) struct Global {
    pub(crate) index: usize,
    pub(crate) inside: Lent<Inside>,
}

#[repr(u8)]
pub(crate) enum Inside {
    Nothing,
    Code(Counted<Code>, Option<Counted<Env>>),
    Methods(Counted<Methods>),
    Builtin(Builtin),
}

#[derive(Default)]
pub(crate) struct Symbols {
    tables: Vec<(Rc<str>, HashMap<String, Symbol>)>,
    keywords: HashMap<String, Symbol>,
    types: HashMap<Symbol, Counted<Type>>,
    constructors: HashMap<Symbol, Counted<Constructor>>,
    makers: HashMap<Symbol, Counted<Constructor>>,
    cores: Vec<Symbol>,
    vectors: Vec<(Symbol, Value)>,
    records: HashMap<Symbol, Symbol>,
    pub(crate) groups: Groups,
    made: HashMap<String, u64>,
}

pub(crate) enum Pending {
    Cons(Counted<Cons>),
    Function(Counted<Function>),
    Code(Counted<Code>),
    Env(Counted<Env>),
    Table(Counted<Stamped<Table>>),
    Record(Counted<Record>),
    Vector(Counted<Stamped<Vector>>),
}

impl Clone for Value {
    #[inline]
    fn clone(&self) -> Self {
        match *self {
            Self::Empty => Self::Empty,
            Self::Gone => Self::Gone,
            Self::False => Self::False,
            Self::True => Self::True,
            Self::Integer(integer) => Self::Integer(integer),
            Self::Float(float) => Self::Float(float),
            Self::Float32(float) => Self::Float32(float),
            Self::Short(short) => Self::Short(short),
            _ => self.share(),
        }
    }
}

impl Value {
    fn share(&self) -> Self {
        let mut shared = Self::Gone;
        self.share_into(&mut shared);
        shared
    }

    #[inline]
    pub(crate) fn fill(self, slot: &mut Self) {
        mem::forget(mem::replace(slot, self));
    }

    #[inline]
    pub(crate) fn clone_to(&self, slot: &mut Self) {
        if self.is_plain() {
            self.clone().fill(slot);
        } else {
            self.share_into(slot);
        }
    }

    #[inline(never)]
    fn share_into(&self, slot: &mut Self) {
        match self {
            Self::Big(integer) => Self::Big(Counted::clone(integer)).fill(slot),
            Self::Symbol(symbol) => Self::Symbol(symbol.clone()).fill(slot),
            Self::Keyword(symbol) => Self::Keyword(symbol.clone()).fill(slot),
            Self::Cons(cell) => Self::Cons(Counted::clone(cell)).fill(slot),
            Self::Table(stamp, table) if table.is_current(*stamp) => {
                Self::Table(*stamp, Counted::clone(table)).fill(slot);
            }
            Self::Set(stamp, set) if set.is_current(*stamp) => Self::Set(*stamp, Counted::clone(set)).fill(slot),
            Self::Vector(stamp, vector) if vector.is_current(*stamp) => {
                Self::Vector(*stamp, Counted::clone(vector)).fill(slot);
            }
            Self::String(stamp, string) if string.is_current(*stamp) => {
                Self::String(*stamp, Counted::clone(string)).fill(slot);
            }
            Self::Table(..) | Self::Set(..) | Self::Vector(..) | Self::String(..) => self.share_older().fill(slot),
            Self::Record(record) => Self::Record(Counted::clone(record)).fill(slot),
            Self::Function(function) => Self::Function(Counted::clone(function)).fill(slot),
            Self::Handle(handle) => Self::Handle(Counted::clone(handle)).fill(slot),
            Self::Process(process) => Self::Process(Counted::clone(process)).fill(slot),
            Self::Comma(cell) => Self::Comma(Counted::clone(cell)).fill(slot),
            Self::CommaAt(cell) => Self::CommaAt(Counted::clone(cell)).fill(slot),
            Self::Empty
            | Self::Gone
            | Self::False
            | Self::True
            | Self::Integer(_)
            | Self::Float(_)
            | Self::Float32(_)
            | Self::Short(_) => {
                unreachable!("a plain value is copied")
            }
        }
    }

    #[cold]
    #[inline(never)]
    fn share_older(&self) -> Self {
        match self {
            Self::Table(stamp, table) => {
                table.settle(*stamp);
                Self::Table(*stamp, Counted::clone(table))
            }
            Self::Set(stamp, set) => {
                set.settle(*stamp);
                Self::Set(*stamp, Counted::clone(set))
            }
            Self::Vector(stamp, vector) => {
                vector.settle(*stamp);
                Self::Vector(*stamp, Counted::clone(vector))
            }
            Self::String(stamp, string) => {
                string.settle(*stamp);
                Self::String(*stamp, Counted::clone(string))
            }
            _ => unreachable!("only a structure holds a stamp"),
        }
    }

    #[inline]
    pub(crate) fn release(self) {
        if self.is_plain() {
            mem::forget(self);
        }
    }

    #[inline]
    pub(crate) fn nests(&self) -> bool {
        match self {
            Self::Cons(_)
            | Self::Table(..)
            | Self::Record(_)
            | Self::Function(_)
            | Self::Comma(_)
            | Self::CommaAt(_) => true,
            Self::Vector(_, vector) => vector.nests(),
            _ => false,
        }
    }

    #[inline]
    fn ends_nest(&self) -> bool {
        match self {
            Self::Cons(cell) | Self::Comma(cell) | Self::CommaAt(cell) => Counted::count(cell) == 1,
            Self::Table(_, table) => Counted::count(table) == 1,
            Self::Record(record) => Counted::count(record) == 1,
            Self::Function(function) => Counted::count(function) == 1,
            Self::Vector(_, vector) => Counted::count(vector) == 1 && vector.nests(),
            _ => false,
        }
    }

    #[inline]
    pub(crate) fn is_plain(&self) -> bool {
        matches!(
            self,
            Self::Empty
                | Self::Gone
                | Self::False
                | Self::True
                | Self::Integer(_)
                | Self::Float(_)
                | Self::Float32(_)
                | Self::Short(_)
        )
    }

    pub(crate) fn is_list(&self) -> bool {
        matches!(self, Self::Empty | Self::Cons(_))
    }

    pub(crate) fn is_dots(&self) -> bool {
        matches!(self, Self::Symbol(symbol) if symbol.name() == DOTS)
    }

    pub(crate) fn is_colon(&self) -> bool {
        matches!(self, Self::Symbol(symbol) if symbol.name() == COLON)
    }

    pub(crate) fn is_key(&self) -> bool {
        !matches!(
            self,
            Self::Cons(_)
                | Self::Table(..)
                | Self::Set(..)
                | Self::Vector(..)
                | Self::Record(_)
                | Self::Function(_)
                | Self::Handle(_)
                | Self::Process(_)
                | Self::Comma(_)
                | Self::CommaAt(_)
        )
    }

    pub(crate) fn cons(first: Value, rest: Value, position: Option<Position>) -> Value {
        Self::placed(first, rest, position, false)
    }

    pub(crate) fn placed(first: Value, rest: Value, position: Option<Position>, shorthand: bool) -> Value {
        debug_assert!(rest.is_list(), "a cons ends in a list");
        made(Made::List);
        let mut cell = Counted::made(Cons { first, rest }, position, &[]);
        Counted::set_flags(&mut cell, (PLACED * u8::from(position.is_some())) | (SHORTHAND * u8::from(shorthand)));
        Value::Cons(cell)
    }

    pub fn list(values: &[Value]) -> Value {
        Self::listed(values.iter().cloned())
    }

    pub(crate) fn listed(values: impl IntoIterator<IntoIter: DoubleEndedIterator<Item = Value>>) -> Value {
        values.into_iter().rfold(Value::Empty, |rest, first| Value::cons(first, rest, None))
    }

    pub(crate) fn table(table: Table) -> Value {
        made(Made::Table);
        Value::Table(0, Stamped::new(table))
    }

    pub(crate) fn set(set: Table) -> Value {
        made(Made::Set);
        Value::Set(0, Stamped::new(set))
    }

    pub(crate) fn vector(vector: Vector) -> Value {
        made(Made::Vector);
        Value::Vector(0, Stamped::new(vector))
    }

    pub(crate) fn string(text: impl AsRef<str> + Into<String>) -> Value {
        if let Some(short) = Short::new(text.as_ref()) {
            return Value::Short(short);
        }
        made(Made::String);
        Value::String(0, Stamped::new(Text::new(text.into())))
    }

    pub(crate) fn marker(operand: Value, splice: bool) -> Value {
        let cell = Counted::made(Cons { first: operand, rest: Value::Empty }, None, &[]);
        if splice { Value::CommaAt(cell) } else { Value::Comma(cell) }
    }
}

impl Float {
    pub fn new(float: f64) -> Self {
        Self(if float == 0.0 { 0 } else { float.to_bits() })
    }

    pub fn get(self) -> f64 {
        f64::from_bits(self.0)
    }
}

impl Float32 {
    pub fn new(float: f32) -> Self {
        Self(if float == 0.0 { 0 } else { float.to_bits() })
    }

    pub fn get(self) -> f32 {
        f32::from_bits(self.0)
    }
}

impl Symbol {
    pub(crate) fn fresh(name: &str) -> Self {
        Self::made(name, GENSYM, "", None)
    }

    fn made(text: &str, home: usize, module: &str, builtin: Option<Builtin>) -> Self {
        let name = Name { home, builtin: Cell::new(builtin.into()), split: text.len() };
        Self(Counted::made(name, [], [text, module].concat().as_bytes()))
    }

    pub(crate) fn is_interned(&self) -> bool {
        self.0.home != GENSYM
    }

    pub(crate) fn home(&self) -> Option<usize> {
        (self.0.home < KEYWORD).then_some(self.0.home)
    }

    pub(crate) fn is_core(&self) -> bool {
        self.0.home == CORE_HOME
    }

    pub(crate) fn is_core_named(&self, name: &str) -> bool {
        self.is_core() && self.name() == name
    }

    pub(crate) fn module(&self) -> &str {
        &Counted::spelling(&self.0)[self.0.split..]
    }

    pub fn name(&self) -> &str {
        &Counted::spelling(&self.0)[..self.0.split]
    }

    pub(crate) fn builtin(&self) -> Option<Builtin> {
        self.0.builtin.get().into()
    }

    pub(crate) fn host(&self, builtin: Builtin) {
        self.0.builtin.set(Maybe::Just(builtin));
    }

    pub(crate) fn address(&self) -> u64 {
        Counted::as_ptr(&self.0).addr() as u64
    }
}

impl PartialEq for Symbol {
    fn eq(&self, other: &Self) -> bool {
        Counted::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for Symbol {}

impl Hash for Symbol {
    fn hash<H: Hasher>(&self, state: &mut H) {
        ptr::hash(Counted::as_ptr(&self.0), state);
    }
}

impl Counted<Cons> {
    pub(crate) fn position(&self) -> Option<Position> {
        Counted::parts(self).first().copied().filter(|_| Counted::flags(self) & PLACED != 0)
    }

    pub(crate) fn is_shorthand(&self) -> bool {
        Counted::flags(self) & SHORTHAND != 0
    }

    pub(crate) fn unplaced_mut(&mut self) -> Option<&mut Cons> {
        Counted::get_mut(self)?;
        Counted::set_flags(self, 0);
        Counted::get_mut(self)
    }
}

impl Cons {
    fn release(&mut self, pending: &mut Vec<Pending>) {
        let (mut first, mut rest) = self.parts();
        loop {
            set_aside(first, pending);
            let Value::Cons(cell) = rest else { return };
            let Some(mut cell) = Counted::into_inner(cell) else { return };
            (first, rest) = cell.parts();
            mem::forget(cell);
        }
    }

    fn parts(&mut self) -> (Value, Value) {
        (mem::replace(&mut self.first, Value::Empty), mem::replace(&mut self.rest, Value::Empty))
    }
}

impl Function {
    pub(crate) fn object(name: Symbol, index: usize) -> Self {
        let inside = Lent::new(name.builtin().map_or(Inside::Nothing, Inside::Builtin));
        let code = Counted::new(Code { name: Some(name), ..Code::default() });
        Self::new(code, None, false, Runs::Global(Global { index, inside }))
    }

    pub(crate) fn new(code: Counted<Code>, env: Option<Counted<Env>>, generator: bool, runs: Runs) -> Self {
        Self { code, env, generator, runs, entry: Cell::default() }
    }

    pub(crate) fn global(&self) -> &Global {
        match &self.runs {
            Runs::Global(global) => global,
            Runs::Code | Runs::Walk(_) | Runs::Through(_) => unreachable!("a global function holds its definition"),
        }
    }

    pub(crate) fn defines(&self) -> bool {
        !matches!(*self.global().inside.borrow(), Inside::Nothing)
    }

    fn release(&mut self, pending: &mut Vec<Pending>) {
        if let Some(env) = self.env.take() {
            release_env(env, pending);
        }
        if Counted::count(&self.code) == 1 {
            pending.push(Pending::Code(mem::take(&mut self.code)));
        }
        match &mut self.runs {
            Runs::Walk(place) => {
                for value in place.get_mut() {
                    set_aside(mem::replace(value, Value::Empty), pending);
                }
            }
            Runs::Global(global) => {
                if let Inside::Code(code, env) = mem::replace(global.inside.get_mut(), Inside::Nothing) {
                    pending.push(Pending::Code(code));
                    pending.extend(env.map(Pending::Env));
                }
            }
            Runs::Code | Runs::Through(_) => {}
        }
    }
}

fn release_env(env: Counted<Env>, pending: &mut Vec<Pending>) {
    for upvalue in Counted::into_parts(env).into_iter().flat_map(|(_, upvalues)| upvalues) {
        match upvalue {
            Upvalue::Cell(cell) => {
                if let Some(cell) = Counted::into_inner(cell) {
                    set_aside(cell.into_inner(), pending);
                }
            }
            Upvalue::Group(env) => pending.push(Pending::Env(env)),
            Upvalue::Tag(_) => {}
        }
    }
}

impl Drop for Cons {
    #[inline]
    fn drop(&mut self) {
        if self.first.ends_nest() || self.rest.ends_nest() || (self.first.nests() && self.rest.nests()) {
            dismantle(|pending| self.release(pending));
        }
    }
}

impl Drop for Function {
    #[inline]
    fn drop(&mut self) {
        if matches!(self.runs, Runs::Walk(_) | Runs::Global(_))
            || Counted::count(&self.code) == 1
            || self.env.as_ref().is_some_and(|env| Counted::count(env) == 1)
        {
            dismantle(|pending| self.release(pending));
        }
    }
}

pub(crate) fn dismantle(release: impl FnOnce(&mut Vec<Pending>)) {
    let mut pending = Vec::new();
    release(&mut pending);
    while let Some(next) = pending.pop() {
        match next {
            Pending::Cons(cell) => last(Counted::into_inner(cell), |cell| cell.release(&mut pending)),
            Pending::Function(function) => {
                last(Counted::into_inner(function), |function| function.release(&mut pending));
            }
            Pending::Code(code) => last(Counted::into_inner(code), |code| code.release(&mut pending)),
            Pending::Env(env) => release_env(env, &mut pending),
            Pending::Table(table) => last(Counted::into_inner(table), |table| table.release(&mut pending)),
            Pending::Record(mut record) => {
                if let Some(values) = Counted::parts_mut(&mut record) {
                    record::release(values, &mut pending);
                }
            }
            Pending::Vector(vector) => last(Counted::into_inner(vector), |vector| vector.release(&mut pending)),
        }
    }
}

fn last<T>(owned: Option<T>, release: impl FnOnce(&mut T)) {
    if let Some(mut owned) = owned {
        release(&mut owned);
    }
}

pub(crate) fn set_aside_pair(Pair { key, value }: &mut Pair, pending: &mut Vec<Pending>) {
    if let Value::Comma(_) | Value::CommaAt(_) = key {
        set_aside(mem::replace(key, Value::Empty), pending);
    }
    set_aside(mem::replace(value, Value::Empty), pending);
}

pub(crate) fn set_aside(value: Value, pending: &mut Vec<Pending>) {
    match value {
        Value::Cons(cell) | Value::Comma(cell) | Value::CommaAt(cell) => pending.push(Pending::Cons(cell)),
        Value::Function(function) => pending.push(Pending::Function(function)),
        Value::Table(_, table) | Value::Set(_, table) => pending.push(Pending::Table(table)),
        Value::Record(record) => pending.push(Pending::Record(record)),
        Value::Vector(_, vector) if vector.nests() => pending.push(Pending::Vector(vector)),
        flat => flat.release(),
    }
}

impl Symbols {
    pub(crate) fn add(&mut self, module: &Rc<str>) {
        self.tables.push((Rc::clone(module), HashMap::default()));
    }

    pub(crate) fn intern(&mut self, home: usize, name: &str) -> Symbol {
        let (module, table) = &mut self.tables[home];
        if let Some(interned) = table.get(name) {
            return interned.clone();
        }
        let builtin = if home == CORE_HOME { Builtin::named(name) } else { Builtin::standard(module, name) };
        let interned = Symbol::made(name, home, module, builtin);
        table.insert(name.to_owned(), interned.clone());
        interned
    }

    pub(crate) fn core(&mut self, name: &str) -> Symbol {
        self.intern(CORE_HOME, name)
    }

    pub(crate) fn keyword(&mut self, name: &str) -> Symbol {
        if let Some(interned) = self.keywords.get(name) {
            return interned.clone();
        }
        let interned = Symbol::made(name, KEYWORD, "", None);
        self.keywords.insert(name.to_owned(), interned.clone());
        interned
    }

    pub(crate) fn interned(&self, home: usize) -> impl Iterator<Item = &Symbol> {
        self.tables[home].1.values()
    }

    pub(crate) fn find(&self, home: usize, name: &str) -> Option<&Symbol> {
        self.tables[home].1.get(name)
    }

    pub(crate) fn name_types(&mut self) {
        self.cores = TYPES.map(|name| self.keyword(name)).into();
        let vector = self.core("vector");
        self.vectors = ELEMENTS
            .map(Element::name)
            .into_iter()
            .chain([ANY])
            .map(|name| {
                let named = Symbol::fresh(&format!("(vector :{name})"));
                let written = [Value::Symbol(vector.clone()), Value::Keyword(self.keyword(name))];
                (named, Value::list(&written))
            })
            .collect();
        self.groups.vector = Some(self.keyword("vector"));
        for (group, types) in GROUPS {
            let group = self.keyword(group);
            let types: Vec<Symbol> = types.iter().map(|name| self.keyword(name)).collect();
            self.groups.put(&group, &CORE.into(), &types);
        }
    }

    pub(crate) fn names_type(&self, name: &Symbol) -> bool {
        self.types.contains_key(name) || self.groups.has(name)
    }

    pub(crate) fn is_core_type(&self, name: &Symbol) -> bool {
        self.cores.contains(name) || (name.0.home == KEYWORD && self.groups.has(name))
    }

    pub(crate) fn vector_type(&mut self, item: &Item) -> Symbol {
        match item {
            Item::Number(element) => self.vectors[*element as usize].0.clone(),
            Item::Any => self.vectors[ELEMENTS.len()].0.clone(),
            Item::Record(made_as) => self
                .records
                .entry(made_as.name.clone())
                .or_insert_with(|| Symbol::fresh(&format!("(vector {})", made_as.name.name())))
                .clone(),
        }
    }

    pub(crate) fn written_vector(&self, named: &Symbol) -> Option<Value> {
        if let Some((_, written)) = self.vectors.iter().find(|(vector, _)| vector == named) {
            return Some(written.clone());
        }
        let record = self.records.iter().find(|(_, vector)| *vector == named)?.0;
        let vector = self.find(CORE_HOME, "vector").expect("core names vector").clone();
        Some(Value::list(&[Value::Symbol(vector), Value::Symbol(record.clone())]))
    }

    pub(crate) fn core_type(&self, at: usize) -> &Symbol {
        &self.cores[at]
    }

    pub(crate) fn is_width(&self, name: &Symbol) -> bool {
        self.cores[..WIDTHS.len()].contains(name)
    }

    pub(crate) fn group(&mut self, name: &Symbol, module: &Rc<str>, types: &[Symbol]) -> bool {
        let put = self.groups.put(name, module, types);
        if put {
            self.types.remove(name);
            self.constructors.remove(name);
        }
        put
    }

    pub(crate) fn define(&mut self, made_as: Counted<Type>) -> Counted<Type> {
        self.groups.remove(&made_as.name);
        if let Some(known) = self.types.get(&made_as.name)
            && *known == made_as
        {
            return Counted::clone(known);
        }
        self.types.insert(made_as.name.clone(), Counted::clone(&made_as));
        made_as
    }

    pub(crate) fn construct(
        &mut self,
        name: &Symbol,
        maker: &Symbol,
        constructor: Counted<Constructor>,
    ) -> Counted<Constructor> {
        let constructor = match self.constructors.get(name) {
            Some(known) if known.is(&constructor) => Counted::clone(known),
            _ => {
                self.constructors.insert(name.clone(), Counted::clone(&constructor));
                constructor
            }
        };
        self.makers.insert(maker.clone(), Counted::clone(&constructor));
        constructor
    }

    pub(crate) fn constructor(&self, name: &Symbol) -> Option<&Counted<Constructor>> {
        self.constructors.get(name)
    }

    pub(crate) fn maker(&self, name: &Symbol) -> Option<&Counted<Constructor>> {
        self.makers.get(name)
    }

    pub(crate) fn record_types(&self) -> impl Iterator<Item = &Counted<Type>> {
        self.types.values()
    }

    pub(crate) fn type_named(&self, name: &Symbol) -> Option<&Counted<Type>> {
        self.types.get(name)
    }

    pub(crate) fn renumber(&mut self, made: HashMap<String, u64>) -> HashMap<String, u64> {
        mem::replace(&mut self.made, made)
    }

    pub(crate) fn gensym(&mut self, prefix: &str) -> Symbol {
        let count = self.made.entry(prefix.to_owned()).or_default();
        *count += 1;
        Symbol::fresh(&format!("{prefix}{count}"))
    }
}

#[cfg(test)]
mod tests {
    use std::ops::Range;
    use std::ptr;

    use super::{Float, Float32, Symbol, Value};
    use crate::HostValue;
    use crate::tests::interpreter;

    fn lies<T>(value: &Value, field: &T, bytes: Range<usize>) {
        let start = ptr::from_ref(field).addr() - ptr::from_ref(value).addr();
        assert_eq!(start..start + size_of::<T>(), bytes, "{value}");
    }

    #[test]
    fn a_value_is_its_kind_in_a_byte_its_stamp_from_byte_4_and_its_payload_from_byte_8() {
        assert_eq!(align_of::<Value>(), 8);
        assert_eq!(size_of::<Result<Value, [u8; 15]>>(), 16, "a kind takes one byte");
        let text = r#"(require (ashly net)) (require (ashly os)) (require (ashly process)) (record point x)
            (list 1 1.5 1.5f (pow 2 64) 'x :x '(1) {} #{1} [] (point :x 1) "x" "more than 14 bytes" #'list
                  (net:udp "127.0.0.1" 0) (process:start (list os:runner-file "--list")))"#;
        let made = interpreter().load(text).unwrap().elements().unwrap();
        let markers = [false, true].map(|splice| Value::marker(Value::Empty, splice));
        for value in made.iter().map(HostValue::value).chain(&markers) {
            match value {
                Value::Empty | Value::Gone | Value::False | Value::True => {}
                Value::Integer(integer) => lies(value, integer, 8..16),
                Value::Float(Float(bits)) => lies(value, bits, 8..16),
                Value::Float32(Float32(bits)) => lies(value, bits, 8..12),
                Value::Big(integer) => lies(value, integer, 8..16),
                Value::Symbol(Symbol(name)) | Value::Keyword(Symbol(name)) => lies(value, name, 8..16),
                Value::Cons(cell) | Value::Comma(cell) | Value::CommaAt(cell) => lies(value, cell, 8..16),
                Value::Table(stamp, table) | Value::Set(stamp, table) => {
                    lies(value, stamp, 4..8);
                    lies(value, table, 8..16);
                }
                Value::Vector(stamp, vector) => {
                    lies(value, stamp, 4..8);
                    lies(value, vector, 8..16);
                }
                Value::String(stamp, string) => {
                    lies(value, stamp, 4..8);
                    lies(value, string, 8..16);
                }
                Value::Short(short) => lies(value, short, 1..16),
                Value::Record(record) => lies(value, record, 8..16),
                Value::Function(function) => lies(value, function, 8..16),
                Value::Handle(handle) => lies(value, handle, 8..16),
                Value::Process(process) => lies(value, process, 8..16),
            }
        }
    }
}
