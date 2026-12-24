use std::cell::{Cell, RefCell};
use std::fmt::Write as _;
use std::fs;
use std::io::{self, Read, Write};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use ashly::{
    ErrorKind, HostValue, Inspection, Interpreter, Opens, Origin, Part, Recorded, Restart, Shown, Signatures, TraceEnd,
    core_text,
};

const INTERRUPT: &str = "(:interrupt)";
const LENGTH: usize = 8;
const PAGE: usize = 100;
const GRACE: Duration = Duration::from_secs(1);
const PAUSE: Duration = Duration::from_millis(10);

#[derive(Default)]
struct Session {
    views: Vec<Inspection>,
    showing: usize,
    sent: usize,
    error: Option<HostValue>,
}

pub(crate) struct Served {
    pub(crate) disassembles: bool,
    pub(crate) debugs: bool,
}

struct Server<W> {
    output: Rc<RefCell<W>>,
    session: RefCell<Session>,
    received: mpsc::Receiver<String>,
    waiting: Arc<AtomicUsize>,
    closed: Arc<AtomicBool>,
    quitting: Cell<bool>,
}

enum Debugged {
    Answer(String),
    Restart(i64, Restart),
    Quit(i64),
    Other,
}

pub(crate) fn serve(interpreter: &mut Interpreter, served: &Served) -> io::Result<()> {
    serve_on(interpreter, io::stdin(), io::stdout(), served)
}

pub(crate) fn serve_on(
    interpreter: &mut Interpreter,
    input: impl Read + Send + 'static,
    output: impl Write + 'static,
    served: &Served,
) -> io::Result<()> {
    interpreter.keep_history();
    interpreter.warn();
    let output = Rc::new(RefCell::new(output));
    let printing = Rc::clone(&output);
    interpreter.print_on_screen(move |text| printed_out(&printing, text));
    let complaining = Rc::clone(&output);
    interpreter.print_errors_on_screen(move |text| printed_out(&complaining, text));
    if served.disassembles {
        let listing = Rc::clone(&output);
        interpreter.disassemble(move |text| printed_out(&listing, &format!("{text}\n")));
    }
    let (stop, waiting, closed) = (interpreter.stop_flag(), Arc::new(AtomicUsize::new(0)), Arc::default());
    let (requests, received) = mpsc::channel();
    let (listening, closing) = (Arc::clone(&waiting), Arc::clone(&closed));
    thread::spawn(move || listen(input, &stop, (&listening, &closing), requests));
    let session = RefCell::default();
    let server = Rc::new(Server { output, session, received, waiting, closed, quitting: Cell::new(false) });
    if served.debugs {
        let debugging = Rc::clone(&server);
        interpreter.debug(move |interpreter, level| debugging.debug(interpreter, level));
    }
    while let Ok(request) = server.received.recv() {
        server.serve(interpreter, &request)?;
    }
    Ok(())
}

impl<W: Write> Server<W> {
    fn serve(&self, interpreter: &mut Interpreter, request: &str) -> io::Result<()> {
        let module = interpreter.prompt_module().to_owned();
        let (reply, compiled, armed) = answer(interpreter, &self.session, request);
        interpreter.stop_flag().store(self.closed.load(Ordering::Relaxed), Ordering::Relaxed);
        self.waiting.fetch_sub(1, Ordering::Relaxed);
        let mut output = self.output.borrow_mut();
        if interpreter.prompt_module() != module {
            send(&mut *output, &format!("(:module {})", quoted(interpreter.prompt_module())))?;
        }
        let warnings = interpreter.warnings();
        if let Some((id, module)) = compiled {
            let warned = warnings.iter().filter(|warning| warning.module() == module).map(|warning| {
                let at = warning.position();
                format!("({} {} {})", at.line, at.column, quoted(warning.message()))
            });
            send(&mut *output, &format!("(:warnings {id} ({}))", warned.collect::<Vec<_>>().join(" ")))?;
        }
        if let Some((id, armed)) = armed {
            let armed: Vec<String> = armed.iter().map(ToString::to_string).collect();
            send(&mut *output, &format!("(:stickers {id} ({}))", armed.join(" ")))?;
        }
        send(&mut *output, &reply)
    }

    fn debug(&self, interpreter: &mut Interpreter, level: usize) -> Restart {
        if let Some(sticker) = interpreter.debug_sticker(level)
            && self.say(&format!("(:sticker-reached {sticker})")).is_err()
        {
            self.quitting.set(true);
        }
        if self.say(&stopped(interpreter, level)).is_err() {
            self.quitting.set(true);
        }
        loop {
            if self.quitting.get() {
                return self.end(level, Restart::Abort);
            }
            let Ok(request) = self.received.recv() else {
                self.quitting.set(true);
                continue;
            };
            interpreter.stop_flag().store(self.closed.load(Ordering::Relaxed), Ordering::Relaxed);
            match debugged(interpreter, &self.session, level, &request) {
                Debugged::Answer(reply) => {
                    self.waiting.fetch_sub(1, Ordering::Relaxed);
                    if self.say(&reply).is_err() {
                        self.quitting.set(true);
                    }
                }
                Debugged::Restart(id, restart) => {
                    self.waiting.fetch_sub(1, Ordering::Relaxed);
                    if self.say(&format!("(:ok {id} ())")).is_err() {
                        self.quitting.set(true);
                    }
                    return self.end(level, restart);
                }
                Debugged::Quit(id) => {
                    self.waiting.fetch_sub(1, Ordering::Relaxed);
                    drop(self.say(&format!("(:ok {id} ())")));
                    self.quitting.set(true);
                }
                Debugged::Other => {
                    if self.serve(interpreter, &request).is_err() {
                        self.quitting.set(true);
                    }
                }
            }
        }
    }

    fn end(&self, level: usize, restart: Restart) -> Restart {
        drop(self.say(&format!("(:debug-end {level})")));
        if level == 1 {
            self.quitting.set(false);
        }
        restart
    }

    fn say(&self, message: &str) -> io::Result<()> {
        send(&mut *self.output.borrow_mut(), message)
    }
}

fn listen(
    mut input: impl Read,
    stop: &AtomicBool,
    (waiting, closed): (&AtomicUsize, &AtomicBool),
    requests: mpsc::Sender<String>,
) {
    while let Ok(message) = receive(&mut input) {
        if message != INTERRUPT {
            waiting.fetch_add(1, Ordering::Relaxed);
            if requests.send(message).is_err() {
                return;
            }
        } else if waiting.load(Ordering::Relaxed) > 0 {
            stop.store(true, Ordering::Relaxed);
        }
    }
    drop(requests);
    let since = Instant::now();
    while waiting.load(Ordering::Relaxed) > 0 {
        if since.elapsed() >= GRACE {
            closed.store(true, Ordering::Relaxed);
            stop.store(true, Ordering::Relaxed);
        }
        thread::sleep(PAUSE);
    }
}

fn receive(input: &mut impl Read) -> io::Result<String> {
    let mut length = [0; LENGTH];
    input.read_exact(&mut length)?;
    if !length.iter().all(|digit| matches!(digit, b'0'..=b'9' | b'a'..=b'f')) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let length = str::from_utf8(&length).ok().and_then(|digits| u64::from_str_radix(digits, 16).ok());
    let length = length.ok_or(io::ErrorKind::InvalidData)?;
    let mut message = Vec::new();
    input.take(length).read_to_end(&mut message)?;
    if message.len() as u64 != length {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    String::from_utf8(message).map_err(|_| io::ErrorKind::InvalidData.into())
}

fn printed_out(output: &RefCell<impl Write>, text: &str) {
    drop(send(&mut *output.borrow_mut(), &format!("(:output {})", quoted(text))));
}

fn send(output: &mut impl Write, message: &str) -> io::Result<()> {
    output.write_all(format!("{:0LENGTH$x}{message}", message.len()).as_bytes())?;
    output.flush()
}

fn answer(interpreter: &mut Interpreter, session: &RefCell<Session>, request: &str) -> (String, Compiled, Armed) {
    let read = interpreter.read(request).unwrap_or_default();
    let parts = read.first().and_then(HostValue::elements).unwrap_or_default();
    let (Some(kind), Some(id)) =
        (parts.first().and_then(HostValue::as_keyword), parts.get(1).and_then(HostValue::as_integer))
    else {
        return ("(:error -1 \"malformed request\")".to_owned(), None, None);
    };
    let stuck = matches!((kind, parts.len()), ("load", 4) | ("compile" | "inspect", 7));
    if stuck {
        match parts.last().and_then(placed) {
            Some(places) => interpreter.place_stickers(places),
            None => return (replied(id, None), None, None),
        }
    }
    let parts = if stuck { &parts[..parts.len() - 1] } else { &parts[..] };
    let (reply, compiled) = answered(interpreter, session, kind, id, parts);
    (reply, compiled, stuck.then(|| (id, interpreter.armed_stickers())))
}

fn answered(
    interpreter: &mut Interpreter,
    session: &RefCell<Session>,
    kind: &str,
    id: i64,
    parts: &[HostValue],
) -> (String, Compiled) {
    let mut compiled = None;
    let text = |at: usize| parts.get(at).and_then(|part| part.as_str().map(|text| text.to_owned()));
    let module = text(2).map(|given| named(interpreter, &given));
    let module = module.as_deref();
    let number =
        |at: usize| parts.get(at).and_then(HostValue::as_integer).and_then(|number| u32::try_from(number).ok());
    let answered = match (kind, parts.len()) {
        ("entry", 3) => text(2).map(|entry| entered(interpreter, session, &entry)),
        ("clear", 2) => {
            interpreter.clear_history();
            session.borrow_mut().error = None;
            Some(Ok("()".to_owned()))
        }
        ("in-module", 3) => module.map(|module| switched(interpreter, module)),
        ("load", 3) => text(2).map(|file| {
            compiled = Some((id, interpreter.module_of(&file)));
            loaded(interpreter, &file)
        }),
        ("compile", 6) => match (module, number(3), number(4), text(5)) {
            (Some(module), Some(line), Some(column), Some(text)) => {
                compiled = Some((id, module.to_owned()));
                Some(printed(interpreter.load_at(module, line, column, &text).map_err(|error| error.to_string())))
            }
            _ => None,
        },
        ("definitions", 4) => module.zip(text(3)).map(|(module, name)| defined(interpreter, module, &name)),
        ("signature", 4) => module.zip(text(3)).map(|(module, name)| shaped(interpreter, module, &name)),
        ("macro-p", 4) => module.zip(text(3)).map(|(module, form)| match interpreter.is_macro_call(module, &form) {
            Ok(called) => Ok((if called { "t" } else { "()" }).to_owned()),
            Err(error) => Err(error.message()),
        }),
        ("expand", 4) => module.zip(text(3)).map(|(module, form)| expanded(interpreter, module, &form)),
        ("completions", 3) => module.map(|module| completed(interpreter, module)),
        ("test", 3..) => {
            let names =
                parts[3..].iter().map(|name| name.as_str().map(|name| name.to_owned())).collect::<Option<Vec<_>>>();
            module.zip(names).map(|(module, names)| {
                interpreter.set_debugging(false);
                let tested = tested(interpreter, module, &names);
                interpreter.set_debugging(true);
                tested
            })
        }
        ("source", 3) => {
            text(2).map(|module| core_text(&module).map(quoted).ok_or_else(|| format!("no module of core's: {module}")))
        }
        ("inspect", 6) => match (module, number(3), number(4), text(5)) {
            (Some(module), Some(line), Some(column), Some(text)) => {
                let value = interpreter.load_at(module, line, column, &text).map_err(|error| error.to_string());
                Some(value.and_then(|value| opened(interpreter, session, &Part::Value(value))))
            }
            _ => None,
        },
        ("inspect-value", 3) => number(2).map(|number| {
            let value = interpreter.history_value(number as usize);
            let value = value.ok_or_else(|| format!("not in the history: {number}"))?;
            opened(interpreter, session, &Part::Value(value))
        }),
        ("inspect-error", 2) => {
            let error = session.borrow().error.clone().ok_or_else(|| "no error kept".to_owned());
            Some(error.and_then(|error| opened(interpreter, session, &Part::Value(error))))
        }
        ("trace", 4) => module.zip(text(3)).map(|(module, name)| toggled(interpreter, module, &name)),
        ("untrace-all", 2) => {
            interpreter.untrace_all();
            Some(Ok("()".to_owned()))
        }
        ("trace-entries", 3) => {
            let count = interpreter.trace_count();
            number(2).filter(|&from| from as usize <= count).map(|from| Ok(trace_page(interpreter, from as usize)))
        }
        ("trace-entry", 3) => number(2).and_then(|entry| trace_details(interpreter, entry as usize)).map(Ok),
        ("trace-inspect", 4) => match (number(2), number(3)) {
            (Some(entry), Some(at)) => {
                let argument = interpreter.trace_arguments(entry as usize).and_then(|mut all| {
                    let at = at as usize;
                    (at < all.len()).then(|| all.swap_remove(at).1)
                });
                argument.map(|value| opened(interpreter, session, &Part::Value(value)))
            }
            _ => None,
        },
        ("trace-inspect-value", 3) => number(2)
            .and_then(|entry| interpreter.trace_value(entry as usize))
            .map(|value| opened(interpreter, session, &Part::Value(value))),
        ("trace-clear", 2) => {
            interpreter.clear_trace();
            Some(Ok("()".to_owned()))
        }
        ("stickers-fetch", 2) => Some(Ok(sticker_counts(interpreter))),
        ("sticker-recordings", 3) => {
            let count = interpreter.recording_count();
            number(2).filter(|&from| from as usize <= count).map(|from| Ok(recording_page(interpreter, from as usize)))
        }
        ("sticker-inspect", 3) => number(2)
            .and_then(|recording| interpreter.recording_value(recording as usize))
            .map(|value| opened(interpreter, session, &Part::Value(value))),
        ("stickers-clear", 2) => {
            interpreter.clear_recordings();
            Some(Ok("()".to_owned()))
        }
        ("stickers-drop", 3) => parts[2].elements().and_then(|numbers| {
            let numbers: Option<Vec<usize>> =
                numbers.iter().map(|number| usize::try_from(number.as_integer()?).ok()).collect();
            interpreter.drop_stickers(&numbers?);
            Some(Ok("()".to_owned()))
        }),
        ("stickers-break", 2) => {
            let on = !interpreter.breaks_on_stickers();
            interpreter.break_on_stickers(on);
            Some(Ok((if on { "t" } else { "()" }).to_owned()))
        }
        ("profile", 2) => {
            let on = !interpreter.profiling();
            interpreter.set_profiling(on);
            Some(Ok((if on { "t" } else { "()" }).to_owned()))
        }
        ("profile-report", 2) => Some(Ok(profile_report(interpreter))),
        ("profile-flame", 2) => Some(Ok(quoted(&interpreter.profile_flame()))),
        ("profile-clear", 2) => {
            interpreter.clear_profile();
            Some(Ok("()".to_owned()))
        }
        (kind, 2 | 3) if kind.starts_with("inspect-") && !session.borrow().views.is_empty() => {
            inspected(interpreter, &mut session.borrow_mut(), kind, number(2).map(|number| number as usize))
        }
        _ => None,
    };
    (replied(id, answered), compiled)
}

type Compiled = Option<(i64, String)>;

type Armed = Option<(i64, Vec<usize>)>;

fn placed(stickers: &HostValue) -> Option<Vec<(usize, u32, u32)>> {
    let stickers = stickers.elements()?;
    let number = |value: &HostValue| value.as_integer().and_then(|number| u32::try_from(number).ok());
    let placed = stickers.iter().map(|sticker| match sticker.elements()?.as_slice() {
        [sticker, line, column] => Some((usize::try_from(sticker.as_integer()?).ok()?, number(line)?, number(column)?)),
        _ => None,
    });
    placed.collect()
}

fn recorded(recorded: &Recorded) -> String {
    match recorded {
        Recorded::Value(text) => quoted(text),
        Recorded::Left => ":left".to_owned(),
    }
}

fn sticker_counts(interpreter: &mut Interpreter) -> String {
    let counts = interpreter.sticker_counts().into_iter().map(|count| {
        let newest = count.newest.map_or_else(|| "()".to_owned(), |(at, value)| format!("({at} {})", recorded(&value)));
        format!("({} {} {newest})", count.sticker, count.count)
    });
    format!("({})", counts.collect::<Vec<_>>().join(" "))
}

fn recording_page(interpreter: &mut Interpreter, from: usize) -> String {
    let stopped = if interpreter.recording_stopped() { "t" } else { "()" };
    let recordings = interpreter
        .recordings(from, PAGE)
        .into_iter()
        .enumerate()
        .map(|(at, recording)| format!("({} {} {})", from + at, recording.sticker, recorded(&recording.recorded)));
    let left = interpreter.recording_count().saturating_sub(from + PAGE);
    format!("({stopped} ({}) {left})", recordings.collect::<Vec<_>>().join(" "))
}

fn replied(id: i64, answered: Option<Result<String, String>>) -> String {
    match answered {
        Some(Ok(value)) => format!("(:ok {id} {value})"),
        Some(Err(error)) => format!("(:error {id} {})", quoted(&error)),
        None => format!("(:error {id} \"malformed request\")"),
    }
}

fn stopped(interpreter: &Interpreter, level: usize) -> String {
    let error = interpreter.debug_error(level).map(ToString::to_string).unwrap_or_default();
    let restarts = interpreter.debug_restarts(level).unwrap_or_default();
    let restarts = restarts.iter().map(|(name, said)| format!("({} {})", quoted(name), quoted(said)));
    let (frames, left) = frames_from(interpreter, level, 0);
    let error = quoted(error.lines().next().unwrap_or_default());
    format!("(:debug {level} {error} ({}) {frames} {left})", restarts.collect::<Vec<_>>().join(" "))
}

fn frames_from(interpreter: &Interpreter, level: usize, from: usize) -> (String, usize) {
    let Some(frames) = interpreter.debug_frames(level) else { return ("()".to_owned(), 0) };
    let count = frames.len();
    let shown = frames.enumerate().skip(from).take(PAGE).map(|(at, frame)| format!("({at} {})", quoted(&frame.call)));
    (format!("({})", shown.collect::<Vec<_>>().join(" ")), count.saturating_sub(from + PAGE))
}

fn debugged(interpreter: &mut Interpreter, session: &RefCell<Session>, level: usize, request: &str) -> Debugged {
    let read = interpreter.read(request).unwrap_or_default();
    let parts = read.first().and_then(HostValue::elements).unwrap_or_default();
    let (Some(kind), Some(id)) =
        (parts.first().and_then(HostValue::as_keyword), parts.get(1).and_then(HostValue::as_integer))
    else {
        return Debugged::Other;
    };
    let Some(kind) = kind.strip_prefix("debug-") else { return Debugged::Other };
    let number =
        |at: usize| parts.get(at).and_then(HostValue::as_integer).and_then(|number| usize::try_from(number).ok());
    let text = |at: usize| parts.get(at).and_then(|part| part.as_str().map(|text| text.to_owned()));
    match (kind, parts.len()) {
        ("quit", 2) => return Debugged::Quit(id),
        _ if number(2) != Some(level) => return Debugged::Answer(replied(id, None)),
        _ => {}
    }
    let retries: Vec<bool> = interpreter.debug_frames(level).into_iter().flatten().map(|frame| frame.retries).collect();
    let frame = number(3).filter(|&frame| frame < retries.len());
    let answered = match (kind, parts.len(), frame) {
        ("frames", 4, _) => number(3).map(|from| {
            let (frames, left) = frames_from(interpreter, level, from);
            Ok(format!("({frames} {left})"))
        }),
        ("frame", 4, Some(frame)) => Some(Ok(details(interpreter, level, frame))),
        ("eval", 5, Some(frame)) => {
            text(4).map(|text| ran(interpreter, level, frame, &text).map(|value| quoted(&Shown(&value).to_string())))
        }
        ("inspect", 5, Some(frame)) => text(4).map(|text| {
            let value = ran(interpreter, level, frame, &text)?;
            opened(interpreter, session, &Part::Value(value))
        }),
        ("inspect-variable", 5, Some(frame)) => {
            let variables = interpreter.debug_variables(level, frame).unwrap_or_default();
            let value = number(4).and_then(|at| variables.into_iter().nth(at)?.value);
            value.map(|value| opened(interpreter, session, &Part::Value(value)))
        }
        ("inspect-error", 3, _) => {
            interpreter.debug_error_value(level).map(|value| opened(interpreter, session, &Part::Value(value)))
        }
        ("restart", 4 | 5, _) => return restarted(interpreter, level, id, number(3), text(4).as_deref()),
        ("retry", 4, Some(frame)) if retries[frame] => return Debugged::Restart(id, Restart::RetryFrame(frame)),
        ("return", 5, Some(frame)) => match text(4).map(|text| ran(interpreter, level, frame, &text)) {
            Some(Ok(value)) => return Debugged::Restart(id, Restart::Return(frame, value)),
            Some(Err(error)) => Some(Err(error)),
            None => None,
        },
        _ => None,
    };
    Debugged::Answer(replied(id, answered))
}

fn ran(interpreter: &mut Interpreter, level: usize, frame: usize, text: &str) -> Result<HostValue, String> {
    interpreter.run_in_frame(level, frame, text).map_err(|error| error.to_string())
}

fn restarted(interpreter: &mut Interpreter, level: usize, id: i64, at: Option<usize>, text: Option<&str>) -> Debugged {
    let restarts = interpreter.debug_restarts(level).unwrap_or_default();
    let restart = match (at.and_then(|at| restarts.get(at)).map(|(name, _)| *name), text) {
        (Some("abort"), None) => Restart::Abort,
        (Some("continue"), None) => Restart::Continue,
        (Some("retry"), None) => Restart::Retry,
        (Some("use"), Some(text)) => match ran(interpreter, level, 0, text) {
            Ok(value) => Restart::Use(value),
            Err(error) => return Debugged::Answer(replied(id, Some(Err(error)))),
        },
        _ => return Debugged::Answer(replied(id, None)),
    };
    Debugged::Restart(id, restart)
}

fn details(interpreter: &Interpreter, level: usize, frame: usize) -> String {
    let place =
        interpreter.debug_frames(level).and_then(|mut frames| frames.nth(frame).map(|frame| origin(&frame.place)));
    let variables = interpreter.debug_variables(level, frame).unwrap_or_default();
    let variables = variables.iter().enumerate().map(|(at, variable)| {
        let opens = if variable.value.is_some() { at.to_string() } else { "()".to_owned() };
        format!("({} {} {opens})", quoted(&variable.name), quoted(&variable.text))
    });
    format!("({} ({}))", place.unwrap_or_else(|| "()".to_owned()), variables.collect::<Vec<_>>().join(" "))
}

fn origin(origin: &Origin) -> String {
    match origin {
        Origin::File { path, line, column } => format!("(:file {} {line} {column})", quoted(path)),
        Origin::Prompt { module, line, column } => format!("(:prompt {} {line} {column})", quoted(module)),
        Origin::Core { module, line, column } => format!("(:core {} {line} {column})", quoted(module)),
        Origin::Rust => "(:core)".to_owned(),
    }
}

fn toggled(interpreter: &mut Interpreter, module: &str, name: &str) -> Result<String, String> {
    if interpreter.trace(module, name, true).map_err(|error| error.message())? {
        return Ok("t".to_owned());
    }
    interpreter.trace(module, name, false).map_err(|error| error.message())?;
    Ok("()".to_owned())
}

fn profile_report(interpreter: &Interpreter) -> String {
    let report = interpreter.profile_report();
    let micros = |time: Duration| time.as_micros();
    let functions = report.functions.iter().map(|function| {
        let made = function.made.iter().map(|(kind, count)| format!("(:{kind} {count})"));
        format!(
            "({} {} {} {} ({}))",
            quoted(&function.name),
            origin(&function.place),
            micros(function.own),
            micros(function.total),
            made.collect::<Vec<_>>().join(" ")
        )
    });
    let flag = |on: bool| if on { "t" } else { "()" };
    let functions = functions.collect::<Vec<_>>().join(" ");
    format!("({} {} {} ({functions}))", flag(interpreter.profiling()), flag(report.stopped), micros(report.time))
}

fn trace_page(interpreter: &mut Interpreter, from: usize) -> String {
    let traced = interpreter.traced();
    let traced = traced.iter().map(|(name, module)| format!("({} {})", quoted(name), quoted(module)));
    let stopped = if interpreter.trace_stopped() { "t" } else { "()" };
    let entries = interpreter.trace_entries(from, PAGE).into_iter().enumerate().map(|(at, entry)| {
        let parent = entry.parent.map_or_else(|| "()".to_owned(), |parent| parent.to_string());
        let end = match entry.end {
            TraceEnd::Running => ":running".to_owned(),
            TraceEnd::Returned(text) => quoted(&text),
            TraceEnd::Left => ":left".to_owned(),
        };
        format!("({} {parent} {} {end})", from + at, quoted(&entry.call))
    });
    let left = interpreter.trace_count().saturating_sub(from + PAGE);
    let traced = traced.collect::<Vec<_>>().join(" ");
    format!("(({traced}) {stopped} ({}) {left})", entries.collect::<Vec<_>>().join(" "))
}

fn trace_details(interpreter: &mut Interpreter, entry: usize) -> Option<String> {
    let place = origin(&interpreter.trace_entries(entry, 1).pop()?.place);
    let arguments = interpreter.trace_arguments(entry)?;
    Some(format!("({place} ({}))", arguments.iter().map(|(text, _)| quoted(text)).collect::<Vec<_>>().join(" ")))
}

fn entered(interpreter: &mut Interpreter, session: &RefCell<Session>, entry: &str) -> Result<String, String> {
    match interpreter.read(entry) {
        Ok(forms) if forms.is_empty() => Ok("()".to_owned()),
        _ => {
            let entered = interpreter.load_entry(entry).map_err(|error| {
                session.borrow_mut().error = Some(interpreter.error_value(&error));
                error.to_string()
            });
            Ok(format!("({} {})", printed(entered)?, interpreter.history_len() - 1))
        }
    }
}

fn inspected(
    interpreter: &mut Interpreter,
    session: &mut Session,
    kind: &str,
    number: Option<usize>,
) -> Option<Result<String, String>> {
    let showing = &session.views[session.showing];
    match (kind, number) {
        ("inspect-part", Some(number)) => {
            let part = showing.part(number)?;
            let view = viewed(interpreter, &part);
            Some(view.map(|view| {
                session.views.truncate(session.showing + 1);
                session.views.push(view);
                session.showing += 1;
                first_page(session)
            }))
        }
        ("inspect-more", None) => {
            let (lines, left) = page(showing, session.sent, PAGE);
            session.sent += PAGE;
            Some(Ok(format!("({lines} {left})")))
        }
        ("inspect-back", None) if session.showing == 0 => Some(Ok("()".to_owned())),
        ("inspect-back", None) => {
            session.showing -= 1;
            Some(Ok(first_page(session)))
        }
        ("inspect-forward", None) if session.showing + 1 == session.views.len() => Some(Ok("()".to_owned())),
        ("inspect-forward", None) => {
            session.showing += 1;
            Some(Ok(first_page(session)))
        }
        ("inspect-refresh", None) => {
            let view = viewed(interpreter, &showing.subject());
            Some(view.map(|view| {
                session.views[session.showing] = view;
                first_page(session)
            }))
        }
        ("inspect-keep", Some(number)) => match showing.part(number)? {
            Part::Value(value) => Some(
                interpreter
                    .keep_value(&value)
                    .map_err(|error| error.message())
                    .map(|kept| format!("({} {kept})", quoted(&Shown(&value).to_string()))),
            ),
            Part::Module(_) => Some(Err("not a value".to_owned())),
        },
        ("inspect-quit", None) => {
            *session = Session { error: session.error.take(), ..Session::default() };
            Some(Ok("()".to_owned()))
        }
        _ => None,
    }
}

fn opened(interpreter: &mut Interpreter, session: &RefCell<Session>, part: &Part) -> Result<String, String> {
    let view = viewed(interpreter, part)?;
    let session = &mut *session.borrow_mut();
    *session = Session { views: vec![view], error: session.error.take(), ..Session::default() };
    Ok(first_page(session))
}

fn viewed(interpreter: &mut Interpreter, part: &Part) -> Result<Inspection, String> {
    match part {
        Part::Value(value) => interpreter.inspect(value),
        Part::Module(module) => interpreter.inspect_module(module),
    }
    .map_err(|error| error.message())
}

fn first_page(session: &mut Session) -> String {
    let view = &session.views[session.showing];
    session.sent = view.header_count() + PAGE;
    let (lines, left) = page(view, 0, session.sent);
    format!("({} {} {lines} {left})", quoted(view.title()), quoted(view.kind()))
}

fn page(view: &Inspection, from: usize, count: usize) -> (String, usize) {
    let mut lines = String::from("(");
    for line in view.lines(from, count) {
        let opens = match line.opens {
            Opens::Nothing => "()".to_owned(),
            Opens::Part(number) => number.to_string(),
            Opens::Place { path, line, column } => format!("(:file {} {line} {column})", quoted(&path)),
        };
        let _ = write!(
            lines,
            "{}({} {} {opens})",
            if lines.len() > 1 { " " } else { "" },
            quoted(&line.label),
            quoted(&line.text)
        );
    }
    (lines + ")", view.line_count().saturating_sub(from + count))
}

fn switched(interpreter: &mut Interpreter, module: &str) -> Result<String, String> {
    interpreter.switch_module(module).map(|()| quoted(module)).map_err(|error| error.message())
}

fn named(interpreter: &Interpreter, given: &str) -> String {
    if given.ends_with(".ash") { interpreter.module_of(given) } else { given.to_owned() }
}

fn loaded(interpreter: &mut Interpreter, file: &str) -> Result<String, String> {
    let text = fs::read_to_string(file).map_err(|error| format!("cannot load {}: {error}", crate::path_shown(file)))?;
    printed(interpreter.load_file(file, &text).map_err(|error| error.to_string()))
}

fn defined(interpreter: &mut Interpreter, module: &str, name: &str) -> Result<String, String> {
    let origins = interpreter.definitions(module, name).map_err(|error| error.message())?;
    Ok(format!("({})", origins.iter().map(origin).collect::<Vec<_>>().join("")))
}

fn expanded(interpreter: &mut Interpreter, module: &str, form: &str) -> Result<String, String> {
    interpreter.is_macro_call(module, form).map_err(|error| error.message())?;
    interpreter.expand_in(module, form).map(|expansion| quoted(&expansion)).map_err(|error| error.to_string())
}

fn tested(interpreter: &mut Interpreter, module: &str, names: &[String]) -> Result<String, String> {
    let tests = interpreter.tests(module).map_err(|error| error.message())?;
    let mut results = Vec::new();
    for (name, test) in tests.iter().filter(|(name, _)| names.is_empty() || names.contains(name)) {
        results.push(match interpreter.call_value(test, &[]) {
            Ok(_) => format!("({})", quoted(name)),
            Err(error) if error.kind() == ErrorKind::Stopped => return Err(error.to_string()),
            Err(error) => format!("({} {})", quoted(name), quoted(&error.to_string())),
        });
    }
    Ok(format!("({})", results.join(" ")))
}

fn completed(interpreter: &Interpreter, module: &str) -> Result<String, String> {
    let names = interpreter.completions(module).map_err(|error| error.message())?;
    let names: Vec<String> = names.iter().map(|(name, kind)| format!("({} :{kind})", quoted(name))).collect();
    Ok(format!("({})", names.join(" ")))
}

fn shaped(interpreter: &mut Interpreter, module: &str, name: &str) -> Result<String, String> {
    match interpreter.signatures(module, name).map_err(|error| error.message())? {
        Signatures::Core => Ok(":core".to_owned()),
        Signatures::Standard(name) => Ok(format!("(:core {})", quoted(&name))),
        Signatures::Defined(shapes) => {
            Ok(format!("({})", shapes.iter().map(|shape| quoted(shape)).collect::<Vec<_>>().join(" ")))
        }
    }
}

fn printed(value: Result<HostValue, String>) -> Result<String, String> {
    value.map(|value| quoted(&Shown(&value).to_string()))
}

fn quoted(text: &str) -> String {
    let mut quoted = String::with_capacity(text.len() + 2);
    quoted.push('"');
    for character in text.chars() {
        if matches!(character, '"' | '\\') {
            quoted.push('\\');
        }
        quoted.push(character);
    }
    quoted.push('"');
    quoted
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::io::{self, Read};
    use std::path::PathBuf;
    use std::thread;

    use ashly::Interpreter;

    use super::{Served, receive, send, serve_on};

    fn served(requests: &[&str], interrupted: Option<&str>) -> Vec<String> {
        let answers = served_with_warnings(requests, interrupted);
        answers.into_iter().filter(|answer| !answer.starts_with("(:warnings ")).collect()
    }

    fn served_with_warnings(requests: &[&str], interrupted: Option<&str>) -> Vec<String> {
        let mut steps: Vec<(&str, &str)> = requests.iter().map(|request| ("", *request)).collect();
        if let Some(cue) = interrupted {
            steps.push((cue, "(:interrupt)"));
        }
        conversed(&steps, false)
    }

    fn debugged(steps: &[(&str, &str)]) -> Vec<String> {
        conversed(steps, true).into_iter().filter(|answer| !answer.starts_with("(:warnings ")).collect()
    }

    fn conversed(steps: &[(&str, &str)], debugs: bool) -> Vec<String> {
        let (input, mut asking) = io::pipe().expect("a pipe for requests");
        let (mut answering, output) = io::pipe().expect("a pipe for answers");
        let steps: Vec<(String, String)> =
            steps.iter().map(|(cue, request)| ((*cue).to_owned(), (*request).to_owned())).collect();
        let talking = thread::spawn(move || {
            let mut answers: Vec<String> = Vec::new();
            for (cue, request) in &steps {
                while !cue.is_empty() && !answers.last().is_some_and(|answer| answer.starts_with(cue)) {
                    answers.push(receive(&mut answering).expect("the server answers"));
                }
                send(&mut asking, request).expect("the server reads");
            }
            drop(asking);
            while let Ok(answer) = receive(&mut answering) {
                answers.push(answer);
            }
            answers
        });
        let mut interpreter = Interpreter::new(1000);
        interpreter.allow_modules(&ashly::BUILTIN_MODULES).expect("every builtin module is one");
        interpreter.set_grants(&ashly::Grants::everything());
        interpreter.set_module_path(Some(PathBuf::from("src/tests/files")));
        let served = Served { disassembles: false, debugs };
        serve_on(&mut interpreter, input, output, &served).expect("the client talks");
        drop(interpreter);
        talking.join().expect("the client ends")
    }

    #[test]
    fn a_traced_functions_calls_are_read_as_entries_whose_parts_open_in_the_inspector() {
        let answers = served(
            &[
                r#"(:entry 1 "(fn fact (n) (if (= n 0) 1 (* n (fact (- n 1)))))")"#,
                r#"(:trace 2 "user" "fact")"#,
                r#"(:entry 3 "(fact 2)")"#,
                "(:trace-entries 4 0)",
                "(:trace-entries 5 2)",
                "(:trace-entries 51 4)",
                "(:trace-entry 6 1)",
                "(:trace-inspect 7 0 0)",
                "(:trace-inspect-value 8 1)",
                "(:trace-entry 9 3)",
                "(:trace-inspect 10 0 1)",
                r#"(:trace 11 "user" "fact")"#,
                r#"(:trace 12 "user" "map")"#,
                "(:trace-clear 13)",
                "(:trace-entries 14 0)",
            ],
            None,
        );
        let number = |n: u8| format!(r#"("{n}" ":uint8" (("hexadecimal" "0x{n}" ()) ("binary" "0b{n:b}" ())) 0)"#);
        assert_eq!(
            answers,
            [
                r#"(:ok 1 ("fact" 0))"#.to_owned(),
                "(:ok 2 t)".to_owned(),
                r#"(:ok 3 ("2" 1))"#.to_owned(),
                r#"(:ok 4 ((("fact" "user")) () ((0 () "(fact 2)" "2") (1 0 "(fact 1)" "1") (2 1 "(fact 0)" "1")) 0))"#
                    .to_owned(),
                r#"(:ok 5 ((("fact" "user")) () ((2 1 "(fact 0)" "1")) 0))"#.to_owned(),
                r#"(:error 51 "malformed request")"#.to_owned(),
                r#"(:ok 6 ((:prompt "user" 1 1) ("1")))"#.to_owned(),
                format!("(:ok 7 {})", number(2)),
                format!("(:ok 8 {})", number(1)),
                r#"(:error 9 "malformed request")"#.to_owned(),
                r#"(:error 10 "malformed request")"#.to_owned(),
                "(:ok 11 ())".to_owned(),
                r#"(:error 12 "not traceable: map")"#.to_owned(),
                "(:ok 13 ())".to_owned(),
                "(:ok 14 (() () () 0))".to_owned(),
            ]
        );
    }

    #[test]
    fn profiling_turns_on_and_off_and_its_report_and_flame_graph_are_read_until_cleared() {
        let answers = served(
            &[
                r#"(:entry 1 "(fn nap () (sleep 0.03) (list 1))")"#,
                "(:profile 2)",
                r#"(:entry 3 "(nap)")"#,
                "(:profile 4)",
                "(:profile-report 5)",
                "(:profile-flame 6)",
                "(:profile-clear 7)",
                "(:profile-report 8)",
                "(:profile-flame 9)",
            ],
            None,
        );
        let started = [r#"(:ok 1 ("nap" 0))"#, "(:ok 2 t)", r#"(:ok 3 ("(1)" 1))"#, "(:ok 4 ())"];
        assert_eq!(answers[..4], started.map(String::from));
        let report = &answers[4];
        assert!(report.starts_with("(:ok 5 (() () ") && report.contains(r#" (("sleep" (:core "ashly" "#), "{report}");
        assert!(report.contains(r#" ("nap" (:prompt "user" 1 1) "#), "{report}");
        let list = report.split_once(r#" ("list" (:core) "#).map_or("", |(_, list)| list);
        assert!(list.split_once(" ((").is_some_and(|(_, made)| made.starts_with(":list 1))")), "{report}");
        let flame = &answers[5];
        let sleep = flame.contains("top level 1:1;nap 1:1;sleep ashly:");
        assert!(flame.starts_with(r#"(:ok 6 "top level 1:1"#) && sleep, "{flame}");
        assert_eq!(answers[6..], ["(:ok 7 ())", "(:ok 8 (() () 0 ()))", r#"(:ok 9 "")"#].map(String::from));
    }

    #[test]
    fn a_profiled_run_stopped_in_the_debugger_goes_on_counting_once_it_leaves_the_stop() {
        let answers = debugged(&[
            ("", r#"(:entry 1 "(fn napper () (sleep 0.03) (cons 1 ()) (first 5))")"#),
            ("", "(:profile 2)"),
            ("", r#"(:entry 3 "(list (napper) (cons 3 ()))")"#),
            ("(:debug 1", r#"(:debug-eval 4 1 0 "(cons 2 ())")"#),
            ("", r#"(:debug-return 5 1 0 "7")"#),
            ("", "(:profile-report 6)"),
        ]);
        assert_eq!(answers[3], r#"(:ok 4 "(2)")"#, "{answers:?}");
        let report = answers.iter().find(|answer| answer.starts_with("(:ok 6 ")).expect("a report");
        assert!(report.starts_with("(:ok 6 (t () "), "{report}");
        assert!(report.contains(r#"("napper" (:prompt "user" 1 1) "#) && report.contains(" ((:list 1)))"), "{report}");
        assert!(report.contains(r#"("top level" (:prompt "user" 1 1) "#), "{report}");
    }

    #[test]
    fn stickers_given_with_a_compile_record_each_value_read_as_recordings_that_open_in_the_inspector() {
        let answers = served(
            &[
                r#"(:compile 1 "user" 1 1 "(fn f (x) (+ x 1))" ((0 1 11) (1 1 7)))"#,
                r#"(:entry 2 "(list (f 1) (f 2))")"#,
                "(:stickers-fetch 3)",
                "(:sticker-recordings 4 0)",
                "(:sticker-recordings 5 1)",
                "(:sticker-recordings 6 3)",
                "(:sticker-inspect 7 1)",
                "(:sticker-inspect 8 2)",
                "(:stickers-drop 9 (0))",
                "(:stickers-fetch 10)",
                "(:stickers-break 11)",
                "(:stickers-break 12)",
                "(:stickers-clear 13)",
                "(:sticker-recordings 14 0)",
                r#"(:compile 15 "user" 1 1 "(+ 1 2)" ((0 1)))"#,
                r#"(:load 16 "src/tests/files/none.ash" ())"#,
            ],
            None,
        );
        let number = |n: u8| format!(r#"("{n}" ":uint8" (("hexadecimal" "0x{n}" ()) ("binary" "0b{n:b}" ())) 0)"#);
        assert_eq!(
            answers,
            [
                "(:stickers 1 (0))".to_owned(),
                r#"(:ok 1 "f")"#.to_owned(),
                r#"(:ok 2 ("(2 3)" 0))"#.to_owned(),
                r#"(:ok 3 ((0 2 (1 "3"))))"#.to_owned(),
                r#"(:ok 4 (() ((0 0 "2") (1 0 "3")) 0))"#.to_owned(),
                r#"(:ok 5 (() ((1 0 "3")) 0))"#.to_owned(),
                r#"(:error 6 "malformed request")"#.to_owned(),
                format!("(:ok 7 {})", number(3)),
                r#"(:error 8 "malformed request")"#.to_owned(),
                "(:ok 9 ())".to_owned(),
                "(:ok 10 ())".to_owned(),
                "(:ok 11 t)".to_owned(),
                "(:ok 12 ())".to_owned(),
                "(:ok 13 ())".to_owned(),
                "(:ok 14 (() () 0))".to_owned(),
                r#"(:error 15 "malformed request")"#.to_owned(),
                "(:stickers 16 ())".to_owned(),
                format!(
                    r#"(:error 16 "cannot load src/tests/files/none.ash: {}")"#,
                    fs::metadata("src/tests/files/none.ash").unwrap_err()
                ),
            ]
        );
    }

    #[test]
    fn a_sticker_reached_while_breaking_stops_in_the_debugger_naming_its_sticker() {
        let answers = debugged(&[
            ("", r#"(:compile 1 "user" 1 1 "(fn f (x) (+ x 1))" ((4 1 11)))"#),
            ("", "(:stickers-break 2)"),
            ("", r#"(:entry 3 "(f 1)")"#),
            ("(:debug 1", "(:debug-restart 4 1 1)"),
        ]);
        assert_eq!(answers[..4], ["(:stickers 1 (4))", r#"(:ok 1 "f")"#, "(:ok 2 t)", "(:sticker-reached 4)"]);
        assert!(
            answers[4].starts_with(r#"(:debug 1 "1:11: sticker reached: 4" (("abort" "#)
                && answers[4].contains(r#"("continue" "Continue from the stop")"#),
            "{answers:?}"
        );
        assert_eq!(answers[5..], ["(:ok 4 ())", "(:debug-end 1)", r#"(:ok 3 ("2" 0))"#]);
    }

    #[test]
    fn a_message_is_its_length_in_eight_hexadecimal_digits_and_its_text() {
        let (mut receiving, mut sending) = io::pipe().expect("a pipe");
        send(&mut sending, "(:entry 1 \"é\")").expect("the pipe takes it");
        drop(sending);
        let mut bytes = Vec::new();
        receiving.read_to_end(&mut bytes).expect("the pipe gives it");
        assert_eq!(String::from_utf8(bytes).ok(), Some("0000000f(:entry 1 \"é\")".to_owned()));
    }

    #[test]
    fn a_length_is_lowercase_hexadecimal_digits_alone_and_its_text_must_follow_whole() {
        let received = |bytes: &[u8]| receive(&mut &*bytes).map_err(|error| error.kind());
        assert_eq!(received(b"00000003(a)"), Ok("(a)".to_owned()));
        assert_eq!(received(b"+0000003(a)"), Err(io::ErrorKind::InvalidData));
        assert_eq!(received(b"0000000A(a)"), Err(io::ErrorKind::InvalidData));
        assert_eq!(received(b"ffffffff(a)"), Err(io::ErrorKind::UnexpectedEof));
    }

    #[test]
    fn an_entry_is_answered_with_its_value_as_the_repl_prints_it() {
        let answers = served(
            &[r#"(:entry 1 "(list 1 \"a\\\\b\")")"#, r#"(:entry 2 " ; none")"#, r#"(:entry 3 "(first ())")"#],
            None,
        );
        assert_eq!(answers, [r#"(:ok 1 ("(1 \"a\\\\b\")" 0))"#, "(:ok 2 ())", r#"(:error 3 "1:1: first of ()")"#]);
    }

    #[test]
    fn an_entrys_value_is_numbered_in_the_history_which_a_clear_starts_over() {
        let requests = [
            r#"(:entry 1 "(+ 1 2)")"#,
            r#"(:entry 2 "(list ##0 #1)")"#,
            "(:clear 3)",
            r#"(:entry 4 "(list #1 ##0)")"#,
            r###"(:entry 5 "##0")"###,
        ];
        let answers = served(&requests, None);
        assert_eq!(
            answers,
            [
                r#"(:ok 1 ("3" 0))"#,
                r#"(:ok 2 ("(3 3)" 1))"#,
                "(:ok 3 ())",
                r#"(:error 4 "1:10: not in the history: 0")"#,
                r#"(:error 5 "1:1: not in the history: 0")"#
            ]
        );
    }

    #[test]
    fn what_an_entry_prints_is_shown_up_to_ten_thousand_characters() {
        let answers = served(&[r#"(:entry 1 "(print (range 0 3000))")"#, r#"(:entry 2 "(print 'y)")"#], None);
        let shown: String = answers.iter().filter(|answer| answer.starts_with("(:output")).cloned().collect();
        assert!(shown.starts_with("(:output \"(0 1 2 3"), "{}", &shown[..40]);
        assert!(shown.ends_with("...)\n\")(:output \"y\n\")"), "{}", &shown[shown.len() - 80..]);
        let first = answers.iter().take_while(|answer| answer.starts_with("(:output"));
        let printed: String = first.map(|answer| &answer["(:output \"".len()..answer.len() - 2]).collect();
        assert!(printed.len() <= 10_001);
        assert!(printed.contains("\n 36 37") && printed.ends_with("...)\n"));
    }

    #[test]
    fn printed_text_is_sent_as_it_is_printed() {
        assert_eq!(served(&[r#"(:entry 1 "(print 'hi)")"#], None), ["(:output \"hi\n\")", r#"(:ok 1 ("hi" 0))"#]);
    }

    #[test]
    fn the_repl_switches_to_a_files_module_by_its_path_and_says_so_by_its_name() {
        let requests = [
            r#"(:load 1 "src/tests/files/user1/foo.ash")"#,
            r#"(:in-module 2 "src/tests/files/user1/foo.ash")"#,
            r#"(:entry 3 "(same 1 1)")"#,
            r#"(:in-module 4 "user")"#,
            r#"(:in-module 5 "pkg/user1/foo")"#,
        ];
        let answers = served(&requests, None);
        assert_eq!(
            answers,
            [
                r#"(:ok 1 "hit")"#,
                r#"(:module "pkg/user1/foo")"#,
                r#"(:ok 2 "pkg/user1/foo")"#,
                r#"(:ok 3 ("true" 0))"#,
                r#"(:module "user")"#,
                r#"(:ok 4 "user")"#,
                r#"(:module "pkg/user1/foo")"#,
                r#"(:ok 5 "pkg/user1/foo")"#
            ]
        );
    }

    #[test]
    fn a_file_outside_the_module_path_is_its_module_by_its_whole_path() {
        let file = format!("{}/src/tests/files/late.ash", env!("CARGO_MANIFEST_DIR").replace('\\', "/"));
        let module = format!("{{{}}}", file.trim_end_matches(".ash"));
        let requests =
            [format!("(:load 1 {file:?})"), format!("(:in-module 2 {file:?})"), "(:load 3 \"nope.ash\")".to_owned()];
        let answers = served(&requests.iter().map(String::as_str).collect::<Vec<_>>(), None);
        assert_eq!(answers[0], "(:ok 1 \"late\")");
        assert_eq!(answers[1..3], [format!("(:module {module:?})"), format!("(:ok 2 {module:?})")]);
        assert!(answers[3].starts_with("(:error 3 \"cannot load nope.ash: "), "{}", answers[3]);
    }

    #[test]
    fn a_load_or_a_compile_sends_the_warnings_of_its_file_before_its_answer() {
        let at = "src/tests/files/linting";
        let answers = served_with_warnings(
            &[
                &format!(r#"(:load 1 "{at}/helper.ash")"#),
                &format!(r#"(:compile 2 "{at}/helper.ash" 9 1 "(fn yell (x) (let ((y 1)) x))")"#),
                r#"(:entry 3 "(let ((z 1)) 2)")"#,
            ],
            None,
        );
        assert_eq!(
            answers,
            [
                r#"(:warnings 1 ((4 9 "unused local: unused")))"#,
                r#"(:ok 1 "shout")"#,
                r#"(:warnings 2 ((9 20 "unused local: y")))"#,
                r#"(:ok 2 "yell")"#,
                r#"(:ok 3 ("2" 0))"#
            ]
        );
    }

    #[test]
    fn a_form_compiled_at_its_place_is_placed_in_its_file() {
        let answers = served(&[r#"(:compile 1 "src/tests/files/user1/foo.ash" 10 3 "(first ())")"#], None);
        assert_eq!(answers, [r#"(:error 1 "src/tests/files/user1/foo.ash:10:3: first of ()")"#]);
    }

    #[test]
    fn definitions_signatures_macro_calls_and_expansions_are_read_as_the_module_reads_them() {
        let requests = [
            r#"(:load 1 "src/tests/files/user1/foo.ash")"#,
            r#"(:definitions 2 "src/tests/files/user1/foo.ash" "same")"#,
            r#"(:macro-p 3 "src/tests/files/user1/foo.ash" "(hit)")"#,
            r#"(:expand 4 "pkg/user1/foo" "(hit)")"#,
            r#"(:definitions 5 "src/tests/files/user9/none.ash" "same")"#,
            r#"(:signature 6 "src/tests/files/user1/foo.ash" "same")"#,
            r#"(:signature 7 "src/tests/files/user1/foo.ash" "map")"#,
            r#"(:compile 8 "user" 1 1 "(require (ashly bits) :as b)")"#,
            r#"(:signature 9 "user" "b:and")"#,
        ];
        let answers = served(&requests, None);
        let expected = [
            r#"(:ok 1 "hit")"#,
            r#"(:ok 2 ((:file "src/tests/files/user1/foo.ash" 3 1)))"#,
            "(:ok 3 t)",
            r#"(:ok 4 "(+ hits 1)")"#,
            r#"(:error 5 "not loaded: pkg/user9/none")"#,
            r#"(:ok 6 ("(same x y)"))"#,
            "(:ok 7 :core)",
            r#"(:ok 8 "true")"#,
            r#"(:ok 9 (:core "ashly/bits:and"))"#,
        ];
        assert_eq!(answers, expected);
    }

    #[test]
    fn a_name_core_writes_in_ashly_is_found_in_a_text_the_server_gives() {
        let requests =
            [r#"(:definitions 1 "user" "always")"#, r#"(:source 2 "ashly/os")"#, r#"(:source 3 "ashly/nope")"#];
        let answers = served(&requests, None);
        let line =
            ashly::core_text("ashly").and_then(|text| text.lines().position(|line| line.starts_with("(fn always ")));
        assert_eq!(answers[0], format!("(:ok 1 ((:core \"ashly\" {} 1)))", line.map_or(0, |line| line + 1)));
        assert!(answers[1].starts_with("(:ok 2 \"(shadow (time) :as base)"), "{}", answers[1]);
        assert_eq!(answers[2], r#"(:error 3 "no module of core's: ashly/nope")"#);
    }

    #[test]
    fn completions_are_the_names_a_module_writes_and_their_kinds() {
        let answers =
            served(&[r#"(:load 1 "src/tests/files/user1/foo.ash")"#, r#"(:completions 2 "pkg/user1/foo")"#], None);
        let own = r#"("both" :fn) ("hit" :macro) ("hits" :constant) ("same" :fn)"#;
        assert_eq!(answers[1], format!("(:ok 2 ({own}))"));
    }

    #[test]
    fn a_modules_tests_run_by_name_or_all_answering_each_failures_error() {
        let file = "src/tests/files/testing/dice.ash";
        let at = format!("{}/{file}", env!("CARGO_MANIFEST_DIR").replace('\\', "/"));
        let answers = served(
            &[
                &format!(r#"(:load 1 "{at}")"#),
                &format!(r#"(:test 2 "{at}" "clamp-keeps-six" "roll-stays-in-range" "nothing")"#),
                &format!(r#"(:test 3 "{at}")"#),
                r#"(:entry 4 "(test passes 1) (test fails (assert (= 1 2)))")"#,
                r#"(:test 5 "user")"#,
                r#"(:test 6 "user" "passes" 7)"#,
                r#"(:test 7 "{/nowhere}")"#,
            ],
            None,
        );
        let roll = format!(
            r#"("roll-stays-in-range" "{at}:10:3: assertion failed: (<= 1 (roll 6) 6), as (<= 1 7 6)
  in roll-stays-in-range at {at}:10:3")"#
        );
        assert_eq!(answers[1], format!(r#"(:ok 2 ({roll} ("clamp-keeps-six")))"#));
        assert!(answers[2].starts_with(&format!(r#"(:ok 3 ({roll} ("clamp-keeps-six") ("checks-by-a-helper" ""#)));
        let fails = r#"("fails" "1:29: assertion failed: (= 1 2)\n  in fails at 1:29")"#.replace("\\n", "\n");
        assert_eq!(answers[4], format!(r#"(:ok 5 (("passes") {fails}))"#));
        assert_eq!(answers[5], r#"(:error 6 "malformed request")"#);
        assert_eq!(answers[6], r#"(:error 7 "not loaded: /nowhere")"#);
    }

    #[test]
    fn a_stop_in_a_test_ends_the_request() {
        let answers = served(
            &[r#"(:entry 1 "(test spins (print 'go) (while true 1))")"#, r#"(:test 2 "user")"#],
            Some("(:output \"go\n\")"),
        );
        assert!(answers.last().is_some_and(|answer| answer.starts_with("(:error 2 ")), "{answers:?}");
    }

    #[test]
    fn a_request_the_server_cannot_read_is_answered_as_malformed() {
        let answers = served(&["(:nope 1)", "junk", r#"(:entry 2)"#], None);
        assert_eq!(
            answers,
            [
                "(:error 1 \"malformed request\")",
                "(:error -1 \"malformed request\")",
                "(:error 2 \"malformed request\")"
            ]
        );
    }

    #[test]
    fn an_interrupt_with_nothing_waiting_is_dropped() {
        let answers = served(&["(:interrupt)", r#"(:entry 1 "(+ 1 2)")"#], None);
        assert_eq!(answers, [r#"(:ok 1 ("3" 0))"#]);
    }

    #[test]
    fn an_interrupt_stops_the_request_running() {
        let answers = served(&[r#"(:entry 1 "(print 'go) (while true 1)")"#], Some("(:output \"go\n\")"));
        assert!(answers.last().is_some_and(|answer| answer.ends_with(": stopped\")")), "{answers:?}");
    }

    #[test]
    fn the_inspector_opens_a_value_and_goes_through_its_parts_back_and_forward() {
        let requests = [
            r#"(:entry 1 "(list 1 [2 3])")"#,
            "(:inspect-value 2 0)",
            "(:inspect-part 3 1)",
            "(:inspect-back 4)",
            "(:inspect-back 5)",
            "(:inspect-forward 6)",
            "(:inspect-forward 7)",
            "(:inspect-value 8 1)",
        ];
        let list = r#"("(1 [2 3])" ":list" (("0" "1" 0) ("1" "[2 3]" 1)) 0)"#;
        let vector =
            r#"("[2 3]" "(vector :int64)" (("element type" ":int64" ()) ("length" "2" ()) ("0" "2" 2) ("1" "3" 3)) 0)"#;
        let expected = [
            r#"(:ok 1 ("(1 [2 3])" 0))"#.to_owned(),
            format!("(:ok 2 {list})"),
            format!("(:ok 3 {vector})"),
            format!("(:ok 4 {list})"),
            "(:ok 5 ())".to_owned(),
            format!("(:ok 6 {vector})"),
            "(:ok 7 ())".to_owned(),
            r#"(:error 8 "not in the history: 1")"#.to_owned(),
        ];
        assert_eq!(served(&requests, None), expected);
    }

    #[test]
    fn a_view_sends_its_parts_a_page_at_a_time() {
        let requests = [r#"(:inspect 1 "user" 1 1 "(range 1 205)")"#, "(:inspect-more 2)", "(:inspect-more 3)"];
        let answers = served(&requests, None);
        assert!(answers[0].ends_with(r#"("99" "100" 99)) 105))"#), "{}", &answers[0][answers[0].len() - 40..]);
        assert!(
            answers[1].starts_with(r#"(:ok 2 ((("100" "101" 100)"#)
                && answers[1].ends_with(r#"("199" "200" 199)) 5))"#)
        );
        assert_eq!(
            answers[2],
            r#"(:ok 3 ((("200" "201" 200) ("201" "202" 201) ("202" "203" 202) ("203" "204" 203) ("204" "205" 204)) 0))"#
        );
    }

    #[test]
    fn a_kept_part_joins_the_history_as_the_newest_value() {
        let requests = [
            r#"(:inspect 1 "user" 1 1 "[4 5]")"#,
            "(:inspect-keep 2 3)",
            r#"(:entry 3 "(list #1 ##0)")"#,
            r#"(:inspect 4 "user" 1 1 "'user")"#,
            "(:inspect-keep 5 0)",
        ];
        let answers = served(&requests, None);
        assert_eq!(
            answers[1..],
            [r#"(:ok 2 ("5" 0))"#, r#"(:ok 3 ("(5 5)" 1))"#, answers[3].as_str(), r#"(:error 5 "not a value")"#]
        );
    }

    #[test]
    fn the_last_entrys_error_opens_as_its_table_until_a_clear() {
        let requests = [
            r#"(:entry 1 "(first ())")"#,
            r#"(:entry 2 "1")"#,
            "(:inspect-error 3)",
            "(:clear 4)",
            "(:inspect-error 5)",
        ];
        let answers = served(&requests, None);
        assert!(answers[2].starts_with(r#"(:ok 3 ("{:kind :missing :message \"first of ()\""#), "{}", answers[2]);
        assert!(
            answers[2]
                .contains(r#"(":frames" "({:function \"top level\" :place \"1:1\" :tail-called () :times 1})" 4)"#)
        );
        assert_eq!(answers[4], r#"(:error 5 "no error kept")"#);
    }

    #[test]
    fn a_functions_place_in_a_file_is_sent_as_the_file_and_its_line_and_column() {
        let requests = [
            r#"(:load 1 "src/tests/files/user1/foo.ash")"#,
            r##"(:inspect 2 "src/tests/files/user1/foo.ash" 9 1 "#'same")"##,
        ];
        let answers = served(&requests, None);
        let place = r#"("place" "src/tests/files/user1/foo.ash:3:1" (:file "src/tests/files/user1/foo.ash" 3 1))"#;
        assert!(answers[1].contains(place), "{}", answers[1]);
    }

    #[test]
    fn an_inspector_request_with_no_view_or_part_is_malformed() {
        let requests = [
            "(:inspect-more 1)",
            r#"(:inspect 2 "user" 1 1 "2")"#,
            "(:inspect-part 3 0)",
            "(:inspect-quit 4)",
            "(:inspect-back 5)",
        ];
        let answers = served(&requests, None);
        let malformed = |id: usize| format!("(:error {id} \"malformed request\")");
        assert_eq!(
            [&answers[0], &answers[2], &answers[3], &answers[4]],
            [&malformed(1), &malformed(3), &"(:ok 4 ())".to_owned(), &malformed(5)]
        );
    }

    #[test]
    fn an_error_stops_where_frames_show_their_variables_run_forms_and_return() {
        let answers = debugged(&[
            ("", r#"(:entry 1 "(fn f (x) (let ((n 3)) (first x) n))")"#),
            ("", r#"(:entry 2 "(list (f 5))")"#),
            ("", "(:debug-frame 3 1 0)"),
            ("", r#"(:debug-eval 4 1 0 "(+ n 1)")"#),
            ("", "(:debug-frames 5 1 1)"),
            ("", r#"(:debug-return 6 1 0 "7")"#),
            ("", r#"(:entry 7 "1")"#),
        ]);
        assert_eq!(
            answers,
            [
                r#"(:ok 1 ("f" 0))"#,
                r#"(:debug 1 "1:24: not of type :list: 5" (("abort" "Return to the top level")) ((0 "(f 5)") (1 "top level")) 0)"#,
                r#"(:ok 3 ((:prompt "user" 1 24) (("x" "gone" ()) ("n" "3" 1))))"#,
                r#"(:ok 4 "4")"#,
                r#"(:ok 5 (((1 "top level")) 0))"#,
                "(:ok 6 ())",
                "(:debug-end 1)",
                r#"(:ok 2 ("(7)" 1))"#,
                r#"(:ok 7 ("1" 2))"#,
            ]
        );
    }

    #[test]
    fn a_form_that_errs_while_stopped_stops_a_level_deeper_and_quitting_aborts_every_level() {
        let answers = debugged(&[
            ("", r#"(:entry 1 "(first 5)")"#),
            ("", r#"(:entry 2 "(+ 1 2)")"#),
            ("", r#"(:debug-eval 3 1 0 "(first 6)")"#),
            ("", "(:debug-restart 4 2 0)"),
            ("", r#"(:debug-eval 5 1 0 "(first 7)")"#),
            ("", "(:debug-quit 6)"),
            ("", r#"(:entry 7 "2")"#),
        ]);
        assert_eq!(
            answers,
            [
                r#"(:debug 1 "1:1: not of type :list: 5" (("abort" "Return to the top level")) ((0 "top level")) 0)"#,
                r#"(:ok 2 ("3" 0))"#,
                r#"(:debug 2 "1:1: not of type :list: 6" (("abort" "Return to level 1")) ((0 "top level")) 0)"#,
                "(:ok 4 ())",
                "(:debug-end 2)",
                r#"(:error 3 "1:1: not of type :list: 6")"#,
                r#"(:debug 2 "1:1: not of type :list: 7" (("abort" "Return to level 1")) ((0 "top level")) 0)"#,
                "(:ok 6 ())",
                "(:debug-end 2)",
                r#"(:error 5 "1:1: not of type :list: 7")"#,
                "(:debug-end 1)",
                r#"(:error 1 "1:1: not of type :list: 5")"#,
                r#"(:ok 7 ("2" 1))"#,
            ]
        );
    }

    #[test]
    fn an_interrupt_stops_in_the_debugger_with_a_restart_that_continues() {
        let answers = debugged(&[
            ("", r#"(:entry 1 "(print 'go) (let ((n 0)) (while (< n 3_000_000) (set n (+ n 1))) n)")"#),
            ("(:output \"go", "(:interrupt)"),
            ("(:debug 1", "(:debug-restart 2 1 1)"),
            ("(:ok 1", "(:interrupt)"),
        ]);
        assert!(
            answers[1].starts_with(r#"(:debug 1 "1:"#)
                && answers[1].contains(r#"("continue" "Continue from the stop")"#),
            "{answers:?}"
        );
        assert_eq!(answers[2..], ["(:ok 2 ())", "(:debug-end 1)", r#"(:ok 1 ("3_000_000" 0))"#]);
    }

    #[test]
    fn an_undefined_function_is_used_in_place_and_tests_never_stop() {
        let answers = debugged(&[
            ("", r#"(:entry 1 "(list (nope 2))")"#),
            ("", r#"(:debug-restart 2 1 1 "(fn (n) (* n 10))")"#),
            ("", r#"(:entry 3 "(test fails (first 1))")"#),
            ("", r#"(:test 4 "user")"#),
        ]);
        assert_eq!(
            answers[0],
            r#"(:debug 1 "1:7: undefined function: nope" (("abort" "Return to the top level") ("use" "Call another function in place of nope") ("retry" "Call nope again")) ((0 "top level")) 0)"#
        );
        assert_eq!(answers[1..4], ["(:ok 2 ())", "(:debug-end 1)", r#"(:ok 1 ("(20)" 0))"#]);
        assert!(answers[5].starts_with(r#"(:ok 4 (("fails" "1:13: not of type :list: 1"#), "{}", answers[5]);
    }

    #[test]
    fn a_debugger_request_for_another_level_or_a_missing_frame_is_malformed() {
        let answers = debugged(&[
            ("", r#"(:entry 1 "(first 5)")"#),
            ("", "(:debug-frame 2 2 0)"),
            ("", "(:debug-frame 3 1 1)"),
            ("", "(:debug-retry 4 1 3)"),
            ("", "(:debug-restart 5 1 1)"),
        ]);
        let malformed = |id: usize| format!("(:error {id} \"malformed request\")");
        assert_eq!(
            answers[1..],
            [malformed(2), malformed(3), malformed(4), malformed(5), "(:debug-end 1)".to_owned(), answers[6].clone()]
        );
    }
}
