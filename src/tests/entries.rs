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
    assert_eq!(
        entered(&["(require user1/foo)", "(in-module user1/foo)", "(list (same 1 1) hits #hits)"]),
        "(true 0 0)"
    );
    assert_eq!(
        entered(&["(require user1/foo)", "(in-module user1/foo)", "(fn twice (x) (* x 2))"]),
        "#user1/foo/twice"
    );
    assert_eq!(
        entered(&["(require user1/foo)", "(in-module user1/foo)", "(require ./calls :as calls) (#calls/ready)"]),
        "true"
    );
}

#[test]
fn a_function_reading_a_last_value_keeps_the_one_it_was_compiled_with() {
    assert_eq!(entered(&["(+ 1 2)", "(fn f () value1)", "10", "(list (f) value1 #1)"]), "(3 10 10)");
}

#[test]
fn in_module_takes_a_module_the_interpreter_has_loaded() {
    assert_eq!(entered(&["(in-module user1/foo)"]), "1:1: not loaded: user1/foo");
    assert_eq!(entered(&["(require user1/foo)", "(in-module user)", "(same 1 1)"]), "1:1: undefined function: same");
    assert_eq!(entered(&["(require /os)", "(in-module /os)"]), "1:1: reserved name: /os");
    assert_eq!(entered(&["(in-module)"]), "1:1: malformed #/repl/in-module");
    assert_eq!(
        entered(&["(in-module \"user\")"]),
        "1:1: module names begin with a letter and hold only a-z, 0-9, - and _: \"user\""
    );
}

#[test]
fn in_module_switches_once_the_top_level_form_calling_it_has_run() {
    assert_eq!(
        entered(&["(require user1/foo)", "(begin (in-module user1/foo) (same 1 1))"]),
        "1:30: undefined function: same"
    );
    assert_eq!(entered(&["(require user1/foo)", "(begin (in-module user1/foo) 1) (same 1 1)"]), "true");
    assert_eq!(entered(&["(require user1/foo)", "(fn f () (in-module user1/foo))", "(f) (same 1 1)"]), "true");
}

#[test]
fn an_entry_sees_the_repls_names_after_its_modules_own() {
    assert_eq!(entered(&["(fn in-module (x) x)", "(in-module 5)"]), "5");
    assert_eq!(
        entered(&["(require user1/foo)", "(macro go (m) `(in-module ,m))", "(go user1/foo) (same 1 1)"]),
        "true"
    );
}

#[test]
fn nothing_but_an_entry_sees_the_repls_names() {
    let mut interpreter = Interpreter::new("src/tests/files", DEPTH_LIMIT);
    interpreter.load_repl();
    assert_eq!(shown(interpreter.load("(in-module 'user)")), "1:1: undefined function: in-module");
    assert_eq!(shown(interpreter.load("(#/repl/in-module user)")), "1:1: /repl is not loaded here: #/repl/in-module");
    assert_eq!(shown(interpreter.load_entry("(macro go () '(in-module user))")), "#user/go");
    assert_eq!(shown(interpreter.load("(go)")), "1:1: misplaced in-module");
    assert_eq!(shown(interpreter.load_module("mine", "(export go) (macro go () '(in-module 'user))")), "#mine/go");
    assert_eq!(shown(interpreter.load_entry("(#mine/go)")), "1:1: undefined function: #mine/in-module");
    assert_eq!(
        entered(&["(require user3/enters)"]),
        "user3/enters.ash:1:1: undefined variable: user\n  called from 1:1"
    );
    assert_eq!(load("(require /repl)"), "1:1: no standard module: /repl");
}

#[test]
fn an_error_in_an_entry_is_placed_by_the_entrys_lines() {
    assert_eq!(entered(&["(require user1/foo)", "(in-module user1/foo)", "\n(first ())"]), "2:1: first of ()");
    let crossed = entered(&["(require user2/fails)", "(in-module user2/fails)", "(list\n (fails))"]);
    assert_eq!(crossed, "user2/fails.ash:2:14: first of ()\n  called from 2:2");
}

#[test]
fn a_type_an_earlier_entry_defined_is_known_in_the_module_the_prompt_is_in() {
    let defined = ["(require user1/foo)", "(in-module user1/foo)", "(record bar (x :uint8))"];
    let after = |entry| entered(&[&defined[..], &[entry]].concat());
    assert_eq!(after("(type-group group bar)"), "#user1/foo/group");
    assert_eq!(after("(method f ([b bar]) 1) (f (bar :x 1))"), "1");
    assert_eq!(after("(record held (b bar)) (type (held :b (bar :x 1)))"), "#user1/foo/held");
}

#[test]
fn the_last_three_entries_values_are_hash_one_to_three() {
    assert_eq!(entered(&["#1", "(+ 1 2)", "(* #1 10)", "(list #1 #2 #3)"]), "(30 3 ())");
    assert_eq!(entered(&["1", "2", "(first ())", "(list #1 #2)"]), "(2 1)");
    assert_eq!(entered(&["(require user1/foo)", "5", "(in-module user1/foo)", "#2"]), "5");
}

#[test]
fn nothing_hides_the_last_values() {
    assert_eq!(entered(&["(const value1 9)", "7", "(list value1 #1)"]), "(9 7)");
    assert_eq!(entered(&["(let ((#1 5)) 1)"]), "1:7: a local variable can't take a full name: #/repl/value1");
}

#[test]
fn hash_and_a_digit_reads_only_at_the_prompt_and_only_to_three() {
    for token in ["#0", "#4", "#01", "#10"] {
        assert_eq!(entered(&[token]), format!("1:1: unreadable token: {token}"));
    }
    let mut interpreter = Interpreter::new("src/tests/files", DEPTH_LIMIT);
    interpreter.load_repl();
    assert_eq!(shown(interpreter.load("#1")), "1:1: unreadable token: #1");
    assert_eq!(shown(interpreter.load_module("mine", "#2")), "src/tests/files/mine.ash:1:1: unreadable token: #2");
    assert_eq!(entered(&["(fn #1+ (x) (+ x 1))", "(#1+ 2)"]), "3");
}

fn kept(entries: &[&str]) -> (String, usize) {
    let mut interpreter = Interpreter::new("src/tests/files", DEPTH_LIMIT);
    interpreter.load_repl();
    interpreter.keep_history();
    let last = entries.iter().map(|entry| shown(interpreter.load_entry(entry))).last();
    (last.unwrap_or_default(), interpreter.history_len())
}

#[test]
fn a_host_keeping_a_history_numbers_each_entrys_value_from_zero() {
    assert_eq!(kept(&["(+ 1 2)", "(first ())", "'a", "(list ##0 ##1 (history 0))"]), ("(3 a 3)".to_owned(), 3));
    assert_eq!(kept(&["'(##0 ##12)"]), ("((#/repl/history 0) (#/repl/history 12))".to_owned(), 1));
    assert_eq!(kept(&["(history 1)"]), ("1:1: not in the history: 1".to_owned(), 0));
    assert_eq!(kept(&["1", "##1"]), ("1:1: not in the history: 1".to_owned(), 1));
    assert_eq!(kept(&["(history 'a)"]).0, "1:1: not of type :int: a");
    assert_eq!(
        kept(&["(history 99_999_999_999_999_999_999)"]).0,
        "1:1: not in the history: 99_999_999_999_999_999_999"
    );
}

#[test]
fn hash_hash_and_digits_read_only_at_the_prompt_of_a_host_keeping_a_history() {
    assert_eq!(entered(&["1", "##0"]), "1:1: unreadable token: ##0");
    for token in ["##", "##01", "##-1", "##1.5", "##a", "##99999999999999999999"] {
        assert_eq!(kept(&[token]).0, format!("1:1: unreadable token: {token}"));
    }
    let mut interpreter = Interpreter::new("src/tests/files", DEPTH_LIMIT);
    interpreter.load_repl();
    interpreter.keep_history();
    interpreter.load_entry("1").expect("the entry loads");
    assert_eq!(shown(interpreter.load("##0")), "1:1: unreadable token: ##0");
}

#[test]
fn clearing_the_history_numbers_from_zero_again_and_forgets_the_last_values() {
    let mut interpreter = Interpreter::new("src/tests/files", DEPTH_LIMIT);
    interpreter.load_repl();
    interpreter.keep_history();
    for entry in ["1", "2"] {
        interpreter.load_entry(entry).expect("the entry loads");
    }
    interpreter.clear_history();
    assert_eq!(interpreter.history_len(), 0);
    assert_eq!(shown(interpreter.load_entry("(list #1 #2 #3)")), "(() () ())");
    assert_eq!(shown(interpreter.load_entry("(list ##0 ##1)")), "1:11: not in the history: 1");
    assert_eq!(shown(interpreter.load_entry("##0")), "(() () ())");
}
