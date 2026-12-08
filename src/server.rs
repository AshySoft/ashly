use std::cell::RefCell;
use std::fmt::Write as _;
use std::fs;
use std::io::{self, Read, Write};
use std::path::Path;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;

use ashly::{ErrorKind, HostValue, Inspection, Interpreter, Opens, Origin, Part, Shown, Signatures, core_text};

const INTERRUPT: &str = "(:interrupt)";
const LENGTH: usize = 8;
const PAGE: usize = 100;

#[derive(Default)]
struct Session {
    views: Vec<Inspection>,
    showing: usize,
    sent: usize,
    error: Option<HostValue>,
    compiled: Option<(i64, String)>,
}

pub(crate) struct Served {
    pub(crate) disassembles: bool,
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
    let (stop, waiting) = (interpreter.stop_flag(), Arc::new(AtomicUsize::new(0)));
    let (requests, received) = mpsc::channel();
    let listening = Arc::clone(&waiting);
    thread::spawn(move || listen(input, &stop, &listening, &requests));
    let mut session = Session::default();
    for request in received {
        let module = interpreter.prompt_module().to_owned();
        let reply = answer(interpreter, &mut session, &request);
        interpreter.stop_flag().store(false, Ordering::Relaxed);
        waiting.fetch_sub(1, Ordering::Relaxed);
        let mut output = output.borrow_mut();
        if interpreter.prompt_module() != module {
            send(&mut *output, &format!("(:module {})", quoted(interpreter.prompt_module())))?;
        }
        let warnings = interpreter.warnings();
        if let Some((id, module)) = session.compiled.take() {
            let warned = warnings.iter().filter(|warning| warning.module() == module).map(|warning| {
                let at = warning.position();
                format!("({} {} {})", at.line, at.column, quoted(warning.message()))
            });
            send(&mut *output, &format!("(:warnings {id} ({}))", warned.collect::<Vec<_>>().join(" ")))?;
        }
        send(&mut *output, &reply)?;
    }
    Ok(())
}

fn listen(mut input: impl Read, stop: &AtomicBool, waiting: &AtomicUsize, requests: &mpsc::Sender<String>) {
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

fn answer(interpreter: &mut Interpreter, session: &mut Session, request: &str) -> String {
    let read = interpreter.read(request).unwrap_or_default();
    let parts = read.first().and_then(HostValue::elements).unwrap_or_default();
    let (Some(kind), Some(id)) =
        (parts.first().and_then(HostValue::as_keyword), parts.get(1).and_then(HostValue::as_integer))
    else {
        return "(:error -1 \"malformed request\")".to_owned();
    };
    let text = |at: usize| parts.get(at).and_then(HostValue::as_str);
    let module = text(2).map(|given| named(interpreter, given));
    let module = module.as_deref();
    let number =
        |at: usize| parts.get(at).and_then(HostValue::as_integer).and_then(|number| u32::try_from(number).ok());
    let answered = match (kind, parts.len()) {
        ("entry", 3) => text(2).map(|entry| entered(interpreter, session, entry)),
        ("clear", 2) => {
            interpreter.clear_history();
            session.error = None;
            Some(Ok("()".to_owned()))
        }
        ("in-module", 3) => module.map(|module| switched(interpreter, module)),
        ("load", 3) => text(2).map(|file| {
            session.compiled = Some((id, interpreter.module_of(file)));
            loaded(interpreter, file)
        }),
        ("compile", 6) => match (module, number(3), number(4), text(5)) {
            (Some(module), Some(line), Some(column), Some(text)) => {
                session.compiled = Some((id, module.to_owned()));
                Some(printed(interpreter.load_at(module, line, column, text).map_err(|error| error.to_string())))
            }
            _ => None,
        },
        ("definitions", 4) => module.zip(text(3)).map(|(module, name)| defined(interpreter, module, name)),
        ("signature", 4) => module.zip(text(3)).map(|(module, name)| shaped(interpreter, module, name)),
        ("macro-p", 4) => module.zip(text(3)).map(|(module, form)| match interpreter.is_macro_call(module, form) {
            Ok(called) => Ok((if called { "t" } else { "()" }).to_owned()),
            Err(error) => Err(error.message()),
        }),
        ("expand", 4) => module.zip(text(3)).map(|(module, form)| expanded(interpreter, module, form)),
        ("completions", 3) => module.map(|module| completed(interpreter, module)),
        ("test", 3..) => {
            let names = parts[3..].iter().map(|name| name.as_str().map(str::to_owned)).collect::<Option<Vec<_>>>();
            module.zip(names).map(|(module, names)| tested(interpreter, module, &names))
        }
        ("source", 3) => {
            text(2).map(|module| core_text(module).map(quoted).ok_or_else(|| format!("no module of core's: {module}")))
        }
        ("inspect", 6) => match (module, number(3), number(4), text(5)) {
            (Some(module), Some(line), Some(column), Some(text)) => {
                let value = interpreter.load_at(module, line, column, text).map_err(|error| error.to_string());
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
            let error = session.error.clone().ok_or_else(|| "no error kept".to_owned());
            Some(error.and_then(|error| opened(interpreter, session, &Part::Value(error))))
        }
        (kind, 2 | 3) if kind.starts_with("inspect-") && !session.views.is_empty() => {
            inspected(interpreter, session, kind, number(2).map(|number| number as usize))
        }
        _ => None,
    };
    match answered {
        Some(Ok(value)) => format!("(:ok {id} {value})"),
        Some(Err(error)) => format!("(:error {id} {})", quoted(&error)),
        None => format!("(:error {id} \"malformed request\")"),
    }
}

fn entered(interpreter: &mut Interpreter, session: &mut Session, entry: &str) -> Result<String, String> {
    match interpreter.read(entry) {
        Ok(forms) if forms.is_empty() => Ok("()".to_owned()),
        _ => {
            let entered = interpreter.load_entry(entry).map_err(|error| {
                session.error = Some(interpreter.error_value(&error));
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

fn opened(interpreter: &mut Interpreter, session: &mut Session, part: &Part) -> Result<String, String> {
    let view = viewed(interpreter, part)?;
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
    let text = fs::read_to_string(file)
        .map_err(|error| format!("cannot load {}: {error}", crate::slashed(Path::new(file))))?;
    printed(interpreter.load_file(file, &text).map_err(|error| error.to_string()))
}

fn defined(interpreter: &mut Interpreter, module: &str, name: &str) -> Result<String, String> {
    let origins = interpreter.definitions(module, name).map_err(|error| error.message())?;
    let mut list = String::from("(");
    for origin in origins {
        let _ = match origin {
            Origin::File { path, line, column } => write!(list, "(:file {} {line} {column})", quoted(&path)),
            Origin::Prompt { module, line, column } => write!(list, "(:prompt {} {line} {column})", quoted(&module)),
            Origin::Core { module, line, column } => write!(list, "(:core {} {line} {column})", quoted(&module)),
            Origin::Rust => write!(list, "(:core)"),
        };
    }
    Ok(list + ")")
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
        let (input, mut asking) = io::pipe().expect("a pipe for requests");
        let (mut answering, output) = io::pipe().expect("a pipe for answers");
        let requests: Vec<String> = requests.iter().map(ToString::to_string).collect();
        let interrupted = interrupted.map(ToString::to_string);
        let talking = thread::spawn(move || {
            for request in &requests {
                send(&mut asking, request).expect("the server reads");
            }
            let mut answers = Vec::new();
            if let Some(cue) = interrupted {
                while answers.last() != Some(&cue) {
                    answers.push(receive(&mut answering).expect("the server answers"));
                }
                send(&mut asking, "(:interrupt)").expect("the server reads");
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
        let served = Served { disassembles: false };
        serve_on(&mut interpreter, input, output, &served).expect("the client talks");
        drop(interpreter);
        talking.join().expect("the client ends")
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
}
