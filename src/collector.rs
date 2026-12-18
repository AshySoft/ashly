use std::cell::RefCell;
use std::collections::hash_map::Entry as Seen;
use std::rc::{Rc, Weak};

use crate::Interpreter;
use crate::code::{Cell, Code, Env, Upvalue};
use crate::hash::{HashMap, HashSet};
use crate::made;
use crate::record::Record;
use crate::stamps::{self, Candidate, Stamped};
use crate::table::{Array, Body, Table};
use crate::value::{Cons, Function, Runs, Value};
use crate::vector::{Node as Branch, SLOTS, Vector};

const FEW: u64 = 64;
const MADE_PER_KEPT: u64 = 16;

enum Node {
    Cell(Rc<Cell>),
    Env(Rc<Env>),
    Function(Rc<Function>),
    Code(Rc<Code>),
    Members(Rc<[Rc<Code>]>),
    Cons(Rc<Cons>),
    Table(Rc<Stamped<Table>>),
    Record(Rc<Record>),
    Array(Rc<Array>),
    Vector(Rc<Stamped<Vector>>),
    Branch(Rc<Vec<Branch<Value, SLOTS>>>),
    Leaf(Rc<[Value; SLOTS]>),
}

impl Node {
    fn of(value: &Value) -> Option<Self> {
        match value {
            Value::Cons(cell) | Value::Comma(cell) | Value::CommaAt(cell) => Some(Self::Cons(Rc::clone(cell))),
            Value::Function(function) => Some(Self::Function(Rc::clone(function))),
            Value::Table(_, table) | Value::Set(_, table) => Some(Self::Table(Rc::clone(table))),
            Value::Record(record) => Some(Self::Record(Rc::clone(record))),
            Value::Vector(_, vector) if vector.nests() => Some(Self::Vector(Rc::clone(vector))),
            _ => None,
        }
    }

    fn branch(node: &Branch<Value, SLOTS>) -> Self {
        match node {
            Branch::Inner(nodes) => Self::Branch(Rc::clone(nodes)),
            Branch::Leaf(slots) => Self::Leaf(Rc::clone(slots)),
        }
    }

    fn key(&self) -> *const () {
        match self {
            Self::Cell(cell) => Rc::as_ptr(cell).cast(),
            Self::Env(env) => Rc::as_ptr(env).cast(),
            Self::Function(function) => Rc::as_ptr(function).cast(),
            Self::Code(code) => Rc::as_ptr(code).cast(),
            Self::Members(members) => Rc::as_ptr(members).cast(),
            Self::Cons(cell) => Rc::as_ptr(cell).cast(),
            Self::Table(table) => Rc::as_ptr(table).cast(),
            Self::Record(record) => Rc::as_ptr(record).cast(),
            Self::Array(array) => Rc::as_ptr(array).cast(),
            Self::Vector(vector) => Rc::as_ptr(vector).cast(),
            Self::Branch(nodes) => Rc::as_ptr(nodes).cast(),
            Self::Leaf(slots) => Rc::as_ptr(slots).cast(),
        }
    }

    fn count(&self) -> usize {
        match self {
            Self::Cell(cell) => Rc::strong_count(cell),
            Self::Env(env) => Rc::strong_count(env),
            Self::Function(function) => Rc::strong_count(function),
            Self::Code(code) => Rc::strong_count(code),
            Self::Members(members) => Rc::strong_count(members),
            Self::Cons(cell) => Rc::strong_count(cell),
            Self::Table(table) => Rc::strong_count(table),
            Self::Record(record) => Rc::strong_count(record),
            Self::Array(array) => Rc::strong_count(array),
            Self::Vector(vector) => Rc::strong_count(vector),
            Self::Branch(nodes) => Rc::strong_count(nodes),
            Self::Leaf(slots) => Rc::strong_count(slots),
        }
    }

    fn size(&self) -> usize {
        1 + match self {
            Self::Cell(_) | Self::Function(_) | Self::Cons(_) => 0,
            Self::Env(env) => env.upvalues.len(),
            Self::Code(code) => code.constants.len() + code.functions.len(),
            Self::Members(members) => members.len(),
            Self::Table(table) => table.newest().flat().map_or(0, <[_]>::len),
            Self::Record(record) => record.values.len(),
            Self::Array(array) => array.places(),
            Self::Vector(vector) => vector.newest().tail().len(),
            Self::Branch(nodes) => nodes.len(),
            Self::Leaf(slots) => slots.len(),
        }
    }

    fn children(&self, into: &mut Vec<Self>) {
        match self {
            Self::Cell(cell) => into.extend(Self::of(&cell.borrow())),
            Self::Env(env) => {
                into.extend(env.upvalues.iter().filter_map(|upvalue| match upvalue {
                    Upvalue::Cell(cell) => Some(Self::Cell(Rc::clone(cell))),
                    Upvalue::Group(env) => Some(Self::Env(Rc::clone(env))),
                    Upvalue::Tag(_) => None,
                }));
                into.extend(env.members.clone().map(Self::Members));
            }
            Self::Function(function) => {
                into.extend(function.env.clone().map(Self::Env));
                into.push(Self::Code(Rc::clone(&function.code)));
                if let Runs::Walk(walk) = &function.runs {
                    into.extend(walk.borrow().iter().filter_map(Self::of));
                }
            }
            Self::Code(code) => {
                into.extend(code.constants.iter().filter_map(Self::of));
                into.extend(code.functions.iter().map(|nested| Self::Code(Rc::clone(&nested.code))));
                into.extend(code.groups.iter().map(|group| Self::Members(Rc::clone(&group.members))));
            }
            Self::Members(members) => into.extend(members.iter().cloned().map(Self::Code)),
            Self::Cons(cell) => into.extend(Self::of(&cell.first).into_iter().chain(Self::of(&cell.rest))),
            Self::Table(table) => {
                match &table.newest().body {
                    Body::Flat(pairs) => {
                        into.extend(pairs.iter().flat_map(|(key, value)| [key, value]).filter_map(Self::of));
                    }
                    Body::Ordered(ordered) => {
                        into.push(Self::Array(Rc::clone(ordered.array())));
                        into.extend(ordered.changed().filter_map(Self::of));
                    }
                }
                into.extend(table.recorded().iter().filter_map(Self::of));
            }
            Self::Record(record) => into.extend(record.values.iter().filter_map(Self::of)),
            Self::Array(array) => into.extend(array.values().filter_map(Self::of)),
            Self::Vector(stamped) => {
                let vector = stamped.newest();
                into.extend(vector.tail().iter().filter_map(Self::of));
                into.extend(vector.root().map(Self::branch));
                into.extend(stamped.recorded().iter().filter_map(Self::of));
            }
            Self::Branch(nodes) => into.extend(nodes.iter().map(Self::branch)),
            Self::Leaf(slots) => into.extend(slots.iter().filter_map(Self::of)),
        }
    }
}

thread_local! {
    static CANDIDATES: RefCell<HashMap<*const Cell, Weak<Cell>>> = RefCell::new(HashMap::default());
}

pub(crate) fn remember(cell: &Rc<Cell>) {
    CANDIDATES.with_borrow_mut(|candidates| {
        if candidates.len() == candidates.capacity() {
            prune(candidates);
        }
        candidates.insert(Rc::as_ptr(cell), Rc::downgrade(cell));
    });
}

fn prune(candidates: &mut HashMap<*const Cell, Weak<Cell>>) {
    candidates.retain(|_, cell| cell.strong_count() > 0);
}

impl Interpreter {
    pub(crate) fn collect_when_due(&mut self) {
        if self.kept <= FEW
            || made::total().wrapping_sub(self.made_at_collection) >= self.kept.saturating_mul(MADE_PER_KEPT)
        {
            self.collect_cycles();
        }
    }

    pub(crate) fn collect_cycles(&mut self) {
        let candidates = CANDIDATES
            .try_with(|candidates| candidates.borrow().values().filter_map(Weak::upgrade).map(Node::Cell).collect());
        let mut pending: Vec<Node> = candidates.unwrap_or_default();
        let structures: Vec<Node> = stamps::candidates()
            .into_iter()
            .map(|candidate| match candidate {
                Candidate::Table(table) => Node::Table(table),
                Candidate::Vector(vector) => Node::Vector(vector),
            })
            .collect();
        let noted: HashSet<*const ()> = structures.iter().map(Node::key).collect();
        pending.extend(structures);
        let mut graph = HashMap::default();
        while let Some(node) = pending.pop() {
            if let Seen::Vacant(entry) = graph.entry(node.key()) {
                node.children(&mut pending);
                entry.insert(node);
            }
        }
        let mut outside: HashMap<_, _> = graph.iter().map(|(&key, node)| (key, node.count() - 1)).collect();
        for node in graph.values() {
            node.children(&mut pending);
            for child in pending.drain(..) {
                if let Some(count) = outside.get_mut(&child.key()) {
                    *count -= 1;
                }
            }
        }
        let mut reached: Vec<_> = outside.into_iter().filter(|&(_, count)| count > 0).map(|(key, _)| key).collect();
        let mut live = HashSet::default();
        self.kept = 0;
        while let Some(key) = reached.pop() {
            if live.insert(key) {
                let node = &graph[&key];
                self.kept += node.size() as u64;
                node.children(&mut pending);
                reached.extend(pending.drain(..).map(|child| child.key()));
            }
        }
        for (key, node) in &graph {
            if live.contains(key) {
                continue;
            }
            match node {
                Node::Cell(cell) => drop(cell.replace(Value::Empty)),
                Node::Table(table) if noted.contains(key) => table.clear(),
                Node::Vector(vector) if noted.contains(key) => vector.clear(),
                _ => {}
            }
        }
        self.made_at_collection = made::total();
        drop(graph);
        let _pruned = CANDIDATES.try_with(|candidates| prune(&mut candidates.borrow_mut()));
    }
}
