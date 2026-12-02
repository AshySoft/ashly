use std::sync::atomic::Ordering;
use std::thread;

use super::{DEPTH_LIMIT, interpreter, shown};
use crate::{Error, ErrorKind, Interpreter, Value};

fn failed(result: Result<Value, Error>) -> (ErrorKind, String, String) {
    let error = result.unwrap_err();
    (error.kind(), error.message(), error.place())
}

fn refused(result: Result<(), Error>) -> String {
    result.map_or_else(|error| format!("{} {}", error.kind().name(), error.message()), |()| "given".to_owned())
}

fn chat(text: &str) -> Interpreter {
    let mut interpreter = interpreter();
    interpreter.load_module("chat", text).expect("the module loads");
    interpreter
}

fn hosting() -> Interpreter {
    let mut interpreter = interpreter();
    let generate = |arguments: &[Value]| Ok(Value::from(format!("re: {}", arguments[0].as_str().unwrap_or("?"))));
    interpreter.give("/host", "generate", 1..=1, generate).expect("the function is given");
    interpreter
}

#[test]
fn values_made_from_rusts_own_types_are_the_languages() {
    let mut interpreter = interpreter();
    let made = [Value::from(true), Value::from(-7), Value::from("hi"), Value::from(String::from("yo"))];
    assert_eq!(Value::list(&made).to_string(), r#"(true -7 "hi" "yo")"#);
    assert_eq!(format!("{:?}", Value::list(&made)), r#"(true -7 "hi" "yo")"#);
    assert_eq!(made.into_iter().rev().collect::<Value>().to_string(), r#"("yo" "hi" -7 true)"#);
    assert_eq!(Value::try_from(0.5).map(|float| float.to_string()).ok().as_deref(), Some("0.5"));
    assert_eq!(Value::try_from(0.5_f32).map(|float| float.to_string()).ok().as_deref(), Some("0.5f"));
    let typed = interpreter.call("type", &[Value::from(false)]);
    assert_eq!(shown(typed), ":boolean");
}

#[test]
fn a_float_that_is_not_finite_is_refused() {
    for float in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let error = Value::try_from(float).unwrap_err();
        assert_eq!((error.kind(), error.message()), (ErrorKind::Arithmetic, format!("float out of range: {float}")));
    }
    for float in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let error = Value::try_from(float).unwrap_err();
        assert_eq!((error.kind(), error.message()), (ErrorKind::Arithmetic, format!("float out of range: {float}")));
    }
}

#[test]
fn symbols_and_keywords_are_made_as_symbol_and_keyword_make_them() {
    let mut interpreter = chat("(fn role? (key) (= key :role)) (export role?)");
    let role = interpreter.keyword("Role").expect("the keyword is made");
    assert_eq!(role.to_string(), ":role");
    assert_eq!(shown(interpreter.call("#chat/role?", &[role])), "true");
    let name = interpreter.symbol("#chat/role?").expect("the symbol is made");
    assert_eq!(shown(interpreter.call_value(&name, &[Value::from(1)])), "false");
    let unreadable = interpreter.symbol("a b").unwrap_err();
    assert_eq!((unreadable.kind(), unreadable.message()), (ErrorKind::Value, r#"not a name: "a b""#.to_owned()));
    assert!(interpreter.keyword(":role").is_err());
}

#[test]
fn a_table_is_made_from_pairs_as_table_takes_its_arguments() {
    let mut interpreter = interpreter();
    let (role, text) = (interpreter.keyword("role").unwrap(), interpreter.keyword("text").unwrap());
    let pairs = [(role.clone(), Value::from("user")), (text, Value::from("hi")), (role, Value::from("system"))];
    assert_eq!(
        Value::table(pairs).map(|table| table.to_string()).ok().as_deref(),
        Some(r#"{:role "system" :text "hi"}"#)
    );
    let error = Value::table([(Value::list(&[Value::from(1)]), Value::from(2))]).unwrap_err();
    assert_eq!((error.kind(), error.message()), (ErrorKind::Value, "not a key: (1)".to_owned()));
}

#[test]
fn a_host_reads_a_values_string_integer_or_float() {
    let mut interpreter = interpreter();
    let values = interpreter.load(r#"(list "elf" 42 (pow 2 64) 1.5 2.5f)"#).unwrap().elements().unwrap();
    let read: Vec<_> = values.iter().map(|value| (value.as_str(), value.as_integer(), value.as_float())).collect();
    assert_eq!(
        read,
        [
            (Some("elf"), None, None),
            (None, Some(42), None),
            (None, None, None),
            (None, None, Some(1.5)),
            (None, None, None)
        ]
    );
    let singles: Vec<_> = values.iter().map(Value::as_float32).collect();
    assert_eq!(singles, [None, None, None, None, Some(2.5)]);
}

#[test]
fn a_host_reads_a_lists_or_vectors_elements() {
    let mut interpreter = interpreter();
    let elements = |value: Value| value.elements().map(|elements| Value::list(&elements).to_string());
    assert_eq!(elements(interpreter.load("'(1 (2) :x)").unwrap()).as_deref(), Some("(1 (2) :x)"));
    assert_eq!(elements(interpreter.load("()").unwrap()).as_deref(), Some("()"));
    assert_eq!(elements(interpreter.load("[1.0 2.5]").unwrap()).as_deref(), Some("(1.0 2.5)"));
    assert_eq!(elements(interpreter.load(r#""ab""#).unwrap()), None);
}

#[test]
fn a_host_reads_a_tables_value_at_a_key_and_its_pairs() {
    let mut interpreter = interpreter();
    let Value::Table(table) = interpreter.load(r#"{:role "user" 1 2}"#).unwrap() else { panic!("a table") };
    let role = interpreter.keyword("role").unwrap();
    assert_eq!(table.lookup(&role).map(ToString::to_string).as_deref(), Some(r#""user""#));
    assert_eq!(table.lookup(&Value::try_from(1.0).unwrap()).map(ToString::to_string).as_deref(), Some("2"));
    assert!(table.lookup(&Value::from(3)).is_none());
    assert!(table.lookup(&Value::list(&[Value::from(1)])).is_none());
    let pairs: Vec<String> = table.pairs().map(|(key, value)| format!("{key} {value}")).collect();
    assert_eq!(pairs, [r#":role "user""#, "1 2"]);
}

#[test]
fn a_host_reads_a_records_fields() {
    let mut interpreter = interpreter();
    let made = interpreter.load("(record dwarf (name :string) (hp :uint8)) (dwarf :name \"Gimli\" :hp 90)").unwrap();
    let Value::Record(record) = made else { panic!("a record") };
    let fields: Vec<String> = record.fields().map(|(name, value)| format!("{name} {value}")).collect();
    assert_eq!(fields, [r#"name "Gimli""#, "hp 90"]);
}

#[test]
fn a_host_calls_a_function_by_its_full_name_passing_keyword_options() {
    let mut interpreter = chat(r#"(fn greet (name :greeting "hi") (string greeting " " name)) (export greet)"#);
    assert_eq!(shown(interpreter.call("#chat/greet", &[Value::from("elf")])), r#""hi elf""#);
    let greeting = interpreter.keyword("greeting").unwrap();
    assert_eq!(
        shown(interpreter.call("#chat/greet", &[Value::from("elf"), greeting, Value::from("yo")])),
        r#""yo elf""#
    );
    assert_eq!(shown(interpreter.call("length", &[Value::from("abc")])), "3");
}

#[test]
fn a_host_holds_a_function_or_stream_and_passes_it_back() {
    let mut interpreter = chat(
        "(fn counter () (let ((n 0)) (fn () (set n (+ n 1))))) (fn twice (f) (call f) (call f)) (export counter twice)",
    );
    let counter = interpreter.call("#chat/counter", &[]).unwrap();
    assert_eq!(shown(interpreter.call_value(&counter, &[])), "1");
    assert_eq!(shown(interpreter.call("#chat/twice", &[counter])), "3");
    let stream = interpreter.load("(stream '(a b))").unwrap();
    assert_eq!(shown(interpreter.call("next", std::slice::from_ref(&stream))), "a");
    assert_eq!(shown(interpreter.call("next", &[stream])), "b");
}

#[test]
fn a_name_with_no_function_is_undefined_at_the_call() {
    let mut interpreter = chat("(fn greet () 1) (export greet)");
    let undefined = (ErrorKind::Undefined, "undefined function: #chat/nope".to_owned(), "1:1".to_owned());
    assert_eq!(failed(interpreter.call("#chat/nope", &[])), undefined);
    assert_eq!(failed(interpreter.call("#elf/greet", &[])).0, ErrorKind::Undefined);
    let arguments = (ErrorKind::Arguments, "wrong number of arguments: #chat/greet".to_owned(), "1:1".to_owned());
    assert_eq!(failed(interpreter.call("#chat/greet", &[Value::from(1)])), arguments);
    assert_eq!(failed(interpreter.call_value(&Value::from(1), &[])).1, "not of type :fn, :stream or :symbol: 1");
}

#[test]
fn an_error_in_a_script_reaches_the_host_with_its_kind_message_and_place() {
    let mut interpreter = chat("(fn reply (message)\n  (get message :text))\n(export reply)");
    let error = interpreter.call("#chat/reply", &[Value::from(3)]).unwrap_err();
    assert_eq!(
        (error.kind(), error.message(), error.place()),
        (ErrorKind::Type, "not of type :sequence, :table or a record: 3".to_owned(), "chat.ash:2:3".to_owned())
    );
    assert!(error.trace.is_empty());
}

#[test]
fn a_call_runs_under_the_depth_limit() {
    let mut interpreter = chat("(fn deep (n) (+ 1 (deep n))) (export deep)");
    assert_eq!(failed(interpreter.call("#chat/deep", &[Value::from(0)])).0, ErrorKind::Depth);
    assert_eq!(shown(interpreter.call("+", &[Value::from(1)])), "1");
}

#[test]
fn a_stop_from_another_thread_ends_a_called_loop() {
    let mut interpreter = chat("(fn spin () (spin)) (export spin)");
    let flag = interpreter.stop_flag();
    let stopped = thread::scope(|scope| {
        scope.spawn(move || flag.store(true, Ordering::Relaxed));
        interpreter.call("#chat/spin", &[])
    });
    assert_eq!(failed(stopped).0, ErrorKind::Stopped);
}

#[test]
fn a_call_takes_any_number_of_arguments() {
    let mut interpreter = interpreter();
    let ones = vec![Value::from(1); 70_000];
    assert_eq!(shown(interpreter.call("+", &ones)), "70_000");
}

#[test]
fn a_host_function_is_reached_once_a_file_loads_its_module() {
    let mut interpreter = hosting();
    assert_eq!(shown(interpreter.load(r#"(#host/generate "hi")"#)), "1:1: no module host: #host/generate");
    assert_eq!(shown(interpreter.load(r#"(call '#/host/generate "hi")"#)), "1:1: undefined function: #/host/generate");
    assert_eq!(shown(interpreter.load(r#"(load /host) (#host/generate "hi")"#)), r#""re: hi""#);
    assert_eq!(shown(interpreter.load(r#"(load /host :as h) (#h/generate "yo")"#)), r#""re: yo""#);
    assert_eq!(shown(interpreter.load(r#"(call '#/host/generate "hi")"#)), r#""re: hi""#);
}

#[test]
fn a_wrong_count_for_a_host_function_is_wrong_number_of_arguments_at_the_call() {
    let mut interpreter = hosting();
    assert_eq!(
        shown(interpreter.load("(load /host)\n(#host/generate)")),
        "2:1: wrong number of arguments: #/host/generate"
    );
    interpreter.give("/host", "any", .., |arguments| Ok(Value::from(i64::try_from(arguments.len()).unwrap()))).unwrap();
    interpreter.give("/host", "none", 0..0, |_| Ok(Value::Empty)).unwrap();
    assert_eq!(shown(interpreter.load("(load /host) (list (#host/any) (#host/any 1 :a 2))")), "(0 3)");
    assert_eq!(shown(interpreter.load("(load /host) (#host/none)")), "1:14: wrong number of arguments: #/host/none");
}

#[test]
fn a_try_handler_given_as_a_host_function_is_checked_by_its_counts() {
    let mut interpreter = hosting();
    interpreter.give("/host", "both", 2..=3, |arguments| Ok(arguments[1].clone())).unwrap();
    assert_eq!(shown(interpreter.load("(load /host) (try (first 3) '#/host/both)")), ":type");
    let refused = "1:14: not a function of two arguments: #/host/generate";
    assert_eq!(shown(interpreter.load("(load /host) (try (first 3) '#/host/generate)")), refused);
}

#[test]
fn a_host_function_fails_with_a_kind_a_script_may_give_at_the_call() {
    let mut interpreter = interpreter();
    interpreter.give("/host", "fail", 1..=1, |_| Err((ErrorKind::Missing, "no reply".to_owned()))).unwrap();
    interpreter.give("/host", "stop", 0..=0, |_| Err((ErrorKind::Stopped, "no".to_owned()))).unwrap();
    let caught = "(load /host) (try (#host/fail 1) (fn (e kind) (list kind (get e :message) (get e :place))))";
    assert_eq!(shown(interpreter.load(caught)), r#"(:missing "no reply" "1:19")"#);
    let error = interpreter.load("(load /host)\n(#host/stop)").unwrap_err();
    assert_eq!((error.kind(), error.message()), (ErrorKind::Value, "not a kind a script raises: :stopped".to_owned()));
}

#[test]
fn a_host_module_is_named_with_a_slash_and_is_none_of_ashlys_own() {
    let mut interpreter = interpreter();
    let mut give = |module: &str, name: &str| refused(interpreter.give(module, name, .., |_| Ok(Value::Empty)));
    assert_eq!(give("host", "f"), "module a host's module starts with a slash: host");
    assert_eq!(give("/os", "f"), "module reserved name: /os");
    assert_eq!(give("/", "f"), "module reserved name: /");
    assert_eq!(give("/Host", "f"), "module module names begin with a letter and hold only a-z, 0-9, - and _: /Host");
    assert_eq!(give("/host/llm", "f"), "given");
    for name in ["Generate", "a/b", "#f", "1", ":f", "a b", "./f"] {
        assert!(give("/host", name).starts_with("value not a name: "), "{name}");
    }
}

#[test]
fn a_host_function_given_again_replaces_it_for_code_compiled_before() {
    let mut interpreter = hosting();
    interpreter.load_module("chat", "(load /host) (fn reply () (#host/generate \"hi\")) (export reply)").unwrap();
    interpreter.give("/host", "generate", 1..=1, |_| Ok(Value::from("again"))).unwrap();
    assert_eq!(shown(interpreter.call("#chat/reply", &[])), r#""again""#);
}

#[test]
fn a_stop_seen_as_a_host_function_returns_ends_the_script_at_its_call() {
    let mut interpreter = interpreter();
    let flag = interpreter.stop_flag();
    interpreter
        .give("/host", "wait", 0..=0, move |_| {
            flag.store(true, Ordering::Relaxed);
            Ok(Value::Empty)
        })
        .unwrap();
    let stopped = interpreter.load("(load /host)\n(try (#host/wait) (fn (e kind) kind))");
    assert_eq!((failed(stopped).0, interpreter.stop_flag().load(Ordering::Relaxed)), (ErrorKind::Stopped, false));
}

#[test]
fn a_host_lists_the_standard_modules_its_scripts_may_load() {
    let mut interpreter = hosting();
    interpreter.allow_modules(&["/math", "/file"]).unwrap();
    assert_eq!(shown(interpreter.load("(load /math) (load /file) (load /host)")), "true");
    assert_eq!(shown(interpreter.load("(load /os)")), "1:1: no standard module: /os");
    assert_eq!(failed(interpreter.load("(load /random)")).0, ErrorKind::Module);
    for listed in ["/host", "/repl", "/nope", "math"] {
        assert_eq!(refused(interpreter.allow_modules(&[listed])), format!("module no standard module: {listed}"));
    }
    interpreter.allow_modules(&[]).unwrap();
    assert_eq!(shown(interpreter.load("(load /math)")), "1:1: no standard module: /math");
}

#[test]
fn a_host_passes_a_script_its_arguments_as_strings() {
    let mut interpreter = Interpreter::new("", DEPTH_LIMIT);
    assert_eq!(shown(interpreter.load("(load /os) (#os/arguments)")), "()");
    interpreter.pass_arguments(["elf", "dwarf"]);
    assert_eq!(shown(interpreter.load("(load /os) (#os/arguments)")), r#"("elf" "dwarf")"#);
}

#[test]
fn public_types_print_for_debugging_as_the_printer_writes_them() {
    let mut interpreter = Interpreter::new("src/tests/files", DEPTH_LIMIT);
    let values = interpreter.load("(load late) (load /math) (list 'x 1.5 ''(a b) (fn () 1) (stream '(1)))").unwrap();
    let elements = values.elements().unwrap();
    let [
        Value::Symbol(symbol),
        Value::Float(float),
        Value::Cons(cell),
        Value::Function(function),
        Value::Function(made),
    ] = elements.as_slice()
    else {
        panic!("a symbol, a float, a list and two functions")
    };
    assert_eq!(
        format!("{symbol:?} {float:?} {cell:?} {function:?} {made:?}"),
        "x 1.5 '(a b) #[function] #[stream in #/stream]"
    );
    let modules = r#"modules: ["user", "/", "/math", "late"]"#;
    assert_eq!(format!("{interpreter:?}"), format!(r#"Interpreter {{ root: "src/tests/files", {modules}, .. }}"#));
}
