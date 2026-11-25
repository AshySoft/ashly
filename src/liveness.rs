use std::mem;
use std::rc::Rc;

use crate::analyzer::{Block, Kind, Lambda, Local, Node, Parameters, Target, Template, Variable};

type Live = Vec<*const Local>;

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
            | Kind::Global(_)
            | Kind::Lambda(_)
            | Kind::Fn(..)
            | Kind::Macro(..)
            | Kind::Method(_)
            | Kind::Missing(_) => {}
            Kind::Local(local, last) => {
                let place = Rc::as_ptr(local);
                let read = live.contains(&place);
                if self.marks {
                    last.set(!read && !self.kept.contains(&place) && !local.captured.get());
                }
                if !read {
                    live.push(place);
                }
            }
            Kind::If(parts) => {
                let (choices, otherwise) = parts.as_chunks();
                let after = live.clone();
                self.body(otherwise, live);
                for [test, then] in choices.iter().rev() {
                    let mut chosen = after.clone();
                    self.node(then, &mut chosen);
                    join(live, chosen);
                    self.node(test, live);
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
                for (variable, value) in pairs.iter().rev() {
                    if let Variable::Local(local) = variable {
                        bind(local, live);
                    }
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
            Kind::Begin(body) | Kind::Flet(_, _, body) => self.body(body, live),
            Kind::Block(block, body) => self.block(block, body, live),
            Kind::Return(block, value) => {
                let block = Rc::as_ptr(block);
                let target = self.blocks.iter().rfind(|(open, _)| *open == block);
                *live = target.map(|(_, after)| after.clone()).unwrap_or_default();
                self.node(value, live);
            }
            Kind::Var(_, value) => self.node(value, live),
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
            Target::List(parameters) => self.parameters(parameters, live),
        }
    }

    fn parameters(&mut self, parameters: &Parameters, live: &mut Live) {
        for key in parameters.keys.iter().rev() {
            for (local, part) in key.parts.iter().flat_map(|parts| parts.locals.iter().rev()) {
                bind(local, live);
                self.node(part, live);
            }
            bind(&key.local, live);
            let passed = live.clone();
            self.node(&key.default, live);
            join(live, passed);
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
            Template::List(parts, _) | Template::Vector(parts, _) | Template::Table(_, parts) => {
                for part in parts.iter().rev() {
                    self.template(part, live);
                }
            }
            Template::Marker(inner, _) => self.template(inner, live),
        }
    }
}

fn bind(local: &Rc<Local>, live: &mut Live) {
    live.retain(|&place| place != Rc::as_ptr(local));
}

fn join(live: &mut Live, other: Live) {
    for place in other {
        if !live.contains(&place) {
            live.push(place);
        }
    }
}
