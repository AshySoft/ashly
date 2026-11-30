use std::fmt::Write as _;
use std::fs;
use std::io::{self, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;

use ashly::{Interpreter, Origin, Shown, Signatures, Value, check_module, core_text};

const INTERRUPT: &str = "(:interrupt)";
const LENGTH: usize = 8;

pub(crate) fn serve(interpreter: &mut Interpreter, socket: &Path, root: &Path) -> io::Result<()> {
    let listener = UnixListener::bind(socket)?;
    let accepted = listener.accept();
    fs::remove_file(socket)?;
    serve_on(interpreter, accepted?.0, root)
}

pub(crate) fn serve_on(interpreter: &mut Interpreter, mut stream: UnixStream, root: &Path) -> io::Result<()> {
    interpreter.keep_history();
    let (reading, mut printing) = (stream.try_clone()?, stream.try_clone()?);
    interpreter.print_on_screen(move |text| drop(send(&mut printing, &format!("(:output {})", quoted(text)))));
    let (stop, waiting) = (interpreter.stop_flag(), Arc::new(AtomicUsize::new(0)));
    let (requests, received) = mpsc::channel();
    let listening = Arc::clone(&waiting);
    thread::spawn(move || listen(reading, &stop, &listening, &requests));
    for request in received {
        let module = interpreter.prompt_module().to_owned();
        let reply = answer(interpreter, &request, root);
        interpreter.stop_flag().store(false, Ordering::Relaxed);
        waiting.fetch_sub(1, Ordering::Relaxed);
        if interpreter.prompt_module() != module {
            send(&mut stream, &format!("(:module {})", quoted(interpreter.prompt_module())))?;
        }
        send(&mut stream, &reply)?;
    }
    Ok(())
}

fn listen(mut stream: UnixStream, stop: &AtomicBool, waiting: &AtomicUsize, requests: &mpsc::Sender<String>) {
    while let Ok(message) = receive(&mut stream) {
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

fn receive(stream: &mut UnixStream) -> io::Result<String> {
    let mut length = [0; LENGTH];
    stream.read_exact(&mut length)?;
    let length = str::from_utf8(&length).ok().and_then(|digits| usize::from_str_radix(digits, 16).ok());
    let mut message = vec![0; length.ok_or(io::ErrorKind::InvalidData)?];
    stream.read_exact(&mut message)?;
    String::from_utf8(message).map_err(|_| io::ErrorKind::InvalidData.into())
}

fn send(stream: &mut UnixStream, message: &str) -> io::Result<()> {
    stream.write_all(format!("{:0LENGTH$x}{message}", message.len()).as_bytes())
}

fn answer(interpreter: &mut Interpreter, request: &str, root: &Path) -> String {
    let read = interpreter.read(request).unwrap_or_default();
    let parts: Vec<&Value> = read.first().map(Value::elements).into_iter().flatten().collect();
    let (Some(Value::Keyword(kind)), Some(&&Value::Integer(id))) = (parts.first(), parts.get(1)) else {
        return "(:error -1 \"malformed request\")".to_owned();
    };
    let text = |at: usize| match parts.get(at) {
        Some(Value::String(text)) => Some(text.as_str()),
        _ => None,
    };
    let number = |at: usize| match parts.get(at) {
        Some(&&Value::Integer(number)) => u32::try_from(number).ok(),
        _ => None,
    };
    let answered = match (kind.name(), parts.len()) {
        ("entry", 3) => text(2).map(|entry| entered(interpreter, entry)),
        ("clear", 2) => {
            interpreter.clear_history();
            Some(Ok("()".to_owned()))
        }
        ("in-module", 3) => text(2).map(|module| switched(interpreter, module)),
        ("load", 3) => text(2).map(|module| loaded(interpreter, module, root)),
        ("compile", 6) => match (text(2), number(3), number(4), text(5)) {
            (Some(module), Some(line), Some(column), Some(text)) => {
                Some(printed(interpreter.load_at(module, line, column, text).map_err(|error| error.to_string())))
            }
            _ => None,
        },
        ("definitions", 4) => text(2).zip(text(3)).map(|(module, name)| defined(interpreter, module, name)),
        ("signature", 4) => text(2).zip(text(3)).map(|(module, name)| shaped(interpreter, module, name)),
        ("macro-p", 4) => text(2).zip(text(3)).map(|(module, form)| match interpreter.is_macro_call(module, form) {
            Ok(called) => Ok((if called { "t" } else { "()" }).to_owned()),
            Err(kind) => Err(kind.to_string()),
        }),
        ("expand", 4) => text(2).zip(text(3)).map(|(module, form)| expanded(interpreter, module, form)),
        ("completions", 3) => text(2).map(|module| completed(interpreter, module)),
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
    interpreter.switch_module(module).map(|()| quoted(module)).map_err(|kind| kind.to_string())
}

fn loaded(interpreter: &mut Interpreter, module: &str, root: &Path) -> Result<String, String> {
    check_module(module).map_err(|kind| kind.to_string())?;
    let path = root.join(format!("{module}.ash"));
    let text = fs::read_to_string(&path).map_err(|error| format!("cannot load {}: {error}", path.display()))?;
    printed(interpreter.load_module(module, &text).map_err(|error| error.to_string()))
}

fn defined(interpreter: &mut Interpreter, module: &str, name: &str) -> Result<String, String> {
    let origins = interpreter.definitions(module, name).map_err(|kind| kind.to_string())?;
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
    interpreter.is_macro_call(module, form).map_err(|kind| kind.to_string())?;
    interpreter.expand_in(module, form).map(|expansion| quoted(&expansion)).map_err(|error| error.to_string())
}

fn completed(interpreter: &Interpreter, module: &str) -> Result<String, String> {
    let names = interpreter.completions(module).map_err(|kind| kind.to_string())?;
    let names: Vec<String> = names.iter().map(|(name, kind)| format!("({} :{kind})", quoted(name))).collect();
    Ok(format!("({})", names.join(" ")))
}

fn shaped(interpreter: &mut Interpreter, module: &str, name: &str) -> Result<String, String> {
    match interpreter.signatures(module, name).map_err(|kind| kind.to_string())? {
        Signatures::Core => Ok(":core".to_owned()),
        Signatures::Standard(name) => Ok(format!("(:core {})", quoted(&name))),
        Signatures::Defined(shapes) => {
            Ok(format!("({})", shapes.iter().map(|shape| quoted(shape)).collect::<Vec<_>>().join(" ")))
        }
    }
}

fn printed(value: Result<Value, String>) -> Result<String, String> {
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
    use std::io::Read;
    use std::net::Shutdown;
    use std::os::unix::net::UnixStream;
    use std::path::Path;
    use std::thread;

    use ashly::Interpreter;

    use super::{receive, send, serve_on};

    fn served(requests: &[&str], interrupted: Option<&str>) -> Vec<String> {
        let (mut client, server) = UnixStream::pair().expect("a pair of sockets");
        let requests: Vec<String> = requests.iter().map(ToString::to_string).collect();
        let interrupted = interrupted.map(ToString::to_string);
        let talking = thread::spawn(move || {
            for request in &requests {
                send(&mut client, request).expect("the server reads");
            }
            let mut answers = Vec::new();
            if let Some(cue) = interrupted {
                while answers.last() != Some(&cue) {
                    answers.push(receive(&mut client).expect("the server answers"));
                }
                send(&mut client, "(:interrupt)").expect("the server reads");
            }
            client.shutdown(Shutdown::Write).expect("the socket shuts");
            while let Ok(answer) = receive(&mut client) {
                answers.push(answer);
            }
            answers
        });
        let mut interpreter = Interpreter::new("src/tests/files", 1000);
        interpreter.load_repl();
        serve_on(&mut interpreter, server, Path::new("src/tests/files")).expect("the client talks");
        drop(interpreter);
        talking.join().expect("the client ends")
    }

    #[test]
    fn a_message_is_its_length_in_eight_hexadecimal_digits_and_its_text() {
        let (mut sending, mut receiving) = UnixStream::pair().expect("a pair of sockets");
        send(&mut sending, "(:entry 1 \"é\")").expect("the socket takes it");
        drop(sending);
        let mut bytes = Vec::new();
        receiving.read_to_end(&mut bytes).expect("the socket gives it");
        assert_eq!(String::from_utf8(bytes).ok(), Some("0000000f(:entry 1 \"é\")".to_owned()));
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
    fn the_repl_switches_to_a_loaded_module_and_says_so() {
        let requests = [r#"(:load 1 "user1/foo")"#, r#"(:in-module 2 "user1/foo")"#, r#"(:entry 3 "(same 1 1)")"#];
        let answers = served(&requests, None);
        assert_eq!(
            answers,
            [
                r##"(:ok 1 "#user1/foo/hit")"##,
                r#"(:module "user1/foo")"#,
                r#"(:ok 2 "user1/foo")"#,
                r#"(:ok 3 ("true" 0))"#
            ]
        );
    }

    #[test]
    fn a_form_compiled_at_its_place_is_placed_in_its_file() {
        let answers = served(&[r#"(:compile 1 "user1/foo" 10 3 "(first ())")"#], None);
        assert_eq!(answers, [r#"(:error 1 "src/tests/files/user1/foo.ash:10:3: first of ()")"#]);
    }

    #[test]
    fn definitions_signatures_macro_calls_and_expansions_are_read_as_the_module_reads_them() {
        let requests = [
            r#"(:load 1 "user1/foo")"#,
            r#"(:definitions 2 "user1/foo" "same")"#,
            r#"(:macro-p 3 "user1/foo" "(hit)")"#,
            r#"(:expand 4 "user1/foo" "(hit)")"#,
            r#"(:definitions 5 "user9/none" "same")"#,
            r#"(:signature 6 "user1/foo" "same")"#,
            r#"(:signature 7 "user1/foo" "map")"#,
            r#"(:compile 8 "user" 1 1 "(load /bits :as b)")"#,
            r##"(:signature 9 "user" "#b/and")"##,
        ];
        let answers = served(&requests, None);
        let expected = [
            r##"(:ok 1 "#user1/foo/hit")"##,
            r#"(:ok 2 ((:file "src/tests/files/user1/foo.ash" 2 1)))"#,
            "(:ok 3 t)",
            r##"(:ok 4 "(set #user1/foo/hits (+ #user1/foo/hits 1))")"##,
            r#"(:error 5 "not loaded: user9/none")"#,
            r#"(:ok 6 ("(same x y)"))"#,
            "(:ok 7 :core)",
            r#"(:ok 8 "true")"#,
            r##"(:ok 9 (:core "#/bits/and"))"##,
        ];
        assert_eq!(answers, expected);
    }

    #[test]
    fn a_name_core_writes_in_ashly_is_found_in_a_text_the_server_gives() {
        let requests = [r#"(:definitions 1 "user" "always")"#, r#"(:source 2 "/os")"#, r#"(:source 3 "/nope")"#];
        let answers = served(&requests, None);
        let line = ashly::core_text("/").and_then(|text| text.lines().position(|line| line.starts_with("(fn always ")));
        assert_eq!(answers[0], format!("(:ok 1 ((:core \"/\" {} 1)))", line.map_or(0, |line| line + 1)));
        assert!(answers[1].starts_with("(:ok 2 \"(fn urandom "), "{}", answers[1]);
        assert_eq!(answers[2], r#"(:error 3 "no module of core's: /nope")"#);
    }

    #[test]
    fn completions_are_the_names_a_module_writes_and_their_kinds() {
        let answers = served(&[r#"(:load 1 "user1/foo")"#, r#"(:completions 2 "user1/foo")"#], None);
        let own = r##"("#both" :fn) ("#hit" :macro) ("#hits" :var) ("#same" :fn)"##;
        let full =
            r##"("#user1/foo/both" :fn) ("#user1/foo/hit" :macro) ("#user1/foo/hits" :var) ("#user1/foo/same" :fn)"##;
        let plain = r#"("both" :fn) ("hit" :macro) ("hits" :var) ("same" :fn)"#;
        assert_eq!(answers[1], format!("(:ok 2 ({own} {full} {plain}))"));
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
