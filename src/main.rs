mod editing;
mod editor;
mod formatting;
mod history;
mod interrupt;
mod linting;
mod output;
mod reference;
mod repl;
mod report;
mod screen;
mod server;
mod session;
mod terminal;
mod testing;

use std::ffi::OsString;
use std::io::{self, BufRead, IsTerminal, Read};
use std::path::{Path, PathBuf};
use std::process::{self, ExitCode};
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use std::{env, fs, panic, thread};

use ashly::{ErrorKind, Grants, HostValue, Input, Interpreter, Shown, Temporaries};
use mimalloc::MiMalloc;

use editing::Editing;
use formatting::Formatting;
use output::{Errors, Output};
use repl::Console;
use server::Served;
use testing::Testing;

#[global_allocator]
static ALLOCATOR: MiMalloc = MiMalloc;

const DEPTH_LIMIT: usize = 100_000;
const CHECK: &str = "--check";
const CORE_FRAMES: &str = "--core-frames";
const DISASSEMBLE: &str = "--disassemble";
const FLAME: &str = "--flame";
const FORMAT: &str = "fmt";
const GRANT_NET: &str = "--grant-net";
const GRANT_NOTHING: &str = "--grant-nothing";
const GRANT_READ: &str = "--grant-read";
const GRANT_RUN: &str = "--grant-run";
const GRANT_WRITE: &str = "--grant-write";
const HELP: &str = "--help";
const HELP_SHORT: &str = "-h";
const LINT: &str = "lint";
const PANICKED: i32 = 101;
const PASSED: &str = "--";
const PROFILE: &str = "--profile";
const REPL: &str = "--repl";
const MODULE_PATH: &str = "--module-path";
const NAMED: &str = "-n";
const MODULE_PATH_SHORT: &str = "-M";
const SCRIPT: &str = "--script";
const SERVER: &str = "--server";
const STACK: usize = 8 * 1024 * 1024;
const STEPS: &str = "--steps";
const TEST: &str = "test";
const TEXT: &str = "-e";
const TIMEOUT: &str = "--timeout";
const VERSION: &str = "--version";
const VARIABLE: &str = "ASHLY_MODULE_PATH";
const USAGE: &str = "Usage:
  ashly [options] (<file.ash> | -e <forms> | --repl)... [-- <argument>...]
  ashly [options] (<file.ash> | -e <forms> | --repl)... --script <file> [<argument>...]
  ashly [options] --server [-- <argument>...]
  ashly [-M <directory>] [--core-frames] test [-n <text>]... [<path>...] [-- <argument>...]
  ashly fmt [--check] [<path>...]
  ashly [-M <directory>] lint [<path>...]
  ashly --version | --help";
const ABOUT: &str = "ashly runs Ashly scripts and their tests, lays out and checks their source, gives you a REPL, or serves your editor.";
const OPTIONS: &str = "Options:
  -e <forms>                     Run the forms as text of the user module
  --repl                         Read entries at a prompt once the files and texts have loaded
  --script <file>                Run <file> last as a program, passing it every word after it
  --server                       Serve the editor that started ashly over standard input and output
  -M, --module-path <directory>  Find packages in <directory> in place of the module path
  --disassemble                  Print the bytecode of each form loaded in place of its value
  --core-frames                  List the frames inside core's own text in every error
  --profile                      Print each function's time and the values it made once ashly ends
  --flame <file>                 Write a flame graph of where the time went to <file>
  --steps <count>                Give each file, -e text and entry <count> steps to run in
  --timeout <seconds>            End each file, -e text and entry still running after <seconds>
  --grant-read <path>            Let the scripts read the file or directory <path> and below it
  --grant-write <path>           Let the scripts read and write <path> and below it
  --grant-net <host>[:<port>]    Let the scripts reach <host>, on <port> alone when one is given
  --grant-run                    Let the scripts run other programs
  --grant-nothing                Grant the scripts nothing the other --grant options leave out
  --version                      Print the version of ashly
  -h, --help                     Print this help
  -n <text>                      After test, run only the tests whose names hold <text>
  --check                        After fmt, list the files it would change in place of changing them
  -- <argument>...               Pass the words after it to the scripts, which os:arguments gives

Files and -e texts load in the order given, and --repl may stand anywhere among
them. -M, --disassemble, --core-frames, --profile, --flame, --steps, --timeout
and the --grant options come before the first of them. A script run as a
program begins with the line
#!/usr/bin/env -S ashly --script

The scripts reach every file, host and program the user can, unless a --grant
option is given, and then only what the --grant options name.

test loads the .ash files given, and those below the directories given or below
the working directory when none are, then runs the tests they define.

fmt lays out the .ash files given, and those below the directories given, in
place, or lays out standard input on standard output when no path is given.

lint loads the .ash files as test finds them, running only their definitions,
and prints each warning of unused names, hidden core names, unreachable forms
and calls with the wrong number of arguments.

Environment:
  ASHLY_MODULE_PATH  The module path when -M names none, else ashly/modules in
                     your data directory, as ~/.local/share/ashly/modules on Linux";

enum Command {
    Run(Program),
    Test(Program, Testing),
    Lint(Program, Vec<(String, String)>),
    Format(Formatting),
    Help,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Run,
    Repl,
    Server,
}

struct Program {
    disassembles: bool,
    core_frames: bool,
    profiling: Profiling,
    script: bool,
    mode: Mode,
    module_path: Option<PathBuf>,
    sources: Vec<Source>,
    arguments: Vec<OsString>,
    budget: Budget,
    grants: Option<Grants>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Profiling {
    report: bool,
    flame: Option<String>,
}

impl Profiling {
    fn is_given(&self) -> bool {
        self.report || self.flame.is_some()
    }
}

#[derive(Default)]
struct Afterwards {
    report: Option<String>,
    flame: Option<(String, String)>,
}

impl Afterwards {
    fn of(profiling: &Profiling, interpreter: &Interpreter) -> Self {
        if !profiling.is_given() {
            return Self::default();
        }
        let report = profiling.report.then(|| report::report(&interpreter.profile_report()));
        let flame = profiling.flame.as_ref().map(|file| (file.clone(), interpreter.profile_flame()));
        Self { report, flame }
    }

    fn finish(self, status: ExitCode) -> ExitCode {
        if let Some(report) = &self.report {
            eprint!("{report}");
        }
        let Some((file, flame)) = self.flame else { return status };
        match fs::write(&file, flame) {
            Ok(()) => status,
            Err(error) => {
                eprintln!("ashly: {}: {error}", slashed(Path::new(&file)));
                if status == ExitCode::SUCCESS { ExitCode::FAILURE } else { status }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Budget {
    steps: Option<u64>,
    timeout: Option<Duration>,
}

impl Budget {
    pub(crate) fn given<T>(self, interpreter: &mut Interpreter, load: impl FnOnce(&mut Interpreter) -> T) -> T {
        interpreter.set_steps(self.steps);
        interpreter.set_deadline(self.timeout.and_then(|timeout| Instant::now().checked_add(timeout)));
        let loaded = load(interpreter);
        interpreter.set_steps(None);
        interpreter.set_deadline(None);
        loaded
    }

    #[cfg(test)]
    pub(crate) fn of(steps: Option<u64>, timeout: Option<Duration>) -> Self {
        Self { steps, timeout }
    }

    fn is_given(self) -> bool {
        self.steps.is_some() || self.timeout.is_some()
    }
}

struct Source {
    file: Option<String>,
    text: String,
}

#[derive(Debug, PartialEq, Eq)]
enum Failure {
    Error(String),
    Interrupted(String),
    Exit(u8),
}

impl From<String> for Failure {
    fn from(error: String) -> Self {
        Self::Error(error)
    }
}

struct StandardInput;

impl Input for StandardInput {
    fn line(&mut self, into: &mut Vec<u8>) -> io::Result<usize> {
        output::settle();
        io::stdin().lock().read_until(b'\n', into)
    }

    fn rest(&mut self, into: &mut Vec<u8>) -> io::Result<usize> {
        output::settle();
        io::stdin().lock().read_to_end(into)
    }
}

static TEMPORARIES: OnceLock<Temporaries> = OnceLock::new();

fn ends_on_panic() {
    let shown = panic::take_hook();
    panic::set_hook(Box::new(move |panic| {
        editing::abandon();
        output::abandon();
        shown(panic);
        if let Some(temporaries) = TEMPORARIES.get() {
            temporaries.remove();
        }
        process::exit(PANICKED);
    }));
}

fn main() -> ExitCode {
    ends_on_panic();
    let ran = thread::Builder::new()
        .stack_size(STACK)
        .spawn(|| {
            let ran = started();
            output::end();
            ran
        })
        .map_err(|error| Failure::Error(error.to_string()))
        .map(|runner| {
            output::watch();
            runner.join().unwrap_or_else(|panic| panic::resume_unwind(panic))
        });
    let (shown, afterwards) = ran.unwrap_or_else(|failure| (Err(failure), Afterwards::default()));
    match shown {
        Ok(shown) => {
            output::last(shown.as_bytes());
            afterwards.finish(ExitCode::SUCCESS)
        }
        Err(Failure::Error(error)) => {
            output::tell(format!("{error}\n").as_bytes());
            afterwards.finish(ExitCode::FAILURE)
        }
        Err(Failure::Interrupted(error)) => {
            output::tell(format!("{error}\n").as_bytes());
            let _ = afterwards.finish(ExitCode::SUCCESS);
            interrupt::ended()
        }
        Err(Failure::Exit(status)) => {
            output::settle();
            afterwards.finish(ExitCode::from(status))
        }
    }
}

fn started() -> (Result<String, Failure>, Afterwards) {
    let words: Vec<OsString> = env::args_os().skip(1).collect();
    if words == [VERSION] {
        return (Ok(format!("ashly {}\n", env!("ASHLY_VERSION"))), Afterwards::default());
    }
    let done = |shown| (shown, Afterwards::default());
    match read(words, env::var_os(VARIABLE)) {
        Err(error) => done(Err(Failure::Error(error))),
        Ok(Command::Run(program)) => ran(&program),
        Ok(Command::Test(program, testing)) => {
            let mut interpreter = interpreter(&program);
            interrupt::ends_on_another(interpreter.stop_flag());
            done(testing::run(&mut interpreter, &testing))
        }
        Ok(Command::Lint(program, files)) => {
            let mut interpreter = interpreter(&program);
            interrupt::ends_on_another(interpreter.stop_flag());
            done(linting::run(&mut interpreter, &files))
        }
        Ok(Command::Format(formatting)) => done(formatting::run(&formatting)),
        Ok(Command::Help) => done(Ok(help())),
    }
}

fn ran(program: &Program) -> (Result<String, Failure>, Afterwards) {
    if program.mode == Mode::Server {
        return (serve(program), Afterwards::default());
    }
    let mut interpreter = interpreter(program);
    let shown = if program.mode == Mode::Repl {
        converse(program, &mut interpreter)
    } else {
        interrupt::ends_on_another(interpreter.stop_flag());
        run(program, &mut interpreter)
    };
    (shown, Afterwards::of(&program.profiling, &interpreter))
}

fn converse(program: &Program, interpreter: &mut Interpreter) -> Result<String, Failure> {
    let prompts = io::stdin().is_terminal();
    if prompts {
        interrupt::sets(interpreter.stop_flag());
    }
    match load(interpreter, program) {
        Err(Failure::Error(error) | Failure::Interrupted(error)) => output::tell(format!("{error}\n").as_bytes()),
        Err(exit) => return Err(exit),
        Ok(_) => {}
    }
    let edits = prompts && io::stdout().is_terminal() && env::var_os("TERM").is_none_or(|term| term != "dumb");
    let mut editing = None;
    if edits {
        let data = ashly::data_dir().map(|data| data.join("ashly"));
        let (mut started, told) =
            Editing::new(data.as_ref().map(|data| data.join("history")), data.map(|data| data.join("session.ash")));
        if let Some(told) = told {
            eprintln!("{told}");
        }
        interpreter.record_entries();
        started.offer(interpreter, &mut io::stdout(), &mut io::stderr()).map_err(|error| error.to_string())?;
        editing = Some(started);
    }
    let shows_values = !program.disassembles;
    let budget = program.budget;
    let mut console =
        Console { input: StandardInput, output: Output, errors: Errors, prompts, shows_values, editing, budget };
    match console.run(interpreter).map_err(|error| error.to_string())? {
        Some(status) => Err(Failure::Exit(status)),
        None => Ok(String::new()),
    }
}

fn serve(program: &Program) -> Result<String, Failure> {
    let mut interpreter = interpreter(program);
    let served = Served { disassembles: program.disassembles, debugs: true };
    server::serve(&mut interpreter, &served).map_err(|error| error.to_string())?;
    Ok(String::new())
}

fn interpreter(program: &Program) -> Interpreter {
    let mut interpreter = Interpreter::new(DEPTH_LIMIT);
    let _ = TEMPORARIES.set(interpreter.temporaries());
    interpreter.allow_modules(&ashly::BUILTIN_MODULES).expect("every builtin module is one");
    interpreter.set_grants(program.grants.as_ref().unwrap_or(&Grants::everything()));
    interpreter.set_module_path(program.module_path.clone());
    interpreter.pass_arguments(program.arguments.iter().cloned());
    if program.mode != Mode::Server {
        if io::stdout().is_terminal() {
            interpreter.print_on_screen(|text| output::print(text.as_bytes()));
        } else {
            interpreter.print(|text| output::print(text.as_bytes()));
        }
        if io::stderr().is_terminal() {
            interpreter.print_errors_on_screen(|text| output::tell(text.as_bytes()));
        } else {
            interpreter.print_errors(|text| output::tell(text.as_bytes()));
        }
        interpreter.read_input_from(StandardInput);
        interpreter.answer_terminals(terminal::answer);
    }
    if program.disassembles {
        interpreter.disassemble(|listing| output::print(format!("{listing}\n").as_bytes()));
    }
    if program.core_frames {
        interpreter.show_core_frames();
    }
    if program.profiling.is_given() {
        interpreter.set_profiling(true);
    }
    interpreter
}

fn run(program: &Program, interpreter: &mut Interpreter) -> Result<String, Failure> {
    let last = load(interpreter, program)?;
    Ok(if program.disassembles || program.script { String::new() } else { format!("{}\n", Shown(&last)) })
}

fn help() -> String {
    format!("{ABOUT}\n\n{USAGE}\n\n{OPTIONS}\n")
}

fn usage(wrong: &str) -> String {
    format!("ashly: {wrong}\n\n{USAGE}\n\nRun `ashly --help` to see what each option does.")
}

fn read(words: Vec<OsString>, variable: Option<OsString>) -> Result<Command, String> {
    if words.is_empty() {
        return Err(help().trim_end().to_owned());
    }
    let (mut disassembles, mut core_frames, mut converses, mut serves, mut script) =
        (false, false, false, false, false);
    let mut budget = Budget::default();
    let mut profiling = Profiling::default();
    let mut grants: Option<Grants> = None;
    let (mut named, mut given) = (None, Vec::new());
    let mut words = words.into_iter();
    let mut next = || words.next().map(text).transpose();
    let mut arguments = Vec::new();
    let mut testing = None;
    while let Some(word) = next()? {
        match word.as_str() {
            TEST if given.is_empty() => {
                if disassembles || converses || serves || budget.is_given() || grants.is_some() || profiling.is_given()
                {
                    return Err(usage("test takes only -M and --core-frames before it"));
                }
                let (mut names, mut paths) = (Vec::new(), Vec::new());
                while let Some(word) = next()? {
                    match word.as_str() {
                        PASSED => {
                            arguments.extend(words);
                            break;
                        }
                        HELP | HELP_SHORT => return Ok(Command::Help),
                        NAMED => names.push(next()?.ok_or_else(|| usage("-n needs a text after it"))?),
                        VERSION => return Err(usage("--version stands alone")),
                        _ if word.len() > 1 && word.starts_with('-') => {
                            return Err(usage(&format!("unknown option: {word}")));
                        }
                        _ => paths.push(word),
                    }
                }
                testing = Some((names, paths));
                break;
            }
            LINT if given.is_empty() => {
                let profiles = profiling.is_given();
                if disassembles
                    || core_frames
                    || converses
                    || serves
                    || budget.is_given()
                    || grants.is_some()
                    || profiles
                {
                    return Err(usage("lint takes only -M before it"));
                }
                let mut paths = Vec::new();
                while let Some(word) = next()? {
                    match word.as_str() {
                        HELP | HELP_SHORT => return Ok(Command::Help),
                        VERSION => return Err(usage("--version stands alone")),
                        _ if word.len() > 1 && word.starts_with('-') => {
                            return Err(usage(&format!("unknown option: {word}")));
                        }
                        _ => paths.push(word),
                    }
                }
                let module_path = match named {
                    Some(named) => Some(named),
                    None => ashly::module_path(variable)?,
                };
                let (sources, mode) = (Vec::new(), Mode::Run);
                let program = Program {
                    disassembles,
                    core_frames,
                    profiling,
                    script,
                    mode,
                    module_path,
                    sources,
                    arguments,
                    budget,
                    grants,
                };
                return Ok(Command::Lint(program, testing::files(&paths)?));
            }
            FORMAT if given.is_empty() => {
                let given = named.is_some() || budget.is_given() || grants.is_some() || profiling.is_given();
                if disassembles || core_frames || converses || serves || given {
                    return Err(usage("fmt takes no option before it"));
                }
                let (mut check, mut paths) = (false, Vec::new());
                while let Some(word) = next()? {
                    match word.as_str() {
                        HELP | HELP_SHORT => return Ok(Command::Help),
                        CHECK => check = true,
                        VERSION => return Err(usage("--version stands alone")),
                        _ if word.len() > 1 && word.starts_with('-') => {
                            return Err(usage(&format!("unknown option: {word}")));
                        }
                        _ => paths.push(word),
                    }
                }
                return Ok(Command::Format(Formatting { check, paths }));
            }
            PASSED => {
                arguments.extend(words);
                break;
            }
            SCRIPT => {
                let file = next()?.ok_or_else(|| usage(&format!("{SCRIPT} needs a file after it")))?;
                given.push((Some(file), String::new()));
                script = true;
                arguments.extend(words);
                break;
            }
            HELP | HELP_SHORT => return Ok(Command::Help),
            DISASSEMBLE | CORE_FRAMES | PROFILE | FLAME | MODULE_PATH | MODULE_PATH_SHORT | STEPS | TIMEOUT
            | GRANT_READ | GRANT_WRITE | GRANT_NET | GRANT_RUN | GRANT_NOTHING
                if !given.is_empty() =>
            {
                return Err(usage(&format!("{word} comes before the first file or -e")));
            }
            GRANT_READ | GRANT_WRITE => {
                let path = next()?.filter(|path| !path.is_empty());
                let path = path.ok_or_else(|| usage(&format!("{word} needs a path after it")))?;
                let granted = grants.take().unwrap_or_default();
                grants = Some(if word == GRANT_READ { granted.read(path) } else { granted.write(path) });
            }
            GRANT_NET => {
                let wanted = || usage(&format!("{word} needs a host, and a port from 0 to 65535 if any, after it"));
                let (host, port) = next()?.as_deref().and_then(host_and_port).ok_or_else(wanted)?;
                grants = Some(grants.take().unwrap_or_default().host(host, port));
            }
            GRANT_RUN => grants = Some(grants.take().unwrap_or_default().programs()),
            GRANT_NOTHING => grants = Some(grants.take().unwrap_or_default()),
            STEPS => {
                let count = next()?.as_deref().and_then(steps);
                budget.steps = Some(count.ok_or_else(|| usage(&format!("{word} needs a whole number after it")))?);
            }
            TIMEOUT => {
                let seconds = next()?.as_deref().and_then(seconds);
                budget.timeout =
                    Some(seconds.ok_or_else(|| usage(&format!("{word} needs a number of seconds after it")))?);
            }
            DISASSEMBLE => disassembles = true,
            CORE_FRAMES => core_frames = true,
            PROFILE => profiling.report = true,
            FLAME => {
                let file = next()?.filter(|file| !file.is_empty());
                profiling.flame = Some(file.ok_or_else(|| usage(&format!("{word} needs a file after it")))?);
            }
            REPL => converses = true,
            SERVER => serves = true,
            MODULE_PATH | MODULE_PATH_SHORT => {
                let directory = next()?.ok_or_else(|| usage(&format!("{word} needs a directory after it")))?;
                named = Some(PathBuf::from(directory));
            }
            TEXT => given.push((None, next()?.ok_or_else(|| usage("-e needs forms after it"))?)),
            VERSION => return Err(usage("--version stands alone")),
            _ if word.len() > 1 && word.starts_with('-') => return Err(usage(&format!("unknown option: {word}"))),
            _ => given.push((Some(word), String::new())),
        }
    }
    if let Some((names, paths)) = testing {
        let module_path = match named {
            Some(named) => Some(named),
            None => ashly::module_path(variable)?,
        };
        let testing = Testing { names, files: testing::files(&paths)? };
        let (sources, mode) = (Vec::new(), Mode::Run);
        let program = Program {
            disassembles,
            core_frames,
            profiling,
            script,
            mode,
            module_path,
            sources,
            arguments,
            budget,
            grants,
        };
        return Ok(Command::Test(program, testing));
    }
    if serves && converses {
        return Err(usage("--server and --repl cannot both be given"));
    }
    if serves && budget.is_given() {
        return Err(usage("--server takes no --steps or --timeout, since the editor loads its texts"));
    }
    if serves && grants.is_some() {
        return Err(usage("--server takes no --grant option, since the editor loads its texts"));
    }
    if serves && profiling.is_given() {
        return Err(usage("--server takes no --profile or --flame, since the editor profiles through its requests"));
    }
    if serves && !given.is_empty() {
        return Err(usage("--server takes no file or -e text, since the editor loads them"));
    }
    if given.is_empty() && !converses && !serves {
        return Err(usage("nothing to run: give a file, -e and forms, --repl or --server"));
    }
    let mode = match (serves, converses) {
        (true, _) => Mode::Server,
        (false, true) => Mode::Repl,
        (false, false) => Mode::Run,
    };
    let module_path = match named {
        Some(named) => Some(named),
        None => ashly::module_path(variable)?,
    };
    let mut sources = Vec::with_capacity(given.len());
    let last = given.len().saturating_sub(1);
    for (index, (file, text)) in given.into_iter().enumerate() {
        sources.push(match file {
            None => Source { file: None, text },
            Some(file) => {
                let named = |error| format!("{}: {error}", slashed(Path::new(&file)));
                let any_name = script && index == last;
                if !(any_name || file.ends_with(".ash")) {
                    return Err(named("not an .ash file".to_owned()));
                }
                let text = fs::read_to_string(&file).map_err(|error| named(error.to_string()))?;
                Source { file: Some(file), text }
            }
        });
    }
    Ok(Command::Run(Program {
        disassembles,
        core_frames,
        profiling,
        script,
        mode,
        module_path,
        sources,
        arguments,
        budget,
        grants,
    }))
}

fn host_and_port(word: &str) -> Option<(String, Option<u16>)> {
    let (host, port) = match word.strip_prefix('[') {
        Some(bracketed) => {
            let (host, rest) = bracketed.split_once(']')?;
            (host, if rest.is_empty() { None } else { Some(rest.strip_prefix(':')?) })
        }
        None => match word.split_once(':') {
            Some((host, port)) if !port.contains(':') => (host, Some(port)),
            _ => (word, None),
        },
    };
    let port = match port {
        Some(port) if port.bytes().all(|byte| byte.is_ascii_digit()) => Some(port.parse().ok()?),
        Some(_) => return None,
        None => None,
    };
    (!host.is_empty()).then(|| (host.to_owned(), port))
}

fn steps(word: &str) -> Option<u64> {
    let bytes = word.as_bytes();
    let digits = bytes.first().is_some_and(u8::is_ascii_digit) && bytes.last().is_some_and(u8::is_ascii_digit);
    let separated = bytes.iter().all(|&byte| byte.is_ascii_digit() || byte == b'_');
    if !digits || !separated {
        return None;
    }
    word.replace('_', "").parse().ok()
}

fn seconds(word: &str) -> Option<Duration> {
    let seconds: f64 = word.parse().ok().filter(|_| word.bytes().all(|byte| byte.is_ascii_digit() || byte == b'.'))?;
    Duration::try_from_secs_f64(seconds).ok()
}

fn text(word: OsString) -> Result<String, String> {
    word.into_string().map_err(|word| format!("{}: not valid UTF-8", word.to_string_lossy()))
}

fn slashed(path: &Path) -> String {
    let shown = path.display().to_string();
    if cfg!(windows) { shown.replace('\\', "/") } else { shown }
}

fn load(interpreter: &mut Interpreter, program: &Program) -> Result<HostValue, Failure> {
    let nothing = HostValue::list([]).map_err(|error| error.to_string())?;
    program.sources.iter().try_fold(nothing, |_, Source { file, text }| {
        let loaded = program.budget.given(interpreter, |interpreter| match file {
            Some(file) => interpreter.load_file(file, text),
            None => interpreter.load(text),
        });
        loaded.map_err(|error| match error.exit_status() {
            Some(status) => Failure::Exit(status),
            None if error.kind() == ErrorKind::Stopped => Failure::Interrupted(error.to_string()),
            None => Failure::Error(error.to_string()),
        })
    })
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::path::{Path, PathBuf};
    use std::time::Duration;

    use super::{
        Budget, Command, DEPTH_LIMIT, Failure, Mode, PANICKED, Profiling, Program, Source, ends_on_panic, help,
        host_and_port, interpreter, read, slashed, usage,
    };

    const FILES: &str = "src/tests/files";
    const MODULES: &str = "src/tests/files/paths/modules";
    const DOWNLOADS: &str = "src/tests/files/paths/downloads";

    fn loaded(sources: &[(&str, &str)]) -> Result<String, String> {
        let source =
            |&(file, text): &(&str, &str)| Source { file: Some(format!("{FILES}/{file}.ash")), text: text.to_owned() };
        let sources = sources.iter().map(source).collect();
        let program = Program {
            disassembles: false,
            core_frames: false,
            profiling: Profiling::default(),
            script: false,
            mode: Mode::Run,
            module_path: None,
            sources,
            arguments: Vec::new(),
            budget: Budget::default(),
            grants: None,
        };
        run(&program)
            .map(|shown| shown.trim_end().to_owned())
            .map_err(|failure| failed(failure).replace(&format!("{FILES}/"), ""))
    }

    fn running() -> Program {
        Program {
            disassembles: false,
            core_frames: false,
            profiling: Profiling::default(),
            script: false,
            mode: Mode::Run,
            module_path: None,
            sources: Vec::new(),
            arguments: Vec::new(),
            budget: Budget::default(),
            grants: None,
        }
    }

    #[test]
    fn a_panic_removes_the_scripts_temporaries_and_ends_with_the_status_of_a_panic() {
        const CRASHING: &str = "ASHLY_TEST_CRASHING";
        if std::env::var_os(CRASHING).is_some() {
            ends_on_panic();
            let mut interpreter = interpreter(&running());
            let made =
                interpreter.load("(require (ashly file)) (file:temporary-directory)").expect("a temporary is made");
            eprintln!("made {}", &*made.as_str().expect("a path"));
            panic!("the panic a crash of the runner stands for");
        }
        let test = std::env::current_exe().expect("the tests are a program");
        let ran = std::process::Command::new(test)
            .args([
                "tests::a_panic_removes_the_scripts_temporaries_and_ends_with_the_status_of_a_panic",
                "--exact",
                "--nocapture",
            ])
            .env(CRASHING, "1")
            .output()
            .expect("the tests run");
        let shown = String::from_utf8_lossy(&ran.stderr);
        let made = shown.lines().find_map(|line| line.strip_prefix("made ")).expect("the temporary is named");
        assert!(shown.contains("the panic a crash of the runner stands for"), "{shown}");
        assert_eq!(ran.status.code(), Some(PANICKED), "{shown}");
        assert!(!Path::new(made).exists(), "{made}");
    }

    fn run(program: &Program) -> Result<String, Failure> {
        super::run(program, &mut interpreter(program))
    }

    fn failed(failure: Failure) -> String {
        match failure {
            Failure::Error(error) | Failure::Interrupted(error) => error,
            Failure::Exit(status) => format!("exit {status}"),
        }
    }

    fn program(words: Vec<OsString>, variable: Option<OsString>) -> Result<Program, String> {
        match read(words, variable)? {
            Command::Run(program) => Ok(program),
            Command::Test(..) => Err("test".to_owned()),
            Command::Format(_) => Err("fmt".to_owned()),
            Command::Lint(..) => Err("lint".to_owned()),
            Command::Help => Err("help".to_owned()),
        }
    }

    fn ran_with(variable: Option<&str>, arguments: &[&str]) -> Result<String, String> {
        let program = program(arguments.iter().map(OsString::from).collect(), variable.map(OsString::from))?;
        run(&program).map(|shown| shown.trim_end().to_owned()).map_err(failed)
    }

    fn ran(arguments: &[&str]) -> Result<String, String> {
        ran_with(None, arguments)
    }

    fn here(shown: &str) -> String {
        shown.replace(&format!("{}/", slashed(Path::new(env!("CARGO_MANIFEST_DIR")))), "")
    }

    #[test]
    fn later_files_reach_earlier_ones_by_requiring_them_and_the_last_value_prints() {
        assert_eq!(
            loaded(&[("lib", "(fn twice (x) (+ x x)) (export twice)"), ("main", "(require lib) (lib:twice 21)")]),
            Ok("42".to_owned())
        );
    }

    #[test]
    fn an_error_names_the_file_it_came_from() {
        assert_eq!(loaded(&[("a", "1"), ("b", "\n(first ())")]), Err("b.ash:2:1: first of ()".to_owned()));
    }

    #[test]
    fn a_file_that_cannot_be_read_or_is_no_ash_file_is_named_in_the_error() {
        assert!(ran(&["missing.ash"]).is_err_and(|error| error.starts_with("missing.ash: ")));
        assert_eq!(ran(&["late"]), Err("late: not an .ash file".to_owned()));
    }

    #[test]
    fn calls_wait_as_deep_as_the_depth_limit() {
        let text = format!("(fn down (n) (if (= n 1) 1 (+ 1 (down (- n 1))))) (down {DEPTH_LIMIT})");
        assert_eq!(loaded(&[("a", &text)]), Ok("100_000".to_owned()));
    }

    #[test]
    fn the_text_after_e_loads_in_place_of_a_file() {
        assert_eq!(ran(&["-e", "(+ 1 2)"]), Ok("3".to_owned()));
        assert_eq!(ran(&["-e", "(const a 1) (+ a 1)"]), Ok("2".to_owned()));
    }

    #[test]
    fn files_and_texts_load_in_the_order_given() {
        assert_eq!(ran(&["src/tests/files/late.ash", "-e", "(fn f () 'f)", "-e", "(f)"]), Ok("f".to_owned()));
        let shown = ran(&["-e", "1", "src/tests/files/late.ash"]).map(|shown| here(&shown));
        assert_eq!(shown, Ok("late".to_owned()));
    }

    #[test]
    fn an_error_in_a_text_has_its_place_and_no_name() {
        assert_eq!(
            ran(&["src/tests/files/late.ash", "-e", "(require late)"]),
            Err("1:1: relative path with no file: late".to_owned())
        );
        assert_eq!(ran(&["-e", "(first ())"]), Err("1:1: first of ()".to_owned()));
        assert_eq!(ran(&["-e", ""]), Err("1:1: no forms".to_owned()));
    }

    #[test]
    fn an_error_lists_its_frames_and_core_frames_shows_those_inside_core() {
        let text = "(fn f (x) (first x))\n(map 'f '(1))";
        assert_eq!(
            ran(&["-e", text]),
            Err("1:11: not of type :list: 1\n  in f at 1:11\n  in top level at 2:1".to_owned())
        );
        let shown = ran(&["--core-frames", "-e", text]).unwrap_err();
        let lines: Vec<&str> = shown.lines().collect();
        assert_eq!(lines.first(), Some(&"1:11: not of type :list: 1"));
        assert_eq!(lines.get(1), Some(&"  in f at 1:11"));
        assert!(lines.get(2).is_some_and(|line| line.starts_with("  in map at ashly:")), "{shown}");
        assert_eq!(lines.last(), Some(&"  in top level at 2:1"));
    }

    #[test]
    fn a_mistaken_command_line_says_what_is_wrong_beside_the_usage() {
        let nothing = "nothing to run: give a file, -e and forms, --repl or --server";
        let served = "--server takes no file or -e text, since the editor loads them";
        for (arguments, wrong) in [
            (&["-e", "1", "-e"][..], "-e needs forms after it"),
            (&["-M"], "-M needs a directory after it"),
            (&["--module-path"], "--module-path needs a directory after it"),
            (&["-M", "a"], nothing),
            (&["--disassemble"], nothing),
            (&["--", "-e", "1"], nothing),
            (&["-e", "1", "-M", "a"], "-M comes before the first file or -e"),
            (&["src/tests/files/late.ash", "--disassemble"], "--disassemble comes before the first file or -e"),
            (&["-e", "1", "--core-frames"], "--core-frames comes before the first file or -e"),
            (&["--root", "a"], "unknown option: --root"),
            (&["-e", "1", "--version"], "--version stands alone"),
            (&["--server", "-e", "1"], served),
            (&["src/tests/files/late.ash", "--server"], served),
            (&["--repl", "--server"], "--server and --repl cannot both be given"),
            (&["-e", "1", "--script"], "--script needs a file after it"),
            (&["--server", "--script", "src/tests/files/paths/script"], served),
            (&["--repl", "test"], "test takes only -M and --core-frames before it"),
            (&["--disassemble", "test"], "test takes only -M and --core-frames before it"),
            (&["test", "--core-frames"], "unknown option: --core-frames"),
            (&["test", "a", "-n"], "-n needs a text after it"),
            (&["test", "--version"], "--version stands alone"),
            (&["--repl", "fmt"], "fmt takes no option before it"),
            (&["-M", "a", "fmt"], "fmt takes no option before it"),
            (&["fmt", "--core-frames"], "unknown option: --core-frames"),
            (&["fmt", "--version"], "--version stands alone"),
            (&["--core-frames", "lint"], "lint takes only -M before it"),
            (&["lint", "-n", "a"], "unknown option: -n"),
            (&["--steps"], "--steps needs a whole number after it"),
            (&["--steps", "x", "-e", "1"], "--steps needs a whole number after it"),
            (&["--steps", "-1", "-e", "1"], "--steps needs a whole number after it"),
            (&["--steps", "_1", "-e", "1"], "--steps needs a whole number after it"),
            (&["--timeout", "-e", "1"], "--timeout needs a number of seconds after it"),
            (&["--timeout", "-0.5", "-e", "1"], "--timeout needs a number of seconds after it"),
            (&["--timeout", "1e3", "-e", "1"], "--timeout needs a number of seconds after it"),
            (&["-e", "1", "--steps", "5"], "--steps comes before the first file or -e"),
            (&["-e", "1", "--timeout", "5"], "--timeout comes before the first file or -e"),
            (&["--steps", "5", "--server"], "--server takes no --steps or --timeout, since the editor loads its texts"),
            (
                &["--timeout", "5", "--server"],
                "--server takes no --steps or --timeout, since the editor loads its texts",
            ),
            (&["--steps", "5", "test"], "test takes only -M and --core-frames before it"),
            (&["--timeout", "5", "lint"], "lint takes only -M before it"),
            (&["--steps", "5", "fmt"], "fmt takes no option before it"),
            (&["--flame"], "--flame needs a file after it"),
            (&["--flame", "", "-e", "1"], "--flame needs a file after it"),
            (&["-e", "1", "--profile"], "--profile comes before the first file or -e"),
            (&["-e", "1", "--flame", "a"], "--flame comes before the first file or -e"),
            (
                &["--profile", "--server"],
                "--server takes no --profile or --flame, since the editor profiles through its requests",
            ),
            (
                &["--flame", "a", "--server"],
                "--server takes no --profile or --flame, since the editor profiles through its requests",
            ),
            (&["--profile", "test"], "test takes only -M and --core-frames before it"),
            (&["--flame", "a", "lint"], "lint takes only -M before it"),
            (&["--profile", "fmt"], "fmt takes no option before it"),
            (&["--grant-read"], "--grant-read needs a path after it"),
            (&["--grant-write", "", "-e", "1"], "--grant-write needs a path after it"),
            (
                &["--grant-net", ":80", "-e", "1"],
                "--grant-net needs a host, and a port from 0 to 65535 if any, after it",
            ),
            (
                &["--grant-net", "a:65536", "-e", "1"],
                "--grant-net needs a host, and a port from 0 to 65535 if any, after it",
            ),
            (&["-e", "1", "--grant-run"], "--grant-run comes before the first file or -e"),
            (&["-e", "1", "--grant-nothing"], "--grant-nothing comes before the first file or -e"),
            (&["--grant-nothing", "--server"], "--server takes no --grant option, since the editor loads its texts"),
            (&["--grant-run", "test"], "test takes only -M and --core-frames before it"),
            (&["--grant-run", "lint"], "lint takes only -M before it"),
            (&["--grant-run", "fmt"], "fmt takes no option before it"),
        ] {
            assert_eq!(ran(arguments), Err(usage(wrong)), "{arguments:?}");
        }
    }

    #[test]
    fn steps_and_timeout_give_each_file_and_text_its_own_budget() {
        assert_eq!(ran(&["--steps", "1_000", "-e", "(for (i 1_000_000) i)"]), Err("1:6: out of steps".to_owned()));
        let each = ["--steps", "300", "-e", "(for (i 200) i) 1", "-e", "(for (i 200) i) 2"];
        assert_eq!(ran(&each), Ok("2".to_owned()));
        let spun = ran(&["--timeout", "0.05", "-e", "(fn spin () (spin)) (spin)"]);
        assert!(spun.as_ref().is_err_and(|error| error.starts_with("1:13: out of time\n")), "{spun:?}");
        assert_eq!(ran(&["--timeout", "10", "-e", "(for (i 1000) i) 3"]), Ok("3".to_owned()));
        let read = program(["--steps", "7", "--timeout", "2.5", "-e", "1"].map(OsString::from).to_vec(), None);
        assert_eq!(read.map(|program| program.budget), Ok(Budget::of(Some(7), Some(Duration::from_millis(2500)))));
    }

    #[test]
    fn profile_and_flame_profile_the_run_and_may_go_with_the_repl() {
        let read = |words: &[&str]| program(words.iter().map(OsString::from).collect(), None);
        let both = read(&["--profile", "--flame", "out.folded", "--repl"]).map(|program| program.profiling);
        assert_eq!(both, Ok(Profiling { report: true, flame: Some("out.folded".to_owned()) }));
        assert_eq!(read(&["-e", "1"]).map(|program| program.profiling), Ok(Profiling::default()));
        let program = read(&["--profile", "-e", "1"]).unwrap();
        assert!(interpreter(&program).profiling());
    }

    #[test]
    fn grant_options_grant_a_run_only_what_they_name() {
        let asked = "(require (ashly file)) (require (ashly net)) (require (ashly process))
                     (list (file:granted? \"Cargo.toml\") (file:granted? \"src/main.rs\" :write true)
                           (net:granted? \"localhost\" 8080) (net:granted? \"::1\" 1) (process:granted?))";
        assert_eq!(ran(&["-e", asked]), Ok("(true true true true true)".to_owned()));
        assert_eq!(ran(&["--grant-nothing", "-e", asked]), Ok("(false false false false false)".to_owned()));
        let granted = ["--grant-read", ".", "--grant-write", "src", "--grant-net", "localhost:8080", "--grant-net"];
        let all = ran(&[&granted[..], &["[::1]", "--grant-run", "-e", asked]].concat());
        assert_eq!(all, Ok("(true true true true true)".to_owned()));
        let read = ran(&["--grant-read", "src", "-e", "(require (ashly file)) (file:size \"Cargo.toml\")"]);
        assert_eq!(read, Err("1:24: cannot read Cargo.toml: not granted".to_owned()));
    }

    #[test]
    fn a_net_grant_is_a_host_with_one_port_or_none() {
        for (word, wanted) in [
            ("example.com", Some(("example.com", None))),
            ("example.com:443", Some(("example.com", Some(443)))),
            ("[::1]:8080", Some(("::1", Some(8080)))),
            ("[::1]", Some(("::1", None))),
            ("::1", Some(("::1", None))),
            ("a:", None),
            (":80", None),
            ("a:65536", None),
            ("a:+1", None),
            ("[::1]8080", None),
            ("[]:80", None),
            ("", None),
        ] {
            let wanted = wanted.map(|(host, port)| (host.to_owned(), port));
            assert_eq!(host_and_port(word), wanted, "{word}");
        }
    }

    #[test]
    fn no_words_show_the_whole_help_and_help_anywhere_before_two_dashes_asks_for_it() {
        assert_eq!(ran(&[]), Err(help().trim_end().to_owned()));
        for arguments in [
            &["--help"][..],
            &["-h"],
            &["-e", "1", "--help"],
            &["--server", "-h"],
            &["test", "a", "-h"],
            &["fmt", "-h"],
        ] {
            let words = arguments.iter().map(OsString::from).collect();
            assert!(matches!(read(words, None), Ok(Command::Help)), "{arguments:?}");
        }
        let after = ran(&["-e", "(require (ashly os)) (os:arguments)", "--", "--help"]);
        assert_eq!(after, Ok(r#"("--help")"#.to_owned()));
    }

    #[test]
    fn the_words_after_two_dashes_are_the_scripts_arguments_and_load_nothing() {
        let arguments = |words: &[&str]| ran(&[&["-e", "(require (ashly os)) (os:arguments)"], words].concat());
        assert_eq!(arguments(&[]), Ok("()".to_owned()));
        assert_eq!(arguments(&["--"]), Ok("()".to_owned()));
        assert_eq!(
            arguments(&["--", "a.ash", "two words", "--", "-e"]),
            Ok(r#"("a.ash" "two words" "--" "-e")"#.to_owned())
        );
    }

    #[test]
    fn an_argument_that_is_not_text_is_its_units_and_any_other_word_is_refused() {
        let (word, units) = not_text();
        let words = |before: Vec<OsString>| {
            let given = [OsString::from("-e"), OsString::from("(require (ashly os)) (os:arguments)")];
            program([&given[..], &before].concat(), None).map(|program| run(&program))
        };
        assert_eq!(words(vec![OsString::from("--"), word()]), Ok(Ok(format!("({units})\n"))));
        assert_eq!(words(vec![word()]).err(), Some("Bj\u{fffd}rk: not valid UTF-8".to_owned()));
        assert_eq!(words(vec![OsString::from("-e"), word()]).err(), Some("Bj\u{fffd}rk: not valid UTF-8".to_owned()));
    }

    #[cfg(unix)]
    fn not_text() -> (impl Fn() -> OsString, &'static str) {
        let word = || std::os::unix::ffi::OsStringExt::from_vec(b"Bj\xf6rk".to_vec());
        (word, "[66 106 246 114 107]")
    }

    #[cfg(windows)]
    fn not_text() -> (impl Fn() -> OsString, &'static str) {
        let word = || std::os::windows::ffi::OsStringExt::from_wide(&[66, 106, 0xD800, 114, 107]);
        (word, "[66 106 55_296 114 107]")
    }

    #[test]
    fn with_repl_files_may_be_left_out_and_it_may_stand_anywhere_among_them() {
        let given = |arguments: &[&str]| {
            let read = program(arguments.iter().map(OsString::from).collect(), None);
            read.map(|program| (program.mode == Mode::Repl, program.disassembles, program.sources.len()))
        };
        assert_eq!(given(&["--repl"]), Ok((true, false, 0)));
        assert_eq!(given(&["--disassemble", "--repl", "-e", "1"]), Ok((true, true, 1)));
        assert_eq!(given(&["-e", "1"]), Ok((false, false, 1)));
        assert_eq!(given(&["-e", "1", "--repl"]), Ok((true, false, 1)));
        assert_eq!(given(&["src/tests/files/late.ash", "--repl", "-e", "2"]), Ok((true, false, 2)));
    }

    #[test]
    fn a_file_anywhere_loads_as_a_relative_module_reaching_the_files_below_it() {
        let tool = format!("{DOWNLOADS}/tool.ash");
        let shown = ran(&["-M", MODULES, &tool]);
        assert_eq!(shown, Ok(r#"("downloads foo" "downloads subdir/bar" "random main")"#.to_owned()));
        let later = ran(&["-M", MODULES, &format!("{DOWNLOADS}/foo.ash"), &tool]);
        assert_eq!(later, Ok(r#"("downloads foo" "downloads subdir/bar" "random main")"#.to_owned()));
    }

    #[test]
    fn m_names_the_module_path_in_place_of_the_variable() {
        for flag in ["-M", "--module-path"] {
            let ran = ran_with(Some("relative"), &[flag, MODULES, "-e", "(require (pkg random)) random:where"]);
            assert_eq!(ran, Ok(r#""random main""#.to_owned()), "{flag}");
        }
    }

    #[test]
    fn the_variable_is_the_module_path_when_absolute_and_refused_when_relative() {
        let whole = slashed(&Path::new(env!("CARGO_MANIFEST_DIR")).join(MODULES));
        let required = |variable: &str| ran_with(Some(variable), &["-e", "(require (pkg random)) random:where"]);
        assert_eq!(required(&whole), Ok(r#""random main""#.to_owned()));
        assert_eq!(required("code/ashly"), Err("ASHLY_MODULE_PATH is not an absolute path: code/ashly".to_owned()));
        let read = program(vec![OsString::from("--repl")], Some(OsString::new())).unwrap();
        assert_eq!(read.module_path, ashly::data_dir().map(|data| data.join("ashly/modules")));
        let read = program(vec![OsString::from("--repl")], None).unwrap();
        assert_eq!(read.module_path, ashly::data_dir().map(|data| data.join("ashly/modules")));
        let read = program(vec![OsString::from("-M"), OsString::from("here"), OsString::from("--repl")], None).unwrap();
        assert_eq!(read.module_path, Some(PathBuf::from("here")));
    }
}
