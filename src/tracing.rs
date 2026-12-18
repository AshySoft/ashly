use crate::layout::Counted;
use std::fmt::Write as _;
use std::mem;

use crate::code::Code;
use crate::debugger::source_of;
use crate::error::{Error, Fault};
use crate::host::{Origin, unplaced};
use crate::inspect::{brief, briefly};
use crate::printer::{Viewing, culprit};
use crate::value::{Inside, Symbol, Value};
use crate::vm::{Machine, function_named};
use crate::{HostValue, Interpreter};

const RECORDED: usize = 10_000;

#[derive(Default)]
pub(crate) struct Tracing {
    traced: Vec<Symbol>,
    entries: Vec<Entry>,
    epoch: u64,
}

struct Entry {
    code: Counted<Code>,
    arguments: Box<[Value]>,
    parent: Option<usize>,
    end: End,
}

#[derive(Clone)]
enum End {
    Running,
    Returned(Value),
    Left,
}

pub(crate) struct Open {
    pub(crate) depth: usize,
    pub(crate) opened: Opened,
}

pub(crate) enum Opened {
    Call { entry: usize, epoch: u64 },
    Form { sticker: Option<usize>, source: u32, tail: bool },
}

pub(crate) enum Closed {
    Call { entry: usize, epoch: u64, value: Option<Value> },
    Form { sticker: usize, source: u32, value: Option<Value> },
}

pub struct TraceEntry {
    pub parent: Option<usize>,
    pub call: String,
    pub place: Origin,
    pub end: TraceEnd,
}

pub enum TraceEnd {
    Running,
    Returned(String),
    Left,
}

impl Machine {
    pub(crate) fn close_open(&mut self, depth: usize, returned: Option<&Value>) {
        while let Some(open) = self.opened.pop_if(|open| open.depth >= depth) {
            let returned = returned.filter(|_| open.depth == depth);
            let returned = returned.filter(|_| !matches!(open.opened, Opened::Form { tail: false, .. }));
            self.close(&open, returned);
        }
    }

    pub(crate) fn close_above(&mut self, count: usize) {
        while self.opened.len() > count {
            let open = self.opened.pop().expect("an open call or form is above the count");
            self.close(&open, None);
        }
        self.rewatch();
    }

    pub(crate) fn close(&mut self, open: &Open, value: Option<&Value>) {
        let value = value.cloned();
        match open.opened {
            Opened::Call { entry, epoch } => self.closed.push(Closed::Call { entry, epoch, value }),
            Opened::Form { sticker: Some(sticker), source, .. } => {
                self.closed.push(Closed::Form { sticker, source, value });
            }
            Opened::Form { sticker: None, .. } => {}
        }
    }
}

impl Interpreter {
    pub fn trace(&mut self, module: &str, name: &str, on: bool) -> Result<bool, Error> {
        let source = self.entered(module)?;
        let traceable = match self.read_one(name, source) {
            Err(error) if on => return Err(error),
            Ok(Value::Symbol(symbol)) => Some(symbol),
            _ => None,
        };
        let not_traceable = || unplaced(Fault::NotTraceable(culprit(name)));
        let Some(symbol) = traceable else { return if on { Err(not_traceable()) } else { Ok(false) } };
        let held = self.tracing.as_ref().and_then(|tracing| tracing.traced.iter().position(|held| *held == symbol));
        let changed = match (on, held) {
            (true, None) => {
                if !self.traceable(&symbol) {
                    return Err(not_traceable());
                }
                self.tracing.get_or_insert_default().traced.push(symbol);
                true
            }
            (false, Some(at)) => {
                self.tracing.as_mut().expect("a traced function is traced").traced.remove(at);
                true
            }
            _ => false,
        };
        self.watch_calls();
        Ok(changed)
    }

    pub fn untrace_all(&mut self) {
        if let Some(tracing) = &mut self.tracing {
            tracing.traced.clear();
        }
        self.watch_calls();
    }

    pub fn traced(&self) -> Vec<(String, String)> {
        let traced = self.tracing.iter().flat_map(|tracing| &tracing.traced);
        let mut named: Vec<_> = traced.map(|symbol| (symbol.name().to_owned(), symbol.module().to_owned())).collect();
        named.sort();
        named
    }

    pub fn trace_count(&mut self) -> usize {
        self.flush_trace();
        self.tracing.as_ref().map_or(0, |tracing| tracing.entries.len())
    }

    pub fn trace_stopped(&mut self) -> bool {
        self.trace_count() >= RECORDED
    }

    pub fn trace_entries(&mut self, from: usize, count: usize) -> Vec<TraceEntry> {
        self.flush_trace();
        let Some(tracing) = &self.tracing else { return Vec::new() };
        let entries = tracing.entries.iter().skip(from).take(count);
        entries.map(|entry| self.shown_entry(entry)).collect()
    }

    pub fn trace_arguments(&mut self, entry: usize) -> Option<Vec<(String, HostValue)>> {
        self.flush_trace();
        let entry = self.tracing.as_ref()?.entries.get(entry)?;
        let source = source_of(&entry.code);
        let _viewing = Viewing::new(Some(self.view(source)));
        Some(entry.arguments.iter().map(|value| (brief(value), self.given_in(value.clone(), source))).collect())
    }

    pub fn trace_value(&mut self, entry: usize) -> Option<HostValue> {
        self.flush_trace();
        let entry = self.tracing.as_ref()?.entries.get(entry)?;
        let End::Returned(value) = entry.end.clone() else { return None };
        Some(self.given_in(value, source_of(&entry.code)))
    }

    pub fn clear_trace(&mut self) {
        self.flush_trace();
        if let Some(tracing) = &mut self.tracing {
            tracing.entries = Vec::new();
            tracing.epoch += 1;
        }
    }

    pub(crate) fn watch_calls(&mut self) {
        let tracing = self.tracing.as_ref().is_some_and(|tracing| !tracing.traced.is_empty());
        let debugging = self.debugging.as_ref().is_some_and(|debugging| debugging.on());
        self.fast_depth = if tracing || debugging || self.profile_on() { 0 } else { self.depth_limit };
    }

    pub(crate) fn trace_call(&mut self, code: &Counted<Code>, count: usize, tail: bool) {
        let Some(tracing) = &self.tracing else { return };
        let Some(name) = code.name.as_ref().filter(|name| tracing.traced.contains(name)) else { return };
        if tracing.entries.len() >= RECORDED || !self.runs(name, code) {
            return;
        }
        let tracing = self.tracing.as_mut().expect("a traced function is traced");
        let m = &mut self.machine;
        let depth = m.waiting.len() + usize::from(!tail);
        let mut calls = m.opened.iter().rev().filter_map(|open| match open.opened {
            Opened::Call { entry, epoch } => Some((open.depth, entry, epoch)),
            Opened::Form { .. } => None,
        });
        let below = calls.find(|&(below, ..)| below < depth);
        let parent = below.filter(|&(_, _, epoch)| epoch == tracing.epoch).map(|(_, entry, _)| entry);
        let arguments = m.stack[m.stack.len() - count..m.stack.len()].into();
        let entry = tracing.entries.len();
        tracing.entries.push(Entry { code: Counted::clone(code), arguments, parent, end: End::Running });
        m.opened.push(Open { depth, opened: Opened::Call { entry, epoch: tracing.epoch } });
        m.rewatch();
    }

    pub(crate) fn trace_ended(&mut self, value: Option<&Value>) {
        self.machine.close_open(0, value);
        self.flush_trace();
    }

    pub(crate) fn flush_trace(&mut self) {
        if self.machine.closed.is_empty() {
            return;
        }
        for closed in mem::take(&mut self.machine.closed) {
            match closed {
                Closed::Call { entry, epoch, value } => {
                    if let Some(tracing) = &mut self.tracing
                        && epoch == tracing.epoch
                    {
                        tracing.entries[entry].end = value.map_or(End::Left, End::Returned);
                    }
                }
                Closed::Form { sticker, source, value } => self.record_closed(sticker, source, value),
            }
        }
    }

    fn traceable(&self, symbol: &Symbol) -> bool {
        if symbol.is_core() || symbol.builtin().is_some() || self.macros.contains_key(symbol) {
            return false;
        }
        let Some(object) = self.operators.get(symbol) else { return false };
        match &*object.global().inside.borrow() {
            Inside::Code(code, _) => code.constructor.is_none() && !code.in_core(),
            Inside::Methods(_) => true,
            Inside::Builtin(_) | Inside::Nothing => false,
        }
    }

    fn runs(&self, name: &Symbol, code: &Counted<Code>) -> bool {
        let Some(object) = self.operators.get(name) else { return false };
        match &*object.global().inside.borrow() {
            Inside::Code(held, _) => Counted::ptr_eq(held, code) && code.constructor.is_none(),
            Inside::Methods(methods) => methods.runs(code),
            Inside::Builtin(_) | Inside::Nothing => false,
        }
    }

    fn shown_entry(&self, entry: &Entry) -> TraceEntry {
        let source = source_of(&entry.code);
        let _viewing = Viewing::new(Some(self.view(source)));
        let name = function_named(&entry.code);
        let call = briefly(|brief| {
            write!(brief, "({name}")?;
            for argument in &entry.arguments {
                write!(brief, " {argument}")?;
            }
            brief.write_char(')')
        });
        let at = entry.code.made_at.get().or_else(|| entry.code.positions.first()).copied();
        let end = match &entry.end {
            End::Running => TraceEnd::Running,
            End::Returned(value) => TraceEnd::Returned(brief(value)),
            End::Left => TraceEnd::Left,
        };
        TraceEntry { parent: entry.parent, call, place: at.map_or(Origin::Rust, |at| self.origin(at)), end }
    }
}
