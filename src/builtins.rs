use std::cmp::Ordering;
use std::collections::HashMap;
use std::iter;
use std::rc::Rc;

use crate::analyzer::{elements, items};
use crate::error::ErrorKind;
use crate::printer::{Culprit, culprit};
use crate::table::{Table, contents};
use crate::value::{Cons, Float, Symbol, Symbols, Value};
use crate::walk::zip;

type Association<'a> = (&'a Value, &'a Value);

const OPERAND: &str = "an identity stands in for a missing operand";

#[derive(Clone, Copy)]
pub(crate) enum Builtin {
    Call,
    Expand,
    Error,
    Cons,
    First,
    Rest,
    List,
    Append,
    Nth,
    Distinct,
    Identity,
    Range,
    Zip,
    Table,
    With,
    Without,
    Get,
    HasKey,
    Has,
    Pairs,
    Keys,
    Values,
    Length,
    Equal,
    Not,
    Gensym,
    Abs,
    Ceiling,
    Floor,
    Round,
    Int,
    Float,
    Power,
    Even,
    Odd,
    Arithmetic(Operator),
    Compare(Comparison),
    Sign(Comparison),
    Empty,
    Is(fn(&Value) -> bool),
}

#[derive(Clone, Copy)]
pub(crate) enum Operator {
    Add,
    Subtract,
    Multiply,
    Divide,
    Modulo,
}

#[derive(Clone, Copy)]
pub(crate) enum Comparison {
    Equal,
    Less,
    Greater,
    AtMost,
    AtLeast,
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
            "expand" => Self::Expand,
            "error" => Self::Error,
            "cons" => Self::Cons,
            "first" => Self::First,
            "rest" => Self::Rest,
            "list" => Self::List,
            "append" => Self::Append,
            "nth" => Self::Nth,
            "distinct" => Self::Distinct,
            "identity" => Self::Identity,
            "range" => Self::Range,
            "zip" => Self::Zip,
            "table" => Self::Table,
            "with" => Self::With,
            "without" => Self::Without,
            "get" => Self::Get,
            "has-key?" => Self::HasKey,
            "has?" => Self::Has,
            "pairs" => Self::Pairs,
            "keys" => Self::Keys,
            "values" => Self::Values,
            "length" => Self::Length,
            "equal" => Self::Equal,
            "not" => Self::Not,
            "gensym" => Self::Gensym,
            "abs" => Self::Abs,
            "ceiling" => Self::Ceiling,
            "floor" => Self::Floor,
            "round" => Self::Round,
            "int" => Self::Int,
            "expt" => Self::Power,
            "even?" => Self::Even,
            "odd?" => Self::Odd,
            "float" => Self::Float,
            "+" => Self::Arithmetic(Operator::Add),
            "-" => Self::Arithmetic(Operator::Subtract),
            "*" => Self::Arithmetic(Operator::Multiply),
            "/" => Self::Arithmetic(Operator::Divide),
            "mod" => Self::Arithmetic(Operator::Modulo),
            "zero?" => Self::Sign(Comparison::Equal),
            "minus?" => Self::Sign(Comparison::Less),
            "plus?" => Self::Sign(Comparison::Greater),
            "=" => Self::Compare(Comparison::Equal),
            "<" => Self::Compare(Comparison::Less),
            ">" => Self::Compare(Comparison::Greater),
            "<=" => Self::Compare(Comparison::AtMost),
            ">=" => Self::Compare(Comparison::AtLeast),
            "symbol?" => Self::Is(|value| matches!(value, Value::Symbol(_) | Value::Keyword(_))),
            "number?" => Self::Is(|value| matches!(value, Value::Integer(_) | Value::Float(_))),
            "int?" => Self::Is(|value| matches!(value, Value::Integer(_))),
            "float?" => Self::Is(|value| matches!(value, Value::Float(_))),
            "list?" => Self::Is(Value::is_list),
            "boolean?" => Self::Is(|value| matches!(value, Value::True | Value::False)),
            "keyword?" => Self::Is(|value| matches!(value, Value::Keyword(_))),
            "string?" => Self::Is(|value| matches!(value, Value::String(_))),
            "table?" => Self::Is(|value| matches!(value, Value::Table(_))),
            "fn?" => Self::Is(|value| matches!(value, Value::Function(_))),
            "empty?" => Self::Empty,
            _ => return None,
        })
    }
}

pub(crate) struct Range {
    pub(crate) first: i64,
    pub(crate) last: i64,
    pub(crate) step: i64,
}

impl Range {
    pub(crate) fn of(first: &Value, last: &Value, options: &[Value]) -> Result<Self, ErrorKind> {
        let of = |value| integer(value).ok_or_else(|| ErrorKind::NotAnInteger(culprit(value)));
        let step = option(options, "by")?.map_or(Ok(1), of)?;
        if step == 0 {
            return Err(ErrorKind::ZeroStep);
        }
        Ok(Self { first: of(first)?, last: of(last)?, step })
    }

    fn list(&self) -> Value {
        let (first, last, step) = (i128::from(self.first), i128::from(self.last), i128::from(self.step));
        let mut list = Value::Empty;
        let mut left = if step > 0 { (last - first).div_euclid(step) } else { (first - last).div_euclid(-step) };
        while left >= 0 {
            let integer = i64::try_from(first + left * step).expect("a range stays between its ends");
            list = Value::cons(Value::Integer(integer), list, None);
            left -= 1;
        }
        list
    }
}

impl Operator {
    fn identity(self) -> i64 {
        match self {
            Self::Add | Self::Subtract => 0,
            Self::Multiply | Self::Divide | Self::Modulo => 1,
        }
    }

    #[inline]
    pub(crate) fn integers(self, left: i64, right: i64) -> Option<i64> {
        match self {
            Self::Add => left.checked_add(right),
            Self::Subtract => left.checked_sub(right),
            Self::Multiply => left.checked_mul(right),
            Self::Divide => left.checked_div(right),
            Self::Modulo if right == 0 => None,
            Self::Modulo => Some(match left.wrapping_rem(right) {
                rest if rest != 0 && (rest < 0) != (right < 0) => rest + right,
                rest => rest,
            }),
        }
    }

    fn floats(self, left: f64, right: f64) -> f64 {
        match self {
            Self::Add => left + right,
            Self::Subtract => left - right,
            Self::Multiply => left * right,
            Self::Divide => left / right,
            Self::Modulo => match left % right {
                rest if rest != 0.0 && (rest < 0.0) != (right < 0.0) => rest + right,
                rest => rest,
            },
        }
    }
}

impl Comparison {
    #[inline]
    pub(crate) fn integers(self, left: i64, right: i64) -> bool {
        match self {
            Self::Equal => left == right,
            Self::Less => left < right,
            Self::Greater => left > right,
            Self::AtMost => left <= right,
            Self::AtLeast => left >= right,
        }
    }

    fn holds(self, order: Ordering) -> bool {
        match self {
            Self::Equal => order.is_eq(),
            Self::Less => order.is_lt(),
            Self::Greater => order.is_gt(),
            Self::AtMost => order.is_le(),
            Self::AtLeast => order.is_ge(),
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

pub(crate) fn compute(
    builtin: Builtin,
    name: &Symbol,
    arguments: &[Value],
    symbols: &mut Symbols,
) -> Result<Value, ErrorKind> {
    match (builtin, arguments) {
        (Builtin::Error, [Value::String(message)]) => Err(ErrorKind::Signaled(message.to_string())),
        (Builtin::Error, [message]) => Err(ErrorKind::NotAString(culprit(message))),
        (Builtin::Cons, [first, rest]) if rest.is_list() => Ok(Value::cons(first.clone(), rest.clone(), None)),
        (Builtin::Cons, [_, rest]) => Err(ErrorKind::NotAList(culprit(rest))),
        (Builtin::First, [list]) => Ok(cell(list, name)?.first.clone()),
        (Builtin::Rest, [list]) => Ok(cell(list, name)?.rest.clone()),
        (Builtin::List, elements) => Ok(Value::list(elements)),
        (Builtin::Append, lists) => append(lists),
        (Builtin::Nth, [index, list]) => nth(index, list),
        (Builtin::Distinct, [list]) => distinct(list),
        (Builtin::Range, [first, last, by @ ..]) => Ok(Range::of(first, last, by)?.list()),
        (Builtin::Identity, [value]) => Ok(value.clone()),
        (Builtin::Zip, [_, ..]) => zip(arguments),
        (Builtin::Table, parts) => table(parts),
        (Builtin::With, [first, others @ ..]) => with(first, others),
        (Builtin::Without, [table, keys @ ..]) => {
            let mut table = Table::clone(of(table)?);
            keys.iter().try_for_each(|key| table.remove(key))?;
            Ok(made(table))
        }
        (Builtin::Get, [collection, key]) => {
            lookup(collection, key)?.cloned().ok_or_else(|| ErrorKind::NoKey(culprit(key)))
        }
        (Builtin::HasKey, [collection, key]) => Ok(truth(lookup(collection, key)?.is_some())),
        (Builtin::Has, [collection, value]) => has(collection, value).map(truth),
        (Builtin::Pairs, [collection]) => pairs(collection),
        (Builtin::Keys, [collection]) => each(collection, |(key, _)| key.clone()),
        (Builtin::Values, [collection]) => each(collection, |(_, value)| value.clone()),
        (Builtin::Length, [collection]) => length(collection),
        (Builtin::Equal, [left, right]) => Ok(truth(equal(left, right))),
        (Builtin::Not, [value]) => Ok(truth(matches!(value, Value::False))),
        (Builtin::Gensym, []) => Ok(Value::Symbol(symbols.gensym())),
        (Builtin::Abs, [value]) => of_kind(value, name, i64::checked_abs, f64::abs),
        (Builtin::Ceiling, [value]) => of_kind(value, name, Some, f64::ceil),
        (Builtin::Floor, [value]) => of_kind(value, name, Some, f64::floor),
        (Builtin::Round, [value]) => of_kind(value, name, Some, f64::round_ties_even),
        (Builtin::Int, [value]) => int(value, name),
        (Builtin::Float, [value]) => float(value),
        (Builtin::Power, [base, exponent]) => power(base, exponent, name),
        (Builtin::Even, [value]) => Ok(truth(parity(value)? == 0)),
        (Builtin::Odd, [value]) => Ok(truth(parity(value)? != 0)),
        (Builtin::Arithmetic(Operator::Modulo), [_] | [_, _, _, ..]) => {
            Err(ErrorKind::ArgumentCount(culprit(name.name())))
        }
        (Builtin::Arithmetic(operator @ (Operator::Add | Operator::Multiply)), _)
        | (Builtin::Arithmetic(operator), [_, ..]) => arithmetic(operator, name, arguments),
        (Builtin::Sign(comparison), [value]) => compare(comparison, &[value.clone(), Value::Integer(0)]),
        (Builtin::Compare(comparison), [_, ..]) => compare(comparison, arguments),
        (Builtin::Empty, [collection]) => is_empty(collection).map(truth),
        (Builtin::Is(test), [value]) => Ok(truth(test(value))),
        _ => Err(ErrorKind::ArgumentCount(culprit(name.name()))),
    }
}

fn cell<'a>(value: &'a Value, name: &Symbol) -> Result<&'a Cons, ErrorKind> {
    match value {
        Value::Cons(cell) => Ok(cell),
        Value::Empty => Err(ErrorKind::EmptyList(culprit(name.name()))),
        _ => Err(ErrorKind::NotAList(culprit(value))),
    }
}

fn option<'a>(options: &'a [Value], name: &str) -> Result<Option<&'a Value>, ErrorKind> {
    let (pairs, rest) = options.as_chunks();
    let mut found = None;
    for [keyword, value] in pairs {
        match keyword {
            Value::Keyword(known) if known.name() == name => {
                if found.replace(value).is_some() {
                    return Err(ErrorKind::GivenTwice(culprit(keyword)));
                }
            }
            Value::Keyword(_) => return Err(ErrorKind::UnknownKeyword(culprit(keyword))),
            _ => return Err(ErrorKind::NotAKeyword(culprit(keyword))),
        }
    }
    match rest {
        [keyword @ Value::Keyword(_)] => Err(ErrorKind::NoKeywordValue(culprit(keyword))),
        [other, ..] => Err(ErrorKind::NotAKeyword(culprit(other))),
        [] => Ok(found),
    }
}

fn distinct(list: &Value) -> Result<Value, ErrorKind> {
    let elements = elements(list).ok_or_else(|| ErrorKind::NotAList(culprit(list)))?;
    let mut kept: Vec<Value> = Vec::new();
    let mut seen: HashMap<u64, Vec<usize>> = HashMap::new();
    for element in elements {
        let alike = seen.entry(contents(element)).or_default();
        if !alike.iter().any(|&index| equal(&kept[index], element)) {
            alike.push(kept.len());
            kept.push(element.clone());
        }
    }
    Ok(Value::list(&kept))
}

fn length(collection: &Value) -> Result<Value, ErrorKind> {
    let length = match collection {
        Value::Table(table) => Some(table.length()),
        Value::String(string) => Some(string.chars().count()),
        _ => elements(collection).map(|elements| elements.len()),
    };
    let length = length.ok_or_else(|| ErrorKind::NotACollection(culprit(collection)))?;
    Ok(Value::Integer(i64::try_from(length).expect("a length fits in 64 bits")))
}

fn is_empty(collection: &Value) -> Result<bool, ErrorKind> {
    match collection {
        Value::Empty => Ok(true),
        Value::Cons(_) => Ok(false),
        Value::Table(table) => Ok(table.length() == 0),
        Value::String(string) => Ok(string.is_empty()),
        _ => Err(ErrorKind::NotACollection(culprit(collection))),
    }
}

fn of(value: &Value) -> Result<&Table, ErrorKind> {
    match value {
        Value::Table(table) => Ok(table),
        _ => Err(ErrorKind::NotATable(culprit(value))),
    }
}

fn table(parts: &[Value]) -> Result<Value, ErrorKind> {
    let (pairs, rest) = parts.as_chunks();
    let mut table = Table::default();
    for [key, value] in pairs {
        table.insert(key, value)?;
    }
    match rest {
        [key] => Err(ErrorKind::NoKeyValue(culprit(key))),
        _ => Ok(made(table)),
    }
}

fn with(first: &Value, others: &[Value]) -> Result<Value, ErrorKind> {
    let mut table = Table::clone(of(first)?);
    for other in others {
        table.take(of(other)?);
    }
    Ok(made(table))
}

fn made(mut table: Table) -> Value {
    table.position = None;
    Value::Table(Rc::new(table))
}

fn nth(index: &Value, list: &Value) -> Result<Value, ErrorKind> {
    let mut left = integer(index).ok_or_else(|| ErrorKind::NotAnInteger(culprit(index)))?;
    let mut rest = list;
    loop {
        match rest {
            Value::Cons(cell) if left == 0 => return Ok(cell.first.clone()),
            Value::Cons(cell) if left > 0 => rest = &cell.rest,
            Value::Cons(_) | Value::Empty => return Err(ErrorKind::NoElement(culprit(index))),
            tail => return Err(ErrorKind::NotAList(culprit(tail))),
        }
        left -= 1;
    }
}

fn lookup<'a>(collection: &'a Value, key: &Value) -> Result<Option<&'a Value>, ErrorKind> {
    if let Value::Table(table) = collection {
        return table.get(key);
    }
    let same = equal_to(key);
    for association in associations(collection)? {
        let (held, value) = association?;
        if same(held) {
            return Ok(Some(value));
        }
    }
    Ok(None)
}

pub(crate) fn pairs(collection: &Value) -> Result<Value, ErrorKind> {
    each(collection, |(key, value)| Value::list(&[key.clone(), value.clone()]))
}

fn each(collection: &Value, part: fn(Association<'_>) -> Value) -> Result<Value, ErrorKind> {
    let parts: Vec<Value> = match collection {
        Value::Table(table) => table.entries().into_iter().map(|entry| part((&entry.key, &entry.value))).collect(),
        _ => associations(collection)?.map(|held| held.map(part)).collect::<Result<_, _>>()?,
    };
    Ok(Value::list(&parts))
}

fn associations(list: &Value) -> Result<impl Iterator<Item = Result<Association<'_>, ErrorKind>>, ErrorKind> {
    let paired = match list {
        Value::Cons(cell) => matches!(cell.first, Value::Cons(_)),
        Value::Empty => false,
        _ => return Err(ErrorKind::HoldsNothing(culprit(list))),
    };
    let mut parts = items(list);
    Ok(iter::from_fn(move || {
        let held = parts.next()?;
        Some(if paired {
            pair(held)
        } else if held.is_key() {
            parts.next().map(|value| (held, value)).ok_or_else(|| ErrorKind::NoKeyValue(culprit(held)))
        } else {
            Err(ErrorKind::NotAKey(culprit(held)))
        })
    }))
}

fn pair(list: &Value) -> Result<Association<'_>, ErrorKind> {
    let mut parts = items(list);
    match (parts.next(), parts.next(), parts.next()) {
        (Some(key), Some(value), None) => Ok((key, value)),
        _ => Err(ErrorKind::NotAPair(culprit(list))),
    }
}

fn has(collection: &Value, value: &Value) -> Result<bool, ErrorKind> {
    let same = equal_to(value);
    match collection {
        Value::Table(table) => Ok(table.entries().into_iter().any(|entry| same(&entry.value))),
        Value::Cons(_) | Value::Empty => Ok(items(collection).any(same)),
        _ => Err(ErrorKind::HoldsNothing(culprit(collection))),
    }
}

fn append(lists: &[Value]) -> Result<Value, ErrorKind> {
    if let Some(other) = lists.iter().find(|list| !list.is_list()) {
        return Err(ErrorKind::NotAList(culprit(other)));
    }
    let Some((last, lists)) = lists.split_last() else { return Ok(Value::Empty) };
    let elements: Vec<&Value> = lists.iter().flat_map(items).collect();
    Ok(elements.into_iter().rfold(last.clone(), |rest, first| Value::cons(first.clone(), rest, None)))
}

#[inline]
pub(crate) fn truth(test: bool) -> Value {
    if test { Value::True } else { Value::False }
}

fn equal_to(value: &Value) -> impl Fn(&Value) -> bool {
    let atom = value.is_key();
    move |other| if atom { equal_atoms(other, value) } else { equal(other, value) }
}

fn equal(left: &Value, right: &Value) -> bool {
    let mut pending = vec![(left, right)];
    while let Some(pair) = pending.pop() {
        let same = match pair {
            (Value::Cons(left), Value::Cons(right)) => {
                pending.extend([(&left.rest, &right.rest), (&left.first, &right.first)]);
                true
            }
            (Value::Comma(left), Value::Comma(right)) | (Value::CommaAt(left), Value::CommaAt(right)) => {
                pending.push((&left.first, &right.first));
                true
            }
            (Value::Table(left), Value::Table(right)) => {
                let entries = left.entries();
                let pairs: Option<Vec<_>> =
                    entries.iter().map(|entry| Some((&entry.value, right.get(&entry.key).ok()??))).collect();
                let same = left.length() == right.length() && pairs.is_some();
                pending.extend(pairs.into_iter().flatten());
                same
            }
            (left, right) => equal_atoms(left, right),
        };
        if !same {
            return false;
        }
    }
    true
}

pub(crate) fn equal_atoms(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Empty, Value::Empty) | (Value::False, Value::False) | (Value::True, Value::True) => true,
        (Value::Symbol(left), Value::Symbol(right)) | (Value::Keyword(left), Value::Keyword(right)) => left == right,
        (Value::Integer(left), Value::Integer(right)) => left == right,
        (Value::Float(left), Value::Float(right)) => left.get() == right.get(),
        (Value::String(left), Value::String(right)) => left == right,
        (Value::Function(left), Value::Function(right)) => Rc::ptr_eq(left, right),
        _ => false,
    }
}

fn number(value: &Value) -> Option<Number> {
    match *value {
        Value::Integer(integer) => Some(Number::Integer(integer)),
        Value::Float(float) => Some(Number::Float(float.get())),
        _ => None,
    }
}

fn integer(value: &Value) -> Option<i64> {
    match *value {
        Value::Integer(integer) => Some(integer),
        _ => None,
    }
}

fn check_numbers(arguments: &[Value]) -> Result<(), ErrorKind> {
    match arguments.iter().find(|argument| number(argument).is_none()) {
        Some(argument) => Err(ErrorKind::NotANumber(culprit(argument))),
        None => Ok(()),
    }
}

fn of_kind(
    value: &Value,
    name: &Symbol,
    integers: fn(i64) -> Option<i64>,
    floats: fn(f64) -> f64,
) -> Result<Value, ErrorKind> {
    match *value {
        Value::Integer(integer) => {
            let result = integers(integer).ok_or_else(|| ErrorKind::IntegerOutOfRange(culprit(name.name())))?;
            Ok(Value::Integer(result))
        }
        Value::Float(float) => Ok(Value::Float(Float::new(floats(float.get())))),
        _ => Err(ErrorKind::NotANumber(culprit(value))),
    }
}

fn power(base: &Value, exponent: &Value, name: &Symbol) -> Result<Value, ErrorKind> {
    let operand = |value| number(value).ok_or_else(|| ErrorKind::NotANumber(culprit(value)));
    let (base, power) = match (operand(base)?, operand(exponent)?) {
        (Number::Integer(_), Number::Integer(..0)) => return Err(ErrorKind::NegativePower(culprit(exponent))),
        (Number::Integer(base), Number::Integer(power)) => {
            let power = if base.unsigned_abs() > 1 { power } else { power.min(2 + power % 2) };
            let result = u32::try_from(power).ok().and_then(|power| base.checked_pow(power));
            return result.map(Value::Integer).ok_or_else(|| ErrorKind::IntegerOutOfRange(culprit(name.name())));
        }
        (base, Number::Float(0.0)) if base.float() == 0.0 => return Err(ErrorKind::ZeroToZero),
        (base, power) => (base.float(), power.float()),
    };
    match base.powf(power) {
        result if result.is_finite() => Ok(Value::Float(Float::new(result))),
        _ if base == 0.0 => Err(ErrorKind::DivisionByZero),
        _ => Err(ErrorKind::FloatOutOfRange(culprit(name.name()))),
    }
}

fn parity(value: &Value) -> Result<i64, ErrorKind> {
    integer(value).map(|integer| integer % 2).ok_or_else(|| ErrorKind::NotAnInteger(culprit(value)))
}

fn int(value: &Value, name: &Symbol) -> Result<Value, ErrorKind> {
    let integer = match number(value) {
        Some(Number::Integer(integer)) => Some(integer),
        Some(Number::Float(float)) => i64::try_from(float as i128).ok(),
        None => return Err(ErrorKind::NotANumber(culprit(value))),
    };
    integer.map(Value::Integer).ok_or_else(|| ErrorKind::IntegerOutOfRange(culprit(name.name())))
}

fn float(value: &Value) -> Result<Value, ErrorKind> {
    match number(value) {
        Some(number) => Ok(Value::Float(Float::new(number.float()))),
        None => Err(ErrorKind::NotANumber(culprit(value))),
    }
}

fn arithmetic(operator: Operator, name: &Symbol, arguments: &[Value]) -> Result<Value, ErrorKind> {
    check_numbers(arguments)?;
    let identity = (arguments.len() < 2).then_some(Value::Integer(operator.identity()));
    let operands = identity.iter().chain(arguments);
    let failed = |by_zero: bool, kind: fn(Culprit) -> ErrorKind| {
        if by_zero { ErrorKind::DivisionByZero } else { kind(culprit(name.name())) }
    };
    if arguments.iter().all(|argument| integer(argument).is_some()) {
        let mut integers = operands.filter_map(integer);
        let first = integers.next().expect(OPERAND);
        let fold = integers.try_fold(first, |left, right| {
            operator.integers(left, right).ok_or_else(|| failed(right == 0, ErrorKind::IntegerOutOfRange))
        });
        return fold.map(Value::Integer);
    }
    let mut floats = operands.filter_map(number).map(Number::float);
    let first = floats.next().expect(OPERAND);
    let fold = floats.try_fold(first, |left, right| match operator.floats(left, right) {
        result if result.is_finite() => Ok(result),
        _ => Err(failed(right == 0.0, ErrorKind::FloatOutOfRange)),
    });
    fold.map(|float| Value::Float(Float::new(float)))
}

fn compare(comparison: Comparison, arguments: &[Value]) -> Result<Value, ErrorKind> {
    check_numbers(arguments)?;
    let mut pairs = arguments.array_windows().filter_map(|[left, right]| number(left).zip(number(right)));
    Ok(truth(pairs.all(|(left, right)| comparison.holds(order(left, right)))))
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
