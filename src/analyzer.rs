use std::collections::HashSet;
use std::rc::Rc;

use crate::builtins::Builtin;
use crate::env::Env;
use crate::error::{Error, ErrorKind, Position};
use crate::eval::Callee;
use crate::printer::short_form;
use crate::value::{Cons, Symbol, Value};
use crate::{Interpreter, Operator};

const RESERVED: [&str; 13] =
    ["quote", "backquote", "lambda", "if", "progn", "set", "let", "flet", "block", "return-from", "fn", "var", "macro"];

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
    Macro(Symbol, Rc<Lambda>),
    Var(Symbol, Box<Node>),
    Call(Symbol, Box<[Node]>),
    Template(Box<Template>),
}

pub(crate) enum Template {
    Constant(Value),
    Unquote(Node),
    Splice(Node),
    List(Box<[Template]>),
    Marker(Box<Template>, bool),
}

pub(crate) struct Lambda {
    pub(crate) name: Option<Symbol>,
    pub(crate) parameters: Parameters,
    pub(crate) body: Box<[Node]>,
}

pub(crate) struct Parameters {
    pub(crate) required: Box<[Target]>,
    pub(crate) rest: Option<Target>,
    pub(crate) keys: Option<Box<[Key]>>,
}

pub(crate) enum Target {
    Name(Symbol),
    List(Box<Parameters>),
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
    functions: Vec<Symbol>,
    trusted: Option<HashSet<*const Cons>>,
}

impl<'a> Analyzer<'a> {
    pub(crate) fn new(interpreter: &'a mut Interpreter) -> Self {
        Self { interpreter, blocks: Vec::new(), functions: Vec::new(), trusted: None }
    }

    pub(crate) fn top_level(&mut self, form: &Value, at: Position) -> Result<Value, Error> {
        let at = self.place(form, at);
        if let Value::Cons(cell) = form {
            if let Some(expanded) = self.expand(cell, at, |analyzer, expansion| analyzer.top_level(expansion, at)) {
                return expanded;
            }
            if matches!(&cell.car, Value::Symbol(operator) if operator.name() == "progn") {
                let forms = elements(&cell.cdr)
                    .filter(|forms| !forms.is_empty())
                    .ok_or_else(|| ErrorKind::Malformed("progn").at(at))?;
                return self.deeper(at, |analyzer| {
                    forms.into_iter().try_fold(Value::Empty, |_, form| analyzer.top_level(form, at))
                });
            }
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
        let at = self.place(form, at);
        self.expand(cell, at, |analyzer, expansion| analyzer.form(expansion, at, place))
            .unwrap_or_else(|| self.deeper(at, |analyzer| analyzer.list(cell, at, place)).map(|kind| Node { at, kind }))
    }

    fn deeper<T>(&mut self, at: Position, analyze: impl FnOnce(&mut Self) -> Result<T, Error>) -> Result<T, Error> {
        self.interpreter.descend(at)?;
        let analyzed = analyze(self);
        self.interpreter.depth -= 1;
        analyzed
    }

    fn place(&self, form: &Value, at: Position) -> Position {
        match form {
            Value::Cons(cell) if self.trusted.as_ref().is_none_or(|trusted| trusted.contains(&Rc::as_ptr(cell))) => {
                cell.position.unwrap_or(at)
            }
            _ => at,
        }
    }

    fn expand<T>(
        &mut self,
        cell: &Cons,
        at: Position,
        then: impl FnOnce(&mut Self, &Value) -> Result<T, Error>,
    ) -> Option<Result<T, Error>> {
        let Value::Symbol(name) = &cell.car else { return None };
        let Some(Operator::Macro(lambda)) =
            self.interpreter.operators.get(name).filter(|_| !self.functions.contains(name))
        else {
            return None;
        };
        let callee = Callee::Lambda(Rc::clone(lambda), Env::default());
        Some(self.deeper(at, |analyzer| {
            let arguments = elements(&cell.cdr).ok_or_else(|| ErrorKind::Malformed("call").at(at))?;
            let mut trusted = HashSet::new();
            reach(arguments.iter().copied(), &mut trusted);
            if let Some(outer) = &analyzer.trusted {
                trusted.retain(|cell| outer.contains(cell));
            }
            let arguments = arguments.into_iter().cloned().collect();
            let expansion = analyzer.interpreter.invoke(callee, arguments, &Env::default(), at)?;
            if reach([&expansion], &mut HashSet::new()) {
                return Err(ErrorKind::FunctionInCode.at(at));
            }
            let outer = analyzer.trusted.replace(trusted);
            let expanded = then(analyzer, &expansion);
            analyzer.trusted = outer;
            expanded
        }))
    }

    fn list(&mut self, cell: &Cons, at: Position, place: Place) -> Result<Kind, Error> {
        let operator = name(&cell.car, at)?;
        let form = RESERVED.into_iter().find(|&reserved| reserved == operator.name()).unwrap_or("call");
        let malformed = || ErrorKind::Malformed(form).at(at);
        let misplaced = match form {
            "fn" => place == Place::Inner,
            "var" | "macro" => place != Place::TopLevel,
            _ => false,
        };
        if misplaced {
            return Err(ErrorKind::Misplaced(form).at(at));
        }
        let parts = elements(&cell.cdr).ok_or_else(malformed)?;
        match (form, parts.as_slice()) {
            ("quote", &[datum]) => Ok(Kind::Constant(datum.clone())),
            ("backquote", &[template]) => {
                self.template(template, at, 1, false).map(|template| Kind::Template(Box::new(template)))
            }
            ("lambda", &[parameters, ref body @ ..]) if !body.is_empty() => {
                self.lambda(None, parameters, body, at, false).map(Kind::Lambda)
            }
            ("if", &[test, then, otherwise]) => self.branch([test, then, otherwise], at),
            ("progn", body) if !body.is_empty() => self.body(body, at, Place::Inner).map(Kind::Progn),
            ("set", parts) if let (pairs @ [_, ..], []) = parts.as_chunks() => self.set(pairs, at),
            ("let", &[bindings, ref body @ ..]) if !body.is_empty() => self.bind(bindings, body, at, place),
            ("flet", &[functions, ref body @ ..]) if !body.is_empty() => self.flet(functions, body, at),
            ("block", &[block, ref body @ ..]) if !body.is_empty() => self.block(block, body, at),
            ("return-from", &[block, value]) => self.return_from(block, value, at),
            (definer @ ("fn" | "macro"), &[name, parameters, ref body @ ..]) if !body.is_empty() => {
                let (name, expands) = (function_name(name, at, true)?, definer == "macro");
                let lambda = self.lambda(Some(name.clone()), parameters, body, at, expands)?;
                Ok(if expands { Kind::Macro(name, lambda) } else { Kind::Fn(name, lambda) })
            }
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
        let list = self.place(bindings, at);
        let bindings = elements(bindings).ok_or_else(|| malformed(list))?;
        let mut bound = Vec::with_capacity(bindings.len());
        for binding in bindings {
            let at = self.place(binding, list);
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
        let list = self.place(functions, at);
        let functions = elements(functions).ok_or_else(|| malformed(list))?;
        let outer = self.functions.len();
        let mut names = HashSet::new();
        let mut definitions = Vec::with_capacity(functions.len());
        for function in functions {
            let at = self.place(function, list);
            let parts = elements(function).filter(|parts| parts.len() > 2).ok_or_else(|| malformed(at))?;
            let name = function_name(parts[0], at, false)?;
            if !names.insert(name.clone()) {
                return Err(ErrorKind::NamedTwice(name.name().to_owned()).at(at));
            }
            self.functions.push(name.clone());
            definitions.push((name, parts, at));
        }
        let lambdas: Result<Rc<[_]>, _> = definitions
            .into_iter()
            .map(|(name, parts, at)| self.lambda(Some(name), parts[1], &parts[2..], at, false))
            .collect();
        let kind = lambdas.and_then(|lambdas| Ok(Kind::Flet(lambdas, self.body(body, at, Place::Inner)?)));
        self.functions.truncate(outer);
        kind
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

    fn template(&mut self, template: &Value, at: Position, level: usize, element: bool) -> Result<Template, Error> {
        let at = self.place(template, at);
        let (cell, splice) = match template {
            Value::Cons(cell) => {
                return self.deeper(at, |analyzer| {
                    let nested = short_form(cell).is_some_and(|(prefix, _)| prefix == "`");
                    let mut parts = vec![analyzer.template(&cell.car, at, level, true)?];
                    let mut rest = &cell.cdr;
                    while let Value::Cons(next) = rest
                        && short_form(next).is_none()
                    {
                        parts.push(analyzer.template(&next.car, at, level + usize::from(nested), !nested)?);
                        rest = &next.cdr;
                    }
                    parts.push(analyzer.template(rest, at, level, false)?);
                    Ok(Template::List(parts.into()))
                });
            }
            Value::Comma(cell) => (cell, false),
            Value::CommaAt(cell) => (cell, true),
            _ => return Ok(Template::Constant(template.clone())),
        };
        match level {
            1 if splice && !element => Err(ErrorKind::Malformed("backquote").at(at)),
            1 => {
                let node = self.form(&cell.car, at, Place::Inner)?;
                Ok(if splice { Template::Splice(node) } else { Template::Unquote(node) })
            }
            _ => self
                .deeper(at, |analyzer| analyzer.template(&cell.car, at, level - 1, element))
                .map(|inner| Template::Marker(Box::new(inner), splice)),
        }
    }

    fn lambda(
        &mut self,
        name: Option<Symbol>,
        parameters: &Value,
        body: &[&Value],
        at: Position,
        destructures: bool,
    ) -> Result<Rc<Lambda>, Error> {
        let parameters = self.parameters(parameters, at, &mut HashSet::new(), destructures)?;
        let body = self.within(name.clone(), body, at)?;
        Ok(Rc::new(Lambda { name, parameters, body }))
    }

    fn parameters(
        &mut self,
        parameters: &Value,
        at: Position,
        names: &mut HashSet<Symbol>,
        destructures: bool,
    ) -> Result<Parameters, Error> {
        let list = self.place(parameters, at);
        let malformed = || ErrorKind::Malformed("parameter list").at(list);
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
                    required.push(self.target(parameter, list, names, destructures)?);
                    Section::Required
                }
                (_, Section::Rest) => {
                    rest = Some(self.target(parameter, list, names, destructures)?);
                    Section::Rested
                }
                (_, Section::Keys) => {
                    keys.push(self.key(parameter, list, names)?);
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

    fn target(
        &mut self,
        parameter: &Value,
        at: Position,
        names: &mut HashSet<Symbol>,
        destructures: bool,
    ) -> Result<Target, Error> {
        match parameter {
            Value::Cons(_) if destructures => self
                .deeper(at, |analyzer| analyzer.parameters(parameter, at, names, true))
                .map(|parameters| Target::List(Box::new(parameters))),
            _ => parameter_name(parameter, at, names).map(Target::Name),
        }
    }

    fn key(&mut self, key: &Value, at: Position, names: &mut HashSet<Symbol>) -> Result<Key, Error> {
        let Value::Cons(_) = key else {
            return Ok((parameter_name(key, at, names)?, None));
        };
        let at = self.place(key, at);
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

fn reach<'a>(roots: impl IntoIterator<Item = &'a Value>, reached: &mut HashSet<*const Cons>) -> bool {
    let mut pending: Vec<&Value> = roots.into_iter().collect();
    while let Some(value) = pending.pop() {
        match value {
            Value::Cons(cell) | Value::Comma(cell) | Value::CommaAt(cell) => {
                if reached.insert(Rc::as_ptr(cell)) {
                    pending.extend([&cell.car, &cell.cdr]);
                }
            }
            Value::Function(_) => return true,
            _ => {}
        }
    }
    false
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
