use std::iter;
use std::rc::Rc;

use crate::Interpreter;
use crate::analyzer::{
    Binding, Block, Callee, Clause, Group, Key, Kind, Lambda, Local, Make, Method, Node, Parameters, Parts, Path,
    Target, Template, Variable,
};
use crate::builtins::Builtin;
use crate::code::{self, Access, Code, GroupCode, Holder, Nested, Op, Row, Tail, Update};
use crate::error::Position;
use crate::liveness::{mark_form, mark_function};
use crate::record::{Type, Whole};
use crate::value::{Symbol, Value};

const ZIP: &str = "zip";

#[derive(Clone)]
enum Entity {
    Local(Rc<Local>),
    Group(Rc<Group>),
    Block(Rc<Block>),
}

struct Exit {
    block: Rc<Block>,
    depth: usize,
    builders: usize,
    windows: usize,
    tail: bool,
    jumps: Vec<usize>,
}

struct State {
    id: usize,
    group: Option<Rc<Group>>,
    captures: usize,
    code: Code,
    depth: usize,
    builders: usize,
    windows: usize,
    exits: Vec<Exit>,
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
    fn new(id: usize, group: Option<Rc<Group>>, captures: usize, name: Option<Symbol>) -> Self {
        let code = Code { name, ..Code::default() };
        Self { id, group, captures, code, depth: 0, builders: 0, windows: 0, exits: Vec::new() }
    }
}

impl<'a> Compiler<'a> {
    pub(crate) fn top_level(interpreter: &'a mut Interpreter, node: &Node) -> Rc<Code> {
        let states = vec![State::new(0, None, 0, None)];
        let mut compiler = Self { interpreter, states, captures: vec![Vec::new()] };
        mark_form(node);
        compiler.node(node, false);
        compiler.close(node.at)
    }

    fn state(&mut self) -> &mut State {
        self.states.last_mut().expect("a function is being compiled")
    }

    fn open(&mut self, lambda: &Lambda, captures: usize) {
        self.states.push(State::new(lambda.id, lambda.group.clone(), captures, lambda.name.clone()));
    }

    fn close(&mut self, at: Position) -> Rc<Code> {
        self.emit(Op::Return, at);
        Rc::new(self.states.pop().expect("a function is being compiled").code)
    }

    fn emit(&mut self, op: Op, at: Position) -> usize {
        let (pushed, popped) = match op {
            Op::Constant(_)
            | Op::Get(_)
            | Op::Take(_)
            | Op::GetCell(_)
            | Op::GetCaptured(_)
            | Op::GetGlobal(_)
            | Op::Closure(_)
            | Op::ListEnd
            | Op::CallEnd(_)
            | Op::VectorEnd(_)
            | Op::TableEnd(_)
            | Op::Spread(_)
            | Op::RestArgs(_)
            | Op::Missing(_)
            | Op::Next { .. } => (1, 0),
            Op::Walk | Op::WalkBeside => (3, 1),
            Op::WalkRange(count) => (3, count),
            Op::Pop
            | Op::JumpIfFalse(_)
            | Op::Case(_)
            | Op::DefineVar(_)
            | Op::ListPush
            | Op::ListSplice
            | Op::Throw(_)
            | Op::Return => (0, 1),
            Op::Match { required, tail, .. } => (required + usize::from(tail == Tail::Rest), 1),
            Op::Arithmetic { .. } | Op::Compare { .. } | Op::Cons(_) | Op::Print | Op::Path(_) => (1, 2),
            Op::Drop(values) | Op::Unwind { values, .. } => (0, values),
            Op::Builtin { count, .. }
            | Op::Fold { count, .. }
            | Op::Global { count, .. }
            | Op::Local { count, .. }
            | Op::Dynamic { count, .. }
            | Op::Record { count, .. }
            | Op::Make { count, .. } => (1, count),
            _ => (0, 0),
        };
        let state = self.state();
        match op {
            Op::ListStart => state.builders += 1,
            Op::ListEnd | Op::CallEnd(_) | Op::VectorEnd(_) | Op::TableEnd(_) | Op::Markers(_) | Op::Spread(_) => {
                state.builders -= 1;
            }
            Op::Match { tail: Tail::Keys, .. } | Op::Extras(_) => state.windows += 1,
            Op::EndKeys => state.windows -= 1,
            _ => {}
        }
        state.depth = state.depth + pushed - popped;
        state.code.ops.push(op);
        state.code.positions.push(at);
        state.code.ops.len() - 1
    }

    fn patch(&mut self, at: usize) {
        let ops = &mut self.state().code.ops;
        let here = ops.len();
        match &mut ops[at] {
            Op::Jump(target)
            | Op::JumpIfFalse(target)
            | Op::Key { target, .. }
            | Op::Whole { target, .. }
            | Op::Next { target, .. }
            | Op::NextPair { target, .. }
            | Op::Ended { target, .. }
            | Op::NextRow { target, .. }
            | Op::Catch { target, .. } => {
                *target = here;
            }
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
        self.emit(Op::Constant(index), at);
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

    fn captured(&mut self, captures: usize) -> Box<[Access]> {
        self.captures[captures].iter().map(|&(_, access)| access).collect()
    }

    fn node(&mut self, node: &Node, tail: bool) {
        let at = node.at;
        match &node.kind {
            Kind::Make(make) => self.make(make, tail, at),
            Kind::Constant(value) => self.constant(value.clone(), at),
            Kind::Local(local, last) => self.get(local, last.get(), at),
            Kind::Global(name) => {
                let global = self.interpreter.globals.id(name);
                self.emit(Op::GetGlobal(global), at);
            }
            Kind::Lambda(lambda) => {
                let function = self.nested(lambda);
                self.emit(Op::Closure(function), at);
            }
            Kind::If(parts) => self.branch(parts, tail, at),
            Kind::Case(key, clauses) => self.case(key, clauses, tail, at),
            Kind::Begin(body) => self.body(body, tail),
            Kind::Set(pairs) => self.set(pairs, at),
            Kind::Let(bindings, body) => self.bind(bindings, body, tail, at),
            Kind::For(binding, body) => self.walk(binding, body, at),
            Kind::While(test, body) => self.repeat(test, body, at),
            Kind::Flet(group, lambdas, body) => self.flet(group, lambdas, body, tail, at),
            Kind::Block(block, body) => self.block(block, body, tail, at),
            Kind::Return(block, value) => self.return_from(block, value, at),
            Kind::Fn(name, lambda) => self.define(name, lambda, at, false),
            Kind::Macro(name, lambda) => self.define(name, lambda, at, true),
            Kind::Method(method) => self.method(method, at),
            Kind::Var(name, value) => {
                self.node(value, false);
                let global = self.interpreter.globals.id(name);
                self.emit(Op::DefineVar(global), at);
                self.constant(Value::Symbol(name.clone()), at);
            }
            Kind::Call(callee, arguments) => self.call(callee, arguments, tail, at),
            Kind::Spread(callee, arguments) => self.spread(callee, arguments, tail, at),
            Kind::Table(keys, values) => {
                self.emit(Op::ListStart, at);
                for value in values {
                    self.node(value, false);
                    self.emit(Op::ListPush, at);
                }
                self.end_table(keys, at);
            }
            Kind::Record(made_as, fields) => self.record(made_as, fields, at),
            Kind::Path(path) => self.path(path, at),
            Kind::Missing(keyword) => self.missing(keyword, at),
            Kind::Template(template) => self.build(template, at),
        }
    }

    fn method(&mut self, method: &Method, at: Position) {
        let Method { name, wanted, lambda, source } = method;
        let function = self.nested(lambda);
        let global = self.interpreter.operators.id(name);
        let method = code::MethodCode { global, function, wanted: Rc::clone(wanted), source: *source };
        let method = push(&mut self.state().code.methods, method);
        self.emit(Op::DefineMethod(method), at);
        self.constant(Value::Symbol(name.clone()), at);
    }

    fn record(&mut self, made_as: &Rc<Type>, fields: &[Node], at: Position) {
        for field in fields {
            self.node(field, false);
        }
        let made_as = push(&mut self.state().code.types, Rc::clone(made_as));
        self.emit(Op::Record { made_as, count: fields.len() }, at);
    }

    fn path(&mut self, path: &Path, at: Position) {
        self.node(&path.base, false);
        self.node(&path.key, false);
        let keys = path.rest.iter().map(|(key, _)| key.clone()).collect();
        let places = iter::once(path.at).chain(path.rest.iter().map(|&(_, at)| at)).collect();
        let path = push(&mut self.state().code.paths, (keys, places));
        self.emit(Op::Path(path), at);
    }

    fn make(&mut self, make: &Make, tail: bool, at: Position) {
        for value in &make.values {
            self.node(value, false);
        }
        let global = self.interpreter.operators.id(&make.name);
        let count = make.keywords.len();
        let made = code::Make { global, plan: make.plan.clone(), keywords: make.keywords.clone() };
        let make = push(&mut self.state().code.makes, made);
        self.emit(Op::Make { make, count, tail }, at);
    }

    fn missing(&mut self, keyword: &Symbol, at: Position) {
        let keyword = push(&mut self.state().code.symbols, keyword.clone());
        self.emit(Op::Missing(keyword), at);
    }

    fn define(&mut self, name: &Symbol, lambda: &Lambda, at: Position, expands: bool) {
        let function = self.nested(lambda);
        let global = self.interpreter.operators.id(name);
        let define = if expands { Op::DefineMacro { global, function } } else { Op::DefineFn { global, function } };
        self.emit(define, at);
        self.constant(Value::Symbol(name.clone()), at);
    }

    fn body(&mut self, body: &[Node], tail: bool) {
        for (index, node) in body.iter().enumerate() {
            if index > 0 {
                self.emit(Op::Pop, node.at);
            }
            self.node(node, tail && index + 1 == body.len());
        }
    }

    fn branch(&mut self, parts: &[Node], tail: bool, at: Position) {
        let (choices, otherwise) = parts.as_chunks();
        let depth = self.state().depth;
        let mut ends = Vec::with_capacity(choices.len());
        for [test, then] in choices {
            self.node(test, false);
            let skip = self.emit(Op::JumpIfFalse(0), at);
            self.node(then, tail);
            if tail {
                self.emit(Op::Return, at);
            } else {
                ends.push(self.emit(Op::Jump(0), at));
            }
            self.patch(skip);
            self.state().depth = depth;
        }
        self.body(otherwise, tail);
        for end in ends {
            self.patch(end);
        }
    }

    fn case(&mut self, key: &Node, clauses: &[Clause], tail: bool, at: Position) {
        self.node(key, false);
        let table = push(&mut self.state().code.cases, Vec::new());
        self.emit(Op::Case(table), at);
        let depth = self.state().depth;
        let mut ends = Vec::with_capacity(clauses.len());
        for (values, body) in clauses {
            let code = &mut self.state().code;
            let target = code.ops.len();
            code.cases[table].extend(values.iter().map(|value| (value.clone(), target)));
            self.state().depth = depth;
            self.body(body, tail);
            if tail {
                self.emit(Op::Return, at);
            } else {
                ends.push(self.emit(Op::Jump(0), at));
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
                Access::Captured(index) => Op::GetCaptured(index),
                _ => Op::GetCell(local.slot.get()),
            }
        } else if last {
            Op::Take(local.slot.get())
        } else {
            Op::Get(local.slot.get())
        };
        self.emit(op, at);
    }

    fn set(&mut self, pairs: &[(Variable, Box<Node>)], at: Position) {
        for (index, (variable, value)) in pairs.iter().enumerate() {
            if index > 0 {
                self.emit(Op::Pop, at);
            }
            let holder = self.holder(variable);
            if let Some(holder) = holder
                && let Kind::Call(callee, arguments) = &value.kind
                && let Callee::Builtin(builtin, _) = &**callee
                && builtin.changes()
                && arguments.first().is_some_and(|first| reads(first, variable))
            {
                self.call(callee, arguments, false, value.at);
                self.update(holder);
                continue;
            }
            self.node(value, false);
            let op = match (holder, variable) {
                (Some(Holder::Cell(cell)), _) => Op::SetCell(cell),
                (Some(Holder::Captured(index)), _) => Op::SetCaptured(index),
                (Some(Holder::Global(global)), _) => Op::SetGlobal(global),
                (None, Variable::Local(local)) => Op::Set(local.slot.get()),
                (None, Variable::Global(_)) => unreachable!("a global has its holder"),
            };
            self.emit(op, at);
        }
    }

    fn holder(&mut self, variable: &Variable) -> Option<Holder> {
        match variable {
            Variable::Global(name) => Some(Holder::Global(self.interpreter.globals.id(name))),
            Variable::Local(local) if local.captured.get() => match self.reach(&Entity::Local(Rc::clone(local))) {
                Access::Captured(index) => Some(Holder::Captured(index)),
                _ => Some(Holder::Cell(local.slot.get())),
            },
            Variable::Local(_) => None,
        }
    }

    fn update(&mut self, holder: Holder) {
        let code = &mut self.state().code;
        let Some(Op::Builtin { builtin, count }) = code.ops.pop() else { unreachable!("a builtin was called") };
        let update = push(&mut code.updates, Update { holder, builtin, count });
        code.ops.push(Op::Update(update));
    }

    fn bind(&mut self, bindings: &[Binding], body: &[Node], tail: bool, at: Position) {
        let depth = self.state().depth;
        for Binding { target, value, at } in bindings {
            self.node(value, false);
            self.name(target, *at, false);
        }
        let values = self.state().depth - depth;
        self.body(body, tail);
        if !tail && values > 0 {
            self.emit(Op::Unwind { values, builders: 0 }, at);
        }
        self.state().depth = depth + 1;
    }

    fn walk(&mut self, Binding { target, value, at: bound }: &Binding, body: &[Node], at: Position) {
        let slot = self.state().depth;
        let zipped = match &value.kind {
            Kind::Call(callee, walked) if matches!(&**callee, Callee::Global(name) if name.name() == ZIP) => &**walked,
            _ => &[],
        };
        for (index, walked) in zipped.iter().enumerate() {
            self.place(walked, if index == 0 { Op::Walk } else { Op::WalkBeside }, value.at);
        }
        if zipped.is_empty() {
            self.place(value, Op::Walk, *bound);
        }
        let (depth, start) = (self.state().depth, self.state().code.ops.len());
        let next = match (zipped.len(), names(target)) {
            (0, _) => {
                let pair = pattern_of_two(target).map(|two| (two, self.emit(Op::NextPair { slot, target: 0 }, *bound)));
                let next = self.emit(Op::Next { slot, target: 0 }, *bound);
                self.emit(Op::Ended { slot, target: 0 }, *bound);
                match pair {
                    Some((two, pair)) => self.matched(two, *bound, false, Some(pair)),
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
        self.body(body, false);
        let values = self.state().depth - depth;
        self.emit(Op::Drop(values), at);
        self.emit(Op::Jump(start), at);
        self.patch(next);
        if zipped.is_empty() {
            self.patch(next + 1);
        }
        self.state().depth = slot + 1;
    }

    fn repeat(&mut self, test: &Node, body: &[Node], at: Position) {
        let start = self.state().code.ops.len();
        self.node(test, false);
        let end = self.emit(Op::JumpIfFalse(0), at);
        self.body(body, false);
        self.emit(Op::Pop, at);
        self.emit(Op::Jump(start), at);
        self.patch(end);
        self.constant(Value::Empty, at);
    }

    fn place(&mut self, walked: &Node, walk: Op, at: Position) {
        match &walked.kind {
            Kind::Call(callee, arguments) if matches!(**callee, Callee::Builtin(Builtin::Range, _)) => {
                for argument in arguments {
                    self.node(argument, false);
                }
                self.emit(Op::WalkRange(arguments.len()), walked.at);
            }
            _ => {
                self.node(walked, false);
                self.emit(walk, at);
            }
        }
    }

    fn next_row(&mut self, row: Row, at: Position) -> usize {
        let index = push(&mut self.state().code.rows, row);
        let next = self.emit(Op::NextRow { row: index, target: 0 }, at);
        self.state().depth += if row.spread { row.count } else { 1 };
        next
    }

    fn declare(&mut self, local: &Local, at: Position) {
        let slot = self.state().depth - 1;
        local.slot.set(slot);
        self.enclose(local, at);
    }

    fn enclose(&mut self, local: &Local, at: Position) {
        if local.captured.get() {
            let (slot, cell) = (local.slot.get(), self.cell());
            local.slot.set(cell);
            self.emit(Op::MakeCell { slot, cell }, at);
        }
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
        let group = push(&mut self.state().code.groups, GroupCode { members: members.into(), captures });
        self.emit(Op::Group { group, cell }, at);
        self.body(body, tail);
    }

    fn nested(&mut self, lambda: &Lambda) -> usize {
        let captures = push(&mut self.captures, Vec::new());
        let code = self.function(lambda, captures);
        let captures = self.captured(captures);
        push(&mut self.state().code.functions, Nested { code, captures })
    }

    fn function(&mut self, lambda: &Lambda, captures: usize) -> Rc<Code> {
        mark_function(lambda);
        self.open(lambda, captures);
        self.state().code.constructor.clone_from(&lambda.constructor);
        self.arguments(&lambda.parameters, lambda.at);
        match &lambda.block {
            Some(block) => self.block(block, &lambda.body, true, lambda.at),
            None => self.body(&lambda.body, true),
        }
        self.close(lambda.at)
    }

    fn arguments(&mut self, parameters: &Parameters, at: Position) {
        let Parameters { required, rest, keys } = parameters;
        let state = self.state();
        (state.code.required, state.code.more) = (required.len(), parameters.open());
        state.depth += required.len();
        if let Some(rest) = rest {
            self.emit(Op::RestArgs(required.len()), at);
            self.declare(rest, at);
        }
        if !keys.is_empty() {
            self.emit(Op::Extras(required.len()), at);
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
                    self.emit(Op::Take(slot), at);
                    self.matched(parameters, at, called, None);
                }
            }
        }
    }

    fn matched(&mut self, parameters: &Parameters, at: Position, called: bool, pair: Option<usize>) {
        let Parameters { required, rest, keys } = parameters;
        let tail = match (keys.is_empty(), rest) {
            (false, _) => Tail::Keys,
            (true, Some(_)) => Tail::Rest,
            (true, None) => Tail::None,
        };
        let from = self.state().depth - 1;
        self.emit(Op::Match { required: required.len(), tail, called }, at);
        if let Some(pair) = pair {
            self.patch(pair);
        }
        if let Some(rest) = rest {
            self.declare(rest, at);
        }
        self.placed(required, from, at, called);
        self.keys(keys, at, called);
    }

    fn keys(&mut self, keys: &[Key], at: Position, called: bool) {
        if keys.is_empty() {
            return;
        }
        let parts = |key: &Key| key.parts.iter().flat_map(|parts| parts.names.iter()).cloned().collect::<Vec<_>>();
        let keywords = keys.iter().flat_map(|key| iter::once(key.keyword.clone()).chain(parts(key))).collect();
        let index = push(&mut self.state().code.keys, keywords);
        self.emit(Op::Keys { keys: index, called }, at);
        for key in keys {
            let Some(Parts { item, names, defaulted, locals }) = &key.parts else {
                let keyword = push(&mut self.state().code.symbols, key.keyword.clone());
                let passed = self.emit(Op::Key { keyword, target: 0 }, at);
                self.node(&key.default, false);
                self.patch(passed);
                self.declare(&key.local, at);
                continue;
            };
            let (name, parts) = (key.keyword.clone(), names.clone());
            let whole = Whole { name, item: item.clone(), parts, defaulted: *defaulted };
            let whole = push(&mut self.state().code.wholes, whole);
            let given = self.emit(Op::Whole { whole, target: 0 }, at);
            self.node(&key.default, false);
            self.emit(Op::Fill(whole), key.default.at);
            self.patch(given);
            self.declare(&key.local, at);
            for (local, part) in locals {
                self.node(part, false);
                self.declare(local, at);
            }
        }
        self.emit(Op::EndKeys, at);
    }

    fn name(&mut self, target: &Target, at: Position, called: bool) {
        match target {
            Target::Name(local) => self.declare(local, at),
            Target::List(parameters) => self.matched(parameters, at, called, None),
        }
    }

    fn block(&mut self, block: &Rc<Block>, body: &[Node], tail: bool, at: Position) {
        let catch = block.nonlocal.get().then(|| {
            let cell = self.cell();
            block.slot.set(cell);
            let block = push(&mut self.state().code.blocks, (block.name.clone(), cell));
            self.emit(Op::Catch { block, target: 0 }, at)
        });
        let tail = tail && catch.is_none();
        let state = self.state();
        let (depth, builders, windows) = (state.depth, state.builders, state.windows);
        state.exits.push(Exit { block: Rc::clone(block), depth, builders, windows, tail, jumps: Vec::new() });
        self.body(body, tail);
        let exit = self.state().exits.pop().expect("a block is open");
        for jump in exit.jumps {
            self.patch(jump);
        }
        if let Some(catch) = catch {
            self.emit(Op::Uncatch, at);
            self.patch(catch);
        }
    }

    fn return_from(&mut self, block: &Rc<Block>, value: &Node, at: Position) {
        let depth = self.state().depth;
        if block.owner != self.state().id {
            self.node(value, false);
            let tag = self.reach(&Entity::Block(Rc::clone(block)));
            self.emit(Op::Throw(tag), at);
            self.state().depth = depth + 1;
            return;
        }
        let state = self.state();
        let exit = state.exits.iter().rposition(|exit| Rc::ptr_eq(&exit.block, block));
        let exit = exit.expect("a block's own function returns from inside it");
        let caught = state.exits[exit + 1..].iter().filter(|exit| exit.block.nonlocal.get()).count();
        let values = depth - state.exits[exit].depth;
        let builders = state.builders - state.exits[exit].builders;
        let windows = state.windows - state.exits[exit].windows;
        if state.exits[exit].tail && caught == 0 && builders == 0 && windows == 0 {
            self.node(value, true);
            self.emit(Op::Return, at);
            self.state().depth = depth + 1;
            return;
        }
        self.node(value, false);
        for _ in 0..caught {
            self.emit(Op::Uncatch, at);
        }
        for _ in 0..windows {
            self.emit(Op::EndKeys, at);
        }
        self.state().windows += windows;
        if values + builders > 0 {
            self.emit(Op::Unwind { values, builders }, at);
        }
        let jump = self.emit(Op::Jump(0), at);
        self.state().exits[exit].jumps.push(jump);
        self.state().depth = depth + 1;
    }

    fn call(&mut self, callee: &Callee, arguments: &[Node], tail: bool, at: Position) {
        for argument in arguments {
            self.node(argument, false);
        }
        let op = match self.callee(callee, arguments.len(), tail) {
            Op::Builtin { builtin, count } => match (self.state().code.builtins[builtin].0, count) {
                (Builtin::Arithmetic(operator), 2) => Op::Arithmetic { operator, builtin },
                (Builtin::Arithmetic(operator), 1 | 3..) if operator.folds() => Op::Fold { operator, builtin, count },
                (Builtin::Compare(comparison), 2) => Op::Compare { comparison, builtin },
                (Builtin::First, 1) => Op::First(builtin),
                (Builtin::Rest, 1) => Op::Rest(builtin),
                (Builtin::Cons, 2) => Op::Cons(builtin),
                (Builtin::Empty, 1) => Op::Empty(builtin),
                (Builtin::Not, 1) => Op::Not,
                (Builtin::Print, 2) => Op::Print,
                (Builtin::Sleep, 1) => Op::Sleep,
                _ => Op::Builtin { builtin, count },
            },
            op => op,
        };
        self.emit(op, at);
    }

    fn spread(&mut self, callee: &Callee, arguments: &[(Node, bool)], tail: bool, at: Position) {
        self.emit(Op::ListStart, at);
        for (argument, spread) in arguments {
            self.node(argument, false);
            self.emit(if *spread { Op::ListSplice } else { Op::ListPush }, at);
        }
        let call = self.callee(callee, arguments.len(), tail);
        let index = push(&mut self.state().code.calls, call);
        self.emit(Op::Spread(index), at);
    }

    fn callee(&mut self, callee: &Callee, count: usize, tail: bool) -> Op {
        match callee {
            Callee::Builtin(builtin, name) => {
                let index = push(&mut self.state().code.builtins, (*builtin, name.clone()));
                match builtin {
                    Builtin::Call | Builtin::Expand => Op::Dynamic { builtin: index, count, tail },
                    _ => Op::Builtin { builtin: index, count },
                }
            }
            Callee::Global(name) => Op::Global { global: self.interpreter.operators.id(name), count, tail },
            Callee::Local(group, member) => {
                let group = self.reach(&Entity::Group(Rc::clone(group)));
                let callee = push(&mut self.state().code.callees, (group, *member));
                Op::Local { callee, count, tail }
            }
        }
    }

    fn end_table(&mut self, keys: &[Value], at: Position) {
        let table = push(&mut self.state().code.tables, keys.into());
        self.emit(Op::TableEnd(table), at);
    }

    fn fill(&mut self, template: &Template, at: Position) {
        match template {
            Template::Splice(node) => {
                self.node(node, false);
                self.emit(Op::ListSplice, node.at);
            }
            Template::Marker(inner, splice) => {
                self.emit(Op::ListStart, at);
                self.fill(inner, at);
                self.emit(Op::Markers(*splice), at);
            }
            _ => {
                self.build(template, at);
                self.emit(Op::ListPush, at);
            }
        }
    }

    fn build(&mut self, template: &Template, at: Position) {
        match template {
            Template::Constant(value) => self.constant(value.clone(), at),
            Template::Unquote(node) => self.node(node, false),
            Template::List(parts, home) => {
                self.parts(parts, at);
                self.emit(home.map_or(Op::ListEnd, Op::CallEnd), at);
            }
            Template::Vector(parts, home) => {
                self.parts(parts, at);
                self.emit(Op::VectorEnd(*home), at);
            }
            Template::Table(keys, parts) => {
                self.parts(parts, at);
                self.end_table(keys, at);
            }
            Template::Splice(_) | Template::Marker(..) => unreachable!("only a list's element is spliced or marked"),
        }
    }

    fn parts(&mut self, parts: &[Template], at: Position) {
        self.emit(Op::ListStart, at);
        for part in parts {
            self.fill(part, at);
        }
    }
}

fn reads(node: &Node, variable: &Variable) -> bool {
    match (&node.kind, variable) {
        (Kind::Local(read, _), Variable::Local(set)) => Rc::ptr_eq(read, set),
        (Kind::Global(read), Variable::Global(set)) => read == set,
        _ => false,
    }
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

fn push<T>(items: &mut Vec<T>, item: T) -> usize {
    items.push(item);
    items.len() - 1
}
