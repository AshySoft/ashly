use std::ops::Deref;
use std::rc::Rc;
use std::{iter, mem, slice};

use crate::Interpreter;
use crate::analyzer::{
    Binding, Block, Callee, Clause, Dead, Group, Key, Kind, Lambda, Local, Make, Method, Node, Parameters, Parts, Path,
    Target, Template,
};
use crate::builtins::Builtin;
use crate::code::{
    self, Access, Called, Case, Code, Cold, GroupCode, Holder, Members, Nested, Op, Role, Row, Side, Slot, Slow,
    Storage, Tail, Typing, Update, Variable, Within,
};
use crate::error::Position;
use crate::hash::HashSet;
use crate::layout::{Array, Counted, Maybe};
use crate::liveness::{mark_form, mark_function};
use crate::record::{Type, Whole};
use crate::stack::WINDOW;
use crate::value::{Symbol, Value};
use crate::walk::PLACE;

const ZIP: &str = "zip";
const NEXT: &str = "next";

enum Right {
    Slot(Slot),
    With(i16),
}

#[derive(Clone)]
enum Entity {
    Local(Rc<Local>),
    Group(Rc<Group>),
    Block(Rc<Block>),
}

struct Exit {
    block: Option<Rc<Block>>,
    region: bool,
    depth: usize,
    builders: usize,
    windows: usize,
    stickers: usize,
    tail: bool,
    jumps: Vec<usize>,
}

struct Ending {
    block: Option<Rc<Block>>,
    last: Position,
}

struct State {
    id: usize,
    group: Option<Rc<Group>>,
    ending: Option<Ending>,
    captures: usize,
    code: Code,
    depth: usize,
    builders: usize,
    windows: usize,
    stickers: usize,
    label: usize,
    exits: Vec<Exit>,
    holders: Vec<Rc<Local>>,
    open: Vec<(usize, usize)>,
}

pub(crate) struct Compiler<'a> {
    interpreter: &'a mut Interpreter,
    states: Vec<State>,
    captures: Vec<Vec<(Entity, Access)>>,
}

impl Entity {
    fn owner(&self) -> usize {
        match self {
            Self::Local(local) => local.owner,
            Self::Group(group) => group.owner,
            Self::Block(block) => block.owner,
        }
    }

    fn slot(&self) -> usize {
        match self {
            Self::Local(local) => local.slot.get(),
            Self::Group(group) => group.slot.get(),
            Self::Block(block) => block.slot.get(),
        }
    }

    fn same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Local(left), Self::Local(right)) => Rc::ptr_eq(left, right),
            (Self::Group(left), Self::Group(right)) => Rc::ptr_eq(left, right),
            (Self::Block(left), Self::Block(right)) => Rc::ptr_eq(left, right),
            _ => false,
        }
    }
}

impl State {
    fn new(id: usize, group: Option<Rc<Group>>, captures: usize, name: Option<Symbol>, within: Option<Within>) -> Self {
        let code = Code { name, within: within.into(), ..Code::default() };
        Self {
            id,
            group,
            ending: None,
            captures,
            code,
            depth: 0,
            builders: 0,
            windows: 0,
            stickers: 0,
            label: 0,
            exits: Vec::new(),
            holders: Vec::new(),
            open: Vec::new(),
        }
    }
}

impl<'a> Compiler<'a> {
    pub(crate) fn top_level(interpreter: &'a mut Interpreter, node: &Node) -> Counted<Code> {
        let states = vec![State::new(0, None, 0, None, None)];
        let mut compiler = Self { interpreter, states, captures: vec![Vec::new()] };
        mark_form(node);
        compiler.node(node, false);
        compiler.close(node.at, None)
    }

    fn state(&mut self) -> &mut State {
        self.states.last_mut().expect("a function is being compiled")
    }

    fn open(&mut self, lambda: &Lambda, captures: usize) {
        let around = self.state();
        let within = match (&around.code.name, &around.group) {
            (Some(name), None) => Some(Within::Global(name.clone())),
            (Some(name), Some(_)) => match around.code.within.get() {
                Some(Within::Global(global)) if global.is_core() => Some(Within::Global(global.clone())),
                _ => Some(Within::Local(name.clone())),
            },
            (None, _) => around.code.within.get().cloned(),
        };
        self.states.push(State::new(lambda.id, lambda.group.clone(), captures, lambda.name.clone(), within));
    }

    fn close(&mut self, at: Position, landing: Option<usize>) -> Counted<Code> {
        let depth = self.state().depth;
        self.exit(at);
        if let Some(catch) = landing {
            self.patch(catch);
            self.state().depth = depth;
            self.emit(Slow::Return, at);
        }
        let mut state = self.states.pop().expect("a function is being compiled");
        let end = state.code.ops.len();
        for (index, _) in state.open.drain(..) {
            state.code.variables[index].end = end;
        }
        let named = |(entity, _): &(Entity, Access)| match entity {
            Entity::Local(local) => Some(local.name.clone()),
            Entity::Group(_) | Entity::Block(_) => None,
        };
        state.code.captured = self.captures[state.captures].iter().map(named).collect();
        Counted::new(state.code)
    }

    fn emit(&mut self, op: Slow, at: Position) -> usize {
        if matches!(op, Slow::Return)
            && let Some((from, _)) = self.last_read()
            && let Ok(count) = Slot::try_from(self.state().depth)
        {
            self.unemit();
            self.state().depth -= 1;
            return self.emit_op(Op::Return { from, count }, Side::default(), at);
        }
        let (pushed, popped) = match op {
            Slow::Constant(_)
            | Slow::Get(_)
            | Slow::Take(_)
            | Slow::GetCell(_)
            | Slow::GetCaptured(_)
            | Slow::Closure(_)
            | Slow::Member(_)
            | Slow::ListEnd
            | Slow::ShorthandEnd
            | Slow::VectorEnd
            | Slow::SetEnd
            | Slow::TableEnd(_)
            | Slow::Spread(_)
            | Slow::RestArgs(_)
            | Slow::Missing(_)
            | Slow::Next { .. }
            | Slow::Ask
            | Slow::NextDeferred(_)
            | Slow::Loop { .. } => (1, 0),
            Slow::Walk | Slow::WalkBeside => (3, 1),
            Slow::WalkRange(count) => (3, count),
            Slow::Pop
            | Slow::JumpIfFalse(_)
            | Slow::Case(_)
            | Slow::DefineConst(_)
            | Slow::ListPush
            | Slow::ListSplice
            | Slow::CallSplice
            | Slow::Throw { .. }
            | Slow::Asked
            | Slow::Return => (0, 1),
            Slow::Match { required, tail, .. } => (required + usize::from(tail == Tail::Rest), 1),
            Slow::MatchTable { count, .. } => (count, 1),
            Slow::Arithmetic { .. } | Slow::Compare { .. } | Slow::Cons(_) | Slow::Print(_) | Slow::Path(_) => (1, 2),
            Slow::Drop(values) | Slow::Unwind { values, .. } => (0, values),
            Slow::Builtin { count, .. }
            | Slow::Lend { count, .. }
            | Slow::Fold { count, .. }
            | Slow::Global { count, .. }
            | Slow::Local { count, .. }
            | Slow::Dynamic { count, .. }
            | Slow::Record { count, .. }
            | Slow::Make { count, .. } => (1, count),
            _ => (0, 0),
        };
        let state = self.state();
        match op {
            Slow::ListStart => state.builders += 1,
            Slow::ListEnd
            | Slow::ShorthandEnd
            | Slow::VectorEnd
            | Slow::SetEnd
            | Slow::TableEnd(_)
            | Slow::Markers(_)
            | Slow::Spread(_) => {
                state.builders -= 1;
            }
            Slow::Match { tail: Tail::Keys, .. } | Slow::Extras(_) => state.windows += 1,
            Slow::EndKeys => state.windows -= 1,
            _ => {}
        }
        let depth = state.depth;
        state.depth = depth + pushed - popped;
        state.code.deepest = state.code.deepest.max(depth + 1).max(state.depth + 1);
        if let Some((hot, mut side)) = hot(op, depth) {
            if let Op::Global { .. } | Op::TailGlobal { .. } = hot {
                let sites = &mut self.state().code.sites;
                side.builtin = u32::try_from(sites.len()).expect("a function has fewer than 2^32 calls");
                sites.push(std::cell::Cell::default());
            }
            if let Op::Clear { from, count } = hot
                && let Some(Op::Clear { from: before, count: cleared }) = self.state().code.ops.last().copied()
                && self.state().label != self.state().code.ops.len()
                && from + count == before
            {
                self.unemit();
                return self.emit_op(Op::Clear { from, count: count + cleared }, side, at);
            }
            return self.emit_op(hot, side, at);
        }
        let code = &mut self.state().code;
        let cold = u32::try_from(code.cold.len()).expect("a function has fewer than 2^32 instructions");
        let keeps = matches!(op, Slow::RestArgs(_) | Slow::Extras(_) | Slow::NextRowAgain { .. });
        code.cold.push(Cold { slow: op, depth: (!keeps).then_some(depth).into() });
        let binds = matches!(
            op,
            Slow::RestArgs(_)
                | Slow::Extras(_)
                | Slow::Keys { .. }
                | Slow::Key { .. }
                | Slow::Whole { .. }
                | Slow::Fill(_)
                | Slow::Missing(_)
                | Slow::Match { .. }
                | Slow::MatchTable { .. }
                | Slow::Typed { .. }
                | Slow::EndKeys
        );
        let builds = matches!(
            op,
            Slow::ListStart
                | Slow::ListPush
                | Slow::ListSplice
                | Slow::CallSplice
                | Slow::ListEnd
                | Slow::ShorthandEnd
                | Slow::VectorEnd
                | Slow::SetEnd
                | Slow::TableEnd(_)
                | Slow::Markers(_)
        );
        let op = match (binds, builds) {
            (true, _) => Op::Bind(cold),
            (_, true) => Op::Build(cold),
            _ => Op::Cold(cold),
        };
        self.emit_op(op, Side::default(), at)
    }

    fn emit_op(&mut self, op: Op, side: Side, at: Position) -> usize {
        let State { open, code, depth, .. } = self.state();
        while let Some(&(index, slot)) = open.last()
            && slot >= *depth
        {
            code.variables[index].end = code.ops.len();
            open.pop();
        }
        code.ops.push(op);
        code.sides.push(side);
        code.positions.push(at);
        code.ops.len() - 1
    }

    fn unemit(&mut self) {
        let code = &mut self.state().code;
        code.ops.edit().pop();
        code.sides.edit().pop();
        code.positions.edit().pop();
    }

    fn last_read(&mut self) -> Option<(Slot, bool)> {
        let state = self.state();
        let top = Slot::try_from(state.depth.checked_sub(1)?).ok()?;
        if state.label == state.code.ops.len() {
            return None;
        }
        match *state.code.ops.last()? {
            Op::Take { into, from } if into == top => Some((from, true)),
            Op::Move { into, from } if into == top => Some((from, false)),
            _ => None,
        }
    }

    fn reserve(&mut self) {
        let state = self.state();
        state.depth += 1;
        state.code.deepest = state.code.deepest.max(state.depth + 1);
    }

    fn fits(&mut self, more: usize) -> bool {
        self.state().depth + more < usize::from(Slot::MAX)
    }

    fn operand(&mut self, node: &Node, later: &[Node]) -> (Slot, bool) {
        if let Kind::Local(local, last) = &node.kind
            && !local.captured.get()
            && !later.iter().any(|node| disturbs(node, local))
        {
            self.reserve();
            return (slot(local.slot.get()), last.get());
        }
        self.node(node, false);
        (slot(self.state().depth - 1), true)
    }

    fn operands(&mut self, left: &Node, right: &Node) -> (Slot, Right, u8) {
        if let Some(with) = small(right) {
            let (left, taken) = self.operand(left, &[]);
            self.reserve();
            return (left, Right::With(with), u8::from(taken));
        }
        let (left, left_taken) = self.operand(left, slice::from_ref(right));
        let (right, right_taken) = self.operand(right, &[]);
        (left, Right::Slot(right), u8::from(left_taken) | u8::from(right_taken) << 1)
    }

    fn operation(&mut self, callee: &Callee, arguments: &[Node], into: Option<usize>, at: Position) -> bool {
        let Callee::Builtin(builtin, name) = callee else { return false };
        let operates = matches!(
            (builtin, arguments),
            (Builtin::Arithmetic(_) | Builtin::Compare(_) | Builtin::Cons, [_, _])
                | (Builtin::First | Builtin::Rest | Builtin::Empty | Builtin::Not, [_])
                | (Builtin::Get, [_, _])
        );
        let keyed = matches!((builtin, arguments), (Builtin::Get, [_, Node { kind: Kind::Constant(_), .. }]));
        if !operates || !self.fits(3) || keyed && self.state().code.constants.len() >= usize::from(Slot::MAX) {
            return false;
        }
        let depth = self.state().depth;
        let builtin_index = push(&mut self.state().code.builtins, Called { builtin: *builtin, name: name.clone() });
        let top = slot(depth);
        let into = into.map_or(top, slot);
        let (op, taken) = match (*builtin, arguments) {
            (Builtin::Arithmetic(operator), [left, right]) => match self.operands(left, right) {
                (left, Right::With(with), taken) => (Op::ArithmeticWith { operator, into, left, with }, taken),
                (left, Right::Slot(right), taken) => (Op::Arithmetic { operator, into, left, right }, taken),
            },
            (Builtin::Compare(comparison), [left, right]) => match self.operands(left, right) {
                (left, Right::With(with), taken) => (Op::CompareWith { comparison, into, left, with }, taken),
                (left, Right::Slot(right), taken) => (Op::Compare { comparison, into, left, right }, taken),
            },
            (Builtin::Cons, [first, rest]) => {
                let (first, first_taken) = self.operand(first, slice::from_ref(rest));
                let (rest, rest_taken) = self.operand(rest, &[]);
                let taken = u8::from(first_taken) | u8::from(rest_taken) << 1;
                (Op::Cons { into, first, rest, taken }, taken)
            }
            (Builtin::Get, [holder, Node { kind: Kind::Constant(key), .. }]) => {
                let (from, taken) = self.operand(holder, &[]);
                self.reserve();
                let key = slot(push(&mut self.state().code.constants, key.clone()));
                let taken = taken && from != into;
                (Op::GetKey { into, from, key, taken }, u8::from(taken))
            }
            (Builtin::Get, [holder, key]) => {
                let (from, Right::Slot(key), taken) = self.operands(holder, key) else {
                    unreachable!("a small key is a constant")
                };
                let taken = taken & !(u8::from(from == into) | u8::from(key == into) << 1);
                (Op::GetAt { into, from, key, taken }, taken)
            }
            (single, [argument]) => {
                let (from, taken) = self.operand(argument, &[]);
                let taken = taken && from != into;
                let op = match single {
                    Builtin::First => Op::First { into, from, taken },
                    Builtin::Rest => Op::Rest { into, from, taken },
                    Builtin::Empty => Op::Empty { into, from, taken },
                    _ => Op::Not { into, from, taken },
                };
                (op, u8::from(taken))
            }
            _ => unreachable!("only an operation's builtins are operated"),
        };
        let builtin = u32::try_from(builtin_index).expect("a function has fewer than 2^32 builtins");
        self.emit_op(op, Side { builtin, top, taken }, at);
        self.state().depth = depth + usize::from(usize::from(into) == depth);
        true
    }

    fn put_key(&mut self, callee: &Callee, arguments: &[Node], into: Option<usize>, at: Position) -> bool {
        let (Callee::Builtin(Builtin::Put, _), [holder, Node { kind: Kind::Constant(key), .. }, value]) =
            (callee, arguments)
        else {
            return false;
        };
        if !self.fits(3) {
            return false;
        }
        let depth = self.state().depth;
        let key = push(&mut self.state().code.constants, key.clone());
        let (from, holder_taken) = self.operand(holder, slice::from_ref(value));
        let (value, value_taken) = self.operand(value, &[]);
        let taken = u8::from(holder_taken) | u8::from(value_taken) << 1;
        let put = Slow::PutKey { into: slot(into.unwrap_or(depth)), from, value, key, taken };
        let code = &mut self.state().code;
        let cold = u32::try_from(code.cold.len()).expect("a function has fewer than 2^32 instructions");
        code.cold.push(Cold { slow: put, depth: Maybe::Nothing });
        self.emit_op(Op::Cold(cold), Side::default(), at);
        self.state().depth = depth + usize::from(into.is_none());
        true
    }

    fn condition(&mut self, test: &Node, holds: bool, at: Position) -> Vec<usize> {
        if let Some((first, second)) = both(test) {
            let mut jumps = self.condition(first, false, at);
            if holds {
                let taken = self.condition(second, true, at);
                for jump in mem::replace(&mut jumps, taken) {
                    self.patch(jump);
                }
            } else {
                jumps.extend(self.condition(second, false, at));
            }
            return jumps;
        }
        if let Some((first, second)) = either(test) {
            let mut jumps = self.condition(first, true, at);
            if holds {
                jumps.extend(self.condition(second, true, at));
            } else {
                let taken = self.condition(second, false, at);
                for jump in mem::replace(&mut jumps, taken) {
                    self.patch(jump);
                }
            }
            return jumps;
        }
        if let Kind::Call(callee, arguments) = &test.kind
            && let (Callee::Builtin(Builtin::Not, _), [inner]) = (&**callee, &**arguments)
        {
            return self.condition(inner, !holds, at);
        }
        vec![self.test(test, holds, at)]
    }

    fn test(&mut self, test: &Node, holds: bool, at: Position) -> usize {
        let depth = self.state().depth;
        if let Kind::Call(callee, arguments) = &test.kind
            && let Callee::Builtin(Builtin::Compare(comparison), name) = &**callee
            && let [left, right] = &**arguments
            && self.fits(3)
        {
            let comparison = *comparison;
            let called = Called { builtin: Builtin::Compare(comparison), name: name.clone() };
            let builtin = push(&mut self.state().code.builtins, called);
            let (op, taken) = match (self.operands(left, right), holds) {
                ((left, Right::With(with), taken), true) => (Op::WhenWith { comparison, left, with, target: 0 }, taken),
                ((left, Right::With(with), taken), false) => {
                    (Op::UnlessWith { comparison, left, with, target: 0 }, taken)
                }
                ((left, Right::Slot(right), taken), true) => (Op::When { comparison, left, right, target: 0 }, taken),
                ((left, Right::Slot(right), taken), false) => {
                    (Op::Unless { comparison, left, right, target: 0 }, taken)
                }
            };
            let builtin = u32::try_from(builtin).expect("a function has fewer than 2^32 builtins");
            let jump = self.emit_op(op, Side { builtin, top: slot(depth), taken }, test.at);
            self.state().depth = depth;
            return jump;
        }
        if !self.fits(1) {
            self.node(test, false);
            if holds {
                self.emit(Slow::Not, at);
            }
            return self.emit(Slow::JumpIfFalse(0), at);
        }
        let (from, taken) = self.operand(test, &[]);
        let op =
            if holds { Op::JumpIfTrue { from, target: 0, taken } } else { Op::JumpIfFalse { from, target: 0, taken } };
        let jump = self.emit_op(op, Side::default(), at);
        self.state().depth = depth;
        jump
    }

    fn effect(&mut self, node: &Node) {
        match &node.kind {
            Kind::Constant(_) => {}
            Kind::Local(local, _) if !local.captured.get() => {}
            Kind::Begin(body) => self.effects(body),
            Kind::If(parts, dead) => self.choose(parts, dead, node.at),
            Kind::Let(bindings, body) => {
                let depth = self.state().depth;
                for Binding { target, value, at } in bindings {
                    self.node(value, false);
                    self.name(target, *at, false);
                }
                self.effects(body);
                let values = self.state().depth - depth;
                if values > 0 {
                    self.emit(Slow::Drop(values), node.at);
                }
            }
            Kind::Set(pairs) => self.set(pairs, node.at, false),
            Kind::For(binding, body) => {
                self.walk(binding, body, node.at);
                self.state().depth -= 1;
            }
            _ => {
                self.node(node, false);
                self.emit(Slow::Pop, node.at);
            }
        }
    }

    fn choose(&mut self, parts: &[Node], dead: &Dead, at: Position) {
        let (choices, otherwise) = parts.as_chunks();
        let depth = self.state().depth;
        let quiet = otherwise.iter().all(|node| matches!(&node.kind, Kind::Constant(_)));
        let mut ends = Vec::with_capacity(choices.len());
        for (index, [test, then]) in choices.iter().enumerate() {
            let skips = self.chosen(test, dead, index, at);
            self.effect(then);
            if !quiet || index + 1 < choices.len() {
                ends.push(self.emit(Slow::Jump(0), at));
            }
            self.rejoin(skips, depth, dead, index, at);
        }
        self.effects(otherwise);
        for end in ends {
            self.patch(end);
        }
    }

    fn chosen(&mut self, test: &Node, dead: &Dead, index: usize, at: Position) -> Vec<usize> {
        let skips = self.condition(test, false, at);
        self.clear(dead, index, true, at);
        skips
    }

    fn leave(&mut self, ends: &mut Vec<usize>, tail: bool, at: Position) {
        if tail {
            self.exit(at);
        } else {
            ends.push(self.emit(Slow::Jump(0), at));
        }
    }

    fn rejoin(&mut self, skips: Vec<usize>, depth: usize, dead: &Dead, index: usize, at: Position) {
        for skip in skips {
            self.patch(skip);
        }
        self.state().depth = depth;
        self.clear(dead, index, false, at);
    }

    fn clear(&mut self, dead: &Dead, index: usize, then: bool, at: Position) {
        let dead = dead.borrow();
        let dead = dead.get(index).map(|(now, otherwise)| if then { now } else { otherwise });
        let held = |local: &&Rc<Local>| {
            self.states.last().is_some_and(|state| state.holders.iter().any(|held| Rc::ptr_eq(held, local)))
        };
        let mut slots: Vec<usize> = dead.into_iter().flatten().filter(held).map(|local| local.slot.get()).collect();
        slots.sort_unstable_by(|left, right| right.cmp(left));
        for from in slots.into_iter().filter_map(|slot| Slot::try_from(slot).ok()) {
            self.emit_op(Op::Clear { from, count: 1 }, Side::default(), at);
        }
    }

    fn effects(&mut self, body: &[Node]) {
        for node in body {
            self.effect(node);
        }
    }

    fn assign(&mut self, local: &Local, value: &Node) {
        let depth = self.state().depth;
        if !self.fits(3) {
            self.node(value, false);
            self.emit(Slow::Set(local.slot.get()), value.at);
            self.emit(Slow::Pop, value.at);
            return;
        }
        let into = slot(local.slot.get());
        if let Kind::Call(callee, arguments) = &value.kind
            && (self.operation(callee, arguments, Some(local.slot.get()), value.at)
                || self.put_key(callee, arguments, Some(local.slot.get()), value.at))
        {
            return;
        }
        self.node(value, false);
        let op = match self.last_read() {
            Some((from, taken)) => {
                self.unemit();
                if taken { Op::Put { into, from } } else { Op::Store { into, from } }
            }
            None => Op::Put { into, from: slot(depth) },
        };
        self.emit_op(op, Side::default(), value.at);
        self.state().depth = depth;
    }

    fn patch(&mut self, at: usize) {
        let state = self.state();
        let here = state.code.ops.len();
        state.label = here;
        let code = &mut state.code;
        let target = u32::try_from(here).expect("a function has fewer than 2^32 instructions");
        match &mut code.ops[at] {
            Op::Unless { target: near, .. }
            | Op::UnlessWith { target: near, .. }
            | Op::When { target: near, .. }
            | Op::WhenWith { target: near, .. } => {
                if let Ok(here) = u16::try_from(here) {
                    *near = here;
                } else {
                    let cold = u32::try_from(code.cold.len()).expect("a function has fewer than 2^32 instructions");
                    code.cold.push(Cold { slow: Slow::Far { op: code.ops[at], target: here }, depth: Maybe::Nothing });
                    code.ops[at] = Op::Cold(cold);
                }
            }
            Op::Jump(jump)
            | Op::JumpIfFalse { target: jump, .. }
            | Op::JumpIfTrue { target: jump, .. }
            | Op::Next { target: jump, .. }
            | Op::NextPair { target: jump, .. } => *jump = target,
            Op::Cold(cold) | Op::Bind(cold) | Op::Build(cold) => match &mut code.cold[*cold as usize].slow {
                Slow::Far { target, .. }
                | Slow::Jump(target)
                | Slow::JumpIfFalse(target)
                | Slow::Key { target, .. }
                | Slow::Whole { target, .. }
                | Slow::Next { target, .. }
                | Slow::NextPair { target, .. }
                | Slow::Ended { target, .. }
                | Slow::NextRow { target, .. }
                | Slow::NextRowAgain { target, .. }
                | Slow::Catch { target, .. }
                | Slow::Region(target)
                | Slow::NextDeferred(target)
                | Slow::Try(target) => *target = here,
                _ => unreachable!("only jumps are patched"),
            },
            _ => unreachable!("only jumps are patched"),
        }
    }

    fn cell(&mut self) -> usize {
        let code = &mut self.state().code;
        code.cells += 1;
        code.cells - 1
    }

    fn constant(&mut self, value: Value, at: Position) {
        let index = push(&mut self.state().code.constants, value);
        self.emit(Slow::Constant(index), at);
    }

    fn access(&mut self, function: usize, entity: &Entity) -> Access {
        let state = &self.states[function];
        if entity.owner() == state.id {
            return Access::Cell(entity.slot());
        }
        if let (Entity::Group(group), Some(own)) = (entity, &state.group)
            && Rc::ptr_eq(own, group)
        {
            return Access::Own;
        }
        let captures = state.captures;
        if let Some(index) = self.captures[captures].iter().position(|(captured, _)| captured.same(entity)) {
            return Access::Captured(index);
        }
        let source = self.access(function - 1, entity);
        Access::Captured(push(&mut self.captures[captures], (entity.clone(), source)))
    }

    fn reach(&mut self, entity: &Entity) -> Access {
        self.access(self.states.len() - 1, entity)
    }

    fn captured(&mut self, captures: usize) -> Array<Access> {
        self.captures[captures].iter().map(|&(_, access)| access).collect()
    }

    fn node(&mut self, node: &Node, tail: bool) {
        let at = node.at;
        match &node.kind {
            Kind::Make(make) => self.make(make, tail, at),
            Kind::Constant(value) => self.constant(value.clone(), at),
            Kind::Local(local, last) => self.get(local, last.get(), at),
            Kind::Lambda(lambda) => {
                let function = self.nested(lambda);
                self.emit(Slow::Closure(function), at);
            }
            Kind::Member(group, member) => {
                let group = self.reach(&Entity::Group(Rc::clone(group)));
                let callee = push(&mut self.state().code.callees, code::Local { group, member: *member });
                self.emit(Slow::Member(callee), at);
            }
            Kind::If(parts, dead) => self.branch(parts, dead, tail, at),
            Kind::Case(key, clauses) => self.case(key, clauses, tail, at),
            Kind::Begin(body) => self.body(body, tail),
            Kind::Set(pairs) => self.set(pairs, at, true),
            Kind::Let(bindings, body) => self.bind(bindings, body, tail, at),
            Kind::For(binding, body) => self.walk(binding, body, at),
            Kind::While(test, body) => self.repeat(test, body, at),
            Kind::Flet(group, lambdas, body) => self.flet(group, lambdas, body, tail, at),
            Kind::Block(block, body) => {
                self.block(block, body, tail, at);
            }
            Kind::Return(block, value) => self.return_from(block, value, at),
            Kind::Try(form, handler) => self.attempt(form, handler, tail, at),
            Kind::Defer(lambda) => {
                let function = self.nested(lambda);
                let code = &mut self.state().code.functions[function].code;
                Counted::get_mut(code).expect("a function just compiled is held once").role = Role::Deferred;
                self.emit(Slow::Closure(function), at);
                self.emit(Slow::Defer, at);
            }
            Kind::Region(body) => self.region(body, at),
            Kind::Fn(name, lambda) => self.define(name, lambda, at, false),
            Kind::Macro(name, lambda) => self.define(name, lambda, at, true),
            Kind::Method(method) => self.method(method, at),
            Kind::Const(name, value) => {
                self.node(value, false);
                let global = self.interpreter.globals.id(name);
                self.emit(Slow::DefineConst(global), at);
                self.constant(Value::Symbol(name.clone()), at);
            }
            Kind::Call(callee, arguments) => self.call(callee, arguments, tail, at),
            Kind::Spread(callee, arguments) => self.spread(callee, arguments, tail, at),
            Kind::Table(keys, values) => {
                self.emit(Slow::ListStart, at);
                for value in values {
                    self.node(value, false);
                    self.emit(Slow::ListPush, at);
                }
                self.end_table(keys, at);
            }
            Kind::Record(made_as, fields) => self.record(made_as, fields, at),
            Kind::Path(path) => self.path(path, at),
            Kind::Missing(keyword) => self.missing(keyword, at),
            Kind::Template(template) => self.build(template, at),
            Kind::Sticker(sticker, inner) => self.stick(*sticker, inner, tail, at),
        }
    }

    fn stick(&mut self, sticker: usize, inner: &Node, tail: bool, at: Position) {
        let tail = tail && !escapes(inner, &mut Vec::new());
        self.emit(Slow::Reach { sticker, tail }, at);
        if tail {
            self.node(inner, true);
            return;
        }
        self.state().stickers += 1;
        self.node(inner, false);
        self.state().stickers -= 1;
        self.emit(Slow::Stick, at);
    }

    fn method(&mut self, method: &Method, at: Position) {
        let Method { name, wanted, lambda, source } = method;
        let function = self.nested(lambda);
        let global = self.interpreter.operators.id(name);
        let method = code::MethodCode { global, function, wanted: Counted::clone(wanted), source: *source };
        let method = push(&mut self.state().code.methods, method);
        self.emit(Slow::DefineMethod(method), at);
        self.constant(Value::Symbol(name.clone()), at);
    }

    fn record(&mut self, made_as: &Counted<Type>, fields: &[Node], at: Position) {
        for field in fields {
            self.node(field, false);
        }
        let made_as = push(&mut self.state().code.types, Counted::clone(made_as));
        self.emit(Slow::Record { made_as, count: fields.len() }, at);
    }

    fn path(&mut self, path: &Path, at: Position) {
        self.node(&path.base, false);
        self.node(&path.key, false);
        let keys = path.rest.iter().map(|(key, _)| key.clone()).collect();
        let places = iter::once(path.at).chain(path.rest.iter().map(|&(_, at)| at)).collect();
        let path = push(&mut self.state().code.paths, code::Path { keys, places });
        self.emit(Slow::Path(path), at);
    }

    fn make(&mut self, make: &Make, tail: bool, at: Position) {
        for value in &make.values {
            self.node(value, false);
        }
        let global = self.interpreter.operators.id(&make.name);
        let count = make.keywords.len();
        let made = code::Make { global, plan: make.plan.clone(), keywords: make.keywords.to_vec().into() };
        let make = push(&mut self.state().code.makes, made);
        self.emit(Slow::Make { make, count, tail }, at);
    }

    fn missing(&mut self, keyword: &Symbol, at: Position) {
        let keyword = push(&mut self.state().code.symbols, keyword.clone());
        self.emit(Slow::Missing(keyword), at);
    }

    fn define(&mut self, name: &Symbol, lambda: &Lambda, at: Position, expands: bool) {
        let function = self.nested(lambda);
        if expands && at.in_core() {
            let code = &mut self.state().code.functions[function].code;
            Counted::get_mut(code).expect("a function just compiled is held once").role = Role::CoreMacro;
        }
        let global = self.interpreter.operators.id(name);
        let define = if expands { Slow::DefineMacro { global, function } } else { Slow::DefineFn { global, function } };
        self.emit(define, at);
        self.constant(Value::Symbol(name.clone()), at);
    }

    fn body(&mut self, body: &[Node], tail: bool) {
        if let Some((last, before)) = body.split_last() {
            self.effects(before);
            self.node(last, tail);
        }
    }

    fn branch(&mut self, parts: &[Node], dead: &Dead, tail: bool, at: Position) {
        let (choices, otherwise) = parts.as_chunks();
        let depth = self.state().depth;
        let mut ends = Vec::with_capacity(choices.len());
        for (index, [test, then]) in choices.iter().enumerate() {
            let skips = self.chosen(test, dead, index, at);
            self.node(then, tail);
            self.leave(&mut ends, tail, at);
            self.rejoin(skips, depth, dead, index, at);
        }
        self.body(otherwise, tail);
        for end in ends {
            self.patch(end);
        }
    }

    fn case(&mut self, key: &Node, clauses: &[Clause], tail: bool, at: Position) {
        self.node(key, false);
        let table = push(&mut self.state().code.cases, Array::new());
        self.emit(Slow::Case(table), at);
        let depth = self.state().depth;
        let mut ends = Vec::with_capacity(clauses.len());
        for (values, body) in clauses {
            let code = &mut self.state().code;
            let target = code.ops.len();
            code.cases[table].extend(values.iter().map(|value| Case { value: value.clone(), target }));
            self.state().label = target;
            self.state().depth = depth;
            self.body(body, tail);
            if tail {
                self.exit(at);
            } else {
                ends.push(self.emit(Slow::Jump(0), at));
            }
        }
        for end in ends {
            self.patch(end);
        }
        self.state().depth = depth + 1;
    }

    fn get(&mut self, local: &Rc<Local>, last: bool, at: Position) {
        let op = if local.captured.get() {
            match self.reach(&Entity::Local(Rc::clone(local))) {
                Access::Captured(index) => Slow::GetCaptured(index),
                _ => Slow::GetCell(local.slot.get()),
            }
        } else if last {
            Slow::Take(local.slot.get())
        } else {
            Slow::Get(local.slot.get())
        };
        self.emit(op, at);
    }

    fn set(&mut self, pairs: &[(Rc<Local>, Box<Node>)], at: Position, keep: bool) {
        for (index, (local, value)) in pairs.iter().enumerate() {
            if keep && index > 0 {
                self.emit(Slow::Pop, at);
            }
            let (holder, quick) = (self.holder(local), local.typed.is_none());
            if quick
                && let Some(holder) = holder
                && let Kind::Call(callee, arguments) = &value.kind
                && let Callee::Builtin(builtin, _) = &**callee
                && builtin.changes()
                && arguments.first().is_some_and(|first| reads(first, local))
            {
                self.invoke(callee, arguments, false, value.at);
                self.update(holder);
                if !keep {
                    self.emit(Slow::Pop, at);
                }
                continue;
            }
            if quick && let (false, None) = (keep, holder) {
                self.assign(local, value);
                continue;
            }
            if quick
                && let (false, Some(holder)) = (keep, holder)
                && self.fits(1)
            {
                self.hold(holder, value);
                continue;
            }
            self.node(value, false);
            let top = self.state().depth - 1;
            self.check(local, top, false, at);
            let op = match holder {
                Some(Holder::Cell(cell)) => Slow::SetCell(cell),
                Some(Holder::Captured(index)) => Slow::SetCaptured(index),
                None => Slow::Set(local.slot.get()),
            };
            self.emit(op, at);
            if !keep {
                self.emit(Slow::Pop, at);
            }
        }
    }

    fn hold(&mut self, holder: Holder, value: &Node) {
        let depth = self.state().depth;
        self.node(value, false);
        let (from, taken) = match self.last_read() {
            Some(read) => {
                self.unemit();
                read
            }
            None => (slot(depth), true),
        };
        let index = |index: usize| u32::try_from(index).expect("a function has fewer than 2^32 holders");
        let op = match holder {
            Holder::Cell(cell) => Op::SetCell { from, taken, cell: index(cell) },
            Holder::Captured(captured) => Op::SetCaptured { from, taken, index: index(captured) },
        };
        self.emit_op(op, Side::default(), value.at);
        self.state().depth = depth;
    }

    fn holder(&mut self, local: &Rc<Local>) -> Option<Holder> {
        if !local.captured.get() {
            return None;
        }
        match self.reach(&Entity::Local(Rc::clone(local))) {
            Access::Captured(index) => Some(Holder::Captured(index)),
            _ => Some(Holder::Cell(local.slot.get())),
        }
    }

    fn update(&mut self, holder: Holder) {
        let depth = self.state().depth;
        let code = &mut self.state().code;
        code.sides.edit().pop();
        let (builtin, count) = match code.ops.edit().pop() {
            Some(Op::Builtin { count, builtin, .. }) => (builtin as usize, usize::from(count)),
            Some(Op::Cold(cold)) => match code.cold[cold as usize].slow {
                Slow::Builtin { builtin, count } => (builtin, count),
                _ => unreachable!("a builtin was called"),
            },
            _ => unreachable!("a builtin was called"),
        };
        let update = push(&mut code.updates, Update { holder, builtin, count });
        let cold = u32::try_from(code.cold.len()).expect("a function has fewer than 2^32 instructions");
        code.cold.push(Cold { slow: Slow::Update(update), depth: Maybe::Just(depth - 1 + count) });
        code.ops.push(Op::Cold(cold));
        code.sides.push(Side::default());
    }

    fn bind(&mut self, bindings: &[Binding], body: &[Node], tail: bool, at: Position) {
        let depth = self.state().depth;
        for Binding { target, value, at } in bindings {
            self.node(value, false);
            self.name(target, *at, false);
        }
        let values = self.state().depth - depth;
        self.body(body, tail);
        if tail {
            return;
        }
        if values > 0 {
            self.emit(Slow::Unwind { values, builders: 0 }, at);
        }
        self.state().depth = depth + 1;
    }

    fn walk(&mut self, Binding { target, value, at: bound }: &Binding, body: &[Node], at: Position) {
        let slot = self.state().depth;
        let zipped = match &value.kind {
            Kind::Call(callee, walked) if matches!(&**callee, Callee::Global(name) if name.is_core_named(ZIP)) => {
                &**walked
            }
            _ => &[],
        };
        for (index, walked) in zipped.iter().enumerate() {
            self.place(walked, if index == 0 { Slow::Walk } else { Slow::WalkBeside }, value.at);
        }
        if zipped.is_empty() {
            self.place(value, Slow::Walk, *bound);
        }
        let (depth, start) = (self.state().depth, self.state().code.ops.len());
        if let (0, Target::Name(local)) = (zipped.len(), target) {
            let enter = self.emit(Slow::Jump(0), *bound);
            let looped = self.state().code.ops.len();
            self.reserve();
            self.declare(local, *bound);
            self.effects(body);
            let values = self.state().depth - depth - 1;
            if values > 0 {
                self.emit(Slow::Drop(values), at);
            }
            self.patch(enter);
            self.state().depth = depth;
            self.emit(Slow::Loop { slot, target: looped }, *bound);
            self.emit(Slow::Again { slot, target: looped }, *bound);
            self.state().depth = slot + 1;
            return;
        }
        let next = match (zipped.len(), names(target)) {
            (0, _) => {
                let pair =
                    pattern_of_two(target).map(|two| (two, self.emit(Slow::NextPair { slot, target: 0 }, *bound)));
                let next = self.emit(Slow::Next { slot, target: 0 }, *bound);
                self.emit(Slow::Ended { slot, target: 0 }, *bound);
                match pair {
                    Some((two, pair)) => self.matched(two, *bound, false, Some(pair), false),
                    None => self.name(target, *bound, false),
                }
                next
            }
            (count, Some(names)) if names.len() == count => {
                let next = self.next_row(Row { slot, count, spread: true }, *bound);
                for (index, name) in names.into_iter().enumerate() {
                    name.slot.set(depth + index);
                    self.enclose(name, *bound);
                }
                next
            }
            (count, _) => {
                let next = self.next_row(Row { slot, count, spread: false }, *bound);
                self.name(target, *bound, false);
                next
            }
        };
        self.effects(body);
        let values = self.state().depth - depth;
        self.emit(Slow::Drop(values), at);
        self.emit(Slow::Jump(start), at);
        self.patch(next);
        self.patch(next + 1);
        self.state().depth = slot + 1;
    }

    fn repeat(&mut self, test: &Node, body: &[Node], at: Position) {
        let start = self.state().code.ops.len();
        let ends = self.condition(test, false, at);
        self.effects(body);
        self.emit(Slow::Jump(start), at);
        for end in ends {
            self.patch(end);
        }
        self.constant(Value::Empty, at);
    }

    fn place(&mut self, walked: &Node, walk: Slow, at: Position) {
        match &walked.kind {
            Kind::Call(callee, arguments) if matches!(**callee, Callee::Builtin(Builtin::Range, _)) => {
                for argument in arguments {
                    self.node(argument, false);
                }
                self.emit(Slow::WalkRange(arguments.len()), walked.at);
            }
            _ => {
                self.node(walked, false);
                self.emit(walk, at);
            }
        }
    }

    fn next_row(&mut self, row: Row, at: Position) -> usize {
        let index = push(&mut self.state().code.rows, row);
        let next = self.emit(Slow::NextRow { row: index, target: 0 }, at);
        self.emit(Slow::NextRowAgain { row: index, target: 0 }, at);
        self.state().depth += if row.spread { row.count } else { 1 };
        next
    }

    fn declare(&mut self, local: &Local, at: Position) {
        let slot = self.state().depth - 1;
        local.slot.set(slot);
        self.enclose(local, at);
    }

    fn enclose(&mut self, local: &Local, at: Position) {
        let slot = local.slot.get();
        self.check(local, slot, matches!(local.typed, Some((_, Typing::Parameter))), at);
        let storage = if local.captured.get() {
            let cell = self.cell();
            local.slot.set(cell);
            self.emit(Slow::MakeCell { slot, cell }, at);
            Storage::Cell(cell)
        } else {
            Storage::Slot(slot)
        };
        let state = self.state();
        let start = state.code.ops.len();
        let variable = Variable { name: local.name.clone(), storage, start, end: usize::MAX };
        state.open.push((push(&mut state.code.variables, variable), slot));
    }

    fn flet(&mut self, group: &Group, lambdas: &[Rc<Lambda>], body: &[Node], tail: bool, at: Position) {
        let cell = self.cell();
        group.slot.set(cell);
        let captures = push(&mut self.captures, Vec::new());
        let mut members = Vec::with_capacity(lambdas.len());
        for lambda in lambdas {
            members.push(self.function(lambda, captures));
        }
        let captures = self.captured(captures);
        let members = Counted::made(Members, members, &[]);
        let group = push(&mut self.state().code.groups, GroupCode { members, captures });
        self.emit(Slow::Group { group, cell }, at);
        self.body(body, tail);
    }

    fn nested(&mut self, lambda: &Lambda) -> usize {
        let captures = push(&mut self.captures, Vec::new());
        let code = self.function(lambda, captures);
        let captures = self.captured(captures);
        push(&mut self.state().code.functions, Nested { code, captures })
    }

    fn function(&mut self, lambda: &Lambda, captures: usize) -> Counted<Code> {
        mark_function(lambda);
        self.open(lambda, captures);
        let code = &mut self.state().code;
        code.constructor.clone_from(&lambda.constructor);
        (code.made_at, code.written) = (Maybe::Just(lambda.at), Maybe::Just(lambda.written.clone()));
        if let Some(kind) = &lambda.result {
            code.result = Maybe::Just(push(&mut code.typed, code::Typed::Result(kind.clone())));
            let last = match lambda.body.last() {
                Some(Node { kind: Kind::Region(body), .. }) => body.last(),
                last => last,
            };
            let last = last.map_or(lambda.at, |last| last.at);
            self.state().ending = Some(Ending { block: lambda.block.clone(), last });
        }
        self.arguments(&lambda.parameters, lambda.at);
        let landing = if let Some(block) = &lambda.block {
            self.block(block, &lambda.body, true, lambda.at)
        } else {
            self.body(&lambda.body, true);
            None
        };
        self.close(lambda.at, landing)
    }

    fn arguments(&mut self, parameters: &Parameters, at: Position) {
        let Parameters { required, rest, keys } = parameters;
        let state = self.state();
        (state.code.required, state.code.more, state.code.rest) = (required.len(), parameters.open(), rest.is_some());
        state.depth += required.len();
        if let Some(rest) = rest {
            self.emit(Slow::RestArgs(required.len()), at);
            self.declare(rest, at);
        }
        if !keys.is_empty() {
            self.emit(Slow::Extras(required.len()), at);
        }
        self.placed(required, 0, at, true);
        self.keys(keys, at, true);
    }

    fn placed(&mut self, targets: &[Target], from: usize, at: Position, called: bool) {
        for (slot, target) in (from..).zip(targets) {
            match target {
                Target::Name(local) => {
                    local.slot.set(slot);
                    self.enclose(local, at);
                }
                Target::List(parameters) => {
                    self.emit(Slow::Take(slot), at);
                    self.matched(parameters, at, called, None, false);
                }
                Target::Vector(parameters) => {
                    self.emit(Slow::Take(slot), at);
                    self.matched(parameters, at, called, None, true);
                }
                Target::Table(keyed) => {
                    self.emit(Slow::Take(slot), at);
                    self.matched_table(&keyed.keys, &keyed.targets, at, called);
                }
            }
        }
    }

    fn matched(&mut self, parameters: &Parameters, at: Position, called: bool, pair: Option<usize>, vector: bool) {
        let Parameters { required, rest, keys } = parameters;
        let tail = match (keys.is_empty(), rest) {
            (false, _) => Tail::Keys,
            (true, Some(_)) => Tail::Rest,
            (true, None) => Tail::None,
        };
        let from = self.state().depth - 1;
        self.emit(Slow::Match { required: required.len(), tail, called, vector }, at);
        if let Some(pair) = pair {
            self.patch(pair);
        }
        if let Some(rest) = rest {
            self.declare(rest, at);
        }
        self.placed(required, from, at, called);
        self.keys(keys, at, called);
    }

    fn matched_table(&mut self, keys: &[Value], targets: &[Target], at: Position, called: bool) {
        let from = self.state().depth - 1;
        let keys = push(&mut self.state().code.tables, keys.to_vec().into());
        self.emit(Slow::MatchTable { keys, count: targets.len(), called }, at);
        self.placed(targets, from, at, called);
    }

    fn keys(&mut self, keys: &[Key], at: Position, called: bool) {
        if keys.is_empty() {
            return;
        }
        let parts = |key: &Key| key.parts.iter().flat_map(|parts| parts.names.iter()).cloned().collect::<Vec<_>>();
        let keywords = keys.iter().flat_map(|key| iter::once(key.keyword.clone()).chain(parts(key))).collect();
        let index = push(&mut self.state().code.keys, keywords);
        self.emit(Slow::Keys { keys: index, called }, at);
        for key in keys {
            let Some(Parts { item, names, defaulted, locals }) = &key.parts else {
                let keyword = push(&mut self.state().code.symbols, key.keyword.clone());
                let passed = self.emit(Slow::Key { keyword, target: 0 }, at);
                self.node(&key.default, false);
                self.patch(passed);
                self.declare(&key.local, at);
                continue;
            };
            let (name, parts) = (key.keyword.clone(), names.to_vec());
            let whole = Whole { name, item: item.clone(), parts: parts.into(), defaulted: *defaulted };
            let whole = push(&mut self.state().code.wholes, whole);
            let given = self.emit(Slow::Whole { whole, target: 0 }, at);
            self.node(&key.default, false);
            self.emit(Slow::Fill(whole), key.default.at);
            self.patch(given);
            self.declare(&key.local, at);
            for (local, part) in locals {
                self.node(part, false);
                self.declare(local, at);
            }
        }
        self.emit(Slow::EndKeys, at);
    }

    fn check(&mut self, local: &Local, slot: usize, called: bool, at: Position) {
        let Some((kind, typing)) = &local.typed else { return };
        let typed = code::Typed::Local { kind: kind.clone(), name: local.name.clone(), typing: *typing };
        let typed = push(&mut self.state().code.typed, typed);
        self.emit(Slow::Typed { slot, typed, called }, at);
    }

    fn exit(&mut self, at: Position) {
        let state = self.state();
        if let (Some(&typed), Some(Ending { last, .. })) = (state.code.result.get(), &state.ending) {
            let (slot, last) = (state.depth - 1, *last);
            self.emit(Slow::Typed { slot, typed, called: false }, last);
        }
        self.emit(Slow::Return, at);
    }

    fn checking_at(&mut self, at: Position, compile: impl FnOnce(&mut Self)) {
        let last = self.state().ending.as_mut().map(|ending| mem::replace(&mut ending.last, at));
        compile(self);
        if let (Some(ending), Some(last)) = (&mut self.state().ending, last) {
            ending.last = last;
        }
    }

    fn declares(&self, block: &Rc<Block>) -> bool {
        self.states.iter().filter_map(|state| state.ending.as_ref()?.block.as_ref()).any(|own| Rc::ptr_eq(own, block))
    }

    fn name(&mut self, target: &Target, at: Position, called: bool) {
        match target {
            Target::Name(local) => self.declare(local, at),
            Target::List(parameters) => self.matched(parameters, at, called, None, false),
            Target::Vector(parameters) => self.matched(parameters, at, called, None, true),
            Target::Table(keyed) => self.matched_table(&keyed.keys, &keyed.targets, at, called),
        }
    }

    fn block(&mut self, block: &Rc<Block>, body: &[Node], tail: bool, at: Position) -> Option<usize> {
        let catch = block.nonlocal.get().then(|| {
            let cell = self.cell();
            block.slot.set(cell);
            let block = push(&mut self.state().code.blocks, code::Block { name: block.name.clone(), cell });
            self.emit(Slow::Catch { block, target: 0 }, at)
        });
        let tail = tail && catch.is_none();
        let state = self.state();
        let (depth, builders, windows, stickers) = (state.depth, state.builders, state.windows, state.stickers);
        let block = Some(Rc::clone(block));
        let exit = Exit { block, region: false, depth, builders, windows, stickers, tail, jumps: Vec::new() };
        state.exits.push(exit);
        self.body(body, tail);
        let exit = self.state().exits.pop().expect("a block is open");
        let values = self.state().depth - 1 - exit.depth;
        if !exit.jumps.is_empty() && values > 0 {
            self.emit(Slow::Unwind { values, builders: 0 }, at);
        }
        for jump in exit.jumps {
            self.patch(jump);
        }
        let catch = catch?;
        self.emit(Slow::Uncatch, at);
        if exit.block.is_some_and(|block| self.declares(&block)) {
            return Some(catch);
        }
        self.patch(catch);
        None
    }

    fn return_from(&mut self, block: &Rc<Block>, value: &Node, at: Position) {
        let depth = self.state().depth;
        let state = self.state();
        let exit = (block.owner == state.id).then(|| {
            let exit =
                state.exits.iter().rposition(|exit| exit.block.as_ref().is_some_and(|open| Rc::ptr_eq(open, block)));
            exit.expect("a block's own function returns from inside it")
        });
        let Some(exit) = exit.filter(|&exit| !state.exits[exit + 1..].iter().any(|exit| exit.region)) else {
            self.node(value, false);
            let (tag, checked) = (self.reach(&Entity::Block(Rc::clone(block))), self.declares(block));
            self.emit(Slow::Throw { tag, checked }, at);
            self.state().depth = depth + 1;
            return;
        };
        let state = self.state();
        let caught =
            state.exits[exit + 1..].iter().filter(|exit| exit.block.as_ref().is_none_or(|open| open.nonlocal.get()));
        let caught = caught.count();
        let values = depth - state.exits[exit].depth;
        let builders = state.builders - state.exits[exit].builders;
        let windows = state.windows - state.exits[exit].windows;
        let stickers = state.stickers - state.exits[exit].stickers;
        let tail = state.exits[exit].tail && caught == 0 && builders == 0 && windows == 0;
        if tail {
            self.checking_at(at, |compiler| {
                compiler.node(value, true);
                compiler.exit(at);
            });
            self.state().depth = depth + 1;
            return;
        }
        let own = self.declares(block);
        self.node(value, false);
        if stickers > 0 {
            self.emit(Slow::Unstick(stickers), at);
        }
        for _ in 0..caught + usize::from(own && block.nonlocal.get()) {
            self.emit(Slow::Uncatch, at);
        }
        for _ in 0..windows {
            self.emit(Slow::EndKeys, at);
        }
        self.state().windows += windows;
        if values + builders > 0 {
            self.emit(Slow::Unwind { values, builders }, at);
        }
        if own {
            self.checking_at(at, |compiler| compiler.exit(at));
            self.state().depth = depth + 1;
            return;
        }
        let jump = self.emit(Slow::Jump(0), at);
        self.state().exits[exit].jumps.push(jump);
        self.state().depth = depth + 1;
    }

    fn region(&mut self, body: &[Node], at: Position) {
        let open = self.emit(Slow::Region(0), at);
        let state = self.state();
        let (depth, builders, windows, stickers) = (state.depth, state.builders, state.windows, state.stickers);
        let exit =
            Exit { block: None, region: true, depth, builders, windows, stickers, tail: false, jumps: Vec::new() };
        state.exits.push(exit);
        self.body(body, false);
        self.state().exits.pop();
        self.emit(Slow::Leave, at);
        self.patch(open);
        let start = self.state().code.ops.len();
        let next = self.emit(Slow::NextDeferred(0), at);
        let name = self.interpreter.symbols.core("call");
        let builtin = push(&mut self.state().code.builtins, Called { builtin: Builtin::Call, name });
        self.emit_call(Slow::Dynamic { builtin, count: 1, tail: false }, at);
        self.emit(Slow::Drop(1), at);
        self.emit(Slow::Redo(start), at);
        self.patch(next);
        self.state().depth = depth + 1;
        self.emit(Slow::Resume, at);
    }

    fn attempt(&mut self, form: &Node, handler: &Node, tail: bool, at: Position) {
        let depth = self.state().depth;
        self.node(handler, false);
        let catch = self.emit(Slow::Try(0), at);
        let state = self.state();
        let (builders, windows, stickers) = (state.builders, state.windows, state.stickers);
        let (region, tail_exit, jumps) = (false, false, Vec::new());
        let exit = Exit { block: None, region, depth: depth + 1, builders, windows, stickers, tail: tail_exit, jumps };
        state.exits.push(exit);
        self.node(form, false);
        self.state().exits.pop();
        self.emit(Slow::Uncatch, at);
        let mut ends = Vec::new();
        if !tail {
            self.emit(Slow::Unwind { values: 1, builders: 0 }, at);
        }
        self.leave(&mut ends, tail, at);
        self.patch(catch);
        self.state().depth = depth + 3;
        let name = self.interpreter.symbols.core("call");
        let builtin = push(&mut self.state().code.builtins, Called { builtin: Builtin::Call, name });
        self.emit_call(Slow::Dynamic { builtin, count: 3, tail }, at);
        for end in ends {
            self.patch(end);
        }
    }

    fn call(&mut self, callee: &Callee, arguments: &[Node], tail: bool, at: Position) {
        if !self.operation(callee, arguments, None, at)
            && !self.put_key(callee, arguments, None, at)
            && !self.ask(callee, arguments, at)
        {
            self.invoke(callee, arguments, tail, at);
        }
    }

    fn ask(&mut self, callee: &Callee, arguments: &[Node], at: Position) -> bool {
        let next = matches!(callee, Callee::Builtin(Builtin::Next, _))
            || matches!(callee, Callee::Global(name) if name.is_core_named(NEXT));
        let (true, [generator]) = (next, arguments) else { return false };
        self.node(generator, false);
        self.emit(Slow::Ask, at);
        self.emit(Slow::Asked, at);
        true
    }

    fn invoke(&mut self, callee: &Callee, arguments: &[Node], tail: bool, at: Position) {
        let op = match self.callee(callee, arguments.len(), tail) {
            Slow::Builtin { builtin, count } => match (self.state().code.builtins[builtin].builtin, count) {
                (Builtin::Arithmetic(operator), 2) => Slow::Arithmetic { operator, builtin },
                (Builtin::Arithmetic(operator), 1 | 3..) if operator.folds() => Slow::Fold { operator, builtin, count },
                (Builtin::Compare(comparison), 2) => Slow::Compare { comparison, builtin },
                (Builtin::First, 1) => Slow::First(builtin),
                (Builtin::Rest, 1) => Slow::Rest(builtin),
                (Builtin::Cons, 2) => Slow::Cons(builtin),
                (Builtin::Empty, 1) => Slow::Empty(builtin),
                (Builtin::Not, 1) => Slow::Not,
                (Builtin::Print(standard), 2) => Slow::Print(standard),
                (Builtin::Sleep, 1) => Slow::Sleep,
                (Builtin::Urandom, 1) => Slow::Urandom,
                (Builtin::InModule, 1) => Slow::InModule,
                _ => Slow::Builtin { builtin, count },
            },
            op => op,
        };
        let general =
            matches!(op, Slow::Builtin { builtin, .. } if !self.state().code.builtins[builtin].builtin.changes());
        let holders = self.state().holders.len();
        let mut lent = Vec::new();
        let lendable = lendables(arguments);
        for (index, argument) in arguments.iter().enumerate() {
            match lendable[index] {
                Some(home) if general => {
                    lent.push(code::Lend { argument: index, home });
                    self.emit(Slow::Take(home), argument.at);
                }
                _ => self.node(argument, false),
            }
            if index == 0
                && let Callee::Builtin(builtin, _) = callee
                && builtin.changes()
                && let Kind::Local(local, last) = &argument.kind
                && !last.get()
            {
                self.state().holders.push(Rc::clone(local));
            }
        }
        self.state().holders.truncate(holders);
        let op = match op {
            Slow::Builtin { builtin, count } if !lent.is_empty() => {
                Slow::Lend { builtin, count, lent: push(&mut self.state().code.lent, Array::from(lent)) }
            }
            op => op,
        };
        self.emit_call(op, at);
    }

    fn emit_call(&mut self, op: Slow, at: Position) {
        let depth = self.state().depth;
        if let Slow::Dynamic { builtin, count: given @ 1.., tail } = op
            && matches!(self.state().code.builtins[builtin].builtin, Builtin::Call)
            && windowed(depth)
            && let (Ok(count), Ok(start), Ok(builtin)) =
                (u8::try_from(given), Slot::try_from(depth - given), u32::try_from(builtin))
        {
            self.emit_op(Op::Call { count, at: start, tail }, Side { builtin, ..Side::default() }, at);
            self.state().depth = depth - given + 1;
            return;
        }
        self.emit(op, at);
    }

    fn spread(&mut self, callee: &Callee, arguments: &[(Node, bool)], tail: bool, at: Position) {
        self.emit(Slow::ListStart, at);
        for (argument, spread) in arguments {
            self.node(argument, false);
            self.emit(if *spread { Slow::CallSplice } else { Slow::ListPush }, at);
        }
        let call = self.callee(callee, arguments.len(), tail);
        let index = push(&mut self.state().code.calls, call);
        self.emit(Slow::Spread(index), at);
    }

    fn callee(&mut self, callee: &Callee, count: usize, tail: bool) -> Slow {
        match callee {
            Callee::Builtin(builtin, name) => {
                let index = push(&mut self.state().code.builtins, Called { builtin: *builtin, name: name.clone() });
                match builtin {
                    Builtin::Call | Builtin::Expand => Slow::Dynamic { builtin: index, count, tail },
                    _ => Slow::Builtin { builtin: index, count },
                }
            }
            Callee::Global(name) => Slow::Global { global: self.interpreter.operators.id(name), count, tail },
            Callee::Local(group, member) => {
                let group = self.reach(&Entity::Group(Rc::clone(group)));
                let callee = push(&mut self.state().code.callees, code::Local { group, member: *member });
                Slow::Local { callee, count, tail }
            }
        }
    }

    fn end_table(&mut self, keys: &[Value], at: Position) {
        let table = push(&mut self.state().code.tables, keys.to_vec().into());
        self.emit(Slow::TableEnd(table), at);
    }

    fn fill(&mut self, template: &Template, at: Position) {
        match template {
            Template::Splice(node) => {
                self.node(node, false);
                self.emit(Slow::ListSplice, node.at);
            }
            Template::Marker(inner, splice) => {
                self.emit(Slow::ListStart, at);
                self.fill(inner, at);
                self.emit(Slow::Markers(*splice), at);
            }
            _ => {
                self.build(template, at);
                self.emit(Slow::ListPush, at);
            }
        }
    }

    fn build(&mut self, template: &Template, at: Position) {
        match template {
            Template::Constant(value) => self.constant(value.clone(), at),
            Template::Unquote(node) => self.node(node, false),
            Template::List(parts, shorthand) => {
                self.parts(parts, at);
                self.emit(if *shorthand { Slow::ShorthandEnd } else { Slow::ListEnd }, at);
            }
            Template::Vector(parts) => {
                self.parts(parts, at);
                self.emit(Slow::VectorEnd, at);
            }
            Template::Set(parts) => {
                self.parts(parts, at);
                self.emit(Slow::SetEnd, at);
            }
            Template::Table(keys, parts) => {
                self.parts(parts, at);
                self.end_table(keys, at);
            }
            Template::Splice(_) | Template::Marker(..) => unreachable!("only a list's element is spliced or marked"),
        }
    }

    fn parts(&mut self, parts: &[Template], at: Position) {
        self.emit(Slow::ListStart, at);
        for part in parts {
            self.fill(part, at);
        }
    }
}

fn escapes(node: &Node, inside: &mut Vec<*const Block>) -> bool {
    let any = |nodes: &[Node], inside: &mut Vec<*const Block>| nodes.iter().any(|node| escapes(node, inside));
    match &node.kind {
        Kind::Constant(_)
        | Kind::Local(..)
        | Kind::Lambda(_)
        | Kind::Member(..)
        | Kind::Defer(_)
        | Kind::Fn(..)
        | Kind::Macro(..)
        | Kind::Method(_)
        | Kind::Missing(_) => false,
        Kind::Return(block, value) => !inside.contains(&Rc::as_ptr(block)) || escapes(value, inside),
        Kind::Block(block, body) => {
            inside.push(Rc::as_ptr(block));
            let escaping = any(body, inside);
            inside.pop();
            escaping
        }
        Kind::If(nodes, _)
        | Kind::Begin(nodes)
        | Kind::Region(nodes)
        | Kind::Flet(_, _, nodes)
        | Kind::Call(_, nodes)
        | Kind::Table(_, nodes)
        | Kind::Record(_, nodes) => any(nodes, inside),
        Kind::Case(key, clauses) => escapes(key, inside) || clauses.iter().any(|(_, body)| any(body, inside)),
        Kind::Set(pairs) => pairs.iter().any(|(_, value)| escapes(value, inside)),
        Kind::Let(bindings, body) => {
            bindings.iter().any(|binding| escapes(&binding.value, inside) || target_escapes(&binding.target, inside))
                || any(body, inside)
        }
        Kind::For(binding, body) => {
            escapes(&binding.value, inside) || target_escapes(&binding.target, inside) || any(body, inside)
        }
        Kind::While(test, body) => escapes(test, inside) || any(body, inside),
        Kind::Try(form, handler) => escapes(form, inside) || escapes(handler, inside),
        Kind::Const(_, value) | Kind::Sticker(_, value) => escapes(value, inside),
        Kind::Spread(_, arguments) => arguments.iter().any(|(argument, _)| escapes(argument, inside)),
        Kind::Make(make) => any(&make.values, inside),
        Kind::Path(path) => escapes(&path.base, inside) || escapes(&path.key, inside),
        Kind::Template(template) => template_escapes(template, inside),
    }
}

fn target_escapes(target: &Target, inside: &mut Vec<*const Block>) -> bool {
    match target {
        Target::Name(_) => false,
        Target::List(parameters) | Target::Vector(parameters) => {
            parameters.required.iter().any(|target| target_escapes(target, inside))
                || parameters.keys.iter().any(|key| escapes(&key.default, inside))
        }
        Target::Table(keyed) => keyed.targets.iter().any(|target| target_escapes(target, inside)),
    }
}

fn template_escapes(template: &Template, inside: &mut Vec<*const Block>) -> bool {
    match template {
        Template::Constant(_) => false,
        Template::Unquote(node) | Template::Splice(node) => escapes(node, inside),
        Template::List(templates, _)
        | Template::Vector(templates)
        | Template::Set(templates)
        | Template::Table(_, templates) => templates.iter().any(|template| template_escapes(template, inside)),
        Template::Marker(template, _) => template_escapes(template, inside),
    }
}

fn reads(node: &Node, set: &Rc<Local>) -> bool {
    matches!(&node.kind, Kind::Local(read, _) if Rc::ptr_eq(read, set))
}

fn pattern_of_two(target: &Target) -> Option<&Parameters> {
    match target {
        Target::List(two) if two.required.len() == 2 && !two.open() => Some(two),
        _ => None,
    }
}

fn names(target: &Target) -> Option<Vec<&Rc<Local>>> {
    match target {
        Target::List(parameters) if !parameters.open() => parameters.required.iter().map(Target::name).collect(),
        _ => None,
    }
}

fn slot(at: usize) -> Slot {
    Slot::try_from(at).expect("a register op's slots fit a place")
}

fn push<T>(items: &mut (impl Extend<T> + Deref<Target = [T]>), item: T) -> usize {
    items.extend([item]);
    items.len() - 1
}

fn windowed(depth: usize) -> bool {
    depth + 2 <= WINDOW
}

fn hot(op: Slow, depth: usize) -> Option<(Op, Side)> {
    if !windowed(depth) {
        return None;
    }
    let place = |at: usize| Slot::try_from(at).ok();
    let index = |at: usize| u32::try_from(at).ok();
    let count = |count: usize| u8::try_from(count).ok();
    let top = |back: usize| depth.checked_sub(back).and_then(place);
    let side = |builtin: usize, back: usize| Some(Side { builtin: index(builtin)?, top: top(back)?, taken: 0 });
    let plain = Side::default();
    Some(match op {
        Slow::Constant(constant) => (Op::Constant { into: place(depth)?, index: index(constant)? }, plain),
        Slow::Get(slot) => (Op::Move { into: place(depth)?, from: place(slot)? }, plain),
        Slow::Take(slot) => (Op::Take { into: place(depth)?, from: place(slot)? }, plain),
        Slow::GetCell(cell) => (Op::GetCell { into: place(depth)?, cell: index(cell)? }, plain),
        Slow::GetCaptured(captured) => (Op::GetCaptured { into: place(depth)?, index: index(captured)? }, plain),
        Slow::Set(slot) => (Op::Store { into: place(slot)?, from: top(1)? }, plain),
        Slow::SetCell(cell) => (Op::SetCell { from: top(1)?, taken: false, cell: index(cell)? }, plain),
        Slow::SetCaptured(captured) => {
            (Op::SetCaptured { from: top(1)?, taken: false, index: index(captured)? }, plain)
        }
        Slow::Pop => (Op::Clear { from: top(1)?, count: 1 }, plain),
        Slow::Drop(values) => (Op::Clear { from: top(values)?, count: place(values)? }, plain),
        Slow::Unwind { values, builders: 0 } => (Op::Unwind { from: top(values + 1)?, count: place(values)? }, plain),
        Slow::Jump(target) => (Op::Jump(index(target)?), plain),
        Slow::JumpIfFalse(target) => (Op::JumpIfFalse { from: top(1)?, target: index(target)?, taken: true }, plain),
        Slow::Next { slot, target } if slot + PLACE == depth => {
            (Op::Next { slot: place(slot)?, target: index(target)? }, plain)
        }
        Slow::NextPair { slot, target } if slot + PLACE == depth => {
            (Op::NextPair { slot: place(slot)?, target: index(target)? }, plain)
        }
        Slow::Loop { slot, target } if slot + PLACE == depth => {
            (Op::Loop { slot: place(slot)?, target: index(target)? }, plain)
        }
        Slow::Arithmetic { operator, builtin } => {
            (Op::Arithmetic { operator, into: top(2)?, left: top(2)?, right: top(1)? }, side(builtin, 2)?)
        }
        Slow::Fold { operator, builtin, count: given } => {
            (Op::Fold { operator, count: count(given)?, at: top(given)? }, side(builtin, given)?)
        }
        Slow::Compare { comparison, builtin } => {
            (Op::Compare { comparison, into: top(2)?, left: top(2)?, right: top(1)? }, side(builtin, 2)?)
        }
        Slow::First(builtin) => (Op::First { into: top(1)?, from: top(1)?, taken: false }, side(builtin, 1)?),
        Slow::Rest(builtin) => (Op::Rest { into: top(1)?, from: top(1)?, taken: false }, side(builtin, 1)?),
        Slow::Cons(builtin) => {
            (Op::Cons { into: top(2)?, first: top(2)?, rest: top(1)?, taken: 0b11 }, side(builtin, 2)?)
        }
        Slow::Empty(builtin) => (Op::Empty { into: top(1)?, from: top(1)?, taken: false }, side(builtin, 1)?),
        Slow::Not => (Op::Not { into: top(1)?, from: top(1)?, taken: false }, plain),
        Slow::Lend { builtin, count: given, lent } => {
            (Op::Lend { count: count(given)?, at: top(given)?, lent: index(lent)? }, side(builtin, given)?)
        }
        Slow::Builtin { builtin, count: given } => {
            (Op::Builtin { count: count(given)?, at: top(given)?, builtin: index(builtin)? }, side(builtin, given)?)
        }
        Slow::Global { global, count: given, tail } => {
            let (count, at, global) = (count(given)?, top(given)?, index(global)?);
            (if tail { Op::TailGlobal { count, at, global } } else { Op::Global { count, at, global } }, plain)
        }
        Slow::Local { callee, count: given, tail } => {
            let (count, at, callee) = (count(given)?, top(given)?, index(callee)?);
            (if tail { Op::TailLocal { count, at, callee } } else { Op::Local { count, at, callee } }, plain)
        }
        Slow::Return => (Op::Return { from: top(1)?, count: place(depth)? }, plain),
        _ => return None,
    })
}

fn both(test: &Node) -> Option<(&Node, &Node)> {
    match &test.kind {
        Kind::If(parts, _) => match &**parts {
            [first, second, Node { kind: Kind::Constant(Value::False), .. }] => Some((first, second)),
            _ => None,
        },
        _ => None,
    }
}

fn either(test: &Node) -> Option<(&Node, &Node)> {
    let Kind::Let(bindings, body) = &test.kind else { return None };
    let ([Binding { target: Target::Name(held), value, .. }], [Node { kind: Kind::If(parts, _), .. }]) =
        (&**bindings, &**body)
    else {
        return None;
    };
    let [Node { kind: Kind::Local(tested, _), .. }, Node { kind: Kind::Local(chosen, _), .. }, second] = &**parts
    else {
        return None;
    };
    (!held.captured.get() && Rc::ptr_eq(held, tested) && Rc::ptr_eq(held, chosen)).then_some((value, second))
}

fn small(node: &Node) -> Option<i16> {
    match node.kind {
        Kind::Constant(Value::Integer(value)) => i16::try_from(value).ok(),
        _ => None,
    }
}

fn disturbs(node: &Node, local: &Rc<Local>) -> bool {
    match &node.kind {
        Kind::Constant(_) | Kind::Lambda(_) | Kind::Missing(_) => false,
        Kind::Local(read, last) => last.get() && Rc::ptr_eq(read, local),
        Kind::Call(_, nodes) | Kind::Begin(nodes) | Kind::If(nodes, _) => {
            nodes.iter().any(|node| disturbs(node, local))
        }
        Kind::Set(pairs) => pairs.iter().any(|(set, value)| Rc::ptr_eq(set, local) || disturbs(value, local)),
        _ => true,
    }
}

fn lendables(arguments: &[Node]) -> Vec<Option<usize>> {
    let mut lendable = vec![None; arguments.len()];
    let (mut apart, mut later) = (true, HashSet::default());
    for (index, argument) in arguments.iter().enumerate().rev() {
        match &argument.kind {
            Kind::Local(local, last) => {
                let lends = apart && !last.get() && !local.captured.get() && !later.contains(&Rc::as_ptr(local));
                lendable[index] = lends.then(|| local.slot.get());
                later.insert(Rc::as_ptr(local));
            }
            Kind::Constant(_) => {}
            _ => apart = false,
        }
    }
    lendable
}
