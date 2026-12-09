use std::collections::HashSet;
use std::mem;
use std::rc::Rc;

use crate::analyzer::{Block, Kind, Lambda, Local, Node, Parameters, Target, Template};
use crate::hash::ByAddress;

type Live = Vec<Rc<Local>>;

const SCANNED: usize = 4096;

struct Liveness {
    marks: bool,
    blocks: Vec<(*const Block, Live)>,
    kept: Live,
}

pub(crate) fn mark_form(node: &Node) {
    Liveness::new().node(node, &mut Live::new());
}

pub(crate) fn mark_function(lambda: &Lambda) {
    let mut liveness = Liveness::new();
    let mut live = Live::new();
    match &lambda.block {
        Some(block) => liveness.block(block, &lambda.body, &mut live),
        None => liveness.body(&lambda.body, &mut live),
    }
    liveness.parameters(&lambda.parameters, &mut live);
}

impl Liveness {
    fn new() -> Self {
        Self { marks: true, blocks: Vec::new(), kept: Live::new() }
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
                let read = has(live, local);
                if self.marks {
                    last.set(!read && !has(&self.kept, local) && !local.captured.get());
                }
                if !read {
                    live.push(Rc::clone(local));
                }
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
                    join(live, chosen);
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
                    join(live, chosen);
                }
                self.node(key, live);
            }
            Kind::Set(pairs) => {
                for (local, value) in pairs.iter().rev() {
                    bind(local, live);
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
                    join(live, after.clone());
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
                let (after, kept) = (live.clone(), self.kept.len());
                self.kept.extend_from_slice(live);
                self.node(form, live);
                self.kept.truncate(kept);
                join(live, after);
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
        let dies = |local: &&Rc<Local>| !has(branch, local) && !has(&self.kept, local) && !local.captured.get();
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
        join(live, before);
        if marks {
            turn(self, &mut live.clone());
        }
    }

    fn block(&mut self, block: &Rc<Block>, body: &[Node], live: &mut Live) {
        let kept = self.kept.len();
        if block.nonlocal.get() {
            self.kept.extend_from_slice(live);
        }
        self.blocks.push((Rc::as_ptr(block), live.clone()));
        self.body(body, live);
        self.blocks.pop();
        self.kept.truncate(kept);
    }

    fn target(&mut self, target: &Target, live: &mut Live) {
        match target {
            Target::Name(local) => bind(local, live),
            Target::List(parameters) | Target::Vector(parameters) => self.parameters(parameters, live),
            Target::Table(keyed) => keyed.targets.iter().rev().for_each(|target| self.target(target, live)),
        }
    }

    fn parameters(&mut self, parameters: &Parameters, live: &mut Live) {
        for key in parameters.keys.iter().rev() {
            for (local, part) in key.parts.iter().flat_map(|parts| parts.locals.iter().rev()) {
                bind(local, live);
                self.node(part, live);
            }
            bind(&key.local, live);
            if matches!(key.default.kind, Kind::Constant(_) | Kind::Missing(_)) {
                continue;
            }
            let passed = live.clone();
            self.node(&key.default, live);
            let kept = live.len() >= passed.len() && live.iter().zip(&passed).all(|(now, was)| Rc::ptr_eq(now, was));
            if !kept {
                join(live, passed);
            }
        }
        if let Some(rest) = &parameters.rest {
            bind(rest, live);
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

fn has(live: &Live, local: &Rc<Local>) -> bool {
    live.iter().any(|held| Rc::ptr_eq(held, local))
}

fn bind(local: &Rc<Local>, live: &mut Live) {
    live.retain(|held| !Rc::ptr_eq(held, local));
}

fn join(live: &mut Live, other: Live) {
    if live.len().saturating_mul(other.len()) <= SCANNED {
        for local in other {
            if !has(live, &local) {
                live.push(local);
            }
        }
        return;
    }
    let held: HashSet<*const Local, ByAddress> = live.iter().map(Rc::as_ptr).collect();
    live.extend(other.into_iter().filter(|local| !held.contains(&Rc::as_ptr(local))));
}
