use std::cell::RefCell;
use std::fmt::Write as _;
use std::fs;
use std::io::{self, Read, Write};
use std::path::Path;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;

use ashly::{HostValue, Interpreter, Origin, Shown, Signatures, core_text};

const INTERRUPT: &str = "(:interrupt)";
const LENGTH: usize = 8;

pub(crate) struct Served {
    pub(crate) disassembles: bool,
}

pub(crate) fn serve(
    interpreter: &mut Interpreter,
    served: &Served,
    loading: impl FnOnce(&mut Interpreter),
) -> io::Result<()> {
    serve_on(interpreter, io::stdin(), io::stdout(), served, loading)
}

pub(crate) fn serve_on(
    interpreter: &mut Interpreter,
    input: impl Read + Send + 'static,
    output: impl Write + 'static,
    served: &Served,
    loading: impl FnOnce(&mut Interpreter),
) -> io::Result<()> {
    interpreter.keep_history();
    let output = Rc::new(RefCell::new(output));
    let printing = Rc::clone(&output);
    interpreter.print_on_screen(move |text| printed_out(&printing, text));
    if served.disassembles {
        let listing = Rc::clone(&output);
        interpreter.disassemble(move |text| printed_out(&listing, &format!("{text}\n")));
    }
    loading(interpreter);
    let (stop, waiting) = (interpreter.stop_flag(), Arc::new(AtomicUsize::new(0)));
    let (requests, received) = mpsc::channel();
    let listening = Arc::clone(&waiting);
    thread::spawn(move || listen(input, &stop, &listening, &requests));
    for request in received {
        let module = interpreter.prompt_module().to_owned();
        let reply = answer(interpreter, &request);
        interpreter.stop_flag().store(false, Ordering::Relaxed);
        waiting.fetch_sub(1, Ordering::Relaxed);
        let mut output = output.borrow_mut();
        if interpreter.prompt_module() != module {
            send(&mut *output, &format!("(:module {})", quoted(interpreter.prompt_module())))?;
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

fn answer(interpreter: &mut Interpreter, request: &str) -> String {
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
        ("entry", 3) => text(2).map(|entry| entered(interpreter, entry)),
        ("clear", 2) => {
            interpreter.clear_history();
            Some(Ok("()".to_owned()))
        }
        ("in-module", 3) => module.map(|module| switched(interpreter, module)),
        ("load", 3) => text(2).map(|file| loaded(interpreter, file)),
        ("compile", 6) => match (module, number(3), number(4), text(5)) {
            (Some(module), Some(line), Some(column), Some(text)) => {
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
        ("source", 3) => {
            text(2).map(|module| core_text(module).map(quoted).ok_or_else(|| format!("no module of core's: {module}")))
        }
        _ => None,
    };
    match answered {
        Some(Ok(value)) => format!("(:ok {id} {value})"),
        Some(Err(error)) => format!("(:error {id} {})", quoted(&error)),
        None => format!("(:error {id} \"malformed request\")"),
    }
}

fn entered(interpreter: &mut Interpreter, entry: &str) -> Result<String, String> {
    match interpreter.read(entry) {
        Ok(forms) if forms.is_empty() => Ok("()".to_owned()),
        _ => {
            let value = printed(interpreter.load_entry(entry).map_err(|error| error.to_string()))?;
            Ok(format!("({value} {})", interpreter.history_len() - 1))
        }
    }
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
        interpreter.set_module_path(Some(PathBuf::from("src/tests/files")));
        let served = Served { disassembles: false };
        serve_on(&mut interpreter, input, output, &served, |_| {}).expect("the client talks");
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
}
