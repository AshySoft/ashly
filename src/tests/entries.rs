use super::{DEPTH_LIMIT, load, shown};
use crate::Interpreter;

fn entered(entries: &[&str]) -> String {
    let mut interpreter = Interpreter::new("src/tests/files", DEPTH_LIMIT);
    interpreter.load_repl();
    let last = entries.iter().map(|entry| shown(interpreter.load_entry(entry))).last();
    last.unwrap_or_default().replace("src/tests/files/", "")
}

#[test]
fn an_entry_is_text_of_the_module_the_prompt_is_in() {
    assert_eq!(entered(&["(load user1/foo)", "(in-module user1/foo)", "(list (same 1 1) hits #hits)"]), "(true 0 0)");
    assert_eq!(entered(&["(load user1/foo)", "(in-module user1/foo)", "(fn twice (x) (* x 2))"]), "#user1/foo/twice");
    assert_eq!(entered(&["(load user1/foo)", "(in-module user1/foo)", "(load ./calls) (#calls/ready)"]), "true");
}

#[test]
fn in_module_takes_a_module_the_interpreter_has_loaded() {
    assert_eq!(entered(&["(in-module user1/foo)"]), "1:1: not loaded: user1/foo");
    assert_eq!(entered(&["(load user1/foo)", "(in-module user)", "(same 1 1)"]), "1:1: undefined function: same");
    assert_eq!(entered(&["(load /os)", "(in-module /os)"]), "1:1: reserved name: /os");
    assert_eq!(entered(&["(in-module)"]), "1:1: wrong number of arguments: #/repl/in-module");
    assert_eq!(
        entered(&["(in-module \"user\")"]),
        "1:1: module names begin with a letter and hold only a-z, 0-9, - and _: \"user\""
    );
}

#[test]
fn in_module_switches_once_the_top_level_form_calling_it_has_run() {
    assert_eq!(
        entered(&["(load user1/foo)", "(begin (in-module user1/foo) (same 1 1))"]),
        "1:30: undefined function: same"
    );
    assert_eq!(entered(&["(load user1/foo)", "(begin (in-module user1/foo) 1) (same 1 1)"]), "true");
    assert_eq!(entered(&["(load user1/foo)", "(fn f () (in-module user1/foo))", "(f) (same 1 1)"]), "true");
}

#[test]
fn an_entry_sees_the_repls_names_after_its_modules_own() {
    assert_eq!(entered(&["(fn in-module (x) x)", "(in-module 5)"]), "5");
    assert_eq!(entered(&["(load user1/foo)", "(macro go (m) `(in-module ,m))", "(go user1/foo) (same 1 1)"]), "true");
}

#[test]
fn nothing_but_an_entry_sees_the_repls_names() {
    let mut interpreter = Interpreter::new("src/tests/files", DEPTH_LIMIT);
    interpreter.load_repl();
    assert_eq!(shown(interpreter.load("(in-module 'user)")), "1:1: undefined function: in-module");
    assert_eq!(shown(interpreter.load("(#/repl/in-module user)")), "1:1: misplaced in-module");
    assert_eq!(shown(interpreter.load_module("mine", "(macro go () '(in-module 'user))")), "#mine/go");
    assert_eq!(shown(interpreter.load_entry("(#mine/go)")), "1:1: undefined function: #mine/in-module");
    assert_eq!(entered(&["(load user3/enters)"]), "user3/enters.ash:1:1: undefined variable: user\n  called from 1:1");
    assert_eq!(load("(load /repl)"), "1:1: no standard module: /repl");
}

#[test]
fn an_error_in_an_entry_is_placed_by_the_entrys_lines() {
    assert_eq!(entered(&["(load user1/foo)", "(in-module user1/foo)", "\n(first ())"]), "2:1: first of ()");
    let crossed = entered(&["(load user2/fails)", "(in-module user2/fails)", "(list\n (fails))"]);
    assert_eq!(crossed, "user2/fails.ash:1:14: first of ()\n  called from 2:2");
}

#[test]
fn a_type_an_earlier_entry_defined_is_known_in_the_module_the_prompt_is_in() {
    let defined = ["(load user1/foo)", "(in-module user1/foo)", "(record bar (x :uint8))"];
    let after = |entry| entered(&[&defined[..], &[entry]].concat());
    assert_eq!(after("(type-group group bar)"), "#user1/foo/group");
    assert_eq!(after("(method f ([bar b]) 1) (f (bar :x 1))"), "1");
    assert_eq!(after("(record held (b bar)) (type (held :b (bar :x 1)))"), "#user1/foo/held");
}
