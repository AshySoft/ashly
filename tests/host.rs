use std::sync::atomic::Ordering;
use std::thread;
use std::time::Duration;

use ashly::{Arguments, Error, ErrorKind, HostValue, Interpreter};

const CHAT: &str = r#"
(require (pkg host/llm))
(export on-message wait-forever)

(fn on-message (message)
  (let ((text (get message :text)))
    (if (= text "")
        (error "an empty message" :kind :value)
        {:role "assistant" :text (llm:generate text) :seen (length text)})))

(fn wait-forever ()
  (while true ()))
"#;

fn host() -> (Interpreter, String) {
    let mut interpreter = Interpreter::new(10_000);
    interpreter.set_module_path(None);
    let generate = |arguments: &Arguments<'_>| {
        let prompt = arguments.get(0).expect("generate takes one argument");
        match prompt.as_str() {
            Some(text) => Ok(HostValue::from(format!("You said {text}."))),
            None => Err((ErrorKind::Type, format!("not a prompt: {prompt}"))),
        }
    };
    interpreter.give("host/llm", "generate", 1..=1, generate).expect("the host gives generate");
    interpreter.register("host/chat", CHAT).expect("the host registers its chat script");
    let chat = interpreter.require("(pkg host/chat)").expect("the chat module loads");
    (interpreter, chat)
}

fn message(interpreter: &mut Interpreter, text: impl Into<HostValue>) -> HostValue {
    let role = interpreter.keyword("role").expect("role is a keyword");
    let text_key = interpreter.keyword("text").expect("text is a keyword");
    HostValue::table([(role, HostValue::from("user")), (text_key, text.into())]).expect("the message is a table")
}

fn field(interpreter: &mut Interpreter, table: &HostValue, name: &str) -> HostValue {
    let key = interpreter.keyword(name).expect("the field's name is a keyword");
    let found = table.lookup(&key).expect("the key is the table's interpreter's");
    found.unwrap_or_else(|| panic!("no field {name} in {table}"))
}

fn failed(called: Result<HostValue, Error>) -> (ErrorKind, String) {
    let error = called.expect_err("the call fails");
    (error.kind(), error.message())
}

#[test]
fn a_message_goes_through_the_script_to_the_hosts_generate_and_back_as_a_table() {
    let (mut interpreter, chat) = host();
    let hi = message(&mut interpreter, "hi");
    let reply = interpreter.call(Some(&chat), "on-message", &[hi]).expect("the script answers");
    assert_eq!(field(&mut interpreter, &reply, "role").as_str().as_deref(), Some("assistant"));
    assert_eq!(field(&mut interpreter, &reply, "text").as_str().as_deref(), Some("You said hi."));
    assert_eq!(field(&mut interpreter, &reply, "seen").as_integer(), Some(2));
}

#[test]
fn a_script_error_reaches_the_host_with_its_kind_and_message() {
    let (mut interpreter, chat) = host();
    let empty = message(&mut interpreter, "");
    let called = interpreter.call(Some(&chat), "on-message", &[empty]);
    assert_eq!(failed(called), (ErrorKind::Value, "an empty message".to_owned()));
    let number = message(&mut interpreter, 7);
    let called = interpreter.call(Some(&chat), "on-message", &[number]);
    assert_eq!(failed(called), (ErrorKind::Type, "not a prompt: 7".to_owned()));
}

#[test]
fn a_stop_set_from_another_thread_ends_a_script_that_loops() {
    let (mut interpreter, chat) = host();
    let stop = interpreter.stop_flag();
    let stopper = thread::spawn(move || {
        thread::sleep(Duration::from_millis(50));
        stop.store(true, Ordering::Relaxed);
    });
    let called = interpreter.call(Some(&chat), "wait-forever", &[]);
    stopper.join().expect("the stopping thread ends");
    assert_eq!(failed(called).0, ErrorKind::Stopped);
    let hi = message(&mut interpreter, "hi");
    let reply = interpreter.call(Some(&chat), "on-message", &[hi]).expect("the script answers after a stop");
    assert_eq!(field(&mut interpreter, &reply, "text").as_str().as_deref(), Some("You said hi."));
}
