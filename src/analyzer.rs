use std::collections::HashSet;
use std::rc::Rc;

use crate::Interpreter;
use crate::builtins::Builtin;
use crate::env::Env;
use crate::error::{Error, ErrorKind, Position};
use crate::value::{Cons, Symbol, Value};

const RESERVED: [&str; 12] =
    ["quote", "lambda", "if", "progn", "set", "let", "flet", "block", "return-from", "fn", "var", "macro"];

pub(crate) type Key = (Symbol, Option<Node>);

pub(crate) struct Node {
    pub(crate) at: Position,
    pub(crate) kind: Kind,
}

pub(crate) enum Kind {
    Constant(Value),
    Variable(Symbol),
    Lambda(Rc<Lambda>),
    If(Box<[Node; 3]>),
    Progn(Box<[Node]>),
    Set(Box<[(Symbol, Node)]>),
    Let(Box<[(Symbol, Node)]>, Box<[Node]>),
    Flet(Rc<[Rc<Lambda>]>, Box<[Node]>),
    Block(Symbol, Box<[Node]>),
    ReturnFrom(Symbol, Box<Node>),
    Fn(Symbol, Rc<Lambda>),
    Var(Symbol, Box<Node>),
    Call(Symbol, Box<[Node]>),
}

pub(crate) struct Lambda {
    pub(crate) name: Option<Symbol>,
    pub(crate) parameters: Parameters,
    pub(crate) body: Box<[Node]>,
}

pub(crate) struct Parameters {
    pub(crate) required: Box<[Symbol]>,
    pub(crate) rest: Option<Symbol>,
    pub(crate) keys: Option<Box<[Key]>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    TopLevel,
    LetBody,
    Inner,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Section {
    Required,
    Rest,
    Rested,
    Keys,
}

pub(crate) struct Analyzer<'a> {
    interpreter: &'a mut Interpreter,
    blocks: Vec<Symbol>,
}

impl<'a> Analyzer<'a> {
    pub(crate) fn new(interpreter: &'a mut Interpreter) -> Self {
        Self { interpreter, blocks: Vec::new() }
    }

    pub(crate) fn top_level(&mut self, form: &Value, at: Position) -> Result<Value, Error> {
        let at = position(form, at);
        if let Value::Cons(cell) = form
            && matches!(&cell.car, Value::Symbol(operator) if operator.name() == "progn")
        {
            let forms = elements(&cell.cdr)
                .filter(|forms| !forms.is_empty())
                .ok_or_else(|| ErrorKind::Malformed("progn").at(at))?;
            self.interpreter.descend(at)?;
            let value = forms.into_iter().try_fold(Value::Empty, |_, form| self.top_level(form, at));
            self.interpreter.depth -= 1;
            return value;
        }
        let node = self.form(form, at, Place::TopLevel)?;
        Ok(self.interpreter.eval(&node, &Env::default())?)
    }

    fn form(&mut self, form: &Value, at: Position, place: Place) -> Result<Node, Error> {
        let Value::Cons(cell) = form else {
            let kind = match form {
                Value::Symbol(name) => Kind::Variable(name.clone()),
                _ => Kind::Constant(form.clone()),
            };
            return Ok(Node { at, kind });
        };
        let at = cell.position.unwrap_or(at);
        self.interpreter.descend(at)?;
        let kind = self.list(cell, at, place);
        self.interpreter.depth -= 1;
        Ok(Node { at, kind: kind? })
    }

    fn list(&mut self, cell: &Cons, at: Position, place: Place) -> Result<Kind, Error> {
        let operator = name(&cell.car, at)?;
        let form = RESERVED.into_iter().find(|&reserved| reserved == operator.name()).unwrap_or("call");
        let malformed = || ErrorKind::Malformed(form).at(at);
        let misplaced = match form {
            "fn" => place == Place::Inner,
            "var" => place != Place::TopLevel,
            _ => false,
        };
        if misplaced {
            return Err(ErrorKind::Misplaced(form).at(at));
        }
        let parts = elements(&cell.cdr).ok_or_else(malformed)?;
        match (form, parts.as_slice()) {
            ("quote", &[datum]) => Ok(Kind::Constant(datum.clone())),
            ("lambda", &[parameters, ref body @ ..]) if !body.is_empty() => {
                self.lambda(None, parameters, body, at).map(Kind::Lambda)
            }
            ("if", &[test, then, otherwise]) => self.branch([test, then, otherwise], at),
            ("progn", body) if !body.is_empty() => self.body(body, at, Place::Inner).map(Kind::Progn),
            ("set", parts) if let (pairs @ [_, ..], []) = parts.as_chunks() => self.set(pairs, at),
            ("let", &[bindings, ref body @ ..]) if !body.is_empty() => self.bind(bindings, body, at, place),
            ("flet", &[functions, ref body @ ..]) if !body.is_empty() => self.flet(functions, body, at),
            ("block", &[block, ref body @ ..]) if !body.is_empty() => self.block(block, body, at),
            ("return-from", &[block, value]) => self.return_from(block, value, at),
            ("fn", &[name, parameters, ref body @ ..]) if !body.is_empty() => self.define(name, parameters, body, at),
            ("var", &[variable, value]) => {
                Ok(Kind::Var(name(variable, at)?, Box::new(self.form(value, at, Place::Inner)?)))
            }
            ("call", arguments) => {
                self.body(arguments, at, Place::Inner).map(|arguments| Kind::Call(operator, arguments))
            }
            _ => Err(malformed()),
        }
    }

    fn body(&mut self, forms: &[&Value], at: Position, place: Place) -> Result<Box<[Node]>, Error> {
        let mut body = Vec::with_capacity(forms.len());
        for form in forms {
            body.push(self.form(form, at, place)?);
        }
        Ok(body.into())
    }

    fn within(&mut self, block: Option<Symbol>, body: &[&Value], at: Position) -> Result<Box<[Node]>, Error> {
        let outer = self.blocks.len();
        self.blocks.extend(block);
        let body = self.body(body, at, Place::Inner);
        self.blocks.truncate(outer);
        body
    }

    fn branch(&mut self, [test, then, otherwise]: [&Value; 3], at: Position) -> Result<Kind, Error> {
        let test = self.form(test, at, Place::Inner)?;
        let then = self.form(then, at, Place::Inner)?;
        Ok(Kind::If(Box::new([test, then, self.form(otherwise, at, Place::Inner)?])))
    }

    fn set(&mut self, pairs: &[[&Value; 2]], at: Position) -> Result<Kind, Error> {
        let mut assignments = Vec::with_capacity(pairs.len());
        for [variable, value] in pairs {
            assignments.push((name(variable, at)?, self.form(value, at, Place::Inner)?));
        }
        Ok(Kind::Set(assignments.into()))
    }

    fn bind(&mut self, bindings: &Value, body: &[&Value], at: Position, place: Place) -> Result<Kind, Error> {
        let malformed = |at| ErrorKind::Malformed("let").at(at);
        let list = position(bindings, at);
        let bindings = elements(bindings).ok_or_else(|| malformed(list))?;
        let mut bound = Vec::with_capacity(bindings.len());
        for binding in bindings {
            let at = position(binding, list);
            let Some(&[variable, value]) = elements(binding).as_deref() else {
                return Err(malformed(at));
            };
            bound.push((name(variable, at)?, self.form(value, at, Place::Inner)?));
        }
        let place = if place == Place::Inner { Place::Inner } else { Place::LetBody };
        Ok(Kind::Let(bound.into(), self.body(body, at, place)?))
    }

    fn flet(&mut self, functions: &Value, body: &[&Value], at: Position) -> Result<Kind, Error> {
        let malformed = |at| ErrorKind::Malformed("flet").at(at);
        let list = position(functions, at);
        let functions = elements(functions).ok_or_else(|| malformed(list))?;
        let mut names = HashSet::new();
        let mut bound = Vec::with_capacity(functions.len());
        for function in functions {
            let at = position(function, list);
            let parts = elements(function);
            let Some(&[name, parameters, ref body @ ..]) = parts.as_deref().filter(|parts| parts.len() > 2) else {
                return Err(malformed(at));
            };
            let name = function_name(name, at, false)?;
            if !names.insert(name.clone()) {
                return Err(ErrorKind::NamedTwice(name.name().to_owned()).at(at));
            }
            bound.push(self.lambda(Some(name), parameters, body, at)?);
        }
        Ok(Kind::Flet(bound.into(), self.body(body, at, Place::Inner)?))
    }

    fn block(&mut self, block: &Value, body: &[&Value], at: Position) -> Result<Kind, Error> {
        let block = name(block, at)?;
        Ok(Kind::Block(block.clone(), self.within(Some(block), body, at)?))
    }

    fn return_from(&mut self, block: &Value, value: &Value, at: Position) -> Result<Kind, Error> {
        let block = name(block, at)?;
        if !self.blocks.contains(&block) {
            return Err(ErrorKind::NoBlock(block.name().to_owned()).at(at));
        }
        Ok(Kind::ReturnFrom(block, Box::new(self.form(value, at, Place::Inner)?)))
    }

    fn define(&mut self, name: &Value, parameters: &Value, body: &[&Value], at: Position) -> Result<Kind, Error> {
        let name = function_name(name, at, true)?;
        Ok(Kind::Fn(name.clone(), self.lambda(Some(name), parameters, body, at)?))
    }

    fn lambda(
        &mut self,
        name: Option<Symbol>,
        parameters: &Value,
        body: &[&Value],
        at: Position,
    ) -> Result<Rc<Lambda>, Error> {
        let parameters = self.parameters(parameters, at)?;
        let body = self.within(name.clone(), body, at)?;
        Ok(Rc::new(Lambda { name, parameters, body }))
    }

    fn parameters(&mut self, parameters: &Value, at: Position) -> Result<Parameters, Error> {
        let list = position(parameters, at);
        let malformed = || ErrorKind::Malformed("parameter list").at(list);
        let mut names = HashSet::new();
        let (mut required, mut rest, mut keys) = (Vec::new(), None, Vec::new());
        let mut section = Section::Required;
        for parameter in elements(parameters).ok_or_else(malformed)? {
            let marker = match parameter {
                Value::Symbol(marker) => marker.name(),
                _ => "",
            };
            section = match (marker, section) {
                ("&rest", Section::Required) => Section::Rest,
                ("&key", Section::Required | Section::Rested) => Section::Keys,
                (_, Section::Required) => {
                    required.push(parameter_name(parameter, list, &mut names)?);
                    Section::Required
                }
                (_, Section::Rest) => {
                    rest = Some(parameter_name(parameter, list, &mut names)?);
                    Section::Rested
                }
                (_, Section::Keys) => {
                    keys.push(self.key(parameter, list, &mut names)?);
                    Section::Keys
                }
                (_, Section::Rested) => return Err(malformed()),
            };
        }
        if section == Section::Rest {
            return Err(malformed());
        }
        let keys = (section == Section::Keys).then(|| keys.into_boxed_slice());
        Ok(Parameters { required: required.into(), rest, keys })
    }

    fn key(&mut self, key: &Value, at: Position, names: &mut HashSet<Symbol>) -> Result<Key, Error> {
        let Value::Cons(_) = key else {
            return Ok((parameter_name(key, at, names)?, None));
        };
        let at = position(key, at);
        match elements(key).as_deref() {
            Some([name, default]) => {
                Ok((parameter_name(name, at, names)?, Some(self.form(default, at, Place::Inner)?)))
            }
            _ => Err(ErrorKind::Malformed("parameter list").at(at)),
        }
    }
}

pub(crate) fn elements(list: &Value) -> Option<Vec<&Value>> {
    let mut elements = Vec::new();
    let mut rest = list;
    while let Value::Cons(cell) = rest {
        elements.push(&cell.car);
        rest = &cell.cdr;
    }
    matches!(rest, Value::Empty).then_some(elements)
}

fn position(form: &Value, at: Position) -> Position {
    match form {
        Value::Cons(cell) => cell.position.unwrap_or(at),
        _ => at,
    }
}

fn name(value: &Value, at: Position) -> Result<Symbol, Error> {
    match value {
        Value::Symbol(name) => Ok(name.clone()),
        _ => Err(ErrorKind::NotAName(value.to_string()).at(at)),
    }
}

fn function_name(value: &Value, at: Position, global: bool) -> Result<Symbol, Error> {
    let name = name(value, at)?;
    if RESERVED.contains(&name.name()) || (global && Builtin::named(name.name()).is_some()) {
        return Err(ErrorKind::Reserved(name.name().to_owned()).at(at));
    }
    Ok(name)
}

fn parameter_name(value: &Value, at: Position, names: &mut HashSet<Symbol>) -> Result<Symbol, Error> {
    let name = name(value, at)?;
    if name.name().starts_with('&') {
        return Err(ErrorKind::NotAName(name.name().to_owned()).at(at));
    }
    if !names.insert(name.clone()) {
        return Err(ErrorKind::NamedTwice(name.name().to_owned()).at(at));
    }
    Ok(name)
}
