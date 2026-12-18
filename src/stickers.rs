use std::mem;
use std::ptr;

use crate::analyzer::{Kind, Node};
use crate::error::{Error, Fault};
use crate::hash::{HashMap, HashSet};
use crate::inspect::brief;
use crate::layout::Counted;
use crate::printer::Viewing;
use crate::tracing::{Open, Opened};
use crate::value::Value;
use crate::vm::{Machine, Resume};
use crate::{HostValue, Interpreter};

const RECORDED: usize = 10_000;

pub(crate) type Places = HashMap<(u32, u32), usize>;

pub(crate) enum Found {
    Shared(*const (), usize),
    Slot(*const Value, usize),
    Top(usize),
}

#[derive(Default)]
pub(crate) struct Sticking {
    shared: HashMap<*const (), usize>,
    slots: HashMap<*const Value, usize>,
    wrapped: Vec<usize>,
    armed: Vec<usize>,
}

#[derive(Default)]
pub(crate) struct Stickers {
    placed: Option<Places>,
    armed: HashSet<usize>,
    newly: Vec<usize>,
    recordings: Vec<Recording>,
    started: usize,
    breaking: bool,
    reached: Option<usize>,
}

struct Recording {
    sticker: usize,
    source: u32,
    value: Option<Value>,
}

pub enum Recorded {
    Value(String),
    Left,
}

pub struct StickerRecording {
    pub sticker: usize,
    pub recorded: Recorded,
}

pub struct StickerCount {
    pub sticker: usize,
    pub count: usize,
    pub newest: Option<(usize, Recorded)>,
}

pub(crate) fn shared(value: &Value) -> Option<*const ()> {
    match value {
        Value::Cons(cell) => Some(Counted::as_ptr(cell).cast()),
        Value::Table(_, held) | Value::Set(_, held) => Some(Counted::as_ptr(held).cast()),
        Value::Vector(_, held) => Some(Counted::as_ptr(held).cast()),
        Value::String(_, held) => Some(Counted::as_ptr(held).cast()),
        _ => None,
    }
}

impl Sticking {
    pub(crate) fn find(&mut self, found: impl Iterator<Item = Found>, top: &Value) {
        self.forget();
        for found in found {
            match found {
                Found::Shared(shared, number) => self.shared.insert(shared, number),
                Found::Slot(slot, number) => self.slots.insert(slot, number),
                Found::Top(number) => self.slots.insert(ptr::from_ref(top), number),
            };
        }
    }

    pub(crate) fn forget(&mut self) {
        self.shared.clear();
        self.slots.clear();
        self.wrapped.clear();
    }

    pub(crate) fn at(&self, form: &Value) -> Option<usize> {
        match shared(form) {
            Some(shared) => self.shared.get(&shared),
            None => self.slots.get(&ptr::from_ref(form)),
        }
        .copied()
    }

    pub(crate) fn wrap(&mut self, sticker: usize, node: Box<Node>) -> Box<Node> {
        self.wrapped.push(sticker);
        Box::new(Node { at: node.at, kind: Kind::Sticker(sticker, node) })
    }
}

impl Machine {
    pub(crate) fn stick(&mut self) {
        let open = self.opened.pop().expect("a marked form is open as it gives its value");
        let value = self.stack[self.stack.len() - 1].clone();
        self.close(&open, Some(&value));
        self.rewatch();
    }

    pub(crate) fn unstick(&mut self, count: usize) {
        for _ in 0..count {
            let open = self.opened.pop().expect("a marked form is open as it is left");
            self.close(&open, None);
        }
        self.rewatch();
    }
}

impl Interpreter {
    pub fn place_stickers(&mut self, stickers: impl IntoIterator<Item = (usize, u32, u32)>) {
        let places = stickers.into_iter().map(|(number, line, column)| ((line, column), number)).collect();
        let stickers = self.stickers.get_or_insert_default();
        (stickers.placed, stickers.newly) = (Some(places), Vec::new());
    }

    pub fn armed_stickers(&mut self) -> Vec<usize> {
        let Some(stickers) = &mut self.stickers else { return Vec::new() };
        stickers.placed = None;
        let mut armed = mem::take(&mut stickers.newly);
        armed.sort_unstable();
        armed.dedup();
        armed
    }

    pub fn drop_stickers(&mut self, numbers: &[usize]) {
        if let Some(stickers) = &mut self.stickers {
            for number in numbers {
                stickers.armed.remove(number);
            }
        }
    }

    pub fn break_on_stickers(&mut self, on: bool) {
        self.stickers.get_or_insert_default().breaking = on;
    }

    pub fn breaks_on_stickers(&self) -> bool {
        self.stickers.as_ref().is_some_and(|stickers| stickers.breaking)
    }

    pub fn sticker_counts(&mut self) -> Vec<StickerCount> {
        self.flush_trace();
        let Some(stickers) = &self.stickers else { return Vec::new() };
        let mut counts: Vec<StickerCount> =
            stickers.armed.iter().map(|&sticker| StickerCount { sticker, count: 0, newest: None }).collect();
        counts.sort_unstable_by_key(|count| count.sticker);
        for (at, recording) in stickers.recordings.iter().enumerate() {
            if let Ok(found) = counts.binary_search_by_key(&recording.sticker, |count| count.sticker) {
                counts[found].count += 1;
                counts[found].newest = Some((at, self.recorded(recording)));
            }
        }
        counts
    }

    pub fn recording_count(&mut self) -> usize {
        self.flush_trace();
        self.stickers.as_ref().map_or(0, |stickers| stickers.recordings.len())
    }

    pub fn recording_stopped(&mut self) -> bool {
        self.flush_trace();
        self.stickers.as_ref().is_some_and(|stickers| stickers.started >= RECORDED)
    }

    pub fn recordings(&mut self, from: usize, count: usize) -> Vec<StickerRecording> {
        self.flush_trace();
        let Some(stickers) = &self.stickers else { return Vec::new() };
        let recordings = stickers.recordings.iter().skip(from).take(count);
        recordings
            .map(|recording| StickerRecording { sticker: recording.sticker, recorded: self.recorded(recording) })
            .collect()
    }

    pub fn recording_value(&mut self, recording: usize) -> Option<HostValue> {
        self.flush_trace();
        let recording = self.stickers.as_ref()?.recordings.get(recording)?;
        let value = recording.value.clone()?;
        Some(self.given_in(value, recording.source))
    }

    pub fn clear_recordings(&mut self) {
        self.flush_trace();
        let running = self.running_forms();
        if let Some(stickers) = &mut self.stickers {
            stickers.recordings = Vec::new();
            stickers.started = running;
        }
    }

    pub(crate) fn take_reached(&mut self) -> Option<usize> {
        self.stickers.as_mut()?.reached.take()
    }

    pub(crate) fn sticker_at(&self, form: &Value) -> Option<usize> {
        self.sticking.as_ref().and_then(|sticking| sticking.at(form))
    }

    pub(crate) fn arm_wrapped(&mut self) {
        let Some(sticking) = &mut self.sticking else { return };
        let wrapped = mem::take(&mut sticking.wrapped);
        self.stickers.get_or_insert_default().armed.extend(wrapped.iter().copied());
        sticking.armed.extend(wrapped);
    }

    pub(crate) fn start_sticking(&mut self) -> Option<(Places, Option<Box<Sticking>>)> {
        let places = self.stickers.as_mut()?.placed.take()?;
        Some((places, self.sticking.replace(Box::default())))
    }

    pub(crate) fn end_sticking(&mut self, outer: Option<Box<Sticking>>) {
        let ended = mem::replace(&mut self.sticking, outer);
        if let (Some(ended), Some(stickers)) = (ended, &mut self.stickers) {
            stickers.newly = ended.armed;
        }
    }

    pub(crate) fn record_closed(&mut self, sticker: usize, source: u32, value: Option<Value>) {
        if let Some(stickers) = &mut self.stickers {
            stickers.recordings.push(Recording { sticker, source, value });
        }
    }

    pub(crate) fn reach(&mut self, sticker: usize, tail: bool, source: u32) -> Result<(), Error> {
        let debugging = self.debugging.as_ref().is_some_and(|debugging| debugging.on());
        let (recording, breaks) = match &mut self.stickers {
            Some(stickers) if stickers.armed.contains(&sticker) => {
                let recording = stickers.started < RECORDED;
                stickers.started += usize::from(recording);
                let breaks = stickers.breaking && debugging;
                if breaks {
                    stickers.reached = Some(sticker);
                }
                (recording, breaks)
            }
            _ => (false, false),
        };
        let m = &mut self.machine;
        if recording || !tail {
            let opened = Opened::Form { sticker: recording.then_some(sticker), source, tail };
            m.opened.push(Open { depth: m.waiting.len(), opened });
            m.rewatch();
        }
        if breaks {
            self.machine.resume = Some(Resume::At(self.machine.current.pc));
            return Err(self.fail(Fault::StickerReached(sticker)));
        }
        Ok(())
    }

    fn running_forms(&self) -> usize {
        let levels = self.debugging.iter().flat_map(|debugging| debugging.machines());
        let running = |machine: &Machine| {
            let open =
                machine.opened.iter().filter(|open| matches!(open.opened, Opened::Form { sticker: Some(_), .. }));
            open.count()
        };
        running(&self.machine) + levels.map(running).sum::<usize>()
    }

    fn recorded(&self, recording: &Recording) -> Recorded {
        let _viewing = Viewing::new(Some(self.view(recording.source)));
        recording.value.as_ref().map_or(Recorded::Left, |value| Recorded::Value(brief(value)))
    }
}
