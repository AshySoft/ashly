use std::cmp::Ordering;
use std::f64::consts::PI;
use std::iter;
use std::rc::Rc;
use std::slice;

use crate::analyzer::{elements, items};
use crate::bits::{self, Logic};
use crate::error::ErrorKind;
use crate::lanes::{self, rows};
use crate::mappings::{Index, each, gather, get, get_each, is_alist, is_plist, only, pairs, table, with, without};
use crate::modules;
use crate::numbers::{
    absolute, float, gcd, int, integer, is_even, is_integer, is_negative, lcm, minus, number, order, power, sign, step,
    whole, within,
};
use crate::path::{get_along, has_along, has_key};
use crate::printer::{Ungrouped, culprit};
use crate::reader::{self, is_keyword, is_symbol};
use crate::real::{Domain, arctangent, near, real};
use crate::sort::{extreme, ordered, sort};
use crate::strings::{cased, decimals, every, join, pad, recase, split, string, titlecase, trim};
use crate::value::{Cons, Float, Function, Symbol, Symbols, Value};
use crate::vector::{Element, Item, element, made, of, of_records, vector};
use crate::walk::{
    advance, chain, count, drop, flatten, half, mismatch, opened, partition, replace, search, sequence, slice, take,
    zip,
};

pub(crate) const OPERAND: &str = "an identity stands in for a missing operand";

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
    AppendAll(u32),
    Vector,
    VectorOf,
    VectorType,
    Rows,
    Literal,
    Nth,
    Repeat,
    Reverse,
    Distinct,
    Identity,
    Range,
    Zip,
    Gather,
    Generator,
    End,
    Unended,
    Positive,
    Partition,
    Chain,
    Opened,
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
    Put,
    PutNth,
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
    IsType,
    GroupTypes,
    TypeGroups,
    IsGroup,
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
    Written,
    Sleep,
    Urandom,
    Unsigned,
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
    Logic(Logic),
    WrapSubtract,
    BitShift,
    BitRotate,
    Wide,
    BitCount,
    BitLength,
    BitSet,
    BitField,
    BitString,
    Wrap(Element),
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
pub(crate) enum Lanes {
    Floats,
    Integers,
    OfKind,
    Wrapped(Element),
    Bits,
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

impl Builtin {
    pub(crate) fn inner(name: &str) -> Self {
        match name {
            "zip" => Self::Zip,
            "vector" => Self::Vector,
            "rows" => Self::Rows,
            "literal" => Self::Literal,
            "join" => Self::Join,
            "trim" => Self::Trim,
            "print" => Self::Print,
            "written" => Self::Written,
            "sleep" => Self::Sleep,
            "urandom" => Self::Urandom,
            "unsigned" => Self::Unsigned,
            "near" => Self::Near,
            "gather" => Self::Gather,
            "generator" => Self::Generator,
            "end" => Self::End,
            "unended" => Self::Unended,
            "positive" => Self::Positive,
            "partition" => Self::Partition,
            "chain" => Self::Chain,
            "opened" => Self::Opened,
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
            _ => unreachable!("core names no other"),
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
                | Self::Logic(_)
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

    pub(crate) fn calls(self) -> bool {
        matches!(self, Self::Call | Self::Expand)
    }

    pub(crate) fn lanes(self) -> Option<Lanes> {
        Some(match self {
            Self::Float | Self::Log | Self::Real(..) | Self::Arctangent => Lanes::Floats,
            Self::Abs
            | Self::Signum
            | Self::Ceiling
            | Self::Floor
            | Self::Round
            | Self::Power
            | Self::Extreme(_)
            | Self::Gcd
            | Self::Lcm => Lanes::OfKind,
            Self::Int => Lanes::Integers,
            Self::Wrap(element) => Lanes::Wrapped(element),
            Self::BitNot
            | Self::Logic(_)
            | Self::Combine(..)
            | Self::WrapSubtract
            | Self::BitShift
            | Self::BitRotate
            | Self::BitCount
            | Self::BitLength
            | Self::BitField => Lanes::Bits,
            _ => return None,
        })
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
            "vector-type" => Self::VectorType,
            "nth" => Self::Nth,
            "repeat" => Self::Repeat,
            "reverse" => Self::Reverse,
            "distinct" => Self::Distinct,
            "identity" => Self::Identity,
            "range" => Self::Range,
            "table" => Self::Table,
            "put" => Self::Put,
            "put-nth" => Self::PutNth,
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
            "type?" => Self::IsType,
            "group-types" => Self::GroupTypes,
            "type-groups" => Self::TypeGroups,
            "type-group?" => Self::IsGroup,
            "keyword" => Self::Keyword,
            "symbol" => Self::Symbol,
            "number" => Self::Number,
            "string" => Self::String,
            "split" => Self::Split,
            "decimals" => Self::Decimals,
            "pad" => Self::Pad,
            "up-case" => Self::Recase(str::to_uppercase),
            "down-case" => Self::Recase(str::to_lowercase),
            "title-case" => Self::Recase(titlecase),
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
            "bit-and" => Self::Logic(Logic::And),
            "bit-or" => Self::Logic(Logic::Or),
            "bit-xor" => Self::Logic(Logic::Xor),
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
            "uint8" => Self::Wrap(Element::Uint8),
            "uint16" => Self::Wrap(Element::Uint16),
            "uint32" => Self::Wrap(Element::Uint32),
            "uint64" => Self::Wrap(Element::Uint64),
            "int8" => Self::Wrap(Element::Int8),
            "int16" => Self::Wrap(Element::Int16),
            "int32" => Self::Wrap(Element::Int32),
            "int64" => Self::Wrap(Element::Int64),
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
            "number?" => Self::Is(|value| number(value).is_some()),
            "int?" => Self::Is(is_integer),
            "float?" => Self::Is(|value| matches!(value, Value::Float(_))),
            "list?" => Self::Is(Value::is_list),
            "boolean?" => Self::Is(|value| matches!(value, Value::True | Value::False)),
            "keyword?" => Self::Is(|value| matches!(value, Value::Keyword(_))),
            "string?" => Self::Is(|value| matches!(value, Value::String(_))),
            "vector?" => Self::Is(|value| matches!(value, Value::Vector(_))),
            "table?" => Self::Is(|value| matches!(value, Value::Table(_))),
            "alist?" => Self::Is(is_alist),
            "plist?" => Self::Is(is_plist),
            "fn?" => Self::Is(|value| matches!(value, Value::Function(function) if !function.generator)),
            "generator?" => Self::Is(|value| matches!(value, Value::Function(function) if function.generator)),
            "empty?" => Self::Empty,
            _ => return None,
        })
    }
}

pub(crate) struct Range {
    pub(crate) first: Value,
    pub(crate) last: Value,
    pub(crate) step: Value,
}

impl Range {
    pub(crate) fn of(first: &Value, last: &Value, options: &[Value]) -> Result<Self, ErrorKind> {
        let step = option(options, "by")?.map_or(Ok(&Value::Integer(1)), integer)?;
        if let Value::Integer(0) = step {
            return Err(ErrorKind::ZeroStep);
        }
        Ok(Self { first: integer(first)?.clone(), last: integer(last)?.clone(), step: step.clone() })
    }

    fn list(self) -> Value {
        let mut place = count(self);
        Value::listed(iter::from_fn(|| advance(&mut place)).collect::<Vec<_>>())
    }
}

impl Operator {
    pub(crate) fn identity(self) -> i64 {
        match self {
            Self::Add | Self::Subtract => 0,
            Self::Multiply | Self::Divide | Self::Modulo | Self::Remainder => 1,
        }
    }

    pub(crate) fn folds(self) -> bool {
        !matches!(self, Self::Modulo | Self::Remainder)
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

    #[inline]
    pub(crate) fn floats(self, left: f64, right: f64) -> f64 {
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
        (Builtin::Vector, [name, series]) => vector(name, series, symbols),
        (Builtin::VectorOf, [name @ Value::Symbol(_), records @ ..]) => of_records(name, records, symbols),
        (Builtin::VectorOf, [element, numbers @ ..]) => made(element, numbers),
        (Builtin::Rows, [values]) => rows(values),
        (Builtin::Literal, [numbers]) => made(&Value::False, &items(numbers).cloned().collect::<Vec<_>>()),
        (Builtin::VectorType, [value]) => Ok(match of(value)?.item() {
            Item::Number(element) => Value::Keyword(symbols.intern(element.name())),
            Item::Record(made_as) => Value::Symbol(made_as.name.clone()),
        }),
        (Builtin::Nth, [list, index]) => nth(list, index),
        (Builtin::Reverse, [collection]) => reverse(collection),
        (Builtin::Repeat, [collection, options @ ..]) => repeat(collection, options),
        (Builtin::Distinct, [list]) => distinct(list),
        (Builtin::Range, [first, last, by @ ..]) => Ok(Range::of(first, last, by)?.list()),
        (Builtin::Identity, [value]) => Ok(value.clone()),
        (Builtin::Zip, [_, ..]) => zip(arguments),
        (Builtin::Chain, [series]) => chain(series),
        (Builtin::Opened, [item]) => opened(item),
        (Builtin::Flatten, [series]) => flatten(series),
        (Builtin::Cycle, [collection, from, to]) => cycle(collection, from, to),
        (Builtin::Whole, [value]) => integer(value).cloned(),
        (Builtin::Take, [series, count]) => take(series, whole(count)?),
        (Builtin::Drop, [series, count]) => drop(series, whole(count)?),
        (Builtin::Sort, [series, keys, reverse]) => sort(series, keys, !matches!(reverse, Value::False)),
        (Builtin::Recase(case), [text]) => recase(text, case),
        (Builtin::Decimals, [value, count]) => decimals(value, natural(count)?),
        (Builtin::Pad, [value, options @ ..]) => pad(value, options),
        (Builtin::Split, [text, options @ ..]) => split(text, options),
        (Builtin::Trim, [text, start, end]) => trim(text, !matches!(start, Value::False), !matches!(end, Value::False)),
        (Builtin::Text(test), [Value::String(text)]) => Ok(truth(test(text))),
        (Builtin::Text(_), [other]) => Err(ErrorKind::NotAString(culprit(other))),
        (Builtin::Half, [series]) => half(series),
        (Builtin::Mismatch, [left, right]) => mismatch(left, right),
        (Builtin::Search, [series, part]) => search(series, part),
        (Builtin::Replace, [series, part, new]) => replace(series, part, new),
        (Builtin::Sequence, [series]) => sequence(series),
        (Builtin::Natural, [count]) => natural(count).map(|_| count.clone()),
        (Builtin::Slice, [series, from, to]) => {
            let to = if matches!(to, Value::False) { usize::MAX } else { natural(to)? };
            slice(series, natural(from)?, to)
        }
        (Builtin::Positive, [count]) => positive(count).map(|_| count.clone()),
        (Builtin::Unsigned, [limit]) => unsigned(limit),
        (Builtin::Partition, [series, count, even]) => {
            partition(series, positive(count)?, !matches!(even, Value::False))
        }
        (Builtin::Generator, [Value::Function(function)]) => generator_of(function),
        (Builtin::End, [Value::Function(function)]) if function.generator => Ok(Value::Symbol(Symbol::fresh("end"))),
        (Builtin::End, [other]) => Err(ErrorKind::NotAGenerator(culprit(other))),
        (Builtin::Unended, [Value::Symbol(item), Value::Symbol(end), generator]) if item == end => {
            Err(ErrorKind::NoNext(culprit(generator)))
        }
        (Builtin::Unended, [item, _, _]) => Ok(item.clone()),
        (Builtin::Gather, [given, backwards]) => {
            let mut series: Vec<Value> = items(backwards).cloned().collect();
            series.reverse();
            gather(given, &series)
        }
        (Builtin::Table, parts) => table(parts),
        (Builtin::With, [_, ..]) => with(arguments),
        (Builtin::Without, [mapping, keys @ ..]) => without(mapping, keys),
        (Builtin::Only, [mapping, keys @ ..]) => only(mapping, keys),
        (Builtin::Get, [Value::Vector(vector), index]) => element(vector, index),
        (Builtin::Get, [Value::Record(record), field]) => record.get(field),
        (Builtin::Get, [mapping, key]) => get(mapping, key),
        (Builtin::Get, [holder, keys @ ..]) if !keys.is_empty() => get_along(holder, keys),
        (Builtin::GetEach, [Value::Vector(vector), indices @ ..]) => {
            let elements: Vec<Value> = indices.iter().map(|index| element(vector, index)).collect::<Result<_, _>>()?;
            Ok(Value::listed(elements))
        }
        (Builtin::GetEach, [Value::Record(record), fields @ ..]) => record.get_each(fields),
        (Builtin::GetEach, [mapping, keys @ ..]) => get_each(mapping, keys),
        (Builtin::HasKey, [holder, key]) => has_key(holder, key).map(truth),
        (Builtin::HasKey, [holder, way @ .., last]) => has_along(holder, way, last).map(truth),
        (Builtin::Has, [collection, value]) => has(collection, value).map(truth),
        (Builtin::Pairs, [mapping]) => pairs(mapping),
        (Builtin::Keys, [mapping]) => each(mapping, |(key, _)| key.clone()),
        (Builtin::Values, [mapping]) => each(mapping, |(_, value)| value.clone()),
        (Builtin::Length, [collection]) => length(collection),
        (Builtin::Not, [value]) => Ok(truth(matches!(value, Value::False))),
        (Builtin::Type, [value]) => Ok(type_value(value, symbols)),
        (Builtin::IsType, [value, name]) => is_of_type(value, name, symbols).map(truth),
        (Builtin::Written, [value]) => Ok(Value::String(Rc::new(Ungrouped(value).to_string()))),
        (Builtin::GroupTypes, [group]) => group_types(group, symbols),
        (Builtin::TypeGroups, [name]) => type_groups(name, symbols),
        (Builtin::IsGroup, [name]) => Ok(truth(is_group(name, symbols))),
        (Builtin::Gensym, []) => Ok(Value::Symbol(symbols.gensym())),
        (Builtin::Keyword, [value]) => keyword(value, symbols),
        (Builtin::Symbol, [value]) => symbol(value, symbols),
        (Builtin::Number, [value]) => read_number(value),
        (Builtin::String, values) => Ok(string(values)),
        (Builtin::Join, [series, separator]) => join(series, separator),
        (Builtin::Abs, [value]) => of_kind(value, absolute, f64::abs),
        (Builtin::Ceiling, [value]) => of_kind(value, Value::clone, f64::ceil),
        (Builtin::Signum, [value]) => of_kind(value, sign, float_sign),
        (Builtin::Floor, [value]) => of_kind(value, Value::clone, f64::floor),
        (Builtin::Round, [value]) => of_kind(value, Value::clone, f64::round_ties_even),
        (Builtin::Int, [value]) => int(value),
        (Builtin::Float, [value]) => float(value).map(|float| Value::Float(Float::new(float))),
        (Builtin::Power, [base, exponent]) => power(base, exponent, name),
        (Builtin::Extreme(comparison), [_, ..]) => extreme(comparison, arguments),
        (Builtin::Log, [value, options @ ..]) => log(value, options),
        (Builtin::Real(of, domain), [value]) => real(value, name, of, domain),
        (Builtin::Arctangent, [y, options @ ..]) => arctangent(y, options),
        (Builtin::Near, [x, y, rel, abs]) => near(x, y, rel, abs).map(truth),
        (Builtin::Wrap(element), [value]) => element.wrapped(value),
        (Builtin::BitNot, [value]) => bits::complement(value),
        (Builtin::Combine(first, combined), values) => bits::combine(values, first.into(), combined),
        (Builtin::Logic(logic), values) => bits::logic(logic, values),
        (Builtin::WrapSubtract, [value]) => bits::subtract(&Value::Integer(0), slice::from_ref(value)),
        (Builtin::WrapSubtract, [first, others @ ..]) => bits::subtract(first, others),
        (Builtin::BitShift, [value, count, options @ ..]) => bits::shift(value, count, options, name),
        (Builtin::BitRotate, [value, count, options @ ..]) => bits::rotate(value, count, options),
        (Builtin::Wide, [left, right, options @ ..]) => bits::wide(left, right, options),
        (Builtin::BitCount, [value]) => bits::count(value),
        (Builtin::BitLength, [value]) => bits::length(value),
        (Builtin::BitSet, [value, index]) => bits::is_set(value, index).map(truth),
        (Builtin::BitField, [value, options @ ..]) => bits::field(value, options, name),
        (Builtin::BitString, [value, options @ ..]) => bits::string(value, options),
        (Builtin::Gcd, integers) => gcd(integers),
        (Builtin::Lcm, integers) => lcm(integers, name),
        (Builtin::Even, [value]) => is_even(value).map(truth),
        (Builtin::Odd, [value]) => is_even(value).map(|even| truth(!even)),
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
        Value::Vector(vector) => Ok(Value::Vector(Rc::new(vector.repeated(times)))),
        _ => Err(ErrorKind::NotAListOrString(culprit(collection))),
    }
}

fn reverse(collection: &Value) -> Result<Value, ErrorKind> {
    match collection {
        Value::String(text) => Ok(Value::String(Rc::new(text.chars().rev().collect()))),
        Value::Cons(_) | Value::Empty => {
            Ok(items(collection).fold(Value::Empty, |rest, element| Value::cons(element.clone(), rest, None)))
        }
        Value::Vector(vector) => Ok(Value::Vector(Rc::new(vector.picked((0..vector.length()).rev())))),
        _ => Err(ErrorKind::NotAListOrString(culprit(collection))),
    }
}

fn unsigned(limit: &Value) -> Result<Value, ErrorKind> {
    if is_negative(integer(limit)?) { Err(ErrorKind::BelowZero(culprit(limit))) } else { Ok(limit.clone()) }
}

fn positive(count: &Value) -> Result<usize, ErrorKind> {
    let positive = usize::try_from(whole(count)?).ok().filter(|&positive| positive > 0);
    positive.ok_or_else(|| ErrorKind::CountBelowOne(culprit(count)))
}

fn times(options: &[Value], default: usize) -> Result<usize, ErrorKind> {
    option(options, "n")?.map_or(Ok(default), natural)
}

fn cycle(collection: &Value, from: &Value, to: &Value) -> Result<Value, ErrorKind> {
    let from = integer(from)?;
    let to = if matches!(to, Value::False) { None } else { Some(integer(to)?) };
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
        Value::Vector(vector) => Ok(Value::Vector(Rc::new(vector.picked(around(vector.length(), from, to))))),
        _ => Err(ErrorKind::NotAListOrString(culprit(collection))),
    }
}

fn around(length: usize, from: &Value, to: Option<&Value>) -> impl DoubleEndedIterator<Item = usize> {
    let count = match to {
        _ if length == 0 => 0,
        None => length,
        Some(to) => whole(&minus(to, from)).map_or(0, |count| usize::try_from(count).unwrap_or(0)),
    };
    let start = if length == 0 { 0 } else { within(from, length) };
    (0..count).map(move |at| (start + at) % length)
}

pub(crate) fn natural(count: &Value) -> Result<usize, ErrorKind> {
    usize::try_from(whole(count)?).map_err(|_| ErrorKind::NegativeCount(culprit(count)))
}

fn distinct(sequence: &Value) -> Result<Value, ErrorKind> {
    let elements: Vec<Value> = match sequence {
        Value::Cons(_) | Value::Empty => items(sequence).cloned().collect(),
        Value::Vector(vector) => vector.values().collect(),
        _ => return Err(ErrorKind::NotAListOrVector(culprit(sequence))),
    };
    let mut kept: Vec<Value> = Vec::new();
    let mut seen = Index::default();
    for element in elements {
        if seen.add(&element, kept.len(), |at| &kept[at]).is_none() {
            kept.push(element);
        }
    }
    gather(sequence, &kept)
}

fn length(collection: &Value) -> Result<Value, ErrorKind> {
    let length = match collection {
        Value::Table(table) => Some(table.length()),
        Value::Vector(vector) => Some(vector.length()),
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
        Value::Vector(vector) => Ok(vector.length() == 0),
        Value::String(string) => Ok(string.is_empty()),
        _ => Err(ErrorKind::NotACollection(culprit(collection))),
    }
}

fn nth(list: &Value, index: &Value) -> Result<Value, ErrorKind> {
    if let Value::Vector(vector) = list {
        return element(vector, index);
    }
    let mut left = whole(index)?;
    let mut rest = list;
    loop {
        match rest {
            Value::Cons(cell) if left == 0 => return Ok(cell.first.clone()),
            Value::Cons(cell) if left > 0 => rest = &cell.rest,
            Value::Cons(_) | Value::Empty => return Err(ErrorKind::NoElement(culprit(index))),
            other => return Err(ErrorKind::NotAListOrVector(culprit(other))),
        }
        left -= 1;
    }
}

pub(crate) fn put_nth(list: &mut Value, index: &Value, value: &Value) -> Result<(), ErrorKind> {
    nth(list, index)?;
    let mut place = list;
    for _ in 0..whole(index)? {
        place = &mut cell_of(place).rest;
    }
    cell_of(place).first = value.clone();
    Ok(())
}

pub(crate) fn cell_of(list: &mut Value) -> &mut Cons {
    let Value::Cons(cell) = list else { unreachable!("an element was found in its cell") };
    let cell = Rc::make_mut(cell);
    cell.position = None;
    cell
}

fn has(collection: &Value, value: &Value) -> Result<bool, ErrorKind> {
    let same = equal_to(value);
    match collection {
        Value::Table(table) => Ok(table.values().any(same)),
        Value::Vector(vector) => Ok(vector.values().any(|held| same(&held))),
        Value::Cons(_) | Value::Empty => Ok(items(collection).any(same)),
        _ => Err(ErrorKind::HoldsNothing(culprit(collection))),
    }
}

pub(crate) const WIDTHS: [&str; 9] =
    ["int8", "int16", "int32", "int64", "uint8", "uint16", "uint32", "uint64", "bigint"];

pub(crate) const TYPES: [&str; 19] = [
    "int8",
    "int16",
    "int32",
    "int64",
    "uint8",
    "uint16",
    "uint32",
    "uint64",
    "bigint",
    "float",
    "string",
    "symbol",
    "keyword",
    "boolean",
    "list",
    "table",
    "fn",
    "generator",
    "comma",
];

pub(crate) const GROUPS: [(&str, &[&str]); 6] = [
    ("int", &WIDTHS),
    ("number", &["int", "float"]),
    ("vector", &[]),
    ("sequence", &["list", "vector"]),
    ("collection", &["sequence", "table", "string"]),
    ("series", &["collection", "int", "generator"]),
];

fn is_of_type(value: &Value, name: &Value, symbols: &mut Symbols) -> Result<bool, ErrorKind> {
    let written = match name {
        Value::Keyword(written) if symbols.is_width(written) => return Ok(fits(value, written.name())),
        Value::Keyword(written) if symbols.is_core_type(written) => written,
        Value::Symbol(written) if modules::split(written.name()).is_some() && symbols.names_type(written) => written,
        Value::Symbol(written) if modules::split(written.name()).is_some() => {
            return match value {
                Value::Record(record) if record.made_as.name == *written => Ok(true),
                _ => Err(ErrorKind::NotAType(culprit(name))),
            };
        }
        Value::Cons(_) => &vector_type(name, symbols)?,
        _ => return Err(ErrorKind::NotAType(culprit(name))),
    };
    Ok(is_of(value, written, symbols))
}

fn named_type(name: &Value, symbols: &mut Symbols) -> Result<Symbol, ErrorKind> {
    match name {
        Value::Keyword(written) if symbols.is_core_type(written) => Ok(written.clone()),
        Value::Symbol(written) if modules::split(written.name()).is_some() && symbols.names_type(written) => {
            Ok(written.clone())
        }
        Value::Cons(_) => vector_type(name, symbols),
        _ => Err(ErrorKind::NotAType(culprit(name))),
    }
}

fn group_types(group: &Value, symbols: &mut Symbols) -> Result<Value, ErrorKind> {
    let named = match named_type(group, symbols) {
        Ok(named) if symbols.groups.has(&named) => named,
        _ => return Err(ErrorKind::NotAGroup(culprit(group))),
    };
    let types = if symbols.groups.vector.as_ref() == Some(&named) {
        let numbers = WIDTHS.iter().filter(|&&width| width != "bigint").chain(["float"].iter());
        let mut names: Vec<String> = numbers.map(|number| format!("(vector :{number})")).collect();
        let records = symbols.record_types().filter(|made_as| made_as.is_of_numbers());
        names.extend(records.map(|made_as| vector_named(&Item::Record(Rc::clone(made_as)))));
        names.iter().map(|name| symbols.intern(name)).collect()
    } else {
        symbols.groups.types(&named)
    };
    Ok(written_types(types, symbols))
}

fn type_groups(name: &Value, symbols: &mut Symbols) -> Result<Value, ErrorKind> {
    let named = named_type(name, symbols)?;
    let groups = symbols.groups.holding(&named);
    Ok(written_types(groups, symbols))
}

fn is_group(name: &Value, symbols: &Symbols) -> bool {
    match name {
        Value::Keyword(written) => modules::split(written.name()).is_none() && symbols.groups.has(written),
        Value::Symbol(written) => modules::split(written.name()).is_some() && symbols.groups.has(written),
        _ => false,
    }
}

fn written_types(mut types: Vec<Symbol>, symbols: &mut Symbols) -> Value {
    types.sort_by_cached_key(shown_type);
    let written: Vec<Value> = types.iter().map(|name| written_type(name, symbols)).collect();
    Value::list(&written)
}

fn written_type(name: &Symbol, symbols: &mut Symbols) -> Value {
    match name.name().strip_prefix("(vector ").and_then(|rest| rest.strip_suffix(')')) {
        Some(element) => {
            let element = match element.strip_prefix(':') {
                Some(number) => Value::Keyword(symbols.intern(number)),
                None => Value::Symbol(symbols.intern(element)),
            };
            Value::list(&[Value::Symbol(symbols.intern("vector")), element])
        }
        None if name.name().starts_with('#') => Value::Symbol(name.clone()),
        None => Value::Keyword(name.clone()),
    }
}

pub(crate) fn is_of(value: &Value, written: &Symbol, symbols: &mut Symbols) -> bool {
    let own = type_of(value, symbols);
    own == *written || symbols.groups.holds(written, &own)
}

pub(crate) fn shown_type(name: &Symbol) -> String {
    match name.name() {
        written if written.starts_with(['#', '(']) => written.to_owned(),
        core => format!(":{core}"),
    }
}

fn fits(value: &Value, width: &str) -> bool {
    let range = |least: i128, most: i128| match value {
        Value::Integer(integer) => (least..=most).contains(&i128::from(*integer)),
        Value::Big(big) => i128::try_from(&**big).is_ok_and(|integer| (least..=most).contains(&integer)),
        _ => false,
    };
    match width {
        "int8" => range(i8::MIN.into(), i8::MAX.into()),
        "int16" => range(i16::MIN.into(), i16::MAX.into()),
        "int32" => range(i32::MIN.into(), i32::MAX.into()),
        "int64" => range(i64::MIN.into(), i64::MAX.into()),
        "uint8" => range(0, u8::MAX.into()),
        "uint16" => range(0, u16::MAX.into()),
        "uint32" => range(0, u32::MAX.into()),
        "uint64" => range(0, u64::MAX.into()),
        _ => matches!(value, Value::Big(_)),
    }
}

pub(crate) fn vector_type(written: &Value, symbols: &mut Symbols) -> Result<Symbol, ErrorKind> {
    match written.elements().collect::<Vec<_>>().as_slice() {
        [Value::Symbol(head), element] if head.name() == "vector" => {
            Ok(symbols.intern(&vector_named(&Item::of(element, symbols).map_err(|_| not_a_type(written))?)))
        }
        _ => Err(not_a_type(written)),
    }
}

fn not_a_type(written: &Value) -> ErrorKind {
    ErrorKind::NotAType(culprit(written))
}

pub(crate) fn vector_named(item: &Item) -> String {
    match item {
        Item::Number(element) => format!("(vector :{})", element.name()),
        Item::Record(made_as) => format!("(vector {})", made_as.name.name()),
    }
}

pub(crate) fn type_of(value: &Value, symbols: &mut Symbols) -> Symbol {
    match value {
        Value::Record(record) => record.made_as.name.clone(),
        Value::Vector(vector) => match vector.item() {
            Item::Number(element) => symbols.vector_of(*element).0.clone(),
            item @ Item::Record(_) => symbols.intern(&vector_named(item)),
        },
        other => symbols.core_type(type_at(other)).clone(),
    }
}

fn type_value(value: &Value, symbols: &mut Symbols) -> Value {
    match value {
        Value::Record(record) => Value::Symbol(record.made_as.name.clone()),
        Value::Vector(vector) => match vector.item() {
            Item::Number(element) => symbols.vector_of(*element).1.clone(),
            Item::Record(made_as) => {
                Value::list(&[Value::Symbol(symbols.intern("vector")), Value::Symbol(made_as.name.clone())])
            }
        },
        other => Value::Keyword(symbols.core_type(type_at(other)).clone()),
    }
}

fn generator_of(function: &Rc<Function>) -> Result<Value, ErrorKind> {
    let code = &function.code;
    if code.required != 1 && !(code.more && code.required == 0) {
        return Err(ErrorKind::NotOneArgument(culprit(Value::Function(Rc::clone(function)))));
    }
    Ok(Value::Function(Rc::new(Function { code: Rc::clone(code), env: function.env.clone(), generator: true })))
}

fn type_at(value: &Value) -> usize {
    match value {
        &Value::Integer(integer) => match integer {
            0..=0xff => const { named("uint8") },
            0x100..=0xffff => const { named("uint16") },
            0x1_0000..=0xffff_ffff => const { named("uint32") },
            -0x80..0 => const { named("int8") },
            -0x8000..-0x80 => const { named("int16") },
            -0x8000_0000..-0x8000 => const { named("int32") },
            _ => const { named("int64") },
        },
        Value::Big(_) => const { named("bigint") },
        Value::Float(_) => const { named("float") },
        Value::String(_) => const { named("string") },
        Value::Symbol(_) => const { named("symbol") },
        Value::Keyword(_) => const { named("keyword") },
        Value::False | Value::True => const { named("boolean") },
        Value::Empty | Value::Cons(_) => const { named("list") },
        Value::Table(_) => const { named("table") },
        Value::Vector(_) | Value::Record(_) => unreachable!("a vector's and a record's types are their own"),
        Value::Function(function) => {
            if function.generator {
                const { named("generator") }
            } else {
                const { named("fn") }
            }
        }
        Value::Comma(_) | Value::CommaAt(_) => const { named("comma") },
    }
}

const fn named(name: &str) -> usize {
    let mut at = 0;
    while at < TYPES.len() {
        if same(TYPES[at].as_bytes(), name.as_bytes()) {
            return at;
        }
        at += 1;
    }
    panic!("a core type is named in TYPES")
}

const fn same(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let mut at = 0;
    while at < left.len() {
        if left[at] != right[at] {
            return false;
        }
        at += 1;
    }
    true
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
        Value::Integer(_) | Value::Big(_) | Value::Float(_) => Ok(value.clone()),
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
        "int64-min" => Value::Integer(i64::MIN),
        "int64-max" => Value::Integer(i64::MAX),
        "int8-min" => Value::Integer(i8::MIN.into()),
        "int8-max" => Value::Integer(i8::MAX.into()),
        "int16-min" => Value::Integer(i16::MIN.into()),
        "int16-max" => Value::Integer(i16::MAX.into()),
        "int32-min" => Value::Integer(i32::MIN.into()),
        "int32-max" => Value::Integer(i32::MAX.into()),
        "uint8-min" | "uint16-min" | "uint32-min" | "uint64-min" => Value::Integer(0),
        "uint8-max" => Value::Integer(u8::MAX.into()),
        "uint16-max" => Value::Integer(u16::MAX.into()),
        "uint32-max" => Value::Integer(u32::MAX.into()),
        "uint64-max" => bits::unsigned(-1),
        _ => return None,
    })
}

fn log(value: &Value, options: &[Value]) -> Result<Value, ErrorKind> {
    let number = float(value)?;
    if number <= 0.0 {
        return Err(ErrorKind::LogarithmOf(culprit(value)));
    }
    let log = match option(options, "base")? {
        None => number.ln(),
        Some(value) => match float(value)? {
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
                let pairs: Option<Vec<_>> =
                    left.entries().map(|(key, value)| Some((value, right.get(key).ok()??))).collect();
                let same = left.length() == right.length() && pairs.is_some();
                pending.extend(pairs.into_iter().flatten());
                same
            }
            (Value::Vector(left), Value::Vector(right)) => left.equals(right),
            (Value::Record(left), Value::Record(right)) => {
                pending.extend(iter::zip(&left.values, &right.values).rev());
                left.is_alike(right)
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
        (Value::Big(left), Value::Big(right)) => left == right,
        (Value::Float(left), Value::Float(right)) => left.get() == right.get(),
        (Value::String(left), Value::String(right)) => same_text(left, right),
        (Value::Function(left), Value::Function(right)) => Rc::ptr_eq(left, right),
        _ => number(left).zip(number(right)).is_some_and(|(left, right)| order(left, right).is_eq()),
    }
}

pub(crate) fn same_text(left: &Rc<String>, right: &Rc<String>) -> bool {
    Rc::ptr_eq(left, right)
        || match (left.as_bytes(), right.as_bytes()) {
            ([left], [right]) => left == right,
            (left, right) => left == right,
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

fn of_kind(value: &Value, integers: fn(&Value) -> Value, floats: fn(f64) -> f64) -> Result<Value, ErrorKind> {
    match value {
        Value::Integer(_) | Value::Big(_) => Ok(integers(value)),
        Value::Float(float) => Ok(Value::Float(Float::new(floats(float.get())))),
        _ => Err(ErrorKind::NotANumber(culprit(value))),
    }
}

fn arithmetic(operator: Operator, name: &Symbol, arguments: &[Value]) -> Result<Value, ErrorKind> {
    if arguments.iter().any(lanes::is_numbers) {
        return lanes::arithmetic(operator, name, arguments);
    }
    check_numbers(arguments)?;
    let identity = (arguments.len() < 2).then_some(Value::Integer(operator.identity()));
    let mut operands = identity.iter().chain(arguments);
    let first = operands.next().expect(OPERAND);
    if arguments.iter().all(is_integer) {
        return operands.try_fold(first.clone(), |left, right| step(operator, &left, right, name));
    }
    let floats: Vec<f64> = operands.map(float).collect::<Result<_, _>>()?;
    let mut floats = floats.into_iter();
    let fold = floats.try_fold(float(first)?, |left, right| float_step(operator, name, left, right));
    fold.map(|float| Value::Float(Float::new(float)))
}

pub(crate) fn float_step(operator: Operator, name: &Symbol, left: f64, right: f64) -> Result<f64, ErrorKind> {
    match operator.floats(left, right) {
        result if result.is_finite() => Ok(result),
        _ if right == 0.0 => Err(ErrorKind::DivisionByZero),
        _ => Err(ErrorKind::FloatOutOfRange(culprit(name.name()))),
    }
}

fn compare(comparison: Comparison, arguments: &[Value]) -> Result<Value, ErrorKind> {
    check_numbers(arguments)?;
    let mut pairs = arguments.array_windows().filter_map(|[left, right]| number(left).zip(number(right)));
    Ok(truth(pairs.all(|(left, right)| comparison.holds(order(left, right)))))
}
