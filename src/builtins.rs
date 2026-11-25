use std::cmp::Ordering;
use std::f64::consts::PI;
use std::iter;
use std::ops::{BitAnd, BitOr, BitXor};
use std::rc::Rc;
use std::slice;

use crate::analyzer::{elements, items};
use crate::bits;
use crate::error::ErrorKind;
use crate::mappings::{
    Index, each, gather, get, get_each, is_alist, is_plist, lookup, only, pairs, table, with, without,
};
use crate::printer::{Culprit, culprit};
use crate::reader::{self, is_keyword, is_symbol};
use crate::real::{Domain, arctangent, near, real};
use crate::sort::{extreme, ordered, sort};
use crate::strings::{cased, decimals, every, join, pad, recase, split, string, titlecase, trim};
use crate::value::{Cons, Float, Symbol, Symbols, Value};
use crate::walk::{chain, drop, flatten, half, mismatch, partition, replace, search, sequence, slice, take, zip};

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
    Repeat,
    Reverse,
    Distinct,
    Identity,
    Range,
    Zip,
    Gather,
    Positive,
    Partition,
    Chain,
    Flatten,
    Natural,
    Slice,
    Whole,
    Take,
    Drop,
    Half,
    Mismatch,
    Search,
    Replace,
    Sequence,
    Sort,
    Cycle,
    Table,
    With,
    Without,
    Only,
    Get,
    GetEach,
    HasKey,
    Has,
    Pairs,
    Keys,
    Values,
    Length,
    Not,
    Type,
    Gensym,
    Keyword,
    Symbol,
    Number,
    String,
    Join,
    Decimals,
    Pad,
    Split,
    Trim,
    Print,
    Sleep,
    Abs,
    Signum,
    Ceiling,
    Floor,
    Round,
    Int,
    Float,
    Power,
    Extreme(Comparison),
    Log,
    Real(fn(f64) -> f64, Domain),
    Arctangent,
    Near,
    BitNot,
    Combine(i8, fn(i64, i64) -> i64),
    WrapSubtract,
    BitShift,
    BitRotate,
    Wide,
    BitCount,
    BitLength,
    BitSet,
    BitField,
    BitString,
    Wrap(fn(i64) -> i64),
    Gcd,
    Lcm,
    Even,
    Odd,
    Arithmetic(Operator),
    Compare(Comparison),
    Sign(Comparison),
    Empty,
    Is(fn(&Value) -> bool),
    Recase(fn(&str) -> String),
    Text(fn(&str) -> bool),
}

#[derive(Clone, Copy)]
pub(crate) enum Operator {
    Add,
    Subtract,
    Multiply,
    Divide,
    Modulo,
    Remainder,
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
pub(crate) enum Number {
    Integer(i64),
    Float(f64),
}

impl Builtin {
    pub(crate) fn inner(name: &str) -> Self {
        match name {
            "zip" => Self::Zip,
            "join" => Self::Join,
            "trim" => Self::Trim,
            "print" => Self::Print,
            "sleep" => Self::Sleep,
            "near" => Self::Near,
            "gather" => Self::Gather,
            "positive" => Self::Positive,
            "partition" => Self::Partition,
            "chain" => Self::Chain,
            "flatten" => Self::Flatten,
            "natural" => Self::Natural,
            "slice" => Self::Slice,
            "whole" => Self::Whole,
            "take" => Self::Take,
            "drop" => Self::Drop,
            "half" => Self::Half,
            "mismatch" => Self::Mismatch,
            "search" => Self::Search,
            "replace" => Self::Replace,
            "sequence" => Self::Sequence,
            "sort" => Self::Sort,
            "cycle" => Self::Cycle,
            _ => unreachable!("the prelude names no other"),
        }
    }

    pub(crate) fn is_numeric(self) -> bool {
        matches!(
            self,
            Self::Abs
                | Self::Signum
                | Self::Ceiling
                | Self::Floor
                | Self::Round
                | Self::Int
                | Self::Float
                | Self::Power
                | Self::Extreme(_)
                | Self::Log
                | Self::Wrap(_)
                | Self::BitNot
                | Self::Combine(..)
                | Self::WrapSubtract
                | Self::BitShift
                | Self::BitRotate
                | Self::BitCount
                | Self::BitLength
                | Self::BitSet
                | Self::BitField
                | Self::Real(..)
                | Self::Arctangent
                | Self::Gcd
                | Self::Lcm
                | Self::Even
                | Self::Odd
                | Self::Arithmetic(_)
                | Self::Compare(_)
                | Self::Sign(_)
        )
    }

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
            "repeat" => Self::Repeat,
            "reverse" => Self::Reverse,
            "distinct" => Self::Distinct,
            "identity" => Self::Identity,
            "range" => Self::Range,
            "table" => Self::Table,
            "with" => Self::With,
            "without" => Self::Without,
            "only" => Self::Only,
            "get" => Self::Get,
            "get-each" => Self::GetEach,
            "has-key?" => Self::HasKey,
            "has?" => Self::Has,
            "pairs" => Self::Pairs,
            "keys" => Self::Keys,
            "values" => Self::Values,
            "length" => Self::Length,
            "not" => Self::Not,
            "gensym" => Self::Gensym,
            "type" => Self::Type,
            "keyword" => Self::Keyword,
            "symbol" => Self::Symbol,
            "number" => Self::Number,
            "string" => Self::String,
            "split" => Self::Split,
            "decimals" => Self::Decimals,
            "pad" => Self::Pad,
            "upcase" => Self::Recase(str::to_uppercase),
            "downcase" => Self::Recase(str::to_lowercase),
            "titlecase" => Self::Recase(titlecase),
            "lowercase?" => Self::Text(|text| cased(text, char::is_lowercase, char::is_uppercase)),
            "uppercase?" => Self::Text(|text| cased(text, char::is_uppercase, char::is_lowercase)),
            "whitespace?" => Self::Text(|text| every(text, char::is_whitespace)),
            "alpha?" => Self::Text(|text| every(text, char::is_alphabetic)),
            "digit?" => Self::Text(|text| every(text, |character| character.is_ascii_digit())),
            "alphanumeric?" => Self::Text(|text| every(text, char::is_alphanumeric)),
            "ascii?" => Self::Text(str::is_ascii),
            "abs" => Self::Abs,
            "sign" => Self::Signum,
            "ceiling" => Self::Ceiling,
            "floor" => Self::Floor,
            "round" => Self::Round,
            "int" => Self::Int,
            "expt" => Self::Power,
            "min" => Self::Extreme(Comparison::Less),
            "max" => Self::Extreme(Comparison::Greater),
            "log" => Self::Log,
            "sqrt" => Self::Real(f64::sqrt, Domain::FromZero),
            "sin" => Self::Real(f64::sin, Domain::Every),
            "cos" => Self::Real(f64::cos, Domain::Every),
            "tan" => Self::Real(f64::tan, Domain::Every),
            "asin" => Self::Real(f64::asin, Domain::Unit),
            "acos" => Self::Real(f64::acos, Domain::Unit),
            "atan" => Self::Arctangent,
            "sinh" => Self::Real(f64::sinh, Domain::Every),
            "cosh" => Self::Real(f64::cosh, Domain::Every),
            "tanh" => Self::Real(f64::tanh, Domain::Every),
            "asinh" => Self::Real(f64::asinh, Domain::Every),
            "acosh" => Self::Real(f64::acosh, Domain::FromOne),
            "atanh" => Self::Real(f64::atanh, Domain::Unit),
            "bit-not" => Self::BitNot,
            "bit-and" => Self::Combine(-1, i64::bitand),
            "bit-or" => Self::Combine(0, i64::bitor),
            "bit-xor" => Self::Combine(0, i64::bitxor),
            "wrap+" => Self::Combine(0, i64::wrapping_add),
            "wrap-" => Self::WrapSubtract,
            "wrap*" => Self::Combine(1, i64::wrapping_mul),
            "bit-shift" => Self::BitShift,
            "bit-rotate" => Self::BitRotate,
            "wide*" => Self::Wide,
            "bit-count" => Self::BitCount,
            "bit-length" => Self::BitLength,
            "bit-set?" => Self::BitSet,
            "bit-field" => Self::BitField,
            "bit-string" => Self::BitString,
            "uint8" => Self::Wrap(|bits| (bits as u8).into()),
            "uint16" => Self::Wrap(|bits| (bits as u16).into()),
            "uint32" => Self::Wrap(|bits| (bits as u32).into()),
            "int8" => Self::Wrap(|bits| (bits as i8).into()),
            "int16" => Self::Wrap(|bits| (bits as i16).into()),
            "int32" => Self::Wrap(|bits| (bits as i32).into()),
            "gcd" => Self::Gcd,
            "lcm" => Self::Lcm,
            "even?" => Self::Even,
            "odd?" => Self::Odd,
            "float" => Self::Float,
            "+" => Self::Arithmetic(Operator::Add),
            "-" => Self::Arithmetic(Operator::Subtract),
            "*" => Self::Arithmetic(Operator::Multiply),
            "/" => Self::Arithmetic(Operator::Divide),
            "mod" => Self::Arithmetic(Operator::Modulo),
            "rem" => Self::Arithmetic(Operator::Remainder),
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
            "alist?" => Self::Is(is_alist),
            "plist?" => Self::Is(is_plist),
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
            Self::Multiply | Self::Divide | Self::Modulo | Self::Remainder => 1,
        }
    }

    #[inline]
    pub(crate) fn integers(self, left: i64, right: i64) -> Option<i64> {
        match self {
            Self::Add => left.checked_add(right),
            Self::Subtract => left.checked_sub(right),
            Self::Multiply => left.checked_mul(right),
            Self::Divide => left.checked_div(right),
            Self::Modulo | Self::Remainder if right == 0 => None,
            Self::Remainder => Some(left.wrapping_rem(right)),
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
            Self::Remainder => left % right,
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

    pub(crate) fn holds(self, order: Ordering) -> bool {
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
    pub(crate) fn float(self) -> f64 {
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
        (Builtin::Nth, [list, index]) => nth(list, index),
        (Builtin::Reverse, [collection]) => reverse(collection),
        (Builtin::Repeat, [collection, options @ ..]) => repeat(collection, options),
        (Builtin::Distinct, [list]) => distinct(list),
        (Builtin::Range, [first, last, by @ ..]) => Ok(Range::of(first, last, by)?.list()),
        (Builtin::Identity, [value]) => Ok(value.clone()),
        (Builtin::Zip, [_, ..]) => zip(arguments),
        (Builtin::Chain, [things]) => chain(things),
        (Builtin::Flatten, [things]) => flatten(things),
        (Builtin::Cycle, [collection, from, to]) => cycle(collection, from, to),
        (Builtin::Whole, [value]) => whole(value).map(Value::Integer),
        (Builtin::Take, [things, count]) => take(things, whole(count)?),
        (Builtin::Drop, [things, count]) => drop(things, whole(count)?),
        (Builtin::Sort, [things, keys, reverse]) => sort(things, keys, !matches!(reverse, Value::False)),
        (Builtin::Recase(case), [text]) => recase(text, case),
        (Builtin::Decimals, [value, count]) => decimals(value, natural(count)?),
        (Builtin::Pad, [value, options @ ..]) => pad(value, options),
        (Builtin::Split, [text, options @ ..]) => split(text, options),
        (Builtin::Trim, [text, start, end]) => trim(text, !matches!(start, Value::False), !matches!(end, Value::False)),
        (Builtin::Text(test), [Value::String(text)]) => Ok(truth(test(text))),
        (Builtin::Text(_), [other]) => Err(ErrorKind::NotAString(culprit(other))),
        (Builtin::Half, [things]) => half(things),
        (Builtin::Mismatch, [left, right]) => mismatch(left, right),
        (Builtin::Search, [things, part]) => search(things, part),
        (Builtin::Replace, [things, part, new]) => replace(things, part, new),
        (Builtin::Sequence, [things]) => sequence(things),
        (Builtin::Natural, [count]) => natural(count).map(|_| count.clone()),
        (Builtin::Slice, [things, from, to]) => {
            let to = if matches!(to, Value::False) { usize::MAX } else { natural(to)? };
            slice(things, natural(from)?, to)
        }
        (Builtin::Positive, [count]) => positive(count).map(|_| count.clone()),
        (Builtin::Partition, [things, count, even]) => {
            partition(things, positive(count)?, !matches!(even, Value::False))
        }
        (Builtin::Gather, [given, backwards]) => {
            let mut things: Vec<Value> = items(backwards).cloned().collect();
            things.reverse();
            gather(given, &things)
        }
        (Builtin::Table, parts) => table(parts),
        (Builtin::With, [_, ..]) => with(arguments),
        (Builtin::Without, [mapping, keys @ ..]) => without(mapping, keys),
        (Builtin::Only, [mapping, keys @ ..]) => only(mapping, keys),
        (Builtin::Get, [mapping, key]) => get(mapping, key),
        (Builtin::GetEach, [mapping, keys @ ..]) => get_each(mapping, keys),
        (Builtin::HasKey, [mapping, key]) => Ok(truth(lookup(mapping, key)?.is_some())),
        (Builtin::Has, [collection, value]) => has(collection, value).map(truth),
        (Builtin::Pairs, [mapping]) => pairs(mapping),
        (Builtin::Keys, [mapping]) => each(mapping, |(key, _)| key.clone()),
        (Builtin::Values, [mapping]) => each(mapping, |(_, value)| value.clone()),
        (Builtin::Length, [collection]) => length(collection),
        (Builtin::Not, [value]) => Ok(truth(matches!(value, Value::False))),
        (Builtin::Type, [value]) => Ok(Value::Symbol(symbols.intern(type_name(value)))),
        (Builtin::Gensym, []) => Ok(Value::Symbol(symbols.gensym())),
        (Builtin::Keyword, [value]) => keyword(value, symbols),
        (Builtin::Symbol, [value]) => symbol(value, symbols),
        (Builtin::Number, [value]) => read_number(value),
        (Builtin::String, values) => Ok(string(values)),
        (Builtin::Join, [things, separator]) => join(things, separator),
        (Builtin::Abs, [value]) => of_kind(value, name, i64::checked_abs, f64::abs),
        (Builtin::Ceiling, [value]) => of_kind(value, name, Some, f64::ceil),
        (Builtin::Signum, [value]) => of_kind(value, name, |integer| Some(integer.signum()), float_sign),
        (Builtin::Floor, [value]) => of_kind(value, name, Some, f64::floor),
        (Builtin::Round, [value]) => of_kind(value, name, Some, f64::round_ties_even),
        (Builtin::Int, [value]) => int(value, name),
        (Builtin::Float, [value]) => float(value),
        (Builtin::Power, [base, exponent]) => power(base, exponent, name),
        (Builtin::Extreme(comparison), [_, ..]) => extreme(comparison, arguments),
        (Builtin::Log, [value, options @ ..]) => log(value, options),
        (Builtin::Real(of, domain), [value]) => real(value, name, of, domain),
        (Builtin::Arctangent, [y, options @ ..]) => arctangent(y, options),
        (Builtin::Near, [x, y, rel, abs]) => near(x, y, rel, abs).map(truth),
        (Builtin::Wrap(wrap), [value]) => Ok(Value::Integer(wrap(whole(value)?))),
        (Builtin::BitNot, [value]) => bits::complement(value),
        (Builtin::Combine(first, combined), values) => bits::combine(values, first.into(), combined),
        (Builtin::WrapSubtract, [value]) => bits::subtract(&Value::Integer(0), slice::from_ref(value)),
        (Builtin::WrapSubtract, [first, others @ ..]) => bits::subtract(first, others),
        (Builtin::BitShift, [value, count]) => bits::shift(value, count),
        (Builtin::BitRotate, [value, count, options @ ..]) => bits::rotate(value, count, options),
        (Builtin::Wide, [left, right, options @ ..]) => bits::wide(left, right, options),
        (Builtin::BitCount, [value]) => bits::count(value),
        (Builtin::BitLength, [value]) => bits::length(value),
        (Builtin::BitSet, [value, index]) => bits::is_set(value, index).map(truth),
        (Builtin::BitField, [value, options @ ..]) => bits::field(value, options),
        (Builtin::BitString, [value, options @ ..]) => bits::string(value, options),
        (Builtin::Gcd, integers) => gcd(integers, name),
        (Builtin::Lcm, integers) => lcm(integers, name),
        (Builtin::Even, [value]) => Ok(truth(parity(value)? == 0)),
        (Builtin::Odd, [value]) => Ok(truth(parity(value)? != 0)),
        (Builtin::Arithmetic(Operator::Modulo | Operator::Remainder), [_] | [_, _, _, ..]) => {
            Err(ErrorKind::ArgumentCount(culprit(name.name())))
        }
        (Builtin::Arithmetic(operator @ (Operator::Add | Operator::Multiply)), _)
        | (Builtin::Arithmetic(operator), [_, ..]) => arithmetic(operator, name, arguments),
        (Builtin::Sign(comparison), [value]) => compare(comparison, &[value.clone(), Value::Integer(0)]),
        (Builtin::Compare(Comparison::Equal), [_, ..]) => {
            Ok(truth(arguments.array_windows().all(|[left, right]| equal(left, right))))
        }
        (Builtin::Compare(comparison), [_, ..]) => ordered(comparison, arguments).map(truth),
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

pub(crate) fn option<'a>(given: &'a [Value], name: &str) -> Result<Option<&'a Value>, ErrorKind> {
    let [value] = options(given, [name])?;
    Ok(value)
}

pub(crate) fn options<'a, const N: usize>(
    given: &'a [Value],
    names: [&str; N],
) -> Result<[Option<&'a Value>; N], ErrorKind> {
    let (pairs, rest) = given.as_chunks();
    let mut found = [None; N];
    for [keyword, value] in pairs {
        let Value::Keyword(known) = keyword else { return Err(ErrorKind::NotAKeyword(culprit(keyword))) };
        let Some(index) = names.iter().position(|name| known.name() == *name) else {
            return Err(ErrorKind::UnknownKeyword(culprit(keyword)));
        };
        if found[index].replace(value).is_some() {
            return Err(ErrorKind::GivenTwice(culprit(keyword)));
        }
    }
    match rest {
        [keyword @ Value::Keyword(_)] => Err(ErrorKind::NoKeywordValue(culprit(keyword))),
        [other, ..] => Err(ErrorKind::NotAKeyword(culprit(other))),
        [] => Ok(found),
    }
}

fn repeat(collection: &Value, options: &[Value]) -> Result<Value, ErrorKind> {
    let times = times(options, 0)?;
    match collection {
        Value::String(text) => {
            let mut repeated = String::new();
            let length = text.len().checked_mul(times).ok_or(ErrorKind::TooLong)?;
            repeated.try_reserve_exact(length).map_err(|_| ErrorKind::TooLong)?;
            repeated.extend(iter::repeat_n(text.as_str(), if text.is_empty() { 0 } else { times }));
            Ok(Value::String(Rc::new(repeated)))
        }
        Value::Cons(_) => {
            let elements: Vec<&Value> = items(collection).collect();
            let repeated = iter::repeat_n(elements.iter().rev(), times).flatten();
            Ok(repeated.fold(Value::Empty, |rest, &element| Value::cons(element.clone(), rest, None)))
        }
        Value::Empty => Ok(Value::Empty),
        _ => Err(ErrorKind::NotAListOrString(culprit(collection))),
    }
}

fn reverse(collection: &Value) -> Result<Value, ErrorKind> {
    match collection {
        Value::String(text) => Ok(Value::String(Rc::new(text.chars().rev().collect()))),
        Value::Cons(_) | Value::Empty => {
            Ok(items(collection).fold(Value::Empty, |rest, element| Value::cons(element.clone(), rest, None)))
        }
        _ => Err(ErrorKind::NotAListOrString(culprit(collection))),
    }
}

fn positive(count: &Value) -> Result<usize, ErrorKind> {
    let positive = usize::try_from(whole(count)?).ok().filter(|&positive| positive > 0);
    positive.ok_or_else(|| ErrorKind::CountBelowOne(culprit(count)))
}

fn times(options: &[Value], default: usize) -> Result<usize, ErrorKind> {
    option(options, "n")?.map_or(Ok(default), natural)
}

fn cycle(collection: &Value, from: &Value, to: &Value) -> Result<Value, ErrorKind> {
    let position = |value| whole(value).map(i128::from);
    let from = position(from)?;
    let to = if matches!(to, Value::False) { None } else { Some(position(to)?) };
    match collection {
        Value::String(text) => {
            let characters: Vec<char> = text.chars().collect();
            let mut cycled = String::new();
            let around = around(characters.len(), from, to);
            cycled.try_reserve(around.size_hint().0).map_err(|_| ErrorKind::TooLong)?;
            cycled.extend(around.map(|at| characters[at]));
            Ok(Value::String(Rc::new(cycled)))
        }
        Value::Cons(_) | Value::Empty => {
            let elements: Vec<&Value> = items(collection).collect();
            let around = around(elements.len(), from, to);
            Ok(around.rev().fold(Value::Empty, |rest, at| Value::cons(elements[at].clone(), rest, None)))
        }
        _ => Err(ErrorKind::NotAListOrString(culprit(collection))),
    }
}

fn around(length: usize, from: i128, to: Option<i128>) -> impl DoubleEndedIterator<Item = usize> {
    let length = i128::try_from(length).expect("a collection fits in memory");
    let to = if length == 0 { from } else { to.unwrap_or(from + length) };
    (from..to).map(move |at| usize::try_from(at.rem_euclid(length)).expect("a position is within the collection"))
}

pub(crate) fn whole(value: &Value) -> Result<i64, ErrorKind> {
    integer(value).ok_or_else(|| ErrorKind::NotAnInteger(culprit(value)))
}

pub(crate) fn natural(count: &Value) -> Result<usize, ErrorKind> {
    usize::try_from(whole(count)?).map_err(|_| ErrorKind::NegativeCount(culprit(count)))
}

fn distinct(list: &Value) -> Result<Value, ErrorKind> {
    let elements = elements(list).ok_or_else(|| ErrorKind::NotAList(culprit(list)))?;
    let mut kept: Vec<Value> = Vec::new();
    let mut seen = Index::default();
    for element in elements {
        if seen.add(element, kept.len(), |at| &kept[at]).is_none() {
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

fn nth(list: &Value, index: &Value) -> Result<Value, ErrorKind> {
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

fn has(collection: &Value, value: &Value) -> Result<bool, ErrorKind> {
    let same = equal_to(value);
    match collection {
        Value::Table(table) => Ok(table.entries().into_iter().any(|entry| same(&entry.value))),
        Value::Cons(_) | Value::Empty => Ok(items(collection).any(same)),
        _ => Err(ErrorKind::HoldsNothing(culprit(collection))),
    }
}

fn type_name(value: &Value) -> &'static str {
    match value {
        Value::Integer(_) => "int",
        Value::Float(_) => "float",
        Value::String(_) => "string",
        Value::Symbol(_) => "symbol",
        Value::Keyword(_) => "keyword",
        Value::False | Value::True => "boolean",
        Value::Empty | Value::Cons(_) => "list",
        Value::Table(_) => "table",
        Value::Function(_) => "fn",
        Value::Comma(_) | Value::CommaAt(_) => "comma",
    }
}

fn keyword(value: &Value, symbols: &mut Symbols) -> Result<Value, ErrorKind> {
    if let Value::Keyword(_) = value {
        return Ok(value.clone());
    }
    Ok(Value::Keyword(symbols.intern(&name(value, is_keyword)?)))
}

fn symbol(value: &Value, symbols: &mut Symbols) -> Result<Value, ErrorKind> {
    if let Value::Symbol(_) = value {
        return Ok(value.clone());
    }
    Ok(Value::Symbol(symbols.intern(&name(value, is_symbol)?)))
}

fn read_number(value: &Value) -> Result<Value, ErrorKind> {
    match value {
        Value::Integer(_) | Value::Float(_) => Ok(value.clone()),
        Value::String(text) => Ok(reader::number(text.trim()).and_then(Result::ok).unwrap_or(Value::False)),
        _ => Err(ErrorKind::NotANumberOrString(culprit(value))),
    }
}

fn name(value: &Value, reads: impl Fn(&str) -> bool) -> Result<String, ErrorKind> {
    let name = match value {
        Value::Symbol(symbol) | Value::Keyword(symbol) => symbol.name().to_owned(),
        Value::String(text) => text.to_lowercase(),
        _ => return Err(ErrorKind::NotASymbolOrString(culprit(value))),
    };
    if reads(&name) { Ok(name) } else { Err(ErrorKind::NotAName(culprit(value))) }
}

pub(crate) fn constant(name: &str) -> Option<Value> {
    let float = |float| Value::Float(Float::new(float));
    Some(match name {
        "pi" => float(PI),
        "float-min" => float(f64::MIN),
        "float-max" => float(f64::MAX),
        "int-min" | "int64-min" => Value::Integer(i64::MIN),
        "int-max" | "int64-max" => Value::Integer(i64::MAX),
        "int8-min" => Value::Integer(i8::MIN.into()),
        "int8-max" => Value::Integer(i8::MAX.into()),
        "int16-min" => Value::Integer(i16::MIN.into()),
        "int16-max" => Value::Integer(i16::MAX.into()),
        "int32-min" => Value::Integer(i32::MIN.into()),
        "int32-max" => Value::Integer(i32::MAX.into()),
        "uint8-min" | "uint16-min" | "uint32-min" => Value::Integer(0),
        "uint8-max" => Value::Integer(u8::MAX.into()),
        "uint16-max" => Value::Integer(u16::MAX.into()),
        "uint32-max" => Value::Integer(u32::MAX.into()),
        _ => return None,
    })
}

fn log(value: &Value, options: &[Value]) -> Result<Value, ErrorKind> {
    let operand = |value| number(value).map(Number::float).ok_or_else(|| ErrorKind::NotANumber(culprit(value)));
    let number = operand(value)?;
    if number <= 0.0 {
        return Err(ErrorKind::LogarithmOf(culprit(value)));
    }
    let log = match option(options, "base")? {
        None => number.ln(),
        Some(value) => match operand(value)? {
            base if base <= 0.0 || base == 1.0 => {
                return Err(ErrorKind::LogarithmTo(culprit(value)));
            }
            base => {
                let log = number.ln() / base.ln();
                let whole = log.round();
                if base.powf(whole) == number { whole } else { log }
            }
        },
    };
    Ok(Value::Float(Float::new(log)))
}

fn gcd(integers: &[Value], name: &Symbol) -> Result<Value, ErrorKind> {
    size(Some(sizes(integers)?.into_iter().fold(0, common)), name)
}

fn lcm(integers: &[Value], name: &Symbol) -> Result<Value, ErrorKind> {
    let sizes = sizes(integers)?;
    if sizes.contains(&0) {
        return Ok(Value::Integer(0));
    }
    size(sizes.into_iter().try_fold(1u64, |multiple, size| multiple.checked_mul(size / common(multiple, size))), name)
}

fn common(mut left: u64, mut right: u64) -> u64 {
    while right != 0 {
        (left, right) = (right, left % right);
    }
    left
}

fn sizes(integers: &[Value]) -> Result<Vec<u64>, ErrorKind> {
    let size = |value| integer(value).map(i64::unsigned_abs).ok_or_else(|| ErrorKind::NotAnInteger(culprit(value)));
    integers.iter().map(size).collect()
}

fn size(size: Option<u64>, name: &Symbol) -> Result<Value, ErrorKind> {
    let size = size.and_then(|size| i64::try_from(size).ok());
    size.map(Value::Integer).ok_or_else(|| ErrorKind::IntegerOutOfRange(culprit(name.name())))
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

pub(crate) fn equal_to(value: &Value) -> impl Fn(&Value) -> bool {
    let atom = value.is_key();
    move |other| if atom { equal_atoms(other, value) } else { equal(other, value) }
}

pub(crate) fn equal(left: &Value, right: &Value) -> bool {
    if left.is_key() || right.is_key() {
        return equal_atoms(left, right);
    }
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
        _ => number(left).zip(number(right)).is_some_and(|(left, right)| order(left, right).is_eq()),
    }
}

pub(crate) fn number(value: &Value) -> Option<Number> {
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

fn float_sign(float: f64) -> f64 {
    if float == 0.0 { float } else { float.signum() }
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

pub(crate) fn order(left: Number, right: Number) -> Ordering {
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
