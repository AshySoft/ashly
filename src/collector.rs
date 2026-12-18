use std::collections::hash_map::Entry as Seen;

use crate::Interpreter;
use crate::code::{Cell, Code, Env, Members, Upvalue, read_cell};
use crate::hash::{HashMap, HashSet};
use crate::layout::{self, Counted, List};
use crate::made;
use crate::record::Record;
use crate::stamps::Stamped;
use crate::table::{Body, Storage, Table};
use crate::value::{Cons, Function, Runs, Value};
use crate::vector::{Branch, Node as Child, SLOTS, Vector};

const FEW: u64 = 64;
const MADE_PER_KEPT: u64 = 16;

enum Node {
    Cell(Counted<Cell>),
    Env(Counted<Env>),
    Function(Counted<Function>),
    Code(Counted<Code>),
    Members(Counted<Members>),
    Cons(Counted<Cons>),
    Table(Counted<Stamped<Table>>),
    Record(Counted<Record>),
    Storage(Counted<Storage>),
    Vector(Counted<Stamped<Vector>>),
    Branch(Counted<Branch<Value, SLOTS>>),
    Leaf(Counted<[Value; SLOTS]>),
}

impl Node {
    fn of(value: &Value) -> Option<Self> {
        match value {
            Value::Cons(cell) | Value::Comma(cell) | Value::CommaAt(cell) => Some(Self::Cons(Counted::clone(cell))),
            Value::Function(function) => Some(Self::Function(Counted::clone(function))),
            Value::Table(_, table) | Value::Set(_, table) => Some(Self::Table(Counted::clone(table))),
            Value::Record(record) => Some(Self::Record(Counted::clone(record))),
            Value::Vector(_, vector) if vector.nests() => Some(Self::Vector(Counted::clone(vector))),
            _ => None,
        }
    }

    fn branch(node: &Child<Value, SLOTS>) -> Self {
        match node {
            Child::Inner(nodes) => Self::Branch(Counted::clone(nodes)),
            Child::Leaf(slots) => Self::Leaf(Counted::clone(slots)),
        }
    }

    fn key(&self) -> *const () {
        match self {
            Self::Cell(cell) => Counted::as_ptr(cell).cast(),
            Self::Env(env) => Counted::as_ptr(env).cast(),
            Self::Function(function) => Counted::as_ptr(function).cast(),
            Self::Code(code) => Counted::as_ptr(code).cast(),
            Self::Members(members) => Counted::as_ptr(members).cast(),
            Self::Cons(cell) => Counted::as_ptr(cell).cast(),
            Self::Table(table) => Counted::as_ptr(table).cast(),
            Self::Record(record) => Counted::as_ptr(record).cast(),
            Self::Storage(storage) => Counted::as_ptr(storage).cast(),
            Self::Vector(vector) => Counted::as_ptr(vector).cast(),
            Self::Branch(nodes) => Counted::as_ptr(nodes).cast(),
            Self::Leaf(slots) => Counted::as_ptr(slots).cast(),
        }
    }

    fn count(&self) -> usize {
        match self {
            Self::Cell(cell) => Counted::count(cell) as usize,
            Self::Env(env) => Counted::count(env) as usize,
            Self::Function(function) => Counted::count(function) as usize,
            Self::Code(code) => Counted::count(code) as usize,
            Self::Members(members) => Counted::count(members) as usize,
            Self::Cons(cell) => Counted::count(cell) as usize,
            Self::Table(table) => Counted::count(table) as usize,
            Self::Record(record) => Counted::count(record) as usize,
            Self::Storage(storage) => Counted::count(storage) as usize,
            Self::Vector(vector) => Counted::count(vector) as usize,
            Self::Branch(nodes) => Counted::count(nodes) as usize,
            Self::Leaf(slots) => Counted::count(slots) as usize,
        }
    }

    fn size(&self) -> usize {
        1 + match self {
            Self::Cell(_) | Self::Function(_) | Self::Cons(_) => 0,
            Self::Env(env) => Counted::parts(env).len(),
            Self::Code(code) => code.constants.len() + code.functions.len(),
            Self::Members(members) => Counted::parts(members).len(),
            Self::Table(table) => table.newest().flat().map_or(0, <[_]>::len),
            Self::Record(record) => record.values().len(),
            Self::Storage(storage) => storage.places(),
            Self::Vector(vector) => vector.newest().tail().len(),
            Self::Branch(nodes) => Counted::parts(nodes).len(),
            Self::Leaf(slots) => slots.len(),
        }
    }

    fn children(&self, into: &mut Vec<Self>) {
        match self {
            Self::Cell(cell) => into.extend(Self::of(&read_cell(cell))),
            Self::Env(env) => {
                into.extend(Counted::parts(env).iter().filter_map(|upvalue| match upvalue {
                    Upvalue::Cell(cell) => Some(Self::Cell(Counted::clone(cell))),
                    Upvalue::Group(env) => Some(Self::Env(Counted::clone(env))),
                    Upvalue::Tag(_) => None,
                }));
                into.extend(env.members.clone().map(Self::Members));
            }
            Self::Function(function) => {
                into.extend(function.env.clone().map(Self::Env));
                into.push(Self::Code(Counted::clone(&function.code)));
                if let Runs::Walk(walk) = &function.runs {
                    into.extend(walk.borrow().iter().filter_map(Self::of));
                }
            }
            Self::Code(code) => {
                into.extend(code.constants.iter().filter_map(Self::of));
                into.extend(code.functions.iter().map(|nested| Self::Code(Counted::clone(&nested.code))));
                into.extend(code.groups.iter().map(|group| Self::Members(Counted::clone(&group.members))));
            }
            Self::Members(members) => into.extend(Counted::parts(members).iter().cloned().map(Self::Code)),
            Self::Cons(cell) => into.extend(Self::of(&cell.first).into_iter().chain(Self::of(&cell.rest))),
            Self::Table(table) => {
                match &table.newest().body {
                    Body::Flat(pairs) => {
                        into.extend(pairs.iter().flat_map(|pair| [&pair.key, &pair.value]).filter_map(Self::of));
                    }
                    Body::Ordered(ordered) => {
                        into.push(Self::Storage(Counted::clone(ordered.storage())));
                        into.extend(ordered.changed().filter_map(Self::of));
                    }
                }
                into.extend(table.recorded().iter().filter_map(Self::of));
            }
            Self::Record(record) => into.extend(record.values().iter().filter_map(Self::of)),
            Self::Storage(storage) => into.extend(storage.values().filter_map(Self::of)),
            Self::Vector(stamped) => {
                let vector = stamped.newest();
                into.extend(vector.tail().iter().filter_map(Self::of));
                into.extend(vector.root().map(Self::branch));
                into.extend(stamped.recorded().iter().filter_map(Self::of));
            }
            Self::Branch(nodes) => into.extend(Counted::parts(nodes).iter().map(Self::branch)),
            Self::Leaf(slots) => into.extend(slots.iter().filter_map(Self::of)),
        }
    }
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
        let mut pending: Vec<Node> = layout::listed(List::Candidates).into_iter().map(Node::Cell).collect();
        pending.extend(layout::listed(List::Noted).into_iter().map(Node::Table));
        pending.extend(layout::listed(List::Noted).into_iter().map(Node::Vector));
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
                Node::Table(table) if Counted::is_listed(table, List::Noted) => table.clear(),
                Node::Vector(vector) if Counted::is_listed(vector, List::Noted) => vector.clear(),
                _ => {}
            }
        }
        self.made_at_collection = made::total();
        drop(graph);
    }
}
