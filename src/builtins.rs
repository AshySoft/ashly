use std::cmp::Ordering;
use std::rc::Rc;

use crate::Interpreter;
use crate::analyzer::elements;
use crate::env::Env;
use crate::error::{Error, ErrorKind, Position};
use crate::eval::{Callee, Unwind};
use crate::printer::culprit;
use crate::value::{Cons, Symbol, Value};

const OPERAND: &str = "an identity stands in for a missing operand";

#[derive(Clone, Copy)]
pub(crate) enum Builtin {
    Call,
    Apply,
    Error,
    Cons,
    Car,
    Cdr,
    List,
    Equal,
    Not,
    Gensym,
    Arithmetic(Operator),
    Compare(fn(Ordering) -> bool),
    Is(fn(&Value) -> bool),
}

#[derive(Clone, Copy)]
pub(crate) enum Operator {
    Add,
    Subtract,
    Multiply,
    Divide,
}

#[derive(Clone, Copy)]
enum Number {
    Integer(i64),
    Float(f64),
}

impl Builtin {
    pub(crate) fn named(name: &str) -> Option<Self> {
        Some(match name {
            "call" => Self::Call,
            "apply" => Self::Apply,
            "error" => Self::Error,
            "cons" => Self::Cons,
            "car" => Self::Car,
            "cdr" => Self::Cdr,
            "list" => Self::List,
            "equal" => Self::Equal,
            "not" => Self::Not,
            "gensym" => Self::Gensym,
            "+" => Self::Arithmetic(Operator::Add),
            "-" => Self::Arithmetic(Operator::Subtract),
            "*" => Self::Arithmetic(Operator::Multiply),
            "/" => Self::Arithmetic(Operator::Divide),
            "=" => Self::Compare(Ordering::is_eq),
            "<" => Self::Compare(Ordering::is_lt),
            ">" => Self::Compare(Ordering::is_gt),
            "<=" => Self::Compare(Ordering::is_le),
            ">=" => Self::Compare(Ordering::is_ge),
            "cons?" => Self::Is(|value| matches!(value, Value::Cons(_))),
            "symbol?" => Self::Is(|value| matches!(value, Value::Symbol(_) | Value::Keyword(_))),
            "number?" => Self::Is(|value| matches!(value, Value::Integer(_) | Value::Float(_))),
            "string?" => Self::Is(|value| matches!(value, Value::String(_))),
            "function?" => Self::Is(|value| matches!(value, Value::Function(_))),
            "empty?" => Self::Is(|value| matches!(value, Value::Empty)),
            _ => return None,
        })
    }
}

impl Operator {
    fn identity(self) -> i64 {
        match self {
            Self::Add | Self::Subtract => 0,
            Self::Multiply | Self::Divide => 1,
        }
    }

    fn integers(self, left: i64, right: i64) -> Option<i64> {
        match self {
            Self::Add => left.checked_add(right),
            Self::Subtract => left.checked_sub(right),
            Self::Multiply => left.checked_mul(right),
            Self::Divide => left.checked_div(right),
        }
    }

    fn floats(self, left: f64, right: f64) -> f64 {
        match self {
            Self::Add => left + right,
            Self::Subtract => left - right,
            Self::Multiply => left * right,
            Self::Divide => left / right,
        }
    }
}

impl Number {
    #[expect(clippy::cast_precision_loss)]
    fn float(self) -> f64 {
        match self {
            Self::Integer(integer) => integer as f64,
            Self::Float(float) => float,
        }
    }
}

impl Interpreter {
    pub(crate) fn builtin(
        &mut self,
        builtin: Builtin,
        name: &Symbol,
        mut arguments: Vec<Value>,
        env: &Env,
        at: Position,
    ) -> Result<Value, Unwind> {
        let (callee, arguments) = match (builtin, arguments.as_slice()) {
            (Builtin::Call, [function, ..]) => (self.callee(function, env, at)?, arguments.split_off(1)),
            (Builtin::Apply, [function, spread @ .., list]) => {
                let callee = self.callee(function, env, at)?;
                let list = elements(list).ok_or_else(|| ErrorKind::NotAList(culprit(list)).at(at))?;
                (callee, spread.iter().chain(list).cloned().collect())
            }
            (Builtin::Gensym, []) => return Ok(Value::Symbol(self.symbols.gensym())),
            (builtin, arguments) => return Ok(compute(builtin, name, arguments, at)?),
        };
        self.descend(at)?;
        let value = self.invoke(callee, arguments, env, at);
        self.depth -= 1;
        value
    }

    fn callee(&self, function: &Value, env: &Env, at: Position) -> Result<Callee, Error> {
        match function {
            Value::Function(function) => Ok(Callee::Lambda(Rc::clone(&function.lambda), function.env.clone())),
            Value::Symbol(name) => self.function(name, env, at),
            _ => Err(ErrorKind::NotAFunction(culprit(function)).at(at)),
        }
    }
}

fn compute(builtin: Builtin, name: &Symbol, arguments: &[Value], at: Position) -> Result<Value, Error> {
    match (builtin, arguments) {
        (Builtin::Error, [Value::String(message)]) => Err(ErrorKind::Signaled(message.to_string()).at(at)),
        (Builtin::Error, [message]) => Err(ErrorKind::NotAString(culprit(message)).at(at)),
        (Builtin::Cons, [car, cdr]) => Ok(Value::cons(car.clone(), cdr.clone(), None)),
        (Builtin::Car, [list]) => Ok(cell(list, name, at)?.car.clone()),
        (Builtin::Cdr, [list]) => Ok(cell(list, name, at)?.cdr.clone()),
        (Builtin::List, elements) => Ok(Value::list(elements)),
        (Builtin::Equal, [left, right]) => Ok(truth(equal(left, right))),
        (Builtin::Not, [value]) => Ok(truth(matches!(value, Value::False))),
        (Builtin::Arithmetic(operator @ (Operator::Add | Operator::Multiply)), _)
        | (Builtin::Arithmetic(operator), [_, ..]) => arithmetic(operator, name, arguments, at),
        (Builtin::Compare(test), [_, ..]) => {
            let numbers = numbers(arguments, at)?;
            Ok(truth(numbers.array_windows().all(|&[left, right]| test(order(left, right)))))
        }
        (Builtin::Is(test), [value]) => Ok(truth(test(value))),
        _ => Err(ErrorKind::ArgumentCount(name.name().to_owned()).at(at)),
    }
}

fn cell<'a>(value: &'a Value, name: &Symbol, at: Position) -> Result<&'a Cons, Error> {
    match value {
        Value::Cons(cell) => Ok(cell),
        Value::Empty => Err(ErrorKind::EmptyList(name.name().to_owned()).at(at)),
        _ => Err(ErrorKind::NotAList(culprit(value)).at(at)),
    }
}

fn truth(test: bool) -> Value {
    if test { Value::True } else { Value::False }
}

fn equal(left: &Value, right: &Value) -> bool {
    let mut pending = vec![(left, right)];
    while let Some(pair) = pending.pop() {
        let same = match pair {
            (Value::Cons(left), Value::Cons(right)) => {
                pending.extend([(&left.cdr, &right.cdr), (&left.car, &right.car)]);
                true
            }
            (Value::Comma(left), Value::Comma(right)) | (Value::CommaAt(left), Value::CommaAt(right)) => {
                pending.push((&left.car, &right.car));
                true
            }
            (Value::Empty, Value::Empty) | (Value::False, Value::False) | (Value::True, Value::True) => true,
            (Value::Symbol(left), Value::Symbol(right)) | (Value::Keyword(left), Value::Keyword(right)) => {
                left == right
            }
            (Value::Integer(left), Value::Integer(right)) => left == right,
            (Value::Float(left), Value::Float(right)) => left == right,
            (Value::String(left), Value::String(right)) => left == right,
            (Value::Function(left), Value::Function(right)) => Rc::ptr_eq(left, right),
            _ => false,
        };
        if !same {
            return false;
        }
    }
    true
}

fn numbers<'a>(arguments: impl IntoIterator<Item = &'a Value>, at: Position) -> Result<Vec<Number>, Error> {
    arguments
        .into_iter()
        .map(|argument| match *argument {
            Value::Integer(integer) => Ok(Number::Integer(integer)),
            Value::Float(float) => Ok(Number::Float(float)),
            _ => Err(ErrorKind::NotANumber(culprit(argument)).at(at)),
        })
        .collect()
}

fn arithmetic(operator: Operator, name: &Symbol, arguments: &[Value], at: Position) -> Result<Value, Error> {
    let identity = (arguments.len() < 2).then_some(Value::Integer(operator.identity()));
    let numbers = numbers(identity.iter().chain(arguments), at)?;
    let integers: Option<Vec<i64>> = numbers
        .iter()
        .map(|number| match *number {
            Number::Integer(integer) => Some(integer),
            Number::Float(_) => None,
        })
        .collect();
    let failed = |by_zero: bool, kind: fn(String) -> ErrorKind| {
        (if by_zero { ErrorKind::DivisionByZero } else { kind(name.name().to_owned()) }).at(at)
    };
    if let Some(integers) = integers {
        let (&first, rest) = integers.split_first().expect(OPERAND);
        let fold = rest.iter().try_fold(first, |left, &right| {
            operator.integers(left, right).ok_or_else(|| failed(right == 0, ErrorKind::IntegerOutOfRange))
        });
        return fold.map(Value::Integer);
    }
    let mut floats = numbers.into_iter().map(Number::float);
    let first = floats.next().expect(OPERAND);
    let fold = floats.try_fold(first, |left, right| match operator.floats(left, right) {
        result if result.is_finite() => Ok(if result == 0.0 { 0.0 } else { result }),
        _ => Err(failed(right == 0.0, ErrorKind::FloatOutOfRange)),
    });
    fold.map(Value::Float)
}

fn order(left: Number, right: Number) -> Ordering {
    match (left, right) {
        (Number::Integer(left), Number::Integer(right)) => left.cmp(&right),
        (Number::Float(left), Number::Float(right)) => left.total_cmp(&right),
        (Number::Integer(left), Number::Float(right)) => mixed(left, right),
        (Number::Float(left), Number::Integer(right)) => mixed(right, left).reverse(),
    }
}

fn mixed(integer: i64, float: f64) -> Ordering {
    let whole = float.trunc();
    i128::from(integer).cmp(&(whole as i128)).then(whole.total_cmp(&float))
}
