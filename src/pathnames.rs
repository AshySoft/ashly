use std::ffi::OsStr;
use std::path::Path;

use crate::builtins::truth;
use crate::error::Fault;
use crate::outside::{named, path_of, shown};
use crate::printer::culprit;
use crate::system::{self, SLASH, Unit};
use crate::value::{Symbol, Value};

#[derive(Clone, Copy)]
#[repr(u8)]
pub(crate) enum Pathname {
    Join,
    Name,
    Parent,
    Stem,
    Extension,
    Normalize,
    Relative,
    Matches,
}

struct Parsed {
    root: Vec<Unit>,
    parts: Vec<Vec<Unit>>,
}

enum Part {
    Any,
    Tokens(Vec<Token>),
}

enum Token {
    Star,
    One,
    Class(bool, Vec<(u32, u32)>),
    Point(u32),
}

const DOT: Unit = 0x2E;

pub(crate) fn compute(pathname: Pathname, name: &Symbol, arguments: &[Value]) -> Result<Value, Fault> {
    match (pathname, arguments) {
        (Pathname::Join, paths @ [_, ..]) => join(paths),
        (Pathname::Name, [path]) => file_name(&units(path)?).map(|name| named(&name)),
        (Pathname::Parent, [path]) => parent(path),
        (Pathname::Stem, [path]) => Ok(named(split(&file_name(&units(path)?)?).0)),
        (Pathname::Extension, [path]) => Ok(named(split(&file_name(&units(path)?)?).1)),
        (Pathname::Normalize, [path]) => Ok(written(&normal(&units(path)?))),
        (Pathname::Relative, [path, base]) => relative(path, base),
        (Pathname::Matches, [path, pattern]) => matches(path, pattern),
        _ => Err(Fault::ArgumentCount(culprit(name))),
    }
}

fn units(path: &Value) -> Result<Vec<Unit>, Fault> {
    Ok(system::units(path_of(path)?.as_os_str()))
}

fn shown_units(units: &[Unit]) -> String {
    shown(Path::new(&system::name(units)))
}

fn parsed(units: &[Unit]) -> Parsed {
    let (root, start) = system::root(units);
    let parts = units[start..].split(|&unit| system::separates(unit)).filter(|part| !part.is_empty());
    Parsed { root, parts: parts.map(<[Unit]>::to_vec).collect() }
}

fn written(parsed: &Parsed) -> Value {
    if parsed.root.is_empty() && parsed.parts.is_empty() {
        return named(&[DOT]);
    }
    let mut units = parsed.root.clone();
    for (at, part) in parsed.parts.iter().enumerate() {
        if at > 0 {
            units.push(SLASH);
        }
        units.extend(part);
    }
    named(&system::written(&units))
}

fn join(paths: &[Value]) -> Result<Value, Fault> {
    let mut joined: Vec<Unit> = Vec::new();
    for (at, path) in paths.iter().enumerate() {
        let part = units(path)?;
        if at > 0 && system::root(&part).1 > 0 {
            return Err(Fault::AbsolutePart(shown_units(&part)));
        }
        if part.is_empty() {
            continue;
        }
        if !joined.is_empty() {
            while joined.last().is_some_and(|&unit| system::separates(unit)) {
                joined.pop();
            }
            joined.push(SLASH);
        }
        joined.extend(part);
    }
    Ok(named(&system::written(&joined)))
}

fn file_name(units: &[Unit]) -> Result<Vec<Unit>, Fault> {
    match parsed(units).parts.last() {
        Some(last) if *last != [DOT] && *last != [DOT, DOT] => Ok(last.clone()),
        _ => Err(Fault::NoName(shown_units(units))),
    }
}

fn split(name: &[Unit]) -> (&[Unit], &[Unit]) {
    match name.iter().rposition(|&unit| unit == DOT).filter(|&at| at > 0) {
        Some(at) => (&name[..at], &name[at + 1..]),
        None => (name, &[]),
    }
}

fn parent(path: &Value) -> Result<Value, Fault> {
    let units = units(path)?;
    let mut parsed = parsed(&units);
    if parsed.parts.pop().is_none() {
        return Err(Fault::NoParent(shown_units(&units)));
    }
    Ok(written(&parsed))
}

fn normal(units: &[Unit]) -> Parsed {
    let Parsed { root, parts } = parsed(units);
    let mut kept: Vec<Vec<Unit>> = Vec::new();
    for part in parts {
        if part == [DOT] {
            continue;
        }
        if part == [DOT, DOT] {
            if kept.last().is_some_and(|last| *last != [DOT, DOT]) {
                kept.pop();
            } else if root.last() != Some(&SLASH) {
                kept.push(part);
            }
            continue;
        }
        kept.push(part);
    }
    Parsed { root, parts: kept }
}

fn relative(path: &Value, base: &Value) -> Result<Value, Fault> {
    let (path_units, base_units) = (units(path)?, units(base)?);
    let (path, base) = (normal(&path_units), normal(&base_units));
    let shared = path.parts.iter().zip(&base.parts).take_while(|(path, base)| path == base).count();
    if path.root != base.root || base.parts[shared..].iter().any(|part| *part == [DOT, DOT]) {
        return Err(Fault::Unrelated(shown_units(&path_units), shown_units(&base_units)));
    }
    let up = base.parts[shared..].iter().map(|_| vec![DOT, DOT]);
    let parts = up.chain(path.parts[shared..].iter().cloned()).collect();
    Ok(written(&Parsed { root: Vec::new(), parts }))
}

fn matches(path: &Value, pattern: &Value) -> Result<Value, Fault> {
    let path = parsed(&units(path)?);
    let Some(text) = pattern.as_text() else {
        return Err(Fault::NotA(culprit(":string"), culprit(pattern)));
    };
    let pattern = parsed(&system::units(OsStr::new(&*text)));
    let parts = pattern.parts.iter().map(|part| compiled(part, &text)).collect::<Result<Vec<_>, _>>()?;
    let points: Vec<Vec<u32>> = path.parts.iter().map(|part| system::code_points(part)).collect();
    let matched = path.root == pattern.root
        && wild(
            &parts,
            &points,
            |part| matches!(part, Part::Any),
            |part, points| match part {
                Part::Any => false,
                Part::Tokens(tokens) => {
                    wild(tokens, points, |token| matches!(token, Token::Star), |token, &point| fits(token, point))
                }
            },
        );
    Ok(truth(matched))
}

fn compiled(part: &[Unit], pattern: &str) -> Result<Part, Fault> {
    let points = system::code_points(part);
    if points == [u32::from('*'), u32::from('*')] {
        return Ok(Part::Any);
    }
    let mut tokens = Vec::new();
    let mut at = 0;
    while at < points.len() {
        let point = points[at];
        at += 1;
        tokens.push(match char::from_u32(point) {
            Some('*') => Token::Star,
            Some('?') => Token::One,
            Some('[') => {
                let (class, after) = class(&points, at).ok_or_else(|| Fault::UnclosedClass(pattern.to_owned()))?;
                at = after;
                class
            }
            _ => Token::Point(point),
        });
    }
    Ok(Part::Tokens(tokens))
}

fn class(points: &[u32], mut at: usize) -> Option<(Token, usize)> {
    let negated = points.get(at) == Some(&u32::from('!'));
    if negated {
        at += 1;
    }
    let mut ranges = Vec::new();
    let mut first = true;
    loop {
        let point = *points.get(at)?;
        if point == u32::from(']') && !first {
            return Some((Token::Class(negated, ranges), at + 1));
        }
        first = false;
        match (points.get(at + 1), points.get(at + 2)) {
            (Some(&dash), Some(&last)) if dash == u32::from('-') && last != u32::from(']') => {
                ranges.push((point, last));
                at += 3;
            }
            _ => {
                ranges.push((point, point));
                at += 1;
            }
        }
    }
}

fn fits(token: &Token, point: u32) -> bool {
    match token {
        Token::Star => false,
        Token::One => true,
        Token::Point(wanted) => *wanted == point,
        Token::Class(negated, ranges) => {
            ranges.iter().any(|(first, last)| (*first..=*last).contains(&point)) != *negated
        }
    }
}

fn wild<T, I>(tokens: &[T], items: &[I], star: impl Fn(&T) -> bool, one: impl Fn(&T, &I) -> bool) -> bool {
    let (mut token, mut item) = (0, 0);
    let mut back = None;
    while item < items.len() {
        if tokens.get(token).is_some_and(&star) {
            back = Some((token, item));
            token += 1;
        } else if tokens.get(token).is_some_and(|wanted| one(wanted, &items[item])) {
            token += 1;
            item += 1;
        } else if let Some((star_at, from)) = back {
            token = star_at + 1;
            item = from + 1;
            back = Some((star_at, from + 1));
        } else {
            return false;
        }
    }
    tokens[token..].iter().all(star)
}
