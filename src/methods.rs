use std::cmp::Ordering;

use crate::builtins::{equal, type_of, written_type};
use crate::code::Code;
use crate::groups::Groups;
use crate::layout::{Array, Counted, Heap, Kind, Words};
use crate::modules::USER;
use crate::printer::{Culprit, culprit, listed as listing};
use crate::stamps::Stamped;
use crate::value::{Function, Symbol, Symbols, Value};
use crate::vector::{ELEMENTS, Item, Vector};
use crate::vm::accepts;

const MOST_KNOWN: usize = 64;
const VECTORS: u64 = 32;
pub(crate) const SITE_KINDS: usize = 4;

#[derive(Clone)]
#[repr(u8)]
pub(crate) enum Wanted {
    Any,
    Named(Symbol),
    Equal(Value),
}

#[repr(C)]
pub(crate) struct Wants;

pub(crate) type Signature = Counted<Wants>;

#[repr(C)]
pub(crate) struct Method {
    pub(crate) wanted: Signature,
    pub(crate) module: Words,
    pub(crate) function: Counted<Function>,
}

#[derive(Default)]
#[repr(C)]
pub(crate) struct Methods {
    count: usize,
    held: Array<Method>,
    specialized: Array<usize>,
    known: Array<Known>,
    version: u64,
}

#[repr(C)]
struct Known {
    kinds: Array<u64>,
    found: Found,
}

#[repr(u8)]
enum Found {
    One(usize),
    Ordered(Array<usize>),
    Tied(Array<usize>),
}

impl Heap for Methods {
    const KIND: Kind = Kind::Methods;
    type Part = ();
}

impl Heap for Wants {
    const KIND: Kind = Kind::Signature;
    type Part = Wanted;
}

pub(crate) enum Unfit {
    Count,
    None(Culprit),
    Neither(Box<[Culprit; 3]>),
    Stopped,
}

pub(crate) enum Clash {
    Count(usize),
    Twice,
}

impl Wanted {
    pub(crate) fn key(&self) -> String {
        match self {
            Self::Any => "_".to_owned(),
            Self::Named(name) => {
                name.home().map_or_else(|| name.name().to_owned(), |home| format!("{home}/{}", name.name()))
            }
            Self::Equal(value) => format!("= {value}"),
        }
    }

    pub(crate) fn is(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Any, Self::Any) => true,
            (Self::Named(name), Self::Named(other)) => name == other,
            (Self::Equal(value), Self::Equal(other)) => equal(value, other).unwrap_or(false),
            _ => false,
        }
    }

    fn may_fit(&self, own: &Symbol, groups: &Groups) -> bool {
        match self {
            Self::Any | Self::Equal(_) => true,
            Self::Named(name) => name == own || groups.holds(name, own),
        }
    }

    fn fits(&self, argument: &Value) -> Result<bool, Unfit> {
        match self {
            Self::Any | Self::Named(_) => Ok(true),
            Self::Equal(value) => equal(value, argument).map_err(|_| Unfit::Stopped),
        }
    }

    fn closer(&self, other: &Self, own: &Symbol, groups: &Groups) -> Result<Ordering, (Symbol, Symbol)> {
        let rank = |wanted: &Self| match wanted {
            Self::Any => 0,
            Self::Named(name) if name != own => 1,
            Self::Named(_) => 2,
            Self::Equal(_) => 3,
        };
        match (self, other) {
            (Self::Named(name), Self::Named(outer)) if name != outer && rank(self) == rank(other) => {
                if groups.holds(outer, name) {
                    Ok(Ordering::Greater)
                } else if groups.holds(name, outer) {
                    Ok(Ordering::Less)
                } else {
                    Err((name.clone(), outer.clone()))
                }
            }
            _ => Ok(rank(self).cmp(&rank(other))),
        }
    }
}

pub(crate) fn alike(wanted: &Signature, other: &Signature) -> bool {
    let (wanted, other) = (Counted::parts(wanted), Counted::parts(other));
    wanted.len() == other.len() && wanted.iter().zip(other).all(|(wanted, other)| wanted.is(other))
}

impl Method {
    fn is_stale(&self, module: &str, loaded: &[Signature]) -> bool {
        *module != *USER && *self.module == *module && !loaded.iter().any(|wanted| alike(wanted, &self.wanted))
    }
}

impl Methods {
    pub(crate) fn count(&self) -> usize {
        self.count
    }

    pub(crate) fn takes(&self, count: usize) -> bool {
        count >= self.count
            && self.held.iter().any(|method| accepts(method.function.code.required, method.function.code.more, count))
    }

    pub(crate) fn add(&mut self, method: Method, loaded: &[Signature]) -> Result<(), Clash> {
        let count = Counted::parts(&method.wanted).len();
        if count != self.count {
            if self.held.iter().any(|held| !held.is_stale(&method.module, loaded)) {
                return Err(Clash::Count(self.count));
            }
            self.held.edit().clear();
            self.count = count;
        }
        self.known.edit().clear();
        match self.held.iter_mut().find(|held| alike(&held.wanted, &method.wanted)) {
            Some(held) if *held.module != *method.module => return Err(Clash::Twice),
            Some(held) => *held = method,
            None => self.held.push(method),
        }
        self.specialize();
        Ok(())
    }

    pub(crate) fn runs(&self, code: &Counted<Code>) -> bool {
        self.held.iter().any(|method| Counted::ptr_eq(&method.function.code, code))
    }

    pub(crate) fn holds(&self, wanted: &Signature) -> bool {
        self.held.iter().any(|held| alike(&held.wanted, wanted))
    }

    pub(crate) fn keep(&mut self, module: &str, loaded: &[Signature]) -> bool {
        self.held.edit().retain(|held| !held.is_stale(module, loaded));
        self.known.edit().clear();
        self.specialize();
        !self.held.is_empty()
    }

    fn specialize(&mut self) {
        let specialized =
            |&at: &usize| self.held.iter().any(|held| !matches!(Counted::parts(&held.wanted)[at], Wanted::Any));
        self.specialized = (0..self.count).filter(specialized).collect();
    }

    pub(crate) fn kinds(&self, arguments: &[Value]) -> Option<[u64; SITE_KINDS]> {
        if self.specialized.len() > SITE_KINDS {
            return None;
        }
        let mut kinds = [0; SITE_KINDS];
        for (kind, &at) in kinds.iter_mut().zip(&self.specialized) {
            *kind = kind_of(&arguments[at]);
        }
        Some(kinds)
    }

    pub(crate) fn sits(&self, kinds: &[u64; SITE_KINDS], arguments: &[Value]) -> bool {
        self.specialized.iter().zip(kinds).all(|(&at, kind)| *kind == kind_of(&arguments[at]))
    }

    pub(crate) fn choose(
        &mut self,
        arguments: &[Value],
        symbols: &mut Symbols,
    ) -> Result<(&Counted<Function>, bool), Unfit> {
        let Some(arguments) = arguments.get(..self.count) else { return Err(Unfit::Count) };
        if self.version != symbols.groups.version {
            self.version = symbols.groups.version;
            self.known.edit().clear();
        }
        let same = |known: &Known| {
            known.kinds.iter().zip(&self.specialized).all(|(kind, &at)| *kind == kind_of(&arguments[at]))
        };
        let at = match self.known.iter().position(same) {
            Some(at) => at,
            None => self.learn(arguments, symbols)?,
        };
        let fits = |method: usize| -> Result<bool, Unfit> {
            for (wanted, argument) in Counted::parts(&self.held[method].wanted).iter().zip(arguments) {
                if !wanted.fits(argument)? {
                    return Ok(false);
                }
            }
            Ok(true)
        };
        let settled = matches!(self.known[at].found, Found::One(_));
        let chosen = match &self.known[at].found {
            Found::One(method) => *method,
            Found::Ordered(methods) => {
                let mut found = None;
                for &method in methods {
                    if fits(method)? {
                        found = Some(method);
                        break;
                    }
                }
                match found {
                    Some(method) => method,
                    None => return Err(Unfit::None(listed(&types(arguments, symbols), symbols))),
                }
            }
            Found::Tied(methods) => {
                let mut fitting = Vec::with_capacity(methods.len());
                for &method in methods {
                    if fits(method)? {
                        fitting.push(method);
                    }
                }
                self.closest(&fitting, &types(arguments, symbols), symbols)?
            }
        };
        Ok((&self.held[chosen].function, settled))
    }

    fn learn(&mut self, arguments: &[Value], symbols: &mut Symbols) -> Result<usize, Unfit> {
        let owns = types(arguments, symbols);
        let fits = |method: &Method| {
            Counted::parts(&method.wanted).iter().zip(&owns).all(|(wanted, own)| wanted.may_fit(own, &symbols.groups))
        };
        let fitting: Vec<usize> = (0..self.held.len()).filter(|&at| fits(&self.held[at])).collect();
        let by_value = |&at: &usize| equals(&self.held[at]);
        let found = if fitting.iter().any(by_value) {
            self.ordered(fitting, &owns, &symbols.groups)
        } else {
            Found::One(self.closest(&fitting, &owns, symbols)?)
        };
        if self.known.len() == MOST_KNOWN {
            self.known.edit().clear();
        }
        self.known.push(Known { kinds: self.specialized.iter().map(|&at| kind_of(&arguments[at])).collect(), found });
        Ok(self.known.len() - 1)
    }

    fn compare(
        &self,
        left: usize,
        right: usize,
        owns: &[Symbol],
        groups: &Groups,
    ) -> Result<Ordering, (Symbol, Symbol)> {
        let pairs =
            Counted::parts(&self.held[left].wanted).iter().zip(Counted::parts(&self.held[right].wanted)).zip(owns);
        let mut compared = pairs.map(|((left, right), own)| left.closer(right, own, groups));
        compared.find(|found| !matches!(found, Ok(Ordering::Equal))).unwrap_or(Ok(Ordering::Equal))
    }

    fn ordered(&self, mut fitting: Vec<usize>, owns: &[Symbol], groups: &Groups) -> Found {
        let compare = |left, right| self.compare(left, right, owns, groups);
        let tied = fitting.iter().any(|&one| fitting.iter().any(|&other| compare(one, other).is_err()));
        if tied {
            return Found::Tied(Array::from(fitting));
        }
        let mut ordered = Vec::with_capacity(fitting.len());
        while !fitting.is_empty() {
            let closest = fitting
                .iter()
                .position(|&one| fitting.iter().all(|&other| !matches!(compare(other, one), Ok(Ordering::Greater))));
            let method = fitting.remove(closest.unwrap_or_default());
            ordered.push(method);
            if !equals(&self.held[method]) {
                break;
            }
        }
        match ordered[..] {
            [one] if !equals(&self.held[one]) => Found::One(one),
            _ => Found::Ordered(Array::from(ordered)),
        }
    }

    fn closest(&self, fitting: &[usize], owns: &[Symbol], symbols: &Symbols) -> Result<usize, Unfit> {
        let groups = &symbols.groups;
        let &[mut best, ref others @ ..] = fitting else { return Err(Unfit::None(listed(owns, symbols))) };
        for &other in others {
            if matches!(self.compare(other, best, owns, groups), Ok(Ordering::Greater)) {
                best = other;
            }
        }
        for &other in fitting.iter().filter(|&&other| other != best) {
            if let Err((name, outer)) = self.compare(best, other, owns, groups) {
                let [name, outer] = [name, outer].map(|group| culprit(written_type(&group, symbols)));
                return Err(Unfit::Neither(Box::new([listed(owns, symbols), name, outer])));
            }
        }
        Ok(best)
    }
}

fn equals(method: &Method) -> bool {
    Counted::parts(&method.wanted).iter().any(|wanted| matches!(wanted, Wanted::Equal(_)))
}

fn types(arguments: &[Value], symbols: &mut Symbols) -> Vec<Symbol> {
    arguments.iter().map(|argument| type_of(argument, symbols)).collect()
}

#[inline(never)]
fn vector_kind(vector: &Stamped<Vector>) -> u64 {
    match vector.newest().item() {
        Item::Number(element) => VECTORS + *element as u64,
        Item::Record(made_as) => made_as.name.address() ^ 7,
        Item::Any => VECTORS + ELEMENTS.len() as u64,
    }
}

fn kind_of(value: &Value) -> u64 {
    match value {
        Value::Empty | Value::Gone | Value::Cons(_) => 0,
        Value::False | Value::True => 1,
        Value::Integer(_) | Value::Big(_) => 2,
        Value::Float(_) => 3,
        Value::Float32(_) => 12,
        Value::Symbol(_) => 4,
        Value::Keyword(_) => 5,
        Value::Table(..) => 6,
        Value::Set(..) => 28,
        Value::Vector(_, vector) => vector_kind(vector),
        Value::String(..) | Value::Short(_) => 8,
        Value::Function(function) => {
            if function.generator {
                11
            } else {
                9
            }
        }
        Value::Comma(_) | Value::CommaAt(_) => 10,
        Value::Handle(handle) => handle.kind_code(),
        Value::Process(_) => 27,
        Value::Record(record) => record.made_as.name.address(),
    }
}

fn listed(types: &[Symbol], symbols: &Symbols) -> Culprit {
    listing(types.iter().map(|name| written_type(name, symbols)).collect())
}
