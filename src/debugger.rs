use std::fmt::Write as _;
use std::mem;
use std::rc::Rc;

use crate::analyzer::IGNORED;
use crate::code::{Code, Storage, Upvalue, read_cell};
use crate::error::{Error, ErrorKind, Fault, HOST_CALL, PROMPT, TOP_LEVEL, home};
use crate::files::Tracked;
use crate::host::Origin;
use crate::inspect::{brief, briefly};
use crate::layout::Counted;
use crate::printer::{Viewing, culprit};
use crate::value::{Symbol, Value};
use crate::vm::{Frame, Leaving, Machine, Pending, Resume, Target, function_named};
use crate::{HostValue, Interpreter};

const NOT_STOPPED: &str = "a level is stopped while its debugger runs";

pub(crate) type Debugger = Rc<dyn Fn(&mut Interpreter, usize) -> Restart>;

pub enum Restart {
    Abort,
    Continue,
    Use(HostValue),
    Retry,
    RetryFrame(usize),
    Return(usize, HostValue),
}

pub struct DebugFrame {
    pub call: String,
    pub place: Origin,
    pub retries: bool,
}

pub struct DebugVariable {
    pub name: String,
    pub text: String,
    pub value: Option<HostValue>,
}

pub(crate) struct Debugging {
    debugger: Debugger,
    on: bool,
    levels: Vec<Level>,
    scope: Vec<(Symbol, Option<Value>)>,
}

impl Debugging {
    pub(crate) fn on(&self) -> bool {
        self.on
    }

    pub(crate) fn machines(&self) -> impl Iterator<Item = &Machine> {
        self.levels.iter().map(|level| &level.machine)
    }
}

struct Level {
    machine: Machine,
    error: Error,
    sticker: Option<usize>,
    resume: Option<Resume>,
    frames: Vec<Stopped>,
    entering: bool,
    tracked: Vec<Tracked>,
}

struct Stopped {
    depth: usize,
    entry: bool,
    shown: DebugFrame,
}

impl Interpreter {
    pub fn debug(&mut self, debugger: impl Fn(&mut Self, usize) -> Restart + 'static) {
        let debugger: Debugger = Rc::new(debugger);
        self.debugging = Some(Box::new(Debugging { debugger, on: true, levels: Vec::new(), scope: Vec::new() }));
        self.watch_calls();
    }

    pub fn set_debugging(&mut self, on: bool) {
        if let Some(debugging) = &mut self.debugging {
            debugging.on = on;
            self.watch_calls();
        }
    }

    pub fn debug_levels(&self) -> usize {
        self.debugging.as_ref().map_or(0, |debugging| debugging.levels.len())
    }

    pub fn debug_error(&self, level: usize) -> Option<&Error> {
        Some(&self.level(level)?.error)
    }

    pub fn debug_sticker(&self, level: usize) -> Option<usize> {
        self.level(level)?.sticker
    }

    pub fn debug_frames(&self, level: usize) -> Option<impl ExactSizeIterator<Item = &DebugFrame>> {
        Some(self.level(level)?.frames.iter().map(|frame| &frame.shown))
    }

    pub fn debug_restarts(&self, level: usize) -> Option<Vec<(&'static str, String)>> {
        let stopped = self.level(level)?;
        let back =
            if level == 1 { "Return to the top level".to_owned() } else { format!("Return to level {}", level - 1) };
        let mut restarts = vec![("abort", back)];
        match stopped.resume {
            Some(Resume::Enter(..) | Resume::At(_)) => restarts.push(("continue", "Continue from the stop".to_owned())),
            Some(Resume::Call { global, .. }) => {
                let named = self.named_in(stopped, &self.operators.names[global]);
                restarts.push(("use", format!("Call another function in place of {named}")));
                restarts.push(("retry", format!("Call {named} again")));
            }
            None => {}
        }
        Some(restarts)
    }

    pub fn debug_variables(&self, level: usize, frame: usize) -> Option<Vec<DebugVariable>> {
        let stopped = self.level(level)?;
        let shown = stopped.frames.get(frame)?;
        let source = source_of(&stopped.machine.frame_at(shown.depth).code);
        let _viewing = Viewing::new(Some(self.view(source)));
        let variables = variables(&stopped.machine, shown.depth).into_iter().map(|(name, value)| DebugVariable {
            name: Value::Symbol(name).to_string(),
            text: value.as_ref().map_or_else(|| "gone".to_owned(), brief),
            value: value.map(|value| self.given_in(value, source)),
        });
        Some(variables.collect())
    }

    pub fn debug_error_value(&mut self, level: usize) -> Option<HostValue> {
        let placeholder = Fault::NotStopped(level).at(HOST_CALL);
        let debugging = self.debugging.as_mut()?;
        let error = mem::replace(&mut debugging.levels.get_mut(level.checked_sub(1)?)?.error, placeholder);
        let value = self.error_value(&error);
        if let Some(stopped) = self.debugging.as_mut().and_then(|debugging| debugging.levels.get_mut(level - 1)) {
            stopped.error = error;
        }
        Some(value)
    }

    pub fn run_in_frame(&mut self, level: usize, frame: usize, text: &str) -> Result<HostValue, Error> {
        let stopped = self.level(level).ok_or_else(|| self.not_stopped(level))?;
        let shown = stopped.frames.get(frame).ok_or_else(|| self.not_stopped(level))?;
        let code = &stopped.machine.frame_at(shown.depth).code;
        let source = source_of(code);
        if code.in_core() {
            let name = &self.modules[home(source)].name;
            return Err(Fault::ReservedModule(culprit(&**name)).at(HOST_CALL).placed(&self.paths));
        }
        let scope = variables(&stopped.machine, shown.depth);
        let debugging = self.debugging.as_mut().expect(NOT_STOPPED);
        let outer = mem::replace(&mut debugging.scope, scope);
        self.begin();
        let ran = self.load_source(home(source) as u32 | PROMPT, text, false);
        self.debugging.as_mut().expect(NOT_STOPPED).scope = outer;
        ran.map(|value| self.given_in(value, source))
    }

    pub(crate) fn frame_variable(&self, name: &Symbol) -> Option<&Option<Value>> {
        let scope = &self.debugging.as_ref()?.scope;
        scope.iter().rev().find(|(bound, _)| bound == name).map(|(_, value)| value)
    }

    pub(crate) fn unbound(&self, name: &Symbol) -> Fault {
        match self.frame_variable(name) {
            Some(None) => Fault::ValueGone(culprit(name)),
            _ => Fault::UndefinedVariable(culprit(name)),
        }
    }

    fn level(&self, level: usize) -> Option<&Level> {
        self.debugging.as_ref()?.levels.get(level.checked_sub(1)?)
    }

    fn not_stopped(&self, level: usize) -> Error {
        Fault::NotStopped(level).at(HOST_CALL).placed(&self.paths)
    }

    fn named_in(&self, stopped: &Level, name: &Symbol) -> String {
        let source = stopped
            .frames
            .first()
            .map_or(self.prompt_source(), |frame| source_of(&stopped.machine.frame_at(frame.depth).code));
        let _viewing = Viewing::new(Some(self.view(source)));
        culprit(name).to_string()
    }

    pub(crate) fn stops(&self, error: &Error) -> bool {
        let Some(debugging) = &self.debugging else { return false };
        let caught = self.machine.catches.iter().any(|catch| catch.tag.is_none() && catch.region.is_none());
        debugging.on
            && !error.debugged
            && error.exit_status().is_none()
            && (error.kind() == ErrorKind::Stopped || !caught)
    }

    pub(crate) fn stop_at(&mut self, error: Error, resume: Option<Resume>) -> Result<(), Error> {
        let error = error.placed(&self.paths);
        self.flush_trace();
        let sticker = self.take_reached();
        let frames = self.stopped_frames(&error);
        let (machine, entering, tracked) = (mem::take(&mut self.machine), self.entering, self.tracked());
        self.carried.get_mut().pin(error.held());
        let debugging = self.debugging.as_mut().expect("only a debugger stops");
        debugging.levels.push(Level { machine, error, sticker, resume, frames, entering, tracked });
        let (level, debugger) = (debugging.levels.len(), Rc::clone(&debugging.debugger));
        let restart = debugger(self, level);
        let debugging = self.debugging.as_mut().expect("only a debugger stops");
        let Level { machine, error, resume, frames, entering, tracked, .. } =
            debugging.levels.pop().expect(NOT_STOPPED);
        (self.machine, self.entering) = (machine, entering);
        self.profile_begin();
        self.track(tracked);
        self.carried.get_mut().unpin(error.held());
        self.restart(restart, error, resume, &frames)
    }

    fn restart(
        &mut self,
        restart: Restart,
        error: Error,
        resume: Option<Resume>,
        frames: &[Stopped],
    ) -> Result<(), Error> {
        let leaving = match (restart, resume) {
            (Restart::Continue, Some(Resume::Enter(code, env, count, tail))) => {
                self.carried.get_mut().release(error.held());
                return self.enter(code, env, count, tail);
            }
            (Restart::Continue, Some(Resume::At(pc))) => {
                self.carried.get_mut().release(error.held());
                self.machine.current.pc = pc;
                return Ok(());
            }
            (Restart::Use(function), Some(Resume::Call { count, tail, .. })) => {
                self.carried.get_mut().release(error.held());
                let function = self.taken(&function)?;
                let target = self.resolve(&function)?;
                return self.enter_target(target, count, tail);
            }
            (Restart::Retry, Some(Resume::Call { global, count, tail, sited })) => {
                self.carried.get_mut().release(error.held());
                return self.call_operator(global, count, tail, sited);
            }
            (Restart::RetryFrame(frame), _) if frames.get(frame).is_some_and(|frame| frame.shown.retries) => {
                let frame = &frames[frame];
                (frame.depth, self.retried(frame))
            }
            (Restart::Return(frame, value), _) if frame < frames.len() => match self.taken(&value) {
                Ok(value) => (frames[frame].depth, Leaving::Return(value)),
                Err(_) => return Err(error.marked_debugged()),
            },
            _ => return Err(error.marked_debugged()),
        };
        self.carried.get_mut().release(error.held());
        self.leave_frames(leaving.0, leaving.1)
    }

    fn retried(&self, frame: &Stopped) -> Leaving {
        if frame.entry {
            return Leaving::Retry(None, Vec::new());
        }
        let m = &self.machine;
        let held = m.frame_at(frame.depth);
        let kept = m.kept.iter().find(|kept| kept.depth == frame.depth);
        let arguments = kept.and_then(|kept| Some(m.kept_values[kept.start..kept.start + kept.count?].to_vec()));
        let global = match (&held.code.name, held.code.within.get()) {
            (Some(name), None) => self.operators.find(name).and_then(|global| self.reached(global)),
            _ => None,
        };
        let target = global.unwrap_or_else(|| Target::Code(Counted::clone(&held.code), held.env.clone()));
        Leaving::Retry(Some(target), arguments.unwrap_or_default())
    }

    pub(crate) fn leave_frames(&mut self, depth: usize, leaving: Leaving) -> Result<(), Error> {
        if self.machine.profiling {
            self.profile_frame();
        }
        let m = &mut self.machine;
        let regions = m.catches.iter().rposition(|catch| catch.region.is_some() && catch.mark.waiting >= depth);
        if let Some(open) = regions {
            if let Some(Pending::Error(dropped)) = m.deferring(open, Pending::Leave(depth, leaving)) {
                self.carried.get_mut().release(dropped.held());
            }
            return Ok(());
        }
        let first = m.catches.iter().position(|catch| catch.mark.waiting >= depth).unwrap_or(m.catches.len());
        m.catches.truncate(first);
        let used = m.leave_to(depth);
        let base = m.current.base;
        m.stack.clear_above(base, used);
        if !matches!(leaving, Leaving::Retry(None, _)) {
            m.cells.truncate(m.current.cells);
        }
        match leaving {
            Leaving::Return(value) if depth == 0 => {
                self.finished = Some(value);
                Ok(())
            }
            Leaving::Return(value) => {
                m.called_back(Some(&value));
                m.stack.push(value);
                Ok(())
            }
            Leaving::Retry(None, _) => {
                let cells = m.current.cells + m.current.code.cells;
                m.cells.truncate(cells);
                m.cells.resize(cells, None);
                (m.current.pc, m.current.tail_called) = (0, None);
                m.close_open(0, None);
                m.forget(1, None);
                Ok(())
            }
            Leaving::Retry(Some(target), arguments) => {
                let count = arguments.len();
                let tail = depth == 0;
                let owed = if tail {
                    m.forget(0, None);
                    Vec::new()
                } else {
                    let owed = mem::take(&mut m.current.owed);
                    m.called_back(None);
                    owed
                };
                self.machine.stack.extend(arguments);
                self.enter_target(target, count, tail)?;
                if !tail && self.machine.waiting.len() == depth {
                    self.machine.current.owed = owed;
                }
                Ok(())
            }
        }
    }

    fn stopped_frames(&self, error: &Error) -> Vec<Stopped> {
        let m = &self.machine;
        let all = std::iter::once(&m.current).chain(m.waiting.iter().rev());
        let mut frames = Vec::new();
        for (index, frame) in all.enumerate().skip(usize::from(error.called)) {
            let depth = m.waiting.len() - index;
            let place = frame.at();
            let entry = depth == 0 && frame.tail_called.is_none();
            if entry && place == HOST_CALL {
                continue;
            }
            let place = match frame.tail_called {
                _ if self.core_frames || !place.in_core() => place,
                Some(tail) => tail,
                None => continue,
            };
            let arguments = m
                .kept
                .iter()
                .find(|kept| kept.depth == depth)
                .and_then(|kept| kept.count.map(|count| &m.kept_values[kept.start..kept.start + count]));
            let call = if entry { TOP_LEVEL.to_owned() } else { self.called_as(frame, arguments) };
            let retries = entry || arguments.is_some();
            let shown = DebugFrame { call, place: self.origin(place), retries };
            frames.push(Stopped { depth, entry, shown });
        }
        frames
    }

    fn called_as(&self, frame: &Frame, arguments: Option<&[Value]>) -> String {
        let name = function_named(&frame.code);
        let Some(arguments) = arguments else { return name.into_owned() };
        let _viewing = Viewing::new(Some(self.view(source_of(&frame.code))));
        briefly(|brief| {
            write!(brief, "({name}")?;
            for argument in arguments {
                write!(brief, " {argument}")?;
            }
            brief.write_char(')')
        })
    }
}

impl Machine {
    fn leave_to(&mut self, depth: usize) -> usize {
        let mut used = self.current.base + self.current.code.deepest;
        while self.waiting.len() > depth {
            self.current = self.waiting.pop().expect("a frame waits below the one left");
            used = used.max(self.current.base + self.current.code.deepest);
        }
        self.close_open(depth + 1, None);
        self.rewatch();
        let kept = self.kept.iter().find(|kept| kept.depth == depth);
        let (builders, windows) = kept.map_or((0, 0), |kept| (kept.builders, kept.windows));
        self.builders.truncate(builders);
        while self.windows.len() > windows {
            self.end_keys();
        }
        used
    }

    fn called_back(&mut self, returned: Option<&Value>) {
        let caller = self.waiting.pop().expect("a frame below the top level has a caller");
        self.current.resume(caller);
        self.forget(self.waiting.len() + 1, returned);
    }
}

pub(crate) fn source_of(code: &Code) -> u32 {
    code.positions.first().map_or(PROMPT, |at| at.source)
}

fn variables(machine: &Machine, depth: usize) -> Vec<(Symbol, Option<Value>)> {
    let frame = machine.frame_at(depth);
    let code = &frame.code;
    let at = frame.pc.saturating_sub(1);
    let upvalues = frame.env.as_ref().map_or(&[][..], Counted::parts);
    let mut variables: Vec<(Symbol, Option<Value>)> = code
        .captured
        .iter()
        .zip(upvalues)
        .filter_map(|(name, upvalue)| match (name, upvalue) {
            (Some(name), Upvalue::Cell(cell)) => Some((name.clone(), Some(read_cell(cell)))),
            _ => None,
        })
        .collect();
    for variable in code.variables.iter().filter(|variable| variable.start <= at && at < variable.end) {
        let value = match variable.storage {
            Storage::Slot(slot) => match &machine.stack.slots[frame.base + slot] {
                Value::Gone => None,
                value => Some(value.clone()),
            },
            Storage::Cell(cell) => match machine.cells.get(frame.cells + cell) {
                Some(Some(Upvalue::Cell(cell))) => Some(read_cell(cell)),
                _ => None,
            },
        };
        variables.push((variable.name.clone(), value));
    }
    variables.retain(|(name, _)| name.name() != IGNORED);
    variables
}
