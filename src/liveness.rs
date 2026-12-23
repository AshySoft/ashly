use std::collections::HashMap;
use std::mem;
use std::rc::Rc;

use crate::analyzer::{Block, Kind, Lambda, Local, Node, Parameters, Target, Template};
use crate::hash::ByAddress;

#[derive(Clone, Default)]
struct Live {
    order: Vec<Rc<Local>>,
    held: HashMap<*const Local, usize, ByAddress>,
}

#[derive(Default)]
struct Kept {
    order: Vec<Rc<Local>>,
    counts: HashMap<*const Local, usize, ByAddress>,
}

struct Liveness {
    marks: bool,
    blocks: Vec<(*const Block, Live)>,
    kept: Kept,
}

pub(crate) fn mark_form(node: &Node) {
    Liveness::new().node(node, &mut Live::default());
}

pub(crate) fn mark_function(lambda: &Lambda) {
    let mut liveness = Liveness::new();
    let mut live = Live::default();
    match &lambda.block {
        Some(block) => liveness.block(block, &lambda.body, &mut live),
        None => liveness.body(&lambda.body, &mut live),
    }
    liveness.parameters(&lambda.parameters, &mut live);
}

impl Liveness {
    fn new() -> Self {
        Self { marks: true, blocks: Vec::new(), kept: Kept::default() }
    }

    fn node(&mut self, node: &Node, live: &mut Live) {
        match &node.kind {
            Kind::Constant(_)
            | Kind::Lambda(_)
            | Kind::Member(..)
            | Kind::Fn(..)
            | Kind::Macro(..)
            | Kind::Method(_)
            | Kind::Defer(_)
            | Kind::Missing(_) => {}
            Kind::Local(local, last) => {
                let read = live.has(local);
                if self.marks {
                    last.set(!read && !self.kept.has(local) && !local.captured.get());
                }
                live.push(local);
            }
            Kind::If(parts, dead) => {
                let (choices, otherwise) = parts.as_chunks();
                let after = live.clone();
                self.body(otherwise, live);
                let mut found = Vec::with_capacity(choices.len());
                for [test, then] in choices.iter().rev() {
                    let mut chosen = after.clone();
                    self.node(then, &mut chosen);
                    found.push((self.dead(live, &chosen), self.dead(&chosen, live)));
                    live.join(&chosen);
                    self.node(test, live);
                }
                if self.marks {
                    found.reverse();
                    *dead.borrow_mut() = found;
                }
            }
            Kind::Case(key, clauses) => {
                let after = live.clone();
                for (_, body) in clauses {
                    let mut chosen = after.clone();
                    self.body(body, &mut chosen);
                    live.join(&chosen);
                }
                self.node(key, live);
            }
            Kind::Set(pairs) => {
                for (local, value) in pairs.iter().rev() {
                    live.remove(local);
                    self.node(value, live);
                }
            }
            Kind::Let(bindings, body) => {
                self.body(body, live);
                for binding in bindings.iter().rev() {
                    self.target(&binding.target, live);
                    self.node(&binding.value, live);
                }
            }
            Kind::For(binding, body) => {
                self.turns(live, |liveness, live| {
                    liveness.body(body, live);
                    liveness.target(&binding.target, live);
                });
                self.node(&binding.value, live);
            }
            Kind::While(test, body) => {
                let after = live.clone();
                self.turns(live, |liveness, live| {
                    liveness.body(body, live);
                    live.join(&after);
                    liveness.node(test, live);
                });
            }
            Kind::Begin(body) | Kind::Flet(_, _, body) | Kind::Region(body) => self.body(body, live),
            Kind::Block(block, body) => self.block(block, body, live),
            Kind::Return(block, value) => {
                let block = Rc::as_ptr(block);
                let target = self.blocks.iter().rfind(|(open, _)| *open == block);
                *live = target.map(|(_, after)| after.clone()).unwrap_or_default();
                self.node(value, live);
            }
            Kind::Try(form, handler) => {
                let (after, kept) = (live.clone(), self.kept.order.len());
                self.kept.extend(live);
                self.node(form, live);
                self.kept.truncate(kept);
                live.join(&after);
                self.node(handler, live);
            }
            Kind::Const(_, value) | Kind::Sticker(_, value) => self.node(value, live),
            Kind::Call(_, arguments) => self.body(arguments, live),
            Kind::Spread(_, arguments) => {
                for (argument, _) in arguments.iter().rev() {
                    self.node(argument, live);
                }
            }
            Kind::Make(make) => self.body(&make.values, live),
            Kind::Path(path) => {
                self.node(&path.key, live);
                self.node(&path.base, live);
            }
            Kind::Template(template) => self.template(template, live),
            Kind::Table(_, values) | Kind::Record(_, values) => self.body(values, live),
        }
    }

    fn dead(&self, live: &Live, branch: &Live) -> Vec<Rc<Local>> {
        let dies = |local: &&Rc<Local>| !branch.has(local) && !self.kept.has(local) && !local.captured.get();
        live.iter().filter(dies).cloned().collect()
    }

    fn body(&mut self, body: &[Node], live: &mut Live) {
        for node in body.iter().rev() {
            self.node(node, live);
        }
    }

    fn turns(&mut self, live: &mut Live, turn: impl Fn(&mut Self, &mut Live)) {
        let mut before = live.clone();
        let marks = mem::replace(&mut self.marks, false);
        turn(self, &mut before);
        self.marks = marks;
        live.join(&before);
        if marks {
            turn(self, &mut live.clone());
        }
    }

    fn block(&mut self, block: &Rc<Block>, body: &[Node], live: &mut Live) {
        let kept = self.kept.order.len();
        if block.nonlocal.get() {
            self.kept.extend(live);
        }
        self.blocks.push((Rc::as_ptr(block), live.clone()));
        self.body(body, live);
        if let Some((_, after)) = self.blocks.pop().filter(|_| block.nonlocal.get()) {
            live.join(&after);
        }
        self.kept.truncate(kept);
    }

    fn target(&mut self, target: &Target, live: &mut Live) {
        match target {
            Target::Name(local) => live.remove(local),
            Target::List(parameters) | Target::Vector(parameters) => self.parameters(parameters, live),
            Target::Table(keyed) => keyed.targets.iter().rev().for_each(|target| self.target(target, live)),
        }
    }

    fn parameters(&mut self, parameters: &Parameters, live: &mut Live) {
        for key in parameters.keys.iter().rev() {
            for (local, part) in key.parts.iter().flat_map(|parts| parts.locals.iter().rev()) {
                live.remove(local);
                self.node(part, live);
            }
            live.remove(&key.local);
            if matches!(key.default.kind, Kind::Constant(_) | Kind::Missing(_)) {
                continue;
            }
            let passed = live.clone();
            self.node(&key.default, live);
            let kept =
                live.len() >= passed.len() && live.iter().zip(passed.iter()).all(|(now, was)| Rc::ptr_eq(now, was));
            if !kept {
                live.join(&passed);
            }
        }
        if let Some(rest) = &parameters.rest {
            live.remove(rest);
        }
        for target in parameters.required.iter().rev() {
            self.target(target, live);
        }
    }

    fn template(&mut self, template: &Template, live: &mut Live) {
        match template {
            Template::Constant(_) => {}
            Template::Unquote(node) | Template::Splice(node) => self.node(node, live),
            Template::List(parts, _) | Template::Vector(parts) | Template::Set(parts) | Template::Table(_, parts) => {
                for part in parts.iter().rev() {
                    self.template(part, live);
                }
            }
            Template::Marker(inner, _) => self.template(inner, live),
        }
    }
}

impl Live {
    fn has(&self, local: &Rc<Local>) -> bool {
        self.held.contains_key(&Rc::as_ptr(local))
    }

    fn len(&self) -> usize {
        self.held.len()
    }

    fn iter(&self) -> impl Iterator<Item = &Rc<Local>> {
        let held = &self.held;
        self.order
            .iter()
            .enumerate()
            .filter(move |(at, local)| held.get(&Rc::as_ptr(local)) == Some(at))
            .map(|(_, local)| local)
    }

    fn push(&mut self, local: &Rc<Local>) {
        if self.has(local) {
            return;
        }
        if self.order.len() > 2 * self.held.len() + 16 {
            let order: Vec<Rc<Local>> = self.iter().cloned().collect();
            self.held = order.iter().enumerate().map(|(at, local)| (Rc::as_ptr(local), at)).collect();
            self.order = order;
        }
        self.held.insert(Rc::as_ptr(local), self.order.len());
        self.order.push(Rc::clone(local));
    }

    fn remove(&mut self, local: &Rc<Local>) {
        self.held.remove(&Rc::as_ptr(local));
    }

    fn join(&mut self, other: &Self) {
        for local in other.iter() {
            self.push(local);
        }
    }
}

impl Kept {
    fn has(&self, local: &Rc<Local>) -> bool {
        self.counts.contains_key(&Rc::as_ptr(local))
    }

    fn extend(&mut self, live: &Live) {
        for local in live.iter() {
            *self.counts.entry(Rc::as_ptr(local)).or_default() += 1;
            self.order.push(Rc::clone(local));
        }
    }

    fn truncate(&mut self, length: usize) {
        while self.order.len() > length {
            let Some(local) = self.order.pop() else { break };
            let pointer = Rc::as_ptr(&local);
            if let Some(count) = self.counts.get_mut(&pointer) {
                *count -= 1;
                if *count == 0 {
                    self.counts.remove(&pointer);
                }
            }
        }
    }
}
