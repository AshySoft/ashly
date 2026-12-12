use std::cell::{Cell, Ref};
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;

use fancy_regex::{Captures, CompileError, Error as Refusal, Expr, Regex, RegexBuilder, RuntimeError};

use crate::budget;
use crate::error::Fault;
use crate::printer::culprit;
use crate::table::Table;
use crate::value::{Symbols, Value};

const KEPT: usize = 64;
const BACKTRACK_LIMIT: usize = 10_000_000;

thread_local! {
    static STOPPED: Cell<Option<Fault>> = const { Cell::new(None) };
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Scan {
    Find,
    FindAll,
    Split,
    Escape,
}

#[derive(Default)]
pub(crate) struct Patterns {
    compiled: HashMap<Rc<str>, Regex>,
    order: VecDeque<Rc<str>>,
}

impl Patterns {
    pub(crate) fn compute(&mut self, scan: Scan, arguments: &[Value], symbols: &mut Symbols) -> Result<Value, Fault> {
        match (scan, arguments) {
            (Scan::Escape, [text]) => Ok(Value::string(fancy_regex::escape(&text_of(text)?).into_owned())),
            (Scan::Find, [text, pattern]) => {
                let text = text_of(text)?;
                let regex = self.compiled(pattern)?;
                match regex.captures(&*text).map_err(|refusal| refused(&refusal, pattern))? {
                    Some(captures) => {
                        let start = text[..captures.get(0).map_or(0, |whole| whole.start())].chars().count();
                        Ok(matched(&captures, start, symbols))
                    }
                    None => Ok(Value::False),
                }
            }
            (Scan::FindAll, [text, pattern]) => {
                let text = text_of(text)?;
                let regex = self.compiled(pattern)?;
                let (mut byte, mut character, mut matches) = (0, 0, Vec::new());
                for captures in regex.captures_iter(&*text) {
                    budget::check()?;
                    let captures = captures.map_err(|refusal| refused(&refusal, pattern))?;
                    let whole = captures.get(0).expect("a match has its whole text");
                    let start = character + text[byte..whole.start()].chars().count();
                    (byte, character) = (whole.end(), start + whole.as_str().chars().count());
                    matches.push(matched(&captures, start, symbols));
                }
                Ok(Value::listed(matches))
            }
            (Scan::Split, [text, pattern]) => {
                let text = text_of(text)?;
                let regex = self.compiled(pattern)?;
                let parts = regex.split(&text).map(|part| {
                    budget::check()?;
                    part.map(|part| Value::string(part.to_owned())).map_err(|refusal| refused(&refusal, pattern))
                });
                Ok(Value::listed(parts.collect::<Result<Vec<_>, _>>()?))
            }
            _ => unreachable!("a regex built-in takes its count"),
        }
    }

    #[cfg(test)]
    pub(crate) fn kept(&self) -> usize {
        self.order.len()
    }

    #[cfg(test)]
    pub(crate) fn keeps(&self, pattern: &str) -> bool {
        self.compiled.contains_key(pattern)
    }

    fn compiled(&mut self, pattern: &Value) -> Result<&Regex, Fault> {
        let text = text_of(pattern)?;
        if !self.compiled.contains_key(&*text) {
            checked(&text).map_err(|reason| Fault::NotAPattern(culprit(pattern), reason))?;
            let regex = RegexBuilder::new(&text)
                .backtrack_limit(BACKTRACK_LIMIT)
                .stops(stopping)
                .build()
                .map_err(|refusal| refused(&refusal, pattern))?;
            if self.order.len() == KEPT
                && let Some(oldest) = self.order.pop_front()
            {
                self.compiled.remove(&oldest);
            }
            let key: Rc<str> = (&*text).into();
            self.order.push_back(Rc::clone(&key));
            self.compiled.insert(key, regex);
        }
        Ok(&self.compiled[&*text])
    }
}

fn checked(pattern: &str) -> Result<(), String> {
    let Ok(tree) = Expr::parse_tree(pattern) else { return Ok(()) };
    let mut nodes = Vec::new();
    let mut walk = vec![&tree.expr];
    while let Some(expr) = walk.pop() {
        nodes.push(expr);
        walk.extend(expr.children_iter().collect::<Vec<_>>().into_iter().rev());
    }
    let groups: Vec<&Expr> =
        nodes.iter().filter_map(|expr| if let Expr::Group(inner) = expr { Some(&**inner) } else { None }).collect();
    for expr in &nodes {
        match expr {
            Expr::SubroutineCall(group) if *group > groups.len() => {
                return Err(format!("invalid subroutine call to non-existent group {group}"));
            }
            Expr::BackrefExistsCondition { group, .. } if *group > groups.len() => {
                return Err(format!("invalid condition on non-existent group {group}"));
            }
            Expr::LookAround(inner, _) if keeps_out(inner, &tree.expr, &groups) => {
                return Err("\\K not permitted in lookahead/lookbehind".to_owned());
            }
            _ => {}
        }
    }
    Ok(())
}

fn keeps_out(around: &Expr, whole: &Expr, groups: &[&Expr]) -> bool {
    let mut called = vec![false; groups.len() + 1];
    let mut walk = vec![around];
    while let Some(expr) = walk.pop() {
        match expr {
            Expr::KeepOut => return true,
            Expr::SubroutineCall(group) if !called[*group] => {
                called[*group] = true;
                walk.push(if *group == 0 { whole } else { groups[*group - 1] });
            }
            _ => walk.extend(expr.children_iter()),
        }
    }
    false
}

fn text_of(value: &Value) -> Result<Ref<'_, str>, Fault> {
    value.as_text().ok_or_else(|| Fault::NotAString(culprit(value)))
}

fn matched(captures: &Captures<str>, start: usize, symbols: &mut Symbols) -> Value {
    let whole = captures.get(0).expect("a match has its whole text").as_str();
    let text = |part: &str| Value::string(part.to_owned());
    let groups = (1..captures.len()).map(|group| captures.get(group).map_or(Value::False, |part| text(part.as_str())));
    let end = start + whole.chars().count();
    let position = |at: usize| Value::Integer(i64::try_from(at).expect("a string's length fits an int64"));
    let mut table = Table::sized(4);
    let entries = [
        ("text", text(whole)),
        ("start", position(start)),
        ("end", position(end)),
        ("groups", Value::listed(groups.collect::<Vec<_>>())),
    ];
    for (key, value) in entries {
        table.insert(Value::Keyword(symbols.keyword(key)), value).expect("a keyword is a key");
    }
    Value::table(table)
}

fn stopping(ran: usize) -> bool {
    let spent = budget::spend_count(ran);
    let stops = spent.is_err();
    STOPPED.set(spent.err());
    stops
}

fn refused(refusal: &Refusal, pattern: &Value) -> Fault {
    match refusal {
        Refusal::RuntimeError(RuntimeError::BacktrackLimitExceeded) => return Fault::Backtracks(culprit(pattern)),
        Refusal::RuntimeError(RuntimeError::Stopped) => return STOPPED.take().unwrap_or(Fault::Stopped),
        _ => {}
    }
    let reason = match refusal {
        Refusal::ParseError(_, parse) => parse.to_string(),
        Refusal::CompileError(compile) => match &**compile {
            CompileError::InnerError(inner) => deepest(inner),
            other => other.to_string(),
        },
        other => other.to_string(),
    };
    let last = reason.lines().last().unwrap_or_default().trim();
    let last = last.strip_prefix("error: ").unwrap_or(last);
    let mut characters = last.chars();
    let reason: String = match characters.next() {
        Some(first) if !last.starts_with("Unicode") => first.to_lowercase().chain(characters).collect(),
        _ => last.to_owned(),
    };
    Fault::NotAPattern(culprit(pattern), reason)
}

fn deepest(error: &dyn std::error::Error) -> String {
    let mut at = error;
    while let Some(source) = at.source() {
        at = source;
    }
    at.to_string()
}
