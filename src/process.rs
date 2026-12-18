use std::ffi::OsString;
use std::fmt;
use std::io;
use std::iter;
use std::mem;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crate::buffer::{Buffer, unended};
use crate::builtins::truth;
use crate::calls::{self, Child, Pipe, Started};
use crate::encodings::text;
use crate::error::Fault;
use crate::grants::Reach;
use crate::layout::{Counted, Heap, Kind, Lent, Maybe, RefMut};
use crate::made::{Made, made};
use crate::outside::{named, path_of, shown};
use crate::printer::culprit;
use crate::stepping::{self, items};
use crate::system;
use crate::table::Table;
use crate::value::{Symbol, Symbols, Value};
use crate::writing::{Data, data_of};

const POLL: Duration = Duration::from_millis(10);

pub(crate) type Say<'a> = dyn FnMut(&str) -> Result<(), Fault> + 'a;

#[derive(Clone, Copy)]
#[repr(u8)]
pub(crate) enum Program {
    Run,
    Start,
    Line,
    Write,
    Wait,
    Kill,
    Environment,
    Granted,
}

impl Program {
    pub(crate) fn arity(self) -> (usize, Option<usize>) {
        match self {
            Self::Run | Self::Start => (4, Some(4)),
            Self::Line | Self::Write => (2, Some(2)),
            Self::Wait | Self::Kill => (1, Some(1)),
            Self::Environment | Self::Granted => (0, Some(0)),
        }
    }
}

#[repr(C)]
pub struct Process {
    id: u32,
    open: Lent<Maybe<Running>>,
    relay: Lent<Maybe<Relay>>,
}

impl Heap for Process {
    const KIND: Kind = Kind::Process;
    const BYTES: bool = true;
    const TEXT: bool = true;
    type Part = ();
}

#[repr(C)]
struct Running {
    child: Child,
    input: Input,
    output: Output,
    errors: Reader,
    source: Option<Counted<Process>>,
}

#[repr(u8)]
enum Input {
    Open(Writer),
    Ending(Writer),
    Broken,
    Ended,
}

#[repr(C)]
struct Writer {
    pipe: Pipe,
    owed: Buffer,
}

#[repr(u8)]
enum Output {
    Unread(Pipe),
    Reading(Reader),
    Piped,
}

#[repr(C)]
struct Reader {
    pipe: Maybe<Pipe>,
    kept: Buffer,
}

#[repr(C)]
struct Relay {
    from: Maybe<Pipe>,
    into: Writer,
}

enum Feed<'a> {
    Script,
    Data(Data<'a>),
    Source(Counted<Process>),
}

impl fmt::Display for Counted<Process> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let closed = if self.open.try_borrow().is_some_and(|open| open.get().is_none()) { "closed " } else { "" };
        write!(f, "#[{closed}process {} {}]", self.id, Self::spelling(self))
    }
}

pub(crate) fn compute(
    program: Program,
    name: &Symbol,
    arguments: &[Value],
    symbols: &mut Symbols,
    stop: &AtomicBool,
    reach: &Reach,
    say: &mut Say<'_>,
) -> Result<Value, Fault> {
    match (program, arguments) {
        (Program::Run, [command, input, directory, environment]) => {
            let process = start(command, input, directory, environment, reach)?;
            let (status, output) = finished(&process, stop, say)?;
            if status != 0 {
                return Err(Fault::ExitedWith(Counted::spelling(&process).to_owned(), status));
            }
            text(output)
        }
        (Program::Start, [command, input, directory, environment]) => {
            let started = start(command, input, directory, environment, reach)?;
            made(Made::Process);
            Ok(Value::Process(started))
        }
        (Program::Line, [process, end]) => line(process, end, stop, say),
        (Program::Write, [process, data]) => write(process, data, stop, say).map(|()| data.clone()),
        (Program::Wait, [process]) => {
            drop(running(process)?);
            let (status, output) = finished(process_of(process)?, stop, say)?;
            let mut table = Table::sized(2);
            table.insert(Value::Keyword(symbols.keyword("status")), Value::Integer(status))?;
            table.insert(Value::Keyword(symbols.keyword("output")), text(output)?)?;
            Ok(Value::table(table))
        }
        (Program::Kill, [process]) => {
            drop(process_of(process)?.open.borrow_mut().take());
            Ok(Value::Empty)
        }
        (Program::Environment, []) if reach.programs().is_err() => Ok(Value::table(Table::sized(0))),
        (Program::Environment, []) => environment(),
        (Program::Granted, []) => Ok(truth(reach.programs().is_ok())),
        _ => Err(Fault::ArgumentCount(culprit(name))),
    }
}

fn start(
    command: &Value,
    input: &Value,
    directory: &Value,
    environment: &Value,
    reach: &Reach,
) -> Result<Counted<Process>, Fault> {
    let mut words = words(command)?;
    let directory = match directory {
        Value::False => None,
        given => Some(path_of(given)?.into_owned()),
    };
    let variables = match environment {
        Value::False => None,
        Value::Table(stamp, table) => Some(variables(&table.at(*stamp))?),
        other => return Err(Fault::NotA(culprit(":table"), culprit(other))),
    };
    let feed = match input {
        Value::False => Feed::Script,
        Value::Process(source) => Feed::Source(Counted::clone(source)),
        other => match data_of(other) {
            Ok(held) => Feed::Data(held),
            Err(_) => return Err(Fault::NotA(culprit(":string, (vector :uint8) or :process"), culprit(other))),
        },
    };
    let program = shown(Path::new(&words[0]));
    let cannot = |error| Fault::Program(format!("cannot run {program}"), error);
    reach.programs().map_err(cannot)?;
    let directory = directory.map(|directory| calls::absolute(&directory)).transpose().map_err(cannot)?;
    if let Some(located) = directory.as_deref().and_then(|directory| located(&words[0], directory)) {
        words[0] = located.into_os_string();
    }
    let fed = match &feed {
        Feed::Source(source) => Some(piped(source, input)?),
        _ => None,
    };
    let start = calls::Program { words: &words, directory: directory.as_deref(), variables, input: fed.as_ref() };
    let Started { child, input, output, errors } = match calls::start(start) {
        Ok(started) => started,
        Err(error) => {
            if let (Feed::Source(source), Some(unread)) = (&feed, fed) {
                source.open.borrow_mut().get_mut().expect("a process piped from is open").output =
                    Output::Unread(unread);
            }
            return Err(cannot(error));
        }
    };
    let (input, source) = match (feed, input) {
        (Feed::Script, Some(into)) => (Input::Open(Writer::of(into)), None),
        (Feed::Data(data), Some(into)) => {
            let mut writer = Writer::of(into);
            writer.owe(&data);
            let mut given = Input::Open(writer);
            given.end();
            drop(given.serve());
            (given, None)
        }
        (Feed::Source(source), into) => {
            *source.relay.borrow_mut() =
                fed.zip(into).map(|(from, into)| Relay { from: Maybe::Just(from), into: Writer::of(into) }).into();
            (Input::Ended, Some(source))
        }
        (_, None) => unreachable!("a program fed by no process has an input of its own"),
    };
    let running = Running { child, input, output: Output::Unread(output), errors: Reader::of(errors), source };
    let process =
        Process { id: running.child.id(), open: Lent::new(Maybe::Just(running)), relay: Lent::new(Maybe::Nothing) };
    Ok(Counted::made(process, [], program.as_bytes()))
}

fn words(command: &Value) -> Result<Vec<OsString>, Fault> {
    if !command.is_list() {
        return Err(Fault::NotA(culprit(":list"), culprit(command)));
    }
    let words: Vec<OsString> = items(command).map(|word| unbroken(word?)).collect::<Result<_, _>>()?;
    if words.is_empty() {
        return Err(Fault::NoProgram);
    }
    Ok(words)
}

fn unbroken(value: &Value) -> Result<OsString, Fault> {
    let word = path_of(value)?.into_owned().into_os_string();
    if system::units(&word).contains(&0) {
        return Err(Fault::HoldsNul(culprit(value)));
    }
    Ok(word)
}

fn located(program: &OsString, directory: &Path) -> Option<PathBuf> {
    let separated = system::units(program).into_iter().any(system::separates);
    (separated && Path::new(program).is_relative()).then(|| directory.join(program))
}

fn variables(table: &Table) -> Result<Vec<(OsString, OsString)>, Fault> {
    stepping::entries(table)
        .map(|entry| {
            let (name, value) = entry?;
            let Some(text) = name.as_text() else { return Err(Fault::NotA(culprit(":string"), culprit(name))) };
            let mut after = text.chars();
            if after.next().is_none() || after.as_str().contains('=') {
                return Err(Fault::NotAVariableName(culprit(name)));
            }
            Ok((unbroken(name)?, unbroken(value)?))
        })
        .collect()
}

fn piped(source: &Process, value: &Value) -> Result<Pipe, Fault> {
    let mut open = source.open.borrow_mut();
    let Some(running) = open.get_mut() else { return Err(Fault::Closed(culprit(value))) };
    match mem::replace(&mut running.output, Output::Piped) {
        Output::Unread(output) => Ok(output),
        Output::Piped => Err(Fault::OutputPiped(culprit(value))),
        reading @ Output::Reading(_) => {
            running.output = reading;
            Err(Fault::OutputRead(culprit(value)))
        }
    }
}

fn process_of(value: &Value) -> Result<&Counted<Process>, Fault> {
    match value {
        Value::Process(process) => Ok(process),
        other => Err(Fault::NotA(culprit(":process"), culprit(other))),
    }
}

fn running(value: &Value) -> Result<RefMut<'_, Running>, Fault> {
    let open = process_of(value)?.open.borrow_mut();
    RefMut::filter_map(open, Maybe::get_mut).map_err(|_| Fault::Closed(culprit(value)))
}

fn stopped(stop: &AtomicBool) -> Result<(), Fault> {
    if stop.swap(false, Ordering::Relaxed) { Err(Fault::Stopped) } else { Ok(()) }
}

fn round(
    process: &Counted<Process>,
    running: &mut Running,
    reading: bool,
    within: Duration,
    stop: &AtomicBool,
    say: &mut Say<'_>,
) -> Result<io::Result<()>, Fault> {
    let feeders: Vec<Counted<Process>> =
        iter::successors(running.source.clone(), |feeder| feeder.open.borrow().get()?.source.clone()).collect();
    let mut fed: Vec<RefMut<'_, Running>> =
        feeders.iter().filter_map(|feeder| RefMut::filter_map(feeder.open.borrow_mut(), Maybe::get_mut).ok()).collect();
    let mut relays: Vec<RefMut<'_, Maybe<Relay>>> =
        iter::once(process).chain(&feeders).map(|each| each.relay.borrow_mut()).collect();
    let relaying = relays.iter().filter_map(|relay| {
        let Relay { from, into } = relay.get()?;
        if into.owed.is_empty() { from.get() } else { into.waiting() }
    });
    let pipes: Vec<&Pipe> =
        running.pipes(reading).chain(fed.iter().flat_map(|feeder| feeder.pipes(false))).chain(relaying).collect();
    let waited = Pipe::wait(&pipes, within);
    let served = running.serve(reading);
    for relay in &mut relays {
        let ended = relay.get_mut().is_some_and(|Relay { from, into }| {
            let moved = if into.owed.is_empty() { read(from, &mut into.owed) } else { into.serve() };
            moved.is_err() || (from.get().is_none() && into.owed.is_empty())
        });
        if ended {
            relay.take();
        }
    }
    running.errors.forward(say)?;
    for feeder in &mut fed {
        drop(feeder.serve(false));
        feeder.errors.forward(say)?;
    }
    stopped(stop)?;
    Ok(waited.and(served))
}

fn finished(process: &Counted<Process>, stop: &AtomicBool, say: &mut Say<'_>) -> Result<(i64, Vec<u8>), Fault> {
    let mut open = process.open.borrow_mut();
    let running = open.get_mut().expect("a process is waited for while open");
    running.input.end();
    running.output.begin();
    let failed = |error| cannot_read(process, error);
    let mut pause = Duration::from_micros(100);
    let status = loop {
        let drained = running.errors.pipe.get().is_none()
            && running.output.reader().is_none_or(|reader| reader.pipe.get().is_none());
        if drained && let Some(status) = running.child.status().map_err(failed)? {
            break status;
        }
        round(process, running, true, if drained { pause } else { POLL }, stop, say)?.map_err(failed)?;
        if drained {
            pause = (pause * 2).min(POLL);
        }
    };
    let rest = running.output.reader().map(|reader| reader.kept.rest()).unwrap_or_default();
    open.take();
    Ok((status, rest))
}

fn cannot_read(process: &Counted<Process>, error: io::Error) -> Fault {
    Fault::Program(format!("cannot read {process}"), error)
}

fn line(value: &Value, end: &Value, stop: &AtomicBool, say: &mut Say<'_>) -> Result<Value, Fault> {
    let mut running = running(value)?;
    running.output.begin();
    loop {
        let Some(reader) = running.output.reader() else { return Err(Fault::OutputPiped(culprit(value))) };
        if let Some(end) = reader.kept.line(usize::MAX, |_| true) {
            return text(unended(reader.kept.take(end)));
        }
        if reader.pipe.get().is_none() {
            let rest = reader.kept.rest();
            return if rest.is_empty() { Ok(end.clone()) } else { text(rest) };
        }
        let read = round(process_of(value)?, &mut running, true, POLL, stop, say)?;
        read.map_err(|error| Fault::Program(format!("cannot read {}", culprit(value)), error))?;
    }
}

fn write(value: &Value, data: &Value, stop: &AtomicBool, say: &mut Say<'_>) -> Result<(), Fault> {
    let held = data_of(data)?;
    let failed = |error| Fault::Program(format!("cannot write to {}", culprit(value)), error);
    let mut running = running(value)?;
    match &mut running.input {
        Input::Open(writer) => writer.owe(&held),
        Input::Broken => return Err(failed(io::ErrorKind::BrokenPipe.into())),
        Input::Ending(_) | Input::Ended => return Err(Fault::InputGiven(culprit(value))),
    }
    while running.input.writer().is_some_and(|writer| !writer.owed.is_empty()) {
        round(process_of(value)?, &mut running, false, POLL, stop, say)?.map_err(failed)?;
    }
    Ok(())
}

impl Running {
    fn pipes(&self, reading: bool) -> impl Iterator<Item = &Pipe> {
        let output = match &self.output {
            Output::Reading(reader) if reading => reader.pipe.get(),
            _ => None,
        };
        self.input.writer().and_then(Writer::waiting).into_iter().chain(output).chain(self.errors.pipe.get())
    }

    fn serve(&mut self, reading: bool) -> io::Result<()> {
        let wrote = self.input.serve();
        let took = match &mut self.output {
            Output::Reading(reader) if reading => reader.serve(),
            _ => Ok(()),
        };
        drop(self.errors.serve());
        if reading { took } else { wrote }
    }
}

impl Input {
    fn writer(&self) -> Option<&Writer> {
        match self {
            Self::Open(writer) | Self::Ending(writer) => Some(writer),
            Self::Broken | Self::Ended => None,
        }
    }

    fn end(&mut self) {
        *self = match mem::replace(self, Self::Ended) {
            Self::Open(writer) | Self::Ending(writer) if !writer.owed.is_empty() => Self::Ending(writer),
            _ => Self::Ended,
        };
    }

    fn serve(&mut self) -> io::Result<()> {
        match self {
            Self::Open(writer) => {
                let served = writer.serve();
                if served.is_err() {
                    *self = Self::Broken;
                }
                served
            }
            Self::Ending(writer) => {
                if writer.serve().is_err() || writer.owed.is_empty() {
                    *self = Self::Ended;
                }
                Ok(())
            }
            Self::Broken | Self::Ended => Ok(()),
        }
    }
}

impl Writer {
    fn of(pipe: Pipe) -> Self {
        Self { pipe, owed: Buffer::new() }
    }

    fn owe(&mut self, data: &Data<'_>) {
        for piece in data.pieces() {
            self.owed.add(piece);
        }
    }

    fn waiting(&self) -> Option<&Pipe> {
        (!self.owed.is_empty()).then_some(&self.pipe)
    }

    fn serve(&mut self) -> io::Result<()> {
        if !self.owed.is_empty()
            && let Some(written) = self.pipe.write(&self.owed)
        {
            self.owed.pass(written?);
        }
        Ok(())
    }
}

impl Output {
    fn begin(&mut self) {
        if let Self::Unread(_) = self {
            let Self::Unread(from) = mem::replace(self, Self::Piped) else { unreachable!("the output is unread") };
            *self = Self::Reading(Reader::of(from));
        }
    }

    fn reader(&mut self) -> Option<&mut Reader> {
        match self {
            Self::Reading(reader) => Some(reader),
            _ => None,
        }
    }
}

impl Reader {
    fn of(pipe: Pipe) -> Self {
        Self { pipe: Maybe::Just(pipe), kept: Buffer::new() }
    }

    fn serve(&mut self) -> io::Result<()> {
        read(&mut self.pipe, &mut self.kept)
    }

    fn forward(&mut self, say: &mut Say<'_>) -> Result<(), Fault> {
        let text = decoded(&mut self.kept, self.pipe.get().is_none());
        if text.is_empty() { Ok(()) } else { say(&text) }
    }
}

fn read(from: &mut Maybe<Pipe>, into: &mut Buffer) -> io::Result<()> {
    let Some(pipe) = from.get_mut() else { return Ok(()) };
    match pipe.read(into) {
        Some(Ok(0)) => *from = Maybe::Nothing,
        Some(Err(error)) => {
            *from = Maybe::Nothing;
            return Err(error);
        }
        Some(Ok(_)) | None => {}
    }
    Ok(())
}

fn decoded(bytes: &mut Buffer, ended: bool) -> String {
    let mut text = String::new();
    let mut rest: &[u8] = bytes;
    loop {
        match str::from_utf8(rest) {
            Ok(valid) => {
                text.push_str(valid);
                rest = &[];
                break;
            }
            Err(error) => {
                let (valid, after) = rest.split_at(error.valid_up_to());
                text.push_str(str::from_utf8(valid).expect("the bytes are valid up to here"));
                match error.error_len() {
                    Some(length) => {
                        text.push(char::REPLACEMENT_CHARACTER);
                        rest = &after[length..];
                    }
                    None if ended => {
                        text.push(char::REPLACEMENT_CHARACTER);
                        rest = &[];
                        break;
                    }
                    None => {
                        rest = after;
                        break;
                    }
                }
            }
        }
    }
    bytes.pass(bytes.len() - rest.len());
    text
}

fn environment() -> Result<Value, Fault> {
    let mut table = Table::sized(0);
    for (name, value) in calls::environment() {
        let Some(name) = system::text(&system::units(&name)) else { continue };
        let name = if cfg!(windows) { name.to_uppercase() } else { name };
        table.insert(Value::string(name), named(&system::units(&value)))?;
    }
    Ok(Value::table(table))
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicBool;
    use std::thread;
    use std::time::Duration;

    use super::{Process, Reach, Value, finished, start};
    use crate::grants::Grants;
    use crate::layout::Counted;

    fn sorting(input: &Value) -> Counted<Process> {
        let mut reach = Reach::new();
        reach.set(&Grants::everything());
        start(&Value::list(&[Value::string("sort")]), input, &Value::False, &Value::False, &reach).unwrap()
    }

    #[test]
    fn a_process_holds_its_programs_name_inline_after_its_fields() {
        let process = sorting(&Value::string(""));
        let after = Counted::as_ptr(&process).addr() + size_of::<Process>();
        assert_eq!((Counted::spelling(&process), Counted::bytes(&process).as_ptr().addr()), ("sort", after));
    }

    #[test]
    fn output_a_feeder_wrote_reaches_the_program_it_feeds_whether_the_feeder_is_waited_for_or_killed() {
        let stop = AtomicBool::new(false);
        let sorted = if cfg!(windows) { &b"apple\r\nbanana\r\n"[..] } else { b"apple\nbanana\n" };
        let endings: [fn(&Counted<Process>, &AtomicBool); 2] = [
            |feeder, stop| drop(finished(feeder, stop, &mut |_| Ok(())).unwrap()),
            |feeder, _| drop(feeder.open.borrow_mut().take()),
        ];
        for end in endings {
            let feeder = sorting(&Value::string("banana\napple\n"));
            let fed = sorting(&Value::Process(Counted::clone(&feeder)));
            while feeder.open.borrow_mut().get_mut().unwrap().child.status().unwrap().is_none() {
                thread::sleep(Duration::from_millis(1));
            }
            end(&feeder, &stop);
            assert_eq!(finished(&fed, &stop, &mut |_| Ok(())).unwrap(), (0, sorted.to_vec()));
        }
    }
}
