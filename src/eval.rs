use std::rc::Rc;
use std::{mem, slice};

use crate::analyzer::{Key, Kind, Lambda, Node, Parameters, Target, Template, elements};
use crate::builtins::Builtin;
use crate::env::{Binding, Env};
use crate::error::{Error, ErrorKind, Position};
use crate::printer::culprit;
use crate::value::{Function, Symbol, Value};
use crate::{Interpreter, Operator};

pub(crate) enum Unwind {
    Error(Error),
    Return { block: Rc<Symbol>, value: Value, at: Position },
}

pub(crate) enum Callee {
    Lambda(Rc<Lambda>, Env),
    Builtin(Builtin, Symbol),
}

impl From<Error> for Unwind {
    fn from(error: Error) -> Self {
        Self::Error(error)
    }
}

impl From<Unwind> for Error {
    fn from(unwind: Unwind) -> Self {
        match unwind {
            Unwind::Error(error) => error,
            Unwind::Return { block, at, .. } => ErrorKind::BlockExited(culprit(block.name())).at(at),
        }
    }
}

impl Interpreter {
    pub(crate) fn eval(&mut self, node: &Node, env: &Env) -> Result<Value, Unwind> {
        self.deeper(node.at, |interpreter| interpreter.step(node, env))
    }

    pub(crate) fn deeper<T>(
        &mut self,
        at: Position,
        f: impl FnOnce(&mut Self) -> Result<T, Unwind>,
    ) -> Result<T, Unwind> {
        self.descend(at)?;
        let result = f(self);
        self.depth -= 1;
        result
    }

    fn step(&mut self, node: &Node, env: &Env) -> Result<Value, Unwind> {
        match &node.kind {
            Kind::Constant(value) => Ok(value.clone()),
            Kind::Variable(name) => self.variable(name, env, node.at),
            Kind::Lambda(lambda) => {
                Ok(Value::Function(Rc::new(Function { lambda: Rc::clone(lambda), env: env.clone() })))
            }
            Kind::If(parts) => self.branch(parts, env),
            Kind::Progn(body) => self.body(body, env),
            Kind::Set(pairs) => self.set(pairs, env, node.at),
            Kind::Let(bindings, body) => self.bind(bindings, body, env),
            Kind::Flet(functions, body) => self.body(body, &env.bind(Binding::Functions(Rc::clone(functions)))),
            Kind::Block(name, body) => self.block(name, body, env),
            Kind::ReturnFrom(name, form) => self.return_from(name, form, env, node.at),
            Kind::Fn(name, lambda) => {
                let function = Function { lambda: Rc::clone(lambda), env: env.clone() };
                Ok(self.define(name, Operator::Function(Rc::new(function))))
            }
            Kind::Macro(name, lambda) => Ok(self.define(name, Operator::Macro(Rc::clone(lambda)))),
            Kind::Var(name, form) => self.var(name, form, env),
            Kind::Call(name, arguments) => self.call(name, arguments, env, node.at),
            Kind::Template(template) => self.build(slice::from_ref(template), env, node.at),
        }
    }

    fn variable(&self, name: &Symbol, env: &Env, at: Position) -> Result<Value, Unwind> {
        match env.variable(name) {
            Some((_, binding)) => Ok(binding.borrow().clone()),
            None => self.variables.get(name).cloned().ok_or_else(|| undefined_variable(name, at).into()),
        }
    }

    fn branch(&mut self, parts: &[Node; 3], env: &Env) -> Result<Value, Unwind> {
        let [test, then, otherwise] = parts;
        let branch = if matches!(self.eval(test, env)?, Value::False) { otherwise } else { then };
        self.eval(branch, env)
    }

    fn set(&mut self, pairs: &[(Symbol, Node)], env: &Env, at: Position) -> Result<Value, Unwind> {
        pairs.iter().try_fold(Value::Empty, |_, (name, form)| {
            let value = self.eval(form, env)?;
            self.assign(name, value.clone(), env, at)?;
            Ok(value)
        })
    }

    fn bind(&mut self, bindings: &[(Symbol, Node)], body: &[Node], env: &Env) -> Result<Value, Unwind> {
        let mut scope = env.clone();
        for (name, form) in bindings {
            let value = self.eval(form, &scope)?;
            scope = scope.bind(Binding::Variable(name.clone(), value.into()));
        }
        self.body(body, &scope)
    }

    fn return_from(&mut self, name: &Symbol, form: &Node, env: &Env, at: Position) -> Result<Value, Unwind> {
        let block = env.block(name).expect("the load checked that a block encloses its return-from");
        let value = self.eval(form, env)?;
        Err(Unwind::Return { block, value, at })
    }

    fn define(&mut self, name: &Symbol, operator: Operator) -> Value {
        self.operators.insert(name.clone(), operator);
        Value::Symbol(name.clone())
    }

    fn var(&mut self, name: &Symbol, form: &Node, env: &Env) -> Result<Value, Unwind> {
        let value = self.eval(form, env)?;
        self.variables.insert(name.clone(), value);
        Ok(Value::Symbol(name.clone()))
    }

    fn call(&mut self, name: &Symbol, arguments: &[Node], env: &Env, at: Position) -> Result<Value, Unwind> {
        let arguments = arguments.iter().map(|argument| self.eval(argument, env)).collect::<Result<_, _>>()?;
        let callee = self.function(name, env, at)?;
        self.invoke(callee, arguments, env, at)
    }

    pub(crate) fn function(&self, name: &Symbol, env: &Env, at: Position) -> Result<Callee, Error> {
        if let Some((lambda, scope)) = env.function(name) {
            return Ok(Callee::Lambda(lambda, scope));
        }
        if let Some(Operator::Function(function)) = self.operators.get(name) {
            return Ok(Callee::Lambda(Rc::clone(&function.lambda), function.env.clone()));
        }
        let builtin =
            Builtin::named(name.name()).ok_or_else(|| ErrorKind::UndefinedFunction(culprit(name.name())).at(at))?;
        Ok(Callee::Builtin(builtin, name.clone()))
    }

    fn body(&mut self, body: &[Node], env: &Env) -> Result<Value, Unwind> {
        let mut value = Value::Empty;
        for node in body {
            value = self.eval(node, env)?;
        }
        Ok(value)
    }

    fn block(&mut self, name: &Symbol, body: &[Node], env: &Env) -> Result<Value, Unwind> {
        let block = Rc::new(name.clone());
        match self.body(body, &env.bind(Binding::Block(Rc::clone(&block)))) {
            Err(Unwind::Return { block: target, value, .. }) if Rc::ptr_eq(&target, &block) => Ok(value),
            result => result,
        }
    }

    fn assign(&mut self, name: &Symbol, value: Value, env: &Env, at: Position) -> Result<(), Error> {
        if let Some((frame, binding)) = env.variable(name) {
            *binding.borrow_mut() = value;
            self.remember(frame);
        } else if let Some(global) = self.variables.get_mut(name) {
            *global = value;
        } else {
            return Err(undefined_variable(name, at));
        }
        Ok(())
    }

    pub(crate) fn invoke(
        &mut self,
        callee: Callee,
        arguments: Vec<Value>,
        env: &Env,
        at: Position,
    ) -> Result<Value, Unwind> {
        let (lambda, scope) = match callee {
            Callee::Lambda(lambda, scope) => (lambda, scope),
            Callee::Builtin(builtin, name) => return self.builtin(builtin, &name, arguments, env, at),
        };
        let name = lambda.name.as_ref().map_or("lambda", Symbol::name);
        let scope = self.destructure(&lambda.parameters, scope, arguments, name, at)?;
        let value = match &lambda.name {
            Some(name) => self.block(name, &lambda.body, &scope),
            None => self.body(&lambda.body, &scope),
        };
        value.map_err(|unwind| match unwind {
            Unwind::Error(error) => Unwind::Error(error.called_from(at)),
            unwind @ Unwind::Return { .. } => unwind,
        })
    }

    fn target(&mut self, target: &Target, scope: Env, value: Value, name: &str, at: Position) -> Result<Env, Unwind> {
        match target {
            Target::Name(parameter) => Ok(scope.bind(Binding::Variable(parameter.clone(), value.into()))),
            Target::List(parameters) => {
                let arguments = elements(&value).ok_or_else(|| ErrorKind::NotAList(culprit(&value)).at(at))?;
                let arguments = arguments.into_iter().cloned().collect();
                self.deeper(at, |interpreter| interpreter.destructure(parameters, scope, arguments, name, at))
            }
        }
    }

    fn destructure(
        &mut self,
        parameters: &Parameters,
        mut scope: Env,
        arguments: Vec<Value>,
        name: &str,
        at: Position,
    ) -> Result<Env, Unwind> {
        let Parameters { required, rest, keys } = parameters;
        let more = rest.is_some() || keys.is_some();
        if arguments.len() < required.len() || (!more && arguments.len() > required.len()) {
            return Err(ErrorKind::ArgumentCount(culprit(name)).at(at).into());
        }
        let mut arguments = arguments.into_iter();
        for (target, argument) in required.iter().zip(arguments.by_ref()) {
            scope = self.target(target, scope, argument, name, at)?;
        }
        let extra: Vec<Value> = arguments.collect();
        if let Some(target) = rest {
            scope = self.target(target, scope, Value::list(&extra), name, at)?;
        }
        let Some(keys) = keys else { return Ok(scope) };
        check_keywords(&extra, keys, at)?;
        for (parameter, default) in keys {
            let passed = extra.as_chunks().0.iter().find_map(|[keyword, value]| match keyword {
                Value::Keyword(keyword) if keyword == parameter => Some(value.clone()),
                _ => None,
            });
            let value = match (passed, default) {
                (Some(value), _) => value,
                (None, Some(default)) => self.eval(default, &scope)?,
                (None, None) => Value::False,
            };
            scope = scope.bind(Binding::Variable(parameter.clone(), value.into()));
        }
        Ok(scope)
    }

    fn build(&mut self, templates: &[Template], env: &Env, at: Position) -> Result<Value, Unwind> {
        let mut values = Vec::new();
        for template in templates {
            self.fill(template, env, at, &mut values)?;
        }
        let tail = values.pop().expect("a template's last part gives one value");
        Ok(values.into_iter().rfold(tail, |cdr, car| Value::cons(car, cdr, None)))
    }

    fn fill(&mut self, template: &Template, env: &Env, at: Position, into: &mut Vec<Value>) -> Result<(), Unwind> {
        match template {
            Template::Constant(value) => into.push(value.clone()),
            Template::Unquote(node) => into.push(self.eval(node, env)?),
            Template::Splice(node) => {
                let list = self.eval(node, env)?;
                let spliced = elements(&list).ok_or_else(|| ErrorKind::NotAList(culprit(&list)).at(node.at))?;
                into.extend(spliced.into_iter().cloned());
            }
            Template::List(parts) => into.push(self.deeper(at, |interpreter| interpreter.build(parts, env, at))?),
            Template::Marker(inner, splice) => {
                let start = into.len();
                self.deeper(at, |interpreter| interpreter.fill(inner, env, at, into))?;
                for value in &mut into[start..] {
                    *value = Value::marker(mem::replace(value, Value::Empty), *splice);
                }
            }
        }
        Ok(())
    }
}

fn check_keywords(extra: &[Value], keys: &[Key], at: Position) -> Result<(), Error> {
    let mut extra = extra.iter();
    while let Some(argument) = extra.next() {
        let kind = match (argument, extra.next()) {
            (Value::Keyword(keyword), Some(_)) if keys.iter().any(|(parameter, _)| parameter == keyword) => continue,
            (Value::Keyword(_), Some(_)) => ErrorKind::UnknownKeyword,
            (Value::Keyword(_), None) => ErrorKind::NoKeywordValue,
            _ => ErrorKind::NotAKeyword,
        };
        return Err(kind(culprit(argument)).at(at));
    }
    Ok(())
}

fn undefined_variable(name: &Symbol, at: Position) -> Error {
    ErrorKind::UndefinedVariable(culprit(name.name())).at(at)
}
