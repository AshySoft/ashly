use std::fmt::{self, Display, Formatter};
use std::sync::Arc;

use crate::Interpreter;
use crate::analyzer::{Kind, Node};
use crate::error::{Position, home, located};
use crate::printer::{Culprit, controls_escaped, escaped_name};
use crate::value::{Inside, Symbol};
use crate::vm::accepts;

pub(crate) enum Lint {
    UnusedLocal(Culprit),
    UnusedRequire(String),
    Hides(Culprit),
    Unreachable(Culprit),
    Count(Culprit),
    InlineReads(Culprit),
    CalledEarly(Culprit),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Warning {
    module: String,
    paths: [Arc<str>; 1],
    position: Position,
    message: String,
}

pub(crate) struct Warned {
    pub(crate) at: Position,
    pub(crate) message: String,
}

impl Display for Lint {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnusedLocal(name) => write!(f, "unused local: {name}"),
            Self::UnusedRequire(name) => write!(f, "unused require: {name}"),
            Self::Hides(name) => write!(f, "hides core's name: {name}"),
            Self::Unreachable(form) => write!(f, "unreachable form: {form}"),
            Self::Count(name) => write!(f, "wrong number of arguments: {name}"),
            Self::InlineReads(name) => write!(f, "inline function reads a let's locals: {name}"),
            Self::CalledEarly(name) => write!(f, "called before its inline definition: {name}"),
        }
    }
}

impl Warning {
    pub fn module(&self) -> &str {
        &self.module
    }

    pub fn position(&self) -> Position {
        self.position
    }

    pub fn message(&self) -> &str {
        &self.message
    }
}

impl Display for Warning {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let at = Position { source: 0, ..self.position };
        write!(f, "{}: {}", escaped_name(&located(at, &self.paths)), controls_escaped(&self.message))
    }
}

impl Interpreter {
    pub fn warn(&mut self) {
        self.warned.get_or_insert_with(Vec::new);
    }

    pub fn lint_loads(&mut self) {
        self.warn();
        self.lints = true;
    }

    pub fn warnings(&mut self) -> Vec<Warning> {
        let Some(warned) = &mut self.warned else { return Vec::new() };
        let mut warnings: Vec<Warning> = warned
            .drain(..)
            .map(|Warned { at, message }| Warning {
                module: self.modules[home(at.source)].name.to_string(),
                paths: [Arc::from(at.path_in(&self.paths).unwrap_or_default())],
                position: at,
                message,
            })
            .collect();
        warnings.sort_by_key(|warning| (warning.position.source, warning.position.line, warning.position.column));
        warnings.dedup();
        warnings
    }

    pub(crate) fn takes(&self, name: &Symbol, count: usize) -> bool {
        let Some(function) = self.operators.get(name) else { return true };
        match &*function.global().inside.borrow() {
            Inside::Code(code, _) => accepts(code.required, code.more, count),
            Inside::Methods(methods) => methods.takes(count),
            Inside::Builtin(builtin) if builtin.options() => builtin.arity().is_none_or(|(least, _)| count >= least),
            Inside::Builtin(builtin) => builtin.takes(count),
            Inside::Nothing => true,
        }
    }

    pub(crate) fn warn_at(&mut self, at: Position, lint: &Lint) {
        if let Some(warned) = &mut self.warned {
            warned.push(Warned { at, message: lint.to_string() });
        }
    }
}

pub(crate) fn leaves(node: &Node) -> bool {
    match &node.kind {
        Kind::Return(..) => true,
        Kind::Sticker(_, inner) => leaves(inner),
        Kind::Call(callee, _) | Kind::Spread(callee, _) => callee.is_error(),
        Kind::Begin(body) | Kind::Region(body) | Kind::Let(_, body) | Kind::Flet(_, _, body) => {
            body.last().is_some_and(leaves)
        }
        Kind::If(parts, _) => parts
            .iter()
            .enumerate()
            .filter(|(at, _)| at % 2 == 1 || at + 1 == parts.len())
            .all(|(_, part)| leaves(part)),
        _ => false,
    }
}

pub(crate) fn defines(node: &Node) -> bool {
    match &node.kind {
        Kind::Fn(..) | Kind::Macro(..) | Kind::Method(_) | Kind::Const(..) => true,
        Kind::Sticker(_, inner) => defines(inner),
        Kind::Begin(body) | Kind::Region(body) | Kind::Let(_, body) | Kind::Flet(_, _, body) => {
            body.iter().any(defines)
        }
        _ => false,
    }
}
