use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::rc::{Rc, Weak};

use crate::Interpreter;
use crate::env::{Binding, Frame};
use crate::value::{Cons, Function, Value};

enum Node {
    Frame(Rc<Frame>),
    Function(Rc<Function>),
    Cons(Rc<Cons>),
}

impl Node {
    fn of(value: &Value) -> Option<Self> {
        match value {
            Value::Cons(cell) | Value::Comma(cell) | Value::CommaAt(cell) => Some(Self::Cons(Rc::clone(cell))),
            Value::Function(function) => Some(Self::Function(Rc::clone(function))),
            _ => None,
        }
    }

    fn key(&self) -> *const () {
        match self {
            Self::Frame(frame) => Rc::as_ptr(frame).cast(),
            Self::Function(function) => Rc::as_ptr(function).cast(),
            Self::Cons(cell) => Rc::as_ptr(cell).cast(),
        }
    }

    fn count(&self) -> usize {
        match self {
            Self::Frame(frame) => Rc::strong_count(frame),
            Self::Function(function) => Rc::strong_count(function),
            Self::Cons(cell) => Rc::strong_count(cell),
        }
    }

    fn children(&self, into: &mut Vec<Self>) {
        match self {
            Self::Frame(frame) => {
                into.extend(frame.next.0.clone().map(Self::Frame));
                if let Binding::Variable(_, value) = &frame.binding {
                    into.extend(Self::of(&value.borrow()));
                }
            }
            Self::Function(function) => into.extend(function.env.0.clone().map(Self::Frame)),
            Self::Cons(cell) => into.extend(Self::of(&cell.car).into_iter().chain(Self::of(&cell.cdr))),
        }
    }
}

impl Interpreter {
    pub(crate) fn remember(&mut self, frame: &Rc<Frame>) {
        if self.candidates.len() == self.candidates.capacity() {
            self.prune();
        }
        self.candidates.insert(Rc::as_ptr(frame), Rc::downgrade(frame));
    }

    pub(crate) fn collect_cycles(&mut self) {
        let mut pending: Vec<Node> = self.candidates.values().filter_map(Weak::upgrade).map(Node::Frame).collect();
        let mut graph = HashMap::new();
        while let Some(node) = pending.pop() {
            if let Entry::Vacant(entry) = graph.entry(node.key()) {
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
        let mut live = HashSet::new();
        while let Some(key) = reached.pop() {
            if live.insert(key) {
                graph[&key].children(&mut pending);
                reached.extend(pending.drain(..).map(|child| child.key()));
            }
        }
        for (key, node) in &graph {
            if let Node::Frame(frame) = node
                && let Binding::Variable(_, value) = &frame.binding
                && !live.contains(key)
            {
                *value.borrow_mut() = Value::Empty;
            }
        }
        drop(graph);
        self.prune();
    }

    fn prune(&mut self) {
        self.candidates.retain(|_, frame| frame.strong_count() > 0);
    }
}
