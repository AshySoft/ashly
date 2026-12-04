use std::sync::atomic::Ordering;

use super::{interpreter, load};
use crate::Interpreter;

fn kind_in(interpreter: &mut Interpreter, text: &str) -> String {
    interpreter.load(text).map_or_else(|error| error.kind().name().to_owned(), |value| format!("gave {value}"))
}

fn kind(text: &str) -> String {
    kind_in(&mut interpreter(), text)
}

#[test]
fn each_error_has_one_of_the_languages_kinds_and_the_host_sees_it() {
    let errors = [
        ("(error \"bad elf\")", "error"),
        ("(first 3)", "type"),
        ("(partition '(1 2) 0)", "value"),
        ("(cons 1)", "arguments"),
        ("(nope)", "undefined"),
        ("(call '#other/f)", "undefined"),
        ("(call 'other/f)", "undefined"),
        ("(get {a 1} 'b)", "missing"),
        ("(/ 1 0)", "arithmetic"),
        ("(let (((a b) '(1))) a)", "pattern"),
        ("(case 5 (1 'one))", "no-case"),
        ("(method m ([s :string]) s) (m 1)", "no-method"),
        ("(fn f () (+ 1 (f))) (f)", "depth"),
        ("(call (block b (fn () (return b 1))))", "exited"),
        ("(fn f () 1) (fn f () 2)", "definition"),
        ("(if 1 2)", "form"),
        ("(require user1/nowhere)", "module"),
        ("(", "read"),
    ];
    for (text, wanted) in errors {
        assert_eq!(kind(text), wanted, "{text}");
    }
}

#[test]
fn a_stop_is_of_kind_stopped() {
    let mut interpreter = interpreter();
    interpreter.stop_flag().store(true, Ordering::Relaxed);
    assert_eq!(kind_in(&mut interpreter, "(list 1)"), "stopped");
}

#[test]
fn error_raises_the_kind_a_script_gives_it() {
    let raised = ["error", "type", "value", "arguments", "undefined", "missing", "arithmetic", "pattern", "no-case"];
    for name in raised.iter().chain(&["no-method", "system"]) {
        let text = format!("(error \"bad elf\" :kind :{name})");
        assert_eq!(kind(&text), *name);
        assert_eq!(load(&text), "1:1: bad elf");
    }
}

#[test]
fn error_refuses_a_kind_a_script_cannot_raise() {
    for name in
        [":depth", ":exited", ":definition", ":stopped", ":form", ":module", ":read", ":elf", "'type", "\"type\""]
    {
        let text = format!("(error \"bad elf\" :kind {name})");
        let shown = name.trim_start_matches('\'');
        assert_eq!(load(&text), format!("1:1: not a kind a script raises: {shown}"));
        assert_eq!(kind(&text), "value");
    }
    assert_eq!(load("(error \"bad elf\" :kind)"), "1:1: no value for keyword: :kind");
    assert_eq!(load("(error \"bad elf\" :level 1)"), "1:1: unknown keyword: :level");
    assert_eq!(load("(error)"), "1:1: wrong number of arguments: error");
}

#[test]
fn an_error_in_a_records_field_keeps_the_fields_kind() {
    let text = "(record point (x :uint8)) (point :x \"a\")";
    assert_eq!(load(text), "1:27: not of type :number: \"a\", in field :x");
    assert_eq!(kind(text), "type");
}

#[test]
fn a_type_a_definition_cannot_name_is_a_definition_error() {
    for text in [
        "(type-group cold ice)",
        "(record point (x elf))",
        "(method m ([a elf]) a)",
        "(record r (v (vector :uint8 0)))",
    ] {
        assert_eq!(kind(text), "definition", "{text}");
    }
    assert_eq!(kind("(type? 1 'elf)"), "value");
    assert_eq!(kind("(require (ashly math)) (#math/acosh 0)"), "arithmetic");
}

#[test]
fn the_readers_refusals_are_read_errors() {
    let past = format!("{}.0", "9".repeat(400));
    for text in ["[1 2.0]", "[:uint8 300]", &past, "{a 1 a 2}", "{(1) 2}", "[]"] {
        assert_eq!(kind(text), "read", "{text}");
    }
    assert_eq!(kind("(* float64-max (identity 2))"), "arithmetic");
}

#[test]
fn a_core_macro_given_a_shape_it_cannot_take_is_malformed() {
    for (text, name) in [("(until true)", "until"), ("(and 1)", "and"), ("(typecase 1 (:int))", "typecase")] {
        assert_eq!(load(text), format!("1:1: malformed {name}"));
        assert_eq!(kind(text), "form");
    }
    assert_eq!(load("(expand '(until true))"), "1:1: malformed until");
    assert_eq!(load("(macro m (a) a) (m)"), "1:17: wrong number of arguments: m");
}

#[test]
fn an_error_cores_text_raises_has_a_built_ins_kind() {
    let errors = [
        ("(format 'x)", "type"),
        ("(format \"%d\" 'x)", "type"),
        ("(format \"%q\")", "value"),
        ("(format \"%d\")", "arguments"),
        ("(format \"x\" 1)", "arguments"),
        ("(typecase 'elf (:string 1))", "no-case"),
    ];
    for (text, wanted) in errors {
        assert_eq!(kind(text), wanted, "{text}");
    }
}
