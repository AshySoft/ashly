use std::sync::atomic::Ordering;
use std::thread;
use std::time::Duration;

use ashly::{Error, ErrorKind, Interpreter, Value};

const CHAT: &str = r#"
(load /host)
(export on-message wait-forever)

(fn on-message (message)
  (let ((text (get message :text)))
    (if (= text "")
        (error "an empty message" :kind :value)
        {:role "assistant" :text (#host/generate text) :seen (length text)})))

(fn wait-forever ()
  (while true ()))
"#;

fn host() -> Interpreter {
    let mut interpreter = Interpreter::new(env!("CARGO_MANIFEST_DIR"), 10_000);
    let generate = |arguments: &[Value]| match arguments[0].as_str() {
        Some(prompt) => Ok(Value::from(format!("You said {prompt}."))),
        None => Err((ErrorKind::Type, format!("not a prompt: {}", arguments[0]))),
    };
    interpreter.give("/host", "generate", 1..=1, generate).expect("the host gives generate");
    interpreter.load_module("chat", CHAT).expect("the chat module loads");
    interpreter
}

fn message(interpreter: &mut Interpreter, text: impl Into<Value>) -> Value {
    let role = interpreter.keyword("role").expect("role is a keyword");
    let text_key = interpreter.keyword("text").expect("text is a keyword");
    Value::table([(role, Value::from("user")), (text_key, text.into())]).expect("the message is a table")
}

fn field<'a>(interpreter: &mut Interpreter, table: &'a Value, name: &str) -> &'a Value {
    let key = interpreter.keyword(name).expect("the field's name is a keyword");
    let Value::Table(table) = table else { panic!("not a table: {table}") };
    table.lookup(&key).unwrap_or_else(|| panic!("no field {name}"))
}

fn failed(called: Result<Value, Error>) -> (ErrorKind, String) {
    let error = called.expect_err("the call fails");
    (error.kind(), error.message())
}

#[test]
fn a_message_goes_through_the_script_to_the_hosts_generate_and_back_as_a_table() {
    let mut interpreter = host();
    let hi = message(&mut interpreter, "hi");
    let reply = interpreter.call("#chat/on-message", &[hi]).expect("the script answers");
    assert_eq!(field(&mut interpreter, &reply, "role").as_str(), Some("assistant"));
    assert_eq!(field(&mut interpreter, &reply, "text").as_str(), Some("You said hi."));
    assert_eq!(field(&mut interpreter, &reply, "seen").as_integer(), Some(2));
}

#[test]
fn a_script_error_reaches_the_host_with_its_kind_and_message() {
    let mut interpreter = host();
    let empty = message(&mut interpreter, "");
    let called = interpreter.call("#chat/on-message", &[empty]);
    assert_eq!(failed(called), (ErrorKind::Value, "an empty message".to_owned()));
    let number = message(&mut interpreter, 7);
    let called = interpreter.call("#chat/on-message", &[number]);
    assert_eq!(failed(called), (ErrorKind::Type, "not a prompt: 7".to_owned()));
}

#[test]
fn a_stop_set_from_another_thread_ends_a_script_that_loops() {
    let mut interpreter = host();
    let stop = interpreter.stop_flag();
    let stopper = thread::spawn(move || {
        thread::sleep(Duration::from_millis(50));
        stop.store(true, Ordering::Relaxed);
    });
    let called = interpreter.call("#chat/wait-forever", &[]);
    stopper.join().expect("the stopping thread ends");
    assert_eq!(failed(called).0, ErrorKind::Stopped);
    let hi = message(&mut interpreter, "hi");
    let reply = interpreter.call("#chat/on-message", &[hi]).expect("the script answers after a stop");
    assert_eq!(field(&mut interpreter, &reply, "text").as_str(), Some("You said hi."));
}
