use std::cell::{RefCell, RefMut};
use std::env;
use std::ffi::OsString;
use std::fmt;
use std::io::{self, Read, Write};
use std::mem;
use std::path::{self, Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, ExitStatus, Stdio};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::thread;
use std::time::Duration;

use crate::buffer::{Buffer, unended};
use crate::builtins::truth;
use crate::error::Fault;
use crate::grants::Reach;
use crate::made::{Made, made};
use crate::outside::{named, path_of, shown};
use crate::printer::culprit;
use crate::stepping::{self, items};
use crate::system;
use crate::table::Table;
use crate::value::{Symbol, Symbols, Value};
use crate::vector::{Element, Item, Vector};
use crate::writing::data_of;

const POLL: Duration = Duration::from_millis(10);
const CHUNK: usize = 65_536;

pub(crate) type Say<'a> = dyn FnMut(&str) -> Result<(), Fault> + 'a;

#[derive(Clone, Copy)]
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

pub struct Process {
    id: u32,
    program: String,
    open: RefCell<Option<Running>>,
}

struct Running {
    child: Child,
    input: Input,
    output: Output,
    errors: Errors,
    _source: Option<Rc<Process>>,
}

enum Input {
    Open(ChildStdin),
    Writing(Writer),
    Given,
    Ended,
}

struct Writer {
    data: Sender<Vec<u8>>,
    done: Receiver<io::Result<()>>,
    owed: usize,
}

enum Output {
    Unread(ChildStdout),
    Reading(Reader),
    Piped,
}

struct Reader {
    chunks: Receiver<io::Result<Vec<u8>>>,
    kept: Buffer,
    ended: bool,
}

struct Errors {
    chunks: Receiver<Vec<u8>>,
    carry: Vec<u8>,
    ended: bool,
}

enum Feed {
    Script,
    Data(Vec<u8>),
    Source(Rc<Process>),
}

impl fmt::Display for Process {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let closed = if self.open.try_borrow().is_ok_and(|open| open.is_none()) { "closed " } else { "" };
        write!(f, "#[{closed}process {} {}]", self.id, self.program)
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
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
                return Err(Fault::ExitedWith(process.program.clone(), status));
            }
            text(output)
        }
        (Program::Start, [command, input, directory, environment]) => {
            let started = start(command, input, directory, environment, reach)?;
            made(Made::Process);
            Ok(Value::Process(Rc::new(started)))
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
) -> Result<Process, Fault> {
    let words = words(command)?;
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
        Value::Process(source) => Feed::Source(Rc::clone(source)),
        other => match data_of(other) {
            Ok(held) => Feed::Data(held.pieces().concat()),
            Err(_) => return Err(Fault::NotA(culprit(":string, (vector :uint8) or :process"), culprit(other))),
        },
    };
    let program = shown(Path::new(&words[0]));
    let cannot = |error| Fault::Program(format!("cannot run {program}"), error);
    reach.programs().map_err(cannot)?;
    let mut command = Command::new(located(&words[0], directory.as_deref()).map_err(cannot)?);
    command.args(&words[1..]).stdout(Stdio::piped()).stderr(Stdio::piped());
    if let Some(directory) = &directory {
        command.current_dir(directory);
    }
    if let Some(variables) = variables {
        command.env_clear().envs(variables);
    }
    match &feed {
        Feed::Source(source) => command.stdin(Stdio::from(piped(source, input)?.map_err(cannot)?)),
        _ => command.stdin(Stdio::piped()),
    };
    let mut child = command.spawn().map_err(cannot)?;
    if let Feed::Source(source) = &feed {
        source.open.borrow_mut().as_mut().expect("a process piped from is open").output = Output::Piped;
    }
    let ended = |child: &mut Child, error| {
        let _ = child.kill();
        let _ = child.wait();
        cannot(error)
    };
    let errors = match Errors::of(child.stderr.take().expect("standard error is piped")) {
        Ok(errors) => errors,
        Err(error) => return Err(ended(&mut child, error)),
    };
    let output = Output::Unread(child.stdout.take().expect("standard output is piped"));
    let (input, source) = match feed {
        Feed::Script => (Input::Open(child.stdin.take().expect("standard input is piped")), None),
        Feed::Data(bytes) => {
            let mut into = child.stdin.take().expect("standard input is piped");
            if let Err(error) = spawned(move || drop(into.write_all(&bytes))) {
                return Err(ended(&mut child, error));
            }
            (Input::Given, None)
        }
        Feed::Source(source) => (Input::Given, Some(source)),
    };
    let running = Running { child, input, output, errors, _source: source };
    Ok(Process { id: running.child.id(), program, open: RefCell::new(Some(running)) })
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

fn located(program: &OsString, directory: Option<&Path>) -> io::Result<PathBuf> {
    let path = Path::new(program);
    let separated = system::units(program).into_iter().any(system::separates);
    match directory {
        Some(directory) if separated && path.is_relative() => path::absolute(directory.join(path)),
        _ => Ok(path.to_path_buf()),
    }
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

fn piped(source: &Process, value: &Value) -> Result<io::Result<ChildStdout>, Fault> {
    match source.open.borrow().as_ref().map(|running| &running.output) {
        None => Err(Fault::Closed(culprit(value))),
        Some(Output::Unread(output)) => Ok(duplicate(output)),
        Some(Output::Piped) => Err(Fault::OutputPiped(culprit(value))),
        Some(Output::Reading(_)) => Err(Fault::OutputRead(culprit(value))),
    }
}

#[cfg(unix)]
fn duplicate(output: &ChildStdout) -> io::Result<ChildStdout> {
    use std::os::fd::AsFd;
    output.as_fd().try_clone_to_owned().map(ChildStdout::from)
}

#[cfg(windows)]
fn duplicate(output: &ChildStdout) -> io::Result<ChildStdout> {
    use std::os::windows::io::AsHandle;
    output.as_handle().try_clone_to_owned().map(ChildStdout::from)
}

fn process_of(value: &Value) -> Result<&Process, Fault> {
    match value {
        Value::Process(process) => Ok(process),
        other => Err(Fault::NotA(culprit(":process"), culprit(other))),
    }
}

fn running(value: &Value) -> Result<RefMut<'_, Running>, Fault> {
    let open = process_of(value)?.open.borrow_mut();
    RefMut::filter_map(open, Option::as_mut).map_err(|_| Fault::Closed(culprit(value)))
}

fn stopped(stop: &AtomicBool) -> Result<(), Fault> {
    if stop.swap(false, Ordering::Relaxed) { Err(Fault::Stopped) } else { Ok(()) }
}

fn spawned(work: impl FnOnce() + Send + 'static) -> io::Result<()> {
    thread::Builder::new().spawn(work).map(drop)
}

fn finished(process: &Process, stop: &AtomicBool, say: &mut Say<'_>) -> Result<(i64, Vec<u8>), Fault> {
    let mut open = process.open.borrow_mut();
    let running = open.as_mut().expect("a process is waited for while open");
    running.input = Input::Ended;
    if let Err(error) = running.output.begin() {
        open.take();
        return Err(cannot_read(process, error));
    }
    let Running { child, output, errors, .. } = open.as_mut().expect("a process is waited for while open");
    if let Some(reader) = output.reader() {
        while reader.fill(errors, stop, say)?.map_err(|error| cannot_read(process, error))? {}
    }
    while !errors.ended {
        errors.wait(POLL);
        errors.forward(say)?;
        stopped(stop)?;
    }
    let mut pause = Duration::from_micros(100);
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|error| cannot_read(process, error))? {
            break status;
        }
        thread::sleep(pause);
        pause = (pause * 2).min(POLL);
        stopped(stop)?;
    };
    let rest = output.reader().map(|reader| reader.kept.rest()).unwrap_or_default();
    open.take();
    Ok((status_of(status), rest))
}

fn cannot_read(process: &Process, error: io::Error) -> Fault {
    Fault::Program(format!("cannot read {process}"), error)
}

fn line(value: &Value, end: &Value, stop: &AtomicBool, say: &mut Say<'_>) -> Result<Value, Fault> {
    let mut running = running(value)?;
    if let Err(error) = running.output.begin() {
        drop(running);
        process_of(value)?.open.borrow_mut().take();
        return Err(Fault::Program(format!("cannot read {}", culprit(value)), error));
    }
    let Running { output, errors, .. } = &mut *running;
    let Some(reader) = output.reader() else { return Err(Fault::OutputPiped(culprit(value))) };
    loop {
        if let Some(end) = reader.kept.line(usize::MAX) {
            return text(unended(reader.kept.take(end)));
        }
        let filled = reader.fill(errors, stop, say)?;
        if !filled.map_err(|error| Fault::Program(format!("cannot read {}", culprit(value)), error))? {
            let rest = reader.kept.rest();
            return if rest.is_empty() { Ok(end.clone()) } else { text(rest) };
        }
    }
}

fn write(value: &Value, data: &Value, stop: &AtomicBool, say: &mut Say<'_>) -> Result<(), Fault> {
    let bytes = data_of(data)?.pieces().concat();
    let failed = |error| Fault::Program(format!("cannot write to {}", culprit(value)), error);
    let mut running = running(value)?;
    if let Input::Open(_) = running.input {
        let Input::Open(into) = mem::replace(&mut running.input, Input::Ended) else {
            unreachable!("the input is open")
        };
        match Writer::of(into) {
            Ok(writer) => running.input = Input::Writing(writer),
            Err(error) => {
                drop(running);
                process_of(value)?.open.borrow_mut().take();
                return Err(failed(error));
            }
        }
    }
    let Running { input, errors, .. } = &mut *running;
    let writer = match input {
        Input::Writing(writer) => writer,
        Input::Open(_) | Input::Given | Input::Ended => return Err(Fault::InputGiven(culprit(value))),
    };
    if !bytes.is_empty() {
        writer.data.send(bytes).map_err(|_| failed(io::ErrorKind::BrokenPipe.into()))?;
        writer.owed += 1;
    }
    while writer.owed > 0 {
        match writer.done.recv_timeout(POLL) {
            Ok(written) => {
                writer.owed -= 1;
                written.map_err(failed)?;
            }
            Err(RecvTimeoutError::Disconnected) => return Err(failed(io::ErrorKind::BrokenPipe.into())),
            Err(RecvTimeoutError::Timeout) => {}
        }
        errors.forward(say)?;
        stopped(stop)?;
    }
    errors.forward(say)
}

impl Writer {
    fn of(mut into: ChildStdin) -> io::Result<Self> {
        let (data, taken) = mpsc::channel::<Vec<u8>>();
        let (wrote, done) = mpsc::channel();
        spawned(move || {
            for bytes in taken {
                let written = into.write_all(&bytes).and_then(|()| into.flush());
                let failed = written.is_err();
                if wrote.send(written).is_err() || failed {
                    break;
                }
            }
        })?;
        Ok(Self { data, done, owed: 0 })
    }
}

impl Output {
    fn begin(&mut self) -> io::Result<()> {
        if let Self::Unread(_) = self {
            let Self::Unread(from) = mem::replace(self, Self::Piped) else { unreachable!("the output is unread") };
            *self = Self::Reading(Reader::of(from)?);
        }
        Ok(())
    }

    fn reader(&mut self) -> Option<&mut Reader> {
        match self {
            Self::Reading(reader) => Some(reader),
            _ => None,
        }
    }
}

impl Reader {
    fn of(mut from: ChildStdout) -> io::Result<Self> {
        let (sender, chunks) = mpsc::sync_channel(1);
        spawned(move || {
            let mut buffer = vec![0; CHUNK];
            loop {
                match from.read(&mut buffer) {
                    Ok(0) => break,
                    Ok(count) => {
                        if sender.send(Ok(buffer[..count].to_vec())).is_err() {
                            break;
                        }
                    }
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                    Err(error) => {
                        let _ = sender.send(Err(error));
                        break;
                    }
                }
            }
        })?;
        Ok(Self { chunks, kept: Buffer::new(), ended: false })
    }

    fn fill(&mut self, errors: &mut Errors, stop: &AtomicBool, say: &mut Say<'_>) -> Result<io::Result<bool>, Fault> {
        if self.ended {
            return Ok(Ok(false));
        }
        loop {
            let received = self.chunks.recv_timeout(POLL);
            if let Ok(Ok(chunk)) = &received {
                self.kept.add(chunk);
            }
            errors.forward(say)?;
            stopped(stop)?;
            match received {
                Ok(Ok(_)) => return Ok(Ok(true)),
                Ok(Err(error)) => return Ok(Err(error)),
                Err(RecvTimeoutError::Disconnected) => {
                    self.ended = true;
                    return Ok(Ok(false));
                }
                Err(RecvTimeoutError::Timeout) => {}
            }
        }
    }
}

impl Errors {
    fn of(mut from: impl Read + Send + 'static) -> io::Result<Self> {
        let (sender, chunks) = mpsc::channel();
        spawned(move || {
            let mut buffer = vec![0; CHUNK];
            loop {
                match from.read(&mut buffer) {
                    Ok(0) => break,
                    Ok(count) => {
                        if sender.send(buffer[..count].to_vec()).is_err() {
                            break;
                        }
                    }
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                    Err(_) => break,
                }
            }
        })?;
        Ok(Self { chunks, carry: Vec::new(), ended: false })
    }

    fn wait(&mut self, within: Duration) {
        match self.chunks.recv_timeout(within) {
            Ok(chunk) => self.carry.extend_from_slice(&chunk),
            Err(RecvTimeoutError::Disconnected) => self.ended = true,
            Err(RecvTimeoutError::Timeout) => {}
        }
    }

    fn forward(&mut self, say: &mut Say<'_>) -> Result<(), Fault> {
        while !self.ended {
            match self.chunks.try_recv() {
                Ok(chunk) => self.carry.extend_from_slice(&chunk),
                Err(TryRecvError::Disconnected) => self.ended = true,
                Err(TryRecvError::Empty) => break,
            }
        }
        let text = decoded(&mut self.carry, self.ended);
        if text.is_empty() { Ok(()) } else { say(&text) }
    }
}

fn decoded(bytes: &mut Vec<u8>, ended: bool) -> String {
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
    *bytes = rest.to_vec();
    text
}

fn text(bytes: Vec<u8>) -> Result<Value, Fault> {
    match String::from_utf8(bytes) {
        Ok(text) => Ok(Value::string(text)),
        Err(error) => {
            let bytes = Vector::of_bytes(&Item::Number(Element::Uint8), &error.into_bytes());
            Err(Fault::NotText(culprit(Value::vector(bytes))))
        }
    }
}

#[cfg(unix)]
fn status_of(status: ExitStatus) -> i64 {
    use std::os::unix::process::ExitStatusExt;
    status.code().map_or_else(|| 128 + i64::from(status.signal().unwrap_or(0)), i64::from)
}

#[cfg(windows)]
fn status_of(status: ExitStatus) -> i64 {
    status.code().map_or(0, |code| i64::from(code.cast_unsigned()))
}

fn environment() -> Result<Value, Fault> {
    let mut table = Table::sized(0);
    for (name, value) in env::vars_os() {
        let Some(name) = system::text(&system::units(&name)) else { continue };
        let name = if cfg!(windows) { name.to_uppercase() } else { name };
        table.insert(Value::string(name), named(&system::units(&value)))?;
    }
    Ok(Value::table(table))
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc;

    use super::{Buffer, Errors, Reader};

    #[test]
    fn output_that_arrives_as_a_stop_does_is_kept() {
        let ((output, chunks), (complaint, complaints)) = (mpsc::sync_channel(1), mpsc::channel());
        output.send(Ok(b"out".to_vec())).unwrap();
        complaint.send(b"stop".to_vec()).unwrap();
        let mut reader = Reader { chunks, kept: Buffer::new(), ended: false };
        let mut errors = Errors { chunks: complaints, carry: Vec::new(), ended: false };
        let stop = AtomicBool::new(false);
        let filled = reader.fill(&mut errors, &stop, &mut |_| {
            stop.store(true, Ordering::Relaxed);
            Ok(())
        });
        assert!(filled.is_err());
        assert_eq!(&reader.kept[..], b"out");
    }
}
