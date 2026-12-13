use std::collections::HashMap;
use std::iter;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

use crate::Interpreter;
use crate::code::Code;
use crate::error::{HOST_CALL, Position, TOP_LEVEL, framed};
use crate::hash::ByAddress;
use crate::host::Origin;
use crate::made::{self, Counts, KINDS, NAMES};
use crate::value::Symbol;
use crate::vm::{Frame, Machine, function_named};

const INTERVAL: Duration = Duration::from_millis(1);
const DEEPEST: usize = 1_000;
const PATHS: usize = 100_000;
const ROOT: u32 = 0;
const CUT: &str = "...";
const RUST: &str = "written in Rust";

pub(crate) struct Profile {
    on: bool,
    due: Arc<AtomicBool>,
    ticker: Option<Sender<()>>,
    since: Option<Instant>,
    functions: Vec<Function>,
    codes: HashMap<*const Code, u32, ByAddress>,
    last: Option<(*const Code, u32)>,
    builtins: HashMap<Symbol, u32, ByAddress>,
    cut: Option<u32>,
    nodes: Vec<Node>,
    children: HashMap<usize, u32, ByAddress>,
    stopped: bool,
    time: u64,
    counts: Counts,
}

struct Function {
    name: String,
    at: Option<Position>,
    _code: Option<Rc<Code>>,
    made: [u64; KINDS],
}

#[derive(Clone, Copy)]
struct Stack<'a> {
    waiting: &'a [Frame],
    popped: Option<&'a Frame>,
    current: &'a Frame,
}

impl<'a> Stack<'a> {
    fn of(machine: &'a Machine, popped: Option<&'a Frame>) -> Self {
        Self { waiting: &machine.waiting, popped, current: &machine.current }
    }

    fn len(self) -> usize {
        self.waiting.len() + usize::from(self.popped.is_some()) + 1
    }

    fn frames(self) -> impl Iterator<Item = &'a Frame> {
        self.waiting.iter().chain(self.popped).chain(iter::once(self.current))
    }
}

struct Node {
    parent: u32,
    function: u32,
    weight: u64,
}

enum Owner<'a> {
    Frame,
    Builtin(&'a Symbol),
}

pub struct ProfileReport {
    pub time: Duration,
    pub stopped: bool,
    pub functions: Vec<ProfiledFunction>,
}

pub struct ProfiledFunction {
    pub name: String,
    pub place: Origin,
    pub placed: String,
    pub own: Duration,
    pub total: Duration,
    pub made: Vec<(&'static str, u64)>,
}

impl Profile {
    fn new() -> Self {
        Self {
            on: false,
            due: Arc::default(),
            ticker: None,
            since: None,
            functions: Vec::new(),
            codes: HashMap::default(),
            last: None,
            builtins: HashMap::default(),
            cut: None,
            nodes: vec![Node { parent: ROOT, function: u32::MAX, weight: 0 }],
            children: HashMap::default(),
            stopped: false,
            time: 0,
            counts: made::counts(),
        }
    }

    fn tick(&mut self, on: bool) {
        self.on = on;
        if !on {
            self.ticker = None;
            return;
        }
        if self.ticker.is_some() {
            return;
        }
        let (ticker, stopped) = mpsc::channel::<()>();
        let (began, beginning) = mpsc::channel::<()>();
        let due = Arc::clone(&self.due);
        let spawned = thread::Builder::new().name("ashly profiler".to_owned()).spawn(move || {
            let _ = began.send(());
            while let Err(RecvTimeoutError::Timeout) = stopped.recv_timeout(INTERVAL) {
                due.store(true, Ordering::Relaxed);
            }
        });
        if spawned.is_ok() {
            let _ = beginning.recv();
            self.ticker = Some(ticker);
        }
    }

    fn restart(&mut self) {
        self.since = Some(Instant::now());
        self.due.store(false, Ordering::Relaxed);
        self.counts = made::counts();
    }

    pub(crate) fn leave_out(&mut self, spent: Duration) {
        if let Some(since) = &mut self.since {
            *since += spent;
        }
    }

    fn function(&mut self, name: String, at: Option<Position>, code: Option<Rc<Code>>) -> u32 {
        let index = u32::try_from(self.functions.len()).expect("a profile holds fewer than 2^32 functions");
        self.functions.push(Function { name, at, _code: code, made: [0; KINDS] });
        index
    }

    fn of_code(&mut self, code: &Rc<Code>, entry: bool) -> u32 {
        let held = Rc::as_ptr(code);
        if let Some((last, index)) = self.last
            && last == held
        {
            return index;
        }
        if let Some(&index) = self.codes.get(&held) {
            self.last = Some((held, index));
            return index;
        }
        let (name, at) = if entry {
            (TOP_LEVEL.to_owned(), code.positions.last().copied())
        } else {
            (function_named(code).into_owned(), code.made_at.or_else(|| code.positions.first().copied()))
        };
        let index = self.function(name, at, Some(Rc::clone(code)));
        self.codes.insert(held, index);
        self.last = Some((held, index));
        index
    }

    fn of_builtin(&mut self, name: &Symbol) -> u32 {
        if let Some(&index) = self.builtins.get(name) {
            return index;
        }
        let index = self.function(name.name().to_owned(), None, None);
        self.builtins.insert(name.clone(), index);
        index
    }

    fn of_cut(&mut self) -> u32 {
        if let Some(index) = self.cut {
            return index;
        }
        let index = self.function(CUT.to_owned(), None, None);
        self.cut = Some(index);
        index
    }

    fn child(&mut self, parent: u32, function: u32) -> Option<u32> {
        let key = (parent as usize) << 32 | function as usize;
        if let Some(&child) = self.children.get(&key) {
            return Some(child);
        }
        if self.nodes.len() > PATHS {
            self.stopped = true;
            return None;
        }
        let child = u32::try_from(self.nodes.len()).expect("a profile holds fewer than 2^32 paths");
        self.nodes.push(Node { parent, function, weight: 0 });
        self.children.insert(key, child);
        Some(child)
    }

    fn framed(&mut self, stack: Stack<'_>) -> Option<u32> {
        let skip = stack.len().saturating_sub(DEEPEST);
        let mut node = ROOT;
        if skip > 0 {
            let cut = self.of_cut();
            node = self.child(node, cut)?;
        }
        for (index, frame) in stack.frames().enumerate().skip(skip) {
            let Some(entry) = entered(frame, index == 0) else { continue };
            let function = self.of_code(&frame.code, entry);
            node = self.child(node, function)?;
        }
        Some(node)
    }

    fn sample(&mut self, stack: Stack<'_>, leaf: Option<&Symbol>) {
        self.due.store(false, Ordering::Relaxed);
        let Some(since) = self.since else { return };
        let now = Instant::now();
        self.since = Some(now);
        if self.stopped {
            return;
        }
        let weight = u64::try_from(now.duration_since(since).as_nanos()).unwrap_or(u64::MAX);
        let Some(mut node) = self.framed(stack) else { return };
        if let Some(leaf) = leaf {
            let builtin = self.of_builtin(leaf);
            let Some(child) = self.child(node, builtin) else { return };
            node = child;
        }
        if node != ROOT {
            self.nodes[node as usize].weight += weight;
            self.time += weight;
        }
    }

    fn flush(&mut self, stack: Stack<'_>, owner: &Owner<'_>) {
        let Some(made) = made::since(&mut self.counts) else { return };
        let function = match owner {
            Owner::Frame => {
                let Some(entry) = entered(stack.current, stack.len() == 1) else { return };
                self.of_code(&stack.current.code, entry)
            }
            Owner::Builtin(name) => self.of_builtin(name),
        };
        let counts = &mut self.functions[function as usize].made;
        for (count, made) in counts.iter_mut().zip(made) {
            *count += u64::from(made);
        }
    }

    fn totals(&self) -> (Vec<u64>, Vec<u64>) {
        let count = self.nodes.len();
        let mut inclusive: Vec<u64> = self.nodes.iter().map(|node| node.weight).collect();
        let mut children = vec![Vec::new(); count];
        for index in (1..count).rev() {
            let parent = self.nodes[index].parent as usize;
            inclusive[parent] += inclusive[index];
            children[parent].push(index);
        }
        let (mut own, mut total) = (vec![0; self.functions.len()], vec![0; self.functions.len()]);
        let mut open = vec![0_u32; self.functions.len()];
        let mut stack = vec![(ROOT as usize, true)];
        while let Some((index, entering)) = stack.pop() {
            let function = self.nodes[index].function as usize;
            if index == ROOT as usize {
                stack.extend(children[index].iter().map(|&child| (child, true)));
                continue;
            }
            if !entering {
                open[function] -= 1;
                continue;
            }
            own[function] += self.nodes[index].weight;
            if open[function] == 0 {
                total[function] += inclusive[index];
            }
            open[function] += 1;
            stack.push((index, false));
            stack.extend(children[index].iter().map(|&child| (child, true)));
        }
        (own, total)
    }
}

fn entered(frame: &Frame, bottom: bool) -> Option<bool> {
    let entry = bottom && frame.tail_called.is_none();
    if entry && frame.code.positions.first() == Some(&HOST_CALL) {
        return None;
    }
    Some(entry)
}

fn duration(nanoseconds: u64) -> Duration {
    Duration::from_nanos(nanoseconds)
}

fn written(name: &str) -> String {
    name.replace([';', '\n', '\u{b}', '\u{c}', '\r', '\u{85}', '\u{2028}', '\u{2029}'], " ")
}

impl Interpreter {
    pub fn set_profiling(&mut self, on: bool) {
        if on || self.profile.is_some() {
            self.profile.get_or_insert_with(|| Box::new(Profile::new())).tick(on);
        }
        self.machine.profiling = on;
        self.machine.rewatch();
        self.watch_calls();
    }

    pub fn profiling(&self) -> bool {
        self.profile_on()
    }

    pub(crate) fn profile_on(&self) -> bool {
        self.profile.as_ref().is_some_and(|profile| profile.on)
    }

    pub fn clear_profile(&mut self) {
        if let Some(profile) = &mut self.profile {
            let (on, ticker, due, since) = (profile.on, profile.ticker.take(), Arc::clone(&profile.due), profile.since);
            **profile = Profile { on, due, ticker, since, ..Profile::new() };
        }
    }

    pub fn profile_report(&self) -> ProfileReport {
        let Some(profile) = &self.profile else {
            return ProfileReport { time: Duration::ZERO, stopped: false, functions: Vec::new() };
        };
        let (own, total) = profile.totals();
        let mut functions = Vec::new();
        for (index, function) in profile.functions.iter().enumerate() {
            if profile.cut == Some(index as u32) {
                continue;
            }
            let mut made: Vec<(&'static str, u64)> = function
                .made
                .iter()
                .zip(NAMES)
                .filter(|&(&count, _)| count > 0)
                .map(|(&count, kind)| (kind, count))
                .collect();
            if own[index] == 0 && total[index] == 0 && made.is_empty() {
                continue;
            }
            made.sort_by(|left, right| right.1.cmp(&left.1).then(left.0.cmp(right.0)));
            let (place, placed) = match function.at {
                Some(at) => (self.origin(at), framed(at, &self.paths)),
                None => (Origin::Rust, RUST.to_owned()),
            };
            functions.push(ProfiledFunction {
                name: function.name.clone(),
                place,
                placed,
                own: duration(own[index]),
                total: duration(total[index]),
                made,
            });
        }
        functions.sort_by(|left, right| {
            right.own.cmp(&left.own).then(right.total.cmp(&left.total)).then(left.name.cmp(&right.name))
        });
        ProfileReport { time: duration(profile.time), stopped: profile.stopped, functions }
    }

    pub fn profile_flame(&self) -> String {
        let Some(profile) = &self.profile else { return String::new() };
        let frames: Vec<String> = profile
            .functions
            .iter()
            .map(|function| match function.at {
                Some(at) => written(&format!("{} {}", function.name, framed(at, &self.paths))),
                None => written(&function.name),
            })
            .collect();
        let mut paths: Vec<String> = vec![String::new(); profile.nodes.len()];
        let mut lines = Vec::new();
        for (index, node) in profile.nodes.iter().enumerate().skip(1) {
            let frame = &frames[node.function as usize];
            let path =
                if node.parent == ROOT { frame.clone() } else { format!("{};{frame}", paths[node.parent as usize]) };
            let micros = (node.weight + 500) / 1_000;
            if micros > 0 {
                lines.push(format!("{path} {micros}"));
            }
            paths[index] = path;
        }
        lines.sort();
        let mut flame = String::new();
        for line in lines {
            flame.push_str(&line);
            flame.push('\n');
        }
        flame
    }

    pub(crate) fn profile_begin(&mut self) {
        self.machine.profiling = self.profile_on();
        self.machine.rewatch();
        if self.machine.profiling
            && let Some(profile) = &mut self.profile
        {
            profile.restart();
        }
    }

    pub(crate) fn profile_end(&mut self) {
        if let Some(profile) = &mut self.profile {
            if self.machine.profiling {
                profile.flush(Stack::of(&self.machine, None), &Owner::Frame);
            }
            profile.since = None;
        }
    }

    pub(crate) fn profile_resumed(&mut self) {
        self.machine.profiling = self.profile_on();
        self.machine.rewatch();
        if self.machine.profiling
            && let Some(profile) = &mut self.profile
        {
            profile.restart();
        }
    }

    #[cold]
    #[inline(never)]
    pub(crate) fn profile_returning(&mut self, caller: &Frame) {
        if let Some(profile) = &mut self.profile {
            let stack = Stack::of(&self.machine, Some(caller));
            profile.flush(stack, &Owner::Frame);
            if profile.due.load(Ordering::Relaxed) {
                profile.sample(stack, None);
            }
        }
    }

    #[cold]
    #[inline(never)]
    pub(crate) fn profile_frame(&mut self) {
        if let Some(profile) = &mut self.profile {
            profile.flush(Stack::of(&self.machine, None), &Owner::Frame);
            if profile.due.load(Ordering::Relaxed) {
                profile.sample(Stack::of(&self.machine, None), None);
            }
        }
    }

    #[cold]
    #[inline(never)]
    pub(crate) fn profile_builtin(&mut self, name: &Symbol) {
        if let Some(profile) = &mut self.profile {
            profile.flush(Stack::of(&self.machine, None), &Owner::Builtin(name));
            if profile.due.load(Ordering::Relaxed) {
                profile.sample(Stack::of(&self.machine, None), Some(name));
            }
        }
    }

    #[cold]
    #[inline(never)]
    pub(crate) fn profile_sample(&mut self) {
        if let Some(profile) = &mut self.profile
            && profile.due.load(Ordering::Relaxed)
        {
            profile.sample(Stack::of(&self.machine, None), None);
        }
    }
}
