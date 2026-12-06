use super::{in_files, interpreter, load, module, shown, traced};
use crate::Interpreter;

fn tests(interpreter: &Interpreter, module: &str) -> Vec<String> {
    interpreter.tests(module).expect("the module is loaded").into_iter().map(|(name, _)| name).collect()
}

#[test]
fn a_test_is_a_function_of_no_parameters_that_gives_its_name_and_runs_when_called() {
    assert_eq!(load("(test adds (+ 1 2))"), "adds");
    assert_eq!(load("(test adds (print 'ran) (+ 1 2)) (adds)"), "3");
    assert_eq!(load("(test leaves (return leaves 4) 5) (leaves)"), "4");
    assert_eq!(load("(let ((n 7)) (test sees n)) (sees)"), "7");
}

#[test]
fn a_test_takes_a_plain_name_and_a_body() {
    for text in ["(test)", "(test named)"] {
        assert_eq!(load(text), "1:1: malformed test", "{text}");
    }
    assert_eq!(load("(test 3 1)"), "1:1: not a name: 3");
    assert_eq!(load("(test :named 1)"), "1:1: not a name: :named");
    assert_eq!(load("(list (test named 1))"), "1:7: misplaced test");
}

#[test]
fn an_assertion_gives_true_when_its_form_holds_and_shows_the_call_with_its_values_when_it_fails() {
    assert_eq!(load("(list (assert (= 1 1)) (assert 0) (assert ()))"), "(true true true)");
    let failed = |text: &str| load(&format!("(fn roll (n) (+ n 1)) (let ((xs '(1 2)) (x 3)) {text})"));
    assert_eq!(failed("(assert (<= 1 (roll 6) 6))"), "1:48: assertion failed: (<= 1 (roll 6) 6), as (<= 1 7 6)");
    assert_eq!(failed("(assert (= \"a\" 'b :c x))"), r#"1:48: assertion failed: (= "a" 'b :c x), as (= "a" b :c 3)"#);
    assert_eq!(failed("(assert (= xs... 3))"), "1:48: assertion failed: (= xs... 3), as (= (1 2)... 3)");
    assert_eq!(failed("(assert (= 1 2))"), "1:48: assertion failed: (= 1 2)");
    assert_eq!(failed("(assert (and x false))"), "1:48: assertion failed: (and x false)");
    assert_eq!(failed("(assert (if x false true))"), "1:48: assertion failed: (if x false true)");
    assert_eq!(failed("(assert false)"), "1:48: assertion failed: false");
    assert_eq!(failed("(flet ((no (x) false)) (assert (no x)))"), "1:71: assertion failed: (no x), as (no 3)");
}

#[test]
fn an_assertion_evaluates_each_argument_once_from_left_to_right() {
    let text = "(let ((seen ())) (fn f (x) (set seen (cons x seen)) x) (try (assert (< (f 2) (f 1))) (fn (_ _) seen)))";
    assert_eq!(load(text), "(1 2)");
    assert_eq!(
        load("(fn f (x :by 1) (+ x by)) (assert (= (f 1 :by 2) 4))"),
        "1:27: assertion failed: (= (f 1 :by 2) 4), as (= 3 4)"
    );
}

#[test]
fn a_failed_assertion_is_of_kind_error_and_takes_one_form() {
    assert_eq!(
        load("(try (assert (= 1 2)) (fn (e kind) (list kind (get e :message))))"),
        r#"(:error "assertion failed: (= 1 2)")"#
    );
    assert_eq!(load("(assert)"), "1:1: malformed assert");
    assert_eq!(load("(assert true true)"), "1:1: malformed assert");
}

#[test]
fn a_failed_assertion_in_a_test_lists_the_test_among_its_frames() {
    let text = "(test checks\n  (assert (= (+ 1 1) 3)))\n(checks)";
    let shown = "2:3: assertion failed: (= (+ 1 1) 3), as (= 2 3)\n  in checks at 2:3\n  in top level at 3:1";
    assert_eq!(traced(super::interpreter().load(text)), shown);
}

#[test]
fn a_modules_tests_are_in_the_order_first_defined_and_a_whole_load_keeps_those_it_defined() {
    let mut interpreter = interpreter();
    let text = "(test b 1) (fn helper () 2) (test a 3)";
    module(&mut interpreter, "tested", text).expect("the file loads");
    let name = interpreter.module_of("src/tests/files/tested.ash");
    assert_eq!(tests(&interpreter, &name), ["b", "a"]);
    interpreter.load_at(&name, 1, 1, "(test c 5) (test a 6)").expect("the text compiles");
    assert_eq!(tests(&interpreter, &name), ["b", "a", "c"]);
    module(&mut interpreter, "tested", "(test a 1) (test d 2)").expect("the file loads again");
    assert_eq!(tests(&interpreter, &name), ["a", "d"]);
    let failed = module(&mut interpreter, "tested", "(test e 1) (first ())");
    assert!(failed.is_err());
    assert_eq!(tests(&interpreter, &name), ["a", "d", "e"]);
}

#[test]
fn a_host_runs_a_modules_tests_as_it_calls_any_function() {
    let mut interpreter = interpreter();
    module(&mut interpreter, "tested", "(test passes 1) (test fails (assert (= 1 2)))").expect("the file loads");
    let name = interpreter.module_of("src/tests/files/tested.ash");
    let ran: Vec<String> = interpreter
        .tests(&name)
        .expect("the module is loaded")
        .iter()
        .map(|(name, test)| format!("{name} {}", in_files(&shown(interpreter.call_value(test, &[])))))
        .collect();
    assert_eq!(ran, ["passes 1", "fails tested.ash:1:29: assertion failed: (= 1 2)"]);
    assert_eq!(
        super::interpreter().tests("{/nowhere}").map_err(|error| error.to_string()).err(),
        Some("1:1: not loaded: /nowhere".to_owned())
    );
    assert_eq!(tests(&super::interpreter(), "user"), Vec::<String>::new());
}
