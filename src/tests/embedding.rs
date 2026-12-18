use std::sync::atomic::Ordering;
use std::thread;

use super::{DEPTH_LIMIT, interpreter, packages, shown};
use crate::{Arguments, BUILTIN_MODULES, Error, ErrorKind, HostValue, Interpreter};

fn failed(result: Result<HostValue, Error>) -> (ErrorKind, String, String) {
    let error = result.unwrap_err();
    (error.kind(), error.message(), error.place())
}

fn refused(result: Result<(), Error>) -> String {
    result.map_or_else(|error| format!("{} {}", error.kind().name(), error.message()), |()| "given".to_owned())
}

const CHAT: Option<&str> = Some("pkg/chat");

fn chat(text: &str) -> Interpreter {
    let mut interpreter = interpreter();
    interpreter.register("chat", text).expect("the module is registered");
    assert_eq!(interpreter.require("(pkg chat)").ok().as_deref(), CHAT);
    interpreter
}

fn hosting() -> Interpreter {
    let mut interpreter = interpreter();
    let generate = |arguments: &Arguments<'_>| {
        Ok(HostValue::from(format!(
            "re: {}",
            arguments
                .get(0)
                .and_then(|given| given.as_str().map(|text| text.to_owned()))
                .unwrap_or_else(|| "?".to_owned())
        )))
    };
    interpreter.give("host", "generate", 1..=1, generate).expect("the function is given");
    interpreter
}

#[test]
fn values_made_from_rusts_own_types_are_the_languages() {
    let mut interpreter = interpreter();
    let made = [HostValue::from(true), HostValue::from(-7), HostValue::from("hi"), HostValue::from(String::from("yo"))];
    let listed = HostValue::list(made.clone()).unwrap();
    assert_eq!(listed.to_string(), r#"(true -7 "hi" "yo")"#);
    assert_eq!(format!("{listed:?}"), r#"(true -7 "hi" "yo")"#);
    assert_eq!(HostValue::list(made.into_iter().rev()).unwrap().to_string(), r#"("yo" "hi" -7 true)"#);
    assert_eq!(HostValue::try_from(0.5).map(|float| float.to_string()).ok().as_deref(), Some("0.5"));
    assert_eq!(HostValue::try_from(0.5_f32).map(|float| float.to_string()).ok().as_deref(), Some("0.5f"));
    let typed = interpreter.call(None, "type", &[HostValue::from(false)]);
    assert_eq!(shown(typed), ":boolean");
}

#[test]
fn a_float_that_is_not_finite_is_refused() {
    for float in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let error = HostValue::try_from(float).unwrap_err();
        assert_eq!((error.kind(), error.message()), (ErrorKind::Arithmetic, format!("float out of range: {float}")));
    }
    for float in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let error = HostValue::try_from(float).unwrap_err();
        assert_eq!((error.kind(), error.message()), (ErrorKind::Arithmetic, format!("float out of range: {float}")));
    }
}

#[test]
fn symbols_and_keywords_are_made_as_symbol_and_keyword_make_them() {
    let mut interpreter = chat("(fn role? (key) (= key :role)) (export role?)");
    let role = interpreter.keyword("Role").expect("the keyword is made");
    assert_eq!(role.to_string(), ":role");
    assert_eq!(shown(interpreter.call(CHAT, "role?", &[role])), "true");
    let name = interpreter.symbol(CHAT, "role?").expect("the symbol is made");
    assert_eq!(shown(interpreter.call_value(&name, &[HostValue::from(1)])), "false");
    let unreadable = interpreter.symbol(None, "a b").unwrap_err();
    assert_eq!((unreadable.kind(), unreadable.message()), (ErrorKind::Value, r#"not a name: "a b""#.to_owned()));
    assert!(interpreter.keyword(":role").is_err());
}

#[test]
fn a_table_is_made_from_pairs_as_table_takes_its_arguments() {
    let mut interpreter = interpreter();
    let (role, text) = (interpreter.keyword("role").unwrap(), interpreter.keyword("text").unwrap());
    let pairs =
        [(role.clone(), HostValue::from("user")), (text, HostValue::from("hi")), (role, HostValue::from("system"))];
    assert_eq!(
        HostValue::table(pairs).map(|table| table.to_string()).ok().as_deref(),
        Some(r#"{:role "system" :text "hi"}"#)
    );
    let error = HostValue::table([(HostValue::list([HostValue::from(1)]).unwrap(), HostValue::from(2))]).unwrap_err();
    assert_eq!((error.kind(), error.message()), (ErrorKind::Value, "not a key: (1)".to_owned()));
}

#[test]
fn a_host_reads_a_values_string_integer_or_float() {
    let mut interpreter = interpreter();
    let values = interpreter.load(r#"(list "elf" 42 (pow 2 64) 1.5 2.5f)"#).unwrap().elements().unwrap();
    let read: Vec<_> = values
        .iter()
        .map(|value| (value.as_str().map(|text| text.to_owned()), value.as_integer(), value.as_float()))
        .collect();
    let read: Vec<_> = read.iter().map(|(text, integer, float)| (text.as_deref(), *integer, *float)).collect();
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
    let singles: Vec<_> = values.iter().map(HostValue::as_float32).collect();
    assert_eq!(singles, [None, None, None, None, Some(2.5)]);
}

#[test]
fn a_host_reads_a_lists_or_vectors_elements() {
    let mut interpreter = interpreter();
    let elements = |value: HostValue| value.elements().map(|elements| HostValue::list(elements).unwrap().to_string());
    assert_eq!(elements(interpreter.load("'(1 (2) :x)").unwrap()).as_deref(), Some("(1 (2) :x)"));
    assert_eq!(elements(interpreter.load("()").unwrap()).as_deref(), Some("()"));
    assert_eq!(elements(interpreter.load("[1.0 2.5]").unwrap()).as_deref(), Some("(1.0 2.5)"));
    assert_eq!(elements(interpreter.load(r#""ab""#).unwrap()), None);
}

#[test]
fn a_host_reads_a_tables_value_at_a_key_and_its_pairs() {
    let mut interpreter = interpreter();
    let table = interpreter.load(r#"{:role "user" 1 2}"#).unwrap();
    let role = interpreter.keyword("role").unwrap();
    let found = |key: &HostValue| table.lookup(key).unwrap().map(|value| value.to_string());
    assert_eq!(found(&role).as_deref(), Some(r#""user""#));
    assert_eq!(found(&HostValue::try_from(1.0).unwrap()).as_deref(), Some("2"));
    assert!(found(&HostValue::from(3)).is_none());
    assert!(found(&HostValue::list([HostValue::from(1)]).unwrap()).is_none());
    let pairs: Vec<String> = table.pairs().unwrap().iter().map(|(key, value)| format!("{key} {value}")).collect();
    assert_eq!(pairs, [r#":role "user""#, "1 2"]);
    assert!(role.pairs().is_none());
}

#[test]
fn a_host_reads_a_records_fields() {
    let mut interpreter = interpreter();
    let made = interpreter.load("(record dwarf (name :string) (hp :uint8)) (dwarf :name \"Gimli\" :hp 90)").unwrap();
    let fields: Vec<String> = made.fields().unwrap().iter().map(|(name, value)| format!("{name} {value}")).collect();
    assert_eq!(fields, [r#"name "Gimli""#, "hp 90"]);
}

#[test]
fn a_host_calls_a_function_by_its_module_and_name_passing_keyword_options() {
    let mut interpreter = chat(r#"(fn greet (name :greeting "hi") (string greeting " " name)) (export greet)"#);
    assert_eq!(shown(interpreter.call(CHAT, "greet", &[HostValue::from("elf")])), r#""hi elf""#);
    let greeting = interpreter.keyword("greeting").unwrap();
    assert_eq!(
        shown(interpreter.call(CHAT, "greet", &[HostValue::from("elf"), greeting, HostValue::from("yo")])),
        r#""yo elf""#
    );
    assert_eq!(shown(interpreter.call(None, "length", &[HostValue::from("abc")])), "3");
}

#[test]
fn a_host_holds_a_function_or_stream_and_passes_it_back() {
    let mut interpreter = chat(
        "(fn counter () (let ((n 0)) (fn () (set n (+ n 1))))) (fn twice (f) (call f) (call f)) (export counter twice)",
    );
    let counter = interpreter.call(CHAT, "counter", &[]).unwrap();
    assert_eq!(shown(interpreter.call_value(&counter, &[])), "1");
    assert_eq!(shown(interpreter.call(CHAT, "twice", &[counter])), "3");
    let stream = interpreter.load("(stream '(a b))").unwrap();
    assert_eq!(shown(interpreter.call(None, "next", std::slice::from_ref(&stream))), "user:a");
    assert_eq!(shown(interpreter.call(None, "next", &[stream])), "user:b");
}

#[test]
fn a_name_with_no_function_is_undefined_at_the_call() {
    let mut interpreter = chat("(fn greet () 1) (export greet)");
    let undefined = (ErrorKind::Undefined, "private: pkg/chat:nope".to_owned(), "1:1".to_owned());
    assert_eq!(failed(interpreter.call(CHAT, "nope", &[])), undefined);
    let unloaded = (ErrorKind::Module, "not loaded: pkg/elf".to_owned(), "1:1".to_owned());
    assert_eq!(failed(interpreter.call(Some("pkg/elf"), "greet", &[])), unloaded);
    let arguments = (ErrorKind::Arguments, "wrong number of arguments: pkg/chat:greet".to_owned(), "1:1".to_owned());
    assert_eq!(failed(interpreter.call(CHAT, "greet", &[HostValue::from(1)])), arguments);
    assert_eq!(failed(interpreter.call_value(&HostValue::from(1), &[])).1, "not of type :fn, :stream or :symbol: 1");
}

#[test]
fn an_error_in_a_script_reaches_the_host_with_its_kind_message_place_and_frames() {
    let mut interpreter = chat("(fn reply (message)\n  (get message :text))\n(export reply)");
    let error = interpreter.call(CHAT, "reply", &[HostValue::from(3)]).unwrap_err();
    assert_eq!(
        (error.kind(), error.message(), error.place()),
        (ErrorKind::Type, "not of type :sequence, :table or a record: 3".to_owned(), "2:3".to_owned())
    );
    let frames: Vec<_> = error
        .frames
        .iter()
        .map(|frame| (frame.function.as_str(), error.place_at(frame.position), frame.tail_called, frame.times))
        .collect();
    assert_eq!(frames, [("reply", "2:3".to_owned(), None, 1)]);
}

#[test]
fn a_host_reads_an_errors_data_in_its_table_and_may_send_the_error_to_another_thread() {
    let mut interpreter = chat("(fn reply (message)\n  (error \"no room\" :data {:room message}))\n(export reply)");
    let error = interpreter.call(CHAT, "reply", &[HostValue::from("cellar")]).unwrap_err();
    let table = interpreter.error_value(&error);
    let data = table.lookup(&interpreter.keyword("data").unwrap()).unwrap().unwrap();
    let room = data.lookup(&interpreter.keyword("room").unwrap()).unwrap().unwrap();
    assert_eq!(room.as_str().as_deref(), Some("cellar"));
    let sent = thread::spawn(move || error.message()).join().unwrap();
    assert_eq!(sent, "no room");
}

#[test]
fn a_hosts_call_adds_no_frame_with_core_frames_shown_too() {
    let mut interpreter = chat("(fn reply (message)\n  (list (first message)))\n(export reply)");
    interpreter.show_core_frames();
    let error = interpreter.call(CHAT, "reply", &[HostValue::from(3)]).unwrap_err();
    let functions: Vec<&str> = error.frames.iter().map(|frame| frame.function.as_str()).collect();
    assert_eq!(functions, ["reply"]);
}

#[test]
fn a_call_runs_under_the_depth_limit() {
    let mut interpreter = chat("(fn deep (n) (+ 1 (deep n))) (export deep)");
    assert_eq!(failed(interpreter.call(CHAT, "deep", &[HostValue::from(0)])).0, ErrorKind::Depth);
    assert_eq!(shown(interpreter.call(None, "+", &[HostValue::from(1)])), "1");
}

#[test]
fn a_call_takes_any_number_of_arguments() {
    let mut interpreter = interpreter();
    let ones = vec![HostValue::from(1); 70_000];
    assert_eq!(shown(interpreter.call(None, "+", &ones)), "70_000");
}

#[test]
fn a_host_function_is_reached_once_a_require_loads_its_module() {
    let mut interpreter = hosting();
    assert_eq!(shown(interpreter.load(r#"(host:generate "hi")"#)), "1:2: no module host: host:generate");
    assert_eq!(shown(interpreter.load(r#"(require (pkg host)) (host:generate "hi")"#)), r#""re: hi""#);
    assert_eq!(shown(interpreter.load(r#"(require (pkg host) :as h) (h:generate "yo")"#)), r#""re: yo""#);
    assert_eq!(shown(interpreter.load(r#"(require (pkg host)) (call 'host:generate "hi")"#)), r#""re: hi""#);
}

#[test]
fn a_wrong_count_for_a_host_function_is_wrong_number_of_arguments_at_the_call() {
    let mut interpreter = hosting();
    assert_eq!(
        shown(interpreter.load("(require (pkg host))\n(host:generate)")),
        "2:1: wrong number of arguments: host:generate"
    );
    interpreter
        .give("host", "any", .., |arguments| Ok(HostValue::from(i64::try_from(arguments.len()).unwrap())))
        .unwrap();
    interpreter
        .give("host", "none", 0..0, |_| HostValue::list([]).map_err(|_| (ErrorKind::Value, String::new())))
        .unwrap();
    assert_eq!(shown(interpreter.load("(require (pkg host)) (list (host:any) (host:any 1 :a 2))")), "(0 3)");
    assert_eq!(
        shown(interpreter.load("(require (pkg host)) (host:none)")),
        "1:22: wrong number of arguments: host:none"
    );
}

#[test]
fn a_try_handler_given_as_a_host_function_is_checked_by_its_counts() {
    let mut interpreter = hosting();
    interpreter.give("host", "both", 2..=3, |arguments| Ok(arguments.get(1).expect("a second argument"))).unwrap();
    assert_eq!(shown(interpreter.load("(require (pkg host)) (try (first 3) 'host:both)")), ":type");
    let refused = "1:22: not a function of two arguments: host:generate";
    assert_eq!(shown(interpreter.load("(require (pkg host)) (try (first 3) 'host:generate)")), refused);
}

#[test]
fn a_host_function_fails_with_a_kind_a_script_may_give_at_the_call() {
    let mut interpreter = interpreter();
    interpreter.give("host", "fail", 1..=1, |_| Err((ErrorKind::Missing, "no reply".to_owned()))).unwrap();
    interpreter.give("host", "stop", 0..=0, |_| Err((ErrorKind::Stopped, "no".to_owned()))).unwrap();
    let caught = "(require (pkg host)) (try (host:fail 1) (fn (e kind) (list kind (get e :message) (get e :place))))";
    assert_eq!(shown(interpreter.load(caught)), r#"(:missing "no reply" "1:27")"#);
    let error = interpreter.load("(require (pkg host))\n(host:stop)").unwrap_err();
    assert_eq!((error.kind(), error.message()), (ErrorKind::Value, "not a kind a script raises: :stopped".to_owned()));
}

#[test]
fn a_host_registers_its_modules_at_package_paths_it_picks() {
    let mut interpreter = interpreter();
    let mut give =
        |module: &str, name: &str| refused(interpreter.give(module, name, .., |_| Ok(HostValue::from(true))));
    assert_eq!(give("Host", "f"), "module module names begin with a letter and hold only a-z, 0-9 and -: Host");
    assert_eq!(give("/host", "f"), "module module names begin with a letter and hold only a-z, 0-9 and -: /host");
    assert_eq!(give("host/con", "f"), "module reserved name: host/con");
    assert_eq!(give("host/llm", "f"), "given");
    assert_eq!(give("ashly", "f"), "given");
    for name in ["Generate", "a:b", "#f", "1", ":f", "a b"] {
        assert!(give("host", name).starts_with("value not a name: "), "{name}");
    }
    let text = "(require (pkg host/llm)) (require (pkg ashly) :as mine) (list (llm:f) (mine:f))";
    assert_eq!(shown(interpreter.load(text)), "(true true)");
}

#[test]
fn a_registered_module_holds_text_rust_functions_or_both() {
    let mut interpreter = hosting();
    interpreter.register("host", "(export twice) (fn twice (x) (list (generate x) (generate x)))").unwrap();
    assert_eq!(shown(interpreter.load(r#"(require (pkg host)) (host:twice "a")"#)), r#"("re: a" "re: a")"#);
    interpreter.register("lib/text", "(export n) (const n 1)").unwrap();
    assert_eq!(interpreter.require("(pkg lib/text)").ok().as_deref(), Some("pkg/lib/text"));
    assert_eq!(shown(interpreter.call(Some("pkg/lib/text"), "n", &[])), "1:1: undefined function: pkg/lib/text:n");
}

#[test]
fn a_module_both_registered_and_a_file_is_an_error_as_it_is_required() {
    let mut interpreter = packages();
    interpreter.register("user1/foo", "(export same) (fn same (x y) 'registered)").unwrap();
    let error = interpreter.require("(pkg user1/foo)").unwrap_err();
    assert_eq!((error.kind(), error.message()), (ErrorKind::Module, "registered and a file: pkg/user1/foo".to_owned()));
    interpreter.register("user1/elsewhere", "(export same) (fn same (x y) 'registered)").unwrap();
    assert_eq!(shown(interpreter.load("(require (pkg user1/elsewhere)) (elsewhere:same 1 1)")), "elsewhere:registered");
}

#[test]
fn a_host_requires_a_module_by_its_path() {
    let mut interpreter = packages();
    assert_eq!(interpreter.require("(ashly os)").ok().as_deref(), Some("ashly/os"));
    assert_eq!(interpreter.require("(pkg user1/foo)").ok().as_deref(), Some("pkg/user1/foo"));
    assert_eq!(
        shown(interpreter.call(Some("pkg/user1/foo"), "same", &[HostValue::from(1), HostValue::from(1)])),
        "true"
    );
    let messages = ["(ashly nope)", "late", "(pkg nope)", "(lib a)", "(pkg a) 1"].map(|path| {
        let error = interpreter.require(path).unwrap_err();
        format!("{} {}", error.kind().name(), error.message())
    });
    assert_eq!(
        messages,
        [
            "module no module ashly/nope",
            "module relative path with no file: late",
            "module no module pkg/nope",
            "form malformed require",
            "form malformed require"
        ]
    );
}

#[test]
fn a_host_makes_a_symbol_of_a_modules_exported_name_or_as_user_reads_it() {
    let mut interpreter = chat("(fn shout () 1) (fn quiet () 2) (export shout)");
    assert_eq!(shown(interpreter.symbol(CHAT, "shout")), "pkg/chat:shout");
    assert_eq!(shown(interpreter.symbol(CHAT, "quiet")), "1:1: private: pkg/chat:quiet");
    assert_eq!(shown(interpreter.symbol(CHAT, "#shout")), "1:1: not a name: #shout");
    assert_eq!(shown(interpreter.symbol(None, "Shout")), "user:shout");
    let colon = interpreter.symbol(None, ":").expect("a lone colon names a symbol");
    let read = interpreter.read(":").expect("a lone colon reads").remove(0);
    assert_eq!(shown(interpreter.call(Some("ashly"), "=", &[colon, read])), "true");
    assert_eq!(shown(interpreter.symbol(Some("ashly"), "map")), "ashly:map");
}

#[test]
fn a_host_function_given_again_replaces_it_for_code_compiled_before() {
    let mut interpreter = hosting();
    interpreter.register("chat", "(require (pkg host)) (fn reply () (host:generate \"hi\")) (export reply)").unwrap();
    interpreter.require("(pkg chat)").unwrap();
    interpreter.give("host", "generate", 1..=1, |_| Ok(HostValue::from("again"))).unwrap();
    assert_eq!(shown(interpreter.call(CHAT, "reply", &[])), r#""again""#);
}

#[test]
fn a_stop_seen_as_a_host_function_returns_ends_the_script_at_its_call() {
    let mut interpreter = interpreter();
    let flag = interpreter.stop_flag();
    interpreter
        .give("host", "wait", 0..=0, move |_| {
            flag.store(true, Ordering::Relaxed);
            Ok(HostValue::from(true))
        })
        .unwrap();
    let stopped = interpreter.load("(require (pkg host))\n(try (host:wait) (fn (e kind) kind))");
    assert_eq!((failed(stopped).0, interpreter.stop_flag().load(Ordering::Relaxed)), (ErrorKind::Stopped, false));
}

#[test]
fn a_new_interpreter_allows_no_builtin_module_until_its_host_lists_them() {
    let mut interpreter = Interpreter::new(DEPTH_LIMIT);
    for module in BUILTIN_MODULES {
        let text = format!("(require ({}))", module.replace('/', " "));
        assert_eq!(shown(interpreter.load(&text)), format!("1:1: no module {module}"));
    }
    interpreter.allow_modules(&BUILTIN_MODULES).unwrap();
    assert_eq!(
        shown(interpreter.load("(require (ashly random)) (require (ashly file)) (require (ashly regex))")),
        "true"
    );
}

#[test]
fn time_reads_no_clock_in_a_host_that_leaves_out_ashly_os() {
    let mut interpreter = hosting();
    interpreter.allow_modules(&["ashly/math"]).unwrap();
    let ran = "(let ((ran false)) (try (time (set ran true)) (fn (e kind) (list kind (get e :message) ran))))";
    assert_eq!(shown(interpreter.load(ran)), "(:module \"no module ashly/os\" false)");
    interpreter.allow_modules(&["ashly/os"]).unwrap();
    assert_eq!(shown(interpreter.load("(get (time (+ 1 2)) :value)")), "3");
}

#[test]
fn a_host_lists_the_builtin_modules_its_scripts_may_load() {
    let mut interpreter = hosting();
    interpreter.allow_modules(&["ashly/math", "ashly/file"]).unwrap();
    assert_eq!(shown(interpreter.load("(require (ashly math)) (require (ashly file)) (require (pkg host))")), "true");
    assert_eq!(shown(interpreter.load("(require (ashly os))")), "1:1: no module ashly/os");
    assert_eq!(failed(interpreter.load("(require (ashly random))")).0, ErrorKind::Module);
    for listed in ["pkg/host", "ashly", "ashly/nope", "math", "/math"] {
        assert_eq!(refused(interpreter.allow_modules(&[listed])), format!("module no module {listed}"));
    }
    interpreter.allow_modules(&[]).unwrap();
    assert_eq!(shown(interpreter.load("(require (ashly math))")), "1:1: no module ashly/math");
}

#[test]
fn a_host_passes_a_script_its_arguments_as_strings() {
    let mut interpreter = Interpreter::new(DEPTH_LIMIT);
    interpreter.allow_modules(&["ashly/os"]).unwrap();
    assert_eq!(shown(interpreter.load("(require (ashly os)) (os:arguments)")), "()");
    interpreter.pass_arguments(["elf", "dwarf"]);
    assert_eq!(shown(interpreter.load("(require (ashly os)) (os:arguments)")), r#"("elf" "dwarf")"#);
}

#[test]
fn public_types_print_for_debugging_as_the_printer_writes_them() {
    let mut interpreter = packages();
    let text = "(require (pkg user1/foo)) (require (ashly math)) (list 'x 1.5 ''(a b) (fn () 1) (stream '(1)))";
    let values = interpreter.load(text).unwrap();
    let elements: Vec<String> = values.elements().unwrap().iter().map(|element| format!("{element:?}")).collect();
    assert_eq!(elements.join(" "), "x 1.5 '(a b) #[function] #[stream in stream]");
    let modules = r#"modules: ["user", "ashly", "ashly/math", "pkg/user1/foo"]"#;
    let path = r#"module_path: Some("src/tests/files")"#;
    assert_eq!(format!("{interpreter:?}"), format!("Interpreter {{ {path}, {modules}, .. }}"));
}

fn other() -> (Interpreter, Interpreter) {
    (chat("(fn helper () 'from-a) (fn shout (x) (list (helper) x)) (export shout)"), interpreter())
}

#[test]
fn a_call_refuses_a_function_or_argument_another_interpreter_made() {
    let (mut a, mut b) = other();
    let shout = a.symbol(CHAT, "shout").unwrap();
    let held = a.load("(require (pkg chat)) (fn (x) (chat:shout x))").unwrap();
    let foreign = (ErrorKind::Value, "made by another interpreter: #[function]".to_owned(), "1:1".to_owned());
    assert_eq!(failed(b.call_value(&held, &[HostValue::from(1)])), foreign);
    assert_eq!(failed(b.call_value(&shout, &[])).1, "made by another interpreter: pkg/chat:shout");
    let key = a.keyword("k").unwrap();
    assert_eq!(failed(b.call(None, "list", &[HostValue::from(1), key.clone()])).1, "made by another interpreter: :k");
    let wrapped = HostValue::list([HostValue::from(2), key]).unwrap();
    assert_eq!(failed(b.call(None, "list", &[wrapped])).1, "made by another interpreter: (2 :k)");
    assert_eq!(shown(a.call_value(&held, &[HostValue::from(1)])), "(pkg/chat:from-a 1)");
}

#[test]
fn a_value_whose_kind_holds_nothing_of_an_interpreter_goes_to_any() {
    let (mut a, mut b) = other();
    let crossing = a.load(r#"(list 42 "elf" (pow 2 70) 1.5 2.5f true () (gensym) [1 2])"#).unwrap().elements().unwrap();
    assert_eq!(
        shown(b.call(None, "list", &crossing)),
        r#"(42 "elf" 1_180_591_620_717_411_303_424 1.5 2.5f true () #:g1 [1 2])"#
    );
    let staying = a.load("(list :k 'name (list 1) {1 2} (fn () 1) (stream 3))").unwrap().elements().unwrap();
    for value in &staying {
        assert_eq!(failed(b.call(None, "list", std::slice::from_ref(value))).0, ErrorKind::Value, "{value}");
    }
}

#[test]
fn a_host_built_list_or_table_of_two_interpreters_values_is_refused() {
    let (mut a, mut b) = other();
    let (x, y) = (a.keyword("x").unwrap(), b.keyword("y").unwrap());
    let mixed = HostValue::list([HostValue::from(1), x.clone(), y.clone()]).unwrap_err();
    assert_eq!((mixed.kind(), mixed.message()), (ErrorKind::Value, "made by another interpreter: :y".to_owned()));
    let table = HostValue::table([(x.clone(), HostValue::from(1)), (HostValue::from(2), y.clone())]).unwrap_err();
    assert_eq!(table.message(), "made by another interpreter: :y");
    let neutral = HostValue::list([HostValue::from(1), HostValue::from("s")]).unwrap();
    assert_eq!(shown(a.call(None, "list", &[neutral.clone(), x])), r#"((1 "s") :x)"#);
    assert_eq!(shown(b.call(None, "list", &[neutral, y])), r#"((1 "s") :y)"#);
}

#[test]
fn what_a_host_reads_out_of_a_value_belongs_to_that_values_interpreter() {
    let (mut a, mut b) = other();
    let made = a.load("(record p name n) (list :k 1 {:a 'b 2 3} (p :name 'elf :n 4))").unwrap();
    let elements = made.elements().unwrap();
    assert_eq!(shown(b.call(None, "list", &elements[1..2])), "(1)");
    assert_eq!(failed(b.call(None, "list", &elements[..1])).1, "made by another interpreter: :k");
    let pairs = elements[2].pairs().unwrap();
    assert_eq!(failed(b.call(None, "list", &[pairs[0].1.clone()])).1, "made by another interpreter: user:b");
    assert_eq!(shown(b.call(None, "list", &[pairs[1].0.clone(), pairs[1].1.clone()])), "(2 3)");
    let fields = elements[3].fields().unwrap();
    assert_eq!(failed(b.call(None, "list", &[fields[0].1.clone()])).1, "made by another interpreter: user:elf");
    assert_eq!(shown(b.call(None, "list", &[fields[1].1.clone()])), "(4)");
    let looked = elements[2].lookup(&b.keyword("a").unwrap()).unwrap_err();
    assert_eq!(looked.message(), "made by another interpreter: :a");
}

#[test]
fn a_host_functions_result_of_another_interpreter_is_refused_at_the_scripts_call() {
    let (mut a, mut b) = other();
    let key = a.keyword("k").unwrap();
    b.give("host", "foreign", 0..=0, move |_| Ok(key.clone())).unwrap();
    b.give("host", "echo", 1..=1, |arguments| Ok(arguments.get(0).expect("an argument"))).unwrap();
    assert_eq!(shown(b.load("(require (pkg host))\n(host:foreign)")), "2:1: made by another interpreter: :k");
    let caught = "(require (pkg host)) (try (host:foreign) (fn (e kind) kind))";
    assert_eq!(shown(b.load(caught)), ":value");
    assert_eq!(shown(b.load("(require (pkg host)) (host:echo (list :mine 'too))")), "(:mine too)");
}

#[test]
fn a_value_the_host_holds_stays_whole_once_its_interpreter_and_every_other_on_its_thread_is_dropped() {
    let held = interpreter().load("(list \"more than fourteen bytes\" 100_000_000_000_000_000_000_000)").unwrap();
    let mut other = interpreter();
    other
        .load("(for (i 100_000) (list (string i \" more than fourteen bytes\") (* i 100_000_000_000_000_000_000_000)))")
        .unwrap();
    drop(other);
    assert_eq!(held.to_string(), "(\"more than fourteen bytes\" 100_000_000_000_000_000_000_000)");
}
