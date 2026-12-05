use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::Ordering;

use super::{DEPTH_LIMIT, interpreter, load, shown};
use crate::{HostValue, Interpreter};

fn stopping() -> Interpreter {
    let mut interpreter = interpreter();
    let flag = interpreter.stop_flag();
    let stop = move |_: &crate::Arguments<'_>| {
        flag.store(true, Ordering::Relaxed);
        Ok(HostValue::from(true))
    };
    interpreter.give("host", "stop", 0..=0, stop).expect("the function is given");
    interpreter
}

fn printed_by(mut interpreter: Interpreter, text: &str) -> (String, String) {
    let pieces = Rc::new(RefCell::new(Vec::new()));
    let into = Rc::clone(&pieces);
    interpreter.print(move |piece| into.borrow_mut().push(piece.trim_end().to_owned()));
    let value = shown(interpreter.load(text));
    (pieces.take().join(" "), value)
}

fn printed(text: &str) -> (String, String) {
    printed_by(interpreter(), text)
}

fn pair(printed: &str, value: &str) -> (String, String) {
    (printed.to_owned(), value.to_owned())
}

#[test]
fn deferred_forms_run_when_the_body_is_left_the_last_reached_first() {
    let text = "(let ((x 1)) (defer (print 'a)) (defer (print 'b) (print x)) (set x 2) 10)";
    assert_eq!(printed(text), pair("b 2 a", "10"));
    assert_eq!(printed("(let () (if false (defer (print 'no)) ()) (defer (print 'yes)) 1)"), pair("yes", "1"));
    assert_eq!(printed("(let () (list (defer 1)))"), pair("", "(())"));
}

#[test]
fn every_kind_of_body_runs_its_deferred_forms_as_it_is_left() {
    for (text, wanted) in [
        ("(fn f () (defer (print 'fn)) (print 'in) 1) (f)", pair("in fn", "1")),
        ("(let () (defer (print 'let)) (print 'in) 1)", pair("in let", "1")),
        ("(for (i 2) (defer (print i)) (print (list :pass i)))", pair("(:pass 0) 0 (:pass 1) 1", "()")),
        ("(let ((n 0)) (while (< n 2) (defer (print n)) (set n (+ n 1))))", pair("1 2", "()")),
        ("(block b (defer (print 'block)) (print 'in) 1)", pair("in block", "1")),
        ("(flet ((f () 1)) (defer (print 'flet)) (f))", pair("flet", "1")),
        ("(if true (begin (defer (print 'begin)) (print 'in) 1) 0)", pair("in begin", "1")),
        ("(let () (map (fn (x) (defer (print x)) (* x 2)) '(1 2)))", pair("1 2", "(2 4)")),
    ] {
        assert_eq!(printed(text), wanted, "{text}");
    }
}

#[test]
fn deferred_forms_run_before_an_error_reaches_its_try() {
    let text = "(try (let () (defer (print 'cleaned)) (error \"boom\")) (fn (e kind) (print 'handler) kind))";
    assert_eq!(printed(text), pair("cleaned handler", ":error"));
    let nested = "(try (let () (defer (print 'outer)) (let () (defer (print 'inner)) (car))) (fn (e kind) kind))";
    assert_eq!(printed(nested), pair("inner outer", ":undefined"));
}

#[test]
fn deferred_forms_run_before_a_return_reaches_its_block() {
    for (text, wanted) in [
        ("(block b (let () (defer (print 'left)) (return b 5) 6))", pair("left", "5")),
        ("(fn f () (defer (print 'out)) (return f 1) 2) (f)", pair("out", "1")),
        ("(block b (let () (defer (print 'left)) (call (fn () (return b 7)))))", pair("left", "7")),
        (
            "(block b (let () (defer (print 'outer)) (let () (defer (print 'inner)) (return b 3))))",
            pair("inner outer", "3"),
        ),
        ("(block b (let () (defer (print 'kept)) (block c (return c 1)) 2))", pair("kept", "2")),
    ] {
        assert_eq!(printed(text), wanted, "{text}");
    }
}

#[test]
fn an_error_a_deferred_form_raises_replaces_how_the_body_was_left_and_the_rest_still_run() {
    let caught = |form: &str| format!("(try {form} (fn (e kind) (get e :message)))");
    for (form, wanted) in [
        ("(let () (defer (error \"second\")) (error \"first\"))", pair("", "\"second\"")),
        ("(let () (defer (error \"late\")) 1)", pair("", "\"late\"")),
        ("(let () (defer (print 'a)) (defer (error \"x\")) (defer (print 'c)) 1)", pair("c a", "\"x\"")),
        ("(let () (defer (error \"one\")) (defer (error \"two\")) 1)", pair("", "\"one\"")),
    ] {
        assert_eq!(printed(&caught(form)), wanted, "{form}");
    }
    let returned = "(block b (try (let () (defer (error \"late\")) (return b 1)) (fn (e kind) :replaced)))";
    assert_eq!(printed(returned), pair("", ":replaced"));
}

#[test]
fn a_defer_outside_a_body_or_a_return_out_of_deferred_forms_is_refused_at_load() {
    for (text, wanted) in [
        ("(defer (print 1))", "1:1: defer outside a body"),
        ("(begin (defer (print 1)))", "1:8: defer outside a body"),
        ("(fn f (:a (defer 1)) a)", "1:11: defer outside a body"),
        ("(let () (defer))", "1:9: malformed defer"),
        ("(block b (let () (defer (return b 1)) 2))", "1:25: return out of deferred forms: b"),
        ("(fn f () (defer (map (fn (x) (return f x)) '(1))) 2)", "1:30: return out of deferred forms: f"),
    ] {
        assert_eq!(load(text), wanted, "{text}");
    }
    assert_eq!(load("(let () (block b (defer (block c (return c 1))) 2))"), "2");
}

#[test]
fn a_return_out_of_deferred_forms_through_a_function_made_outside_them_is_exited() {
    let text = "(try (block b (let ((f (fn () (return b 9)))) (let () (defer (call f)) 2))) (fn (e kind) (list kind (get e :message))))";
    assert_eq!(load(text), "(:exited \"return out of deferred forms: b\")");
}

#[test]
fn a_body_holding_a_defer_gives_up_its_tail_calls() {
    let calls = DEPTH_LIMIT * 2;
    assert_eq!(load(&format!("(fn f (n) (if (= n 0) :done (f (- n 1)))) (f {calls})")), ":done");
    let deferring = format!("(fn f (n) (defer 1) (if (= n 0) :done (f (- n 1)))) (try (f {calls}) (fn (e kind) kind))");
    assert_eq!(load(&deferring), ":depth");
}

#[test]
fn a_stop_runs_the_deferred_forms_and_goes_on_whatever_they_raise() {
    let text = "(require (pkg host)) (let () (defer (print 'cleaned)) (host:stop) (while true 1))";
    let (printed, value) = printed_by(stopping(), text);
    assert_eq!(printed, "cleaned");
    assert!(value.ends_with(": stopped"), "{value}");
    let raising = "(require (pkg host)) (try (let () (defer (error \"dropped\")) (defer (print 'ran)) (host:stop) (while true 1)) (fn (e kind) :caught))";
    let (printed, value) = printed_by(stopping(), raising);
    assert_eq!(printed, "ran");
    assert!(value.ends_with(": stopped"), "{value}");
}

#[test]
fn another_stop_ends_a_deferred_form_that_hangs_and_the_rest_still_run() {
    let text = "(require (pkg host)) (let () (defer (print 'rest)) (defer (host:stop) (while true 1)) (host:stop) (while true 1))";
    let (printed, value) = printed_by(stopping(), text);
    assert_eq!(printed, "rest");
    assert!(value.ends_with(": stopped"), "{value}");
}

#[test]
fn an_exit_runs_the_deferred_forms_and_keeps_its_status() {
    let text = "(require (ashly os)) (let () (defer (print 'bye)) (defer (error \"dropped\")) (os:exit 3))";
    let (printed, value) = printed(text);
    assert_eq!(printed, "bye");
    assert!(value.ends_with(": exited with status 3"), "{value}");
}

#[test]
fn deferring_bodies_work_inside_lists_calls_loops_streams_and_methods() {
    for (text, wanted) in [
        ("(list 1 (let () (defer (print 'x)) 2) 3)", pair("x", "(1 2 3)")),
        ("`(1 ,(let () (defer (print 'x)) 2) ,@(list 3))", pair("x", "(1 2 3)")),
        ("(try (list 1 (let () (defer (print 'x)) (error \"e\"))) (fn (e kind) kind))", pair("x", ":error")),
        ("(block b (list 1 (let () (defer (print 'x)) (return b 9))))", pair("x", "9")),
        ("(+ 1 (let () (defer (print 'x)) 2) (list 3 4)...)", pair("x", "10")),
        ("(block b (+ 1 (let () (defer (print 'x)) (return b 7)) (list 3 4)...))", pair("x", "7")),
        ("(for ((k v) {:a 1 :b 2}) (defer (print k)) v)", pair("a b", "()")),
        ("(try (for ((k v) {:a 1 :b 2}) (defer (print k)) (error \"e\")) (fn (e kind) kind))", pair("a", ":error")),
        ("(let (((a b) '(1 2))) (defer (print a)) b)", pair("1", "2")),
        (
            "(let ((n 0)) (collect (take (stream (fn (end) (defer (print n)) (set n (+ n 1)))) 2)))",
            pair("1 2", "(1 2)"),
        ),
        ("(method area ([r :int]) (defer (print 'm)) (* r r)) (area 3)", pair("m", "9")),
        ("(let () (defer (let () (defer (print 'nested)) (print 'deferred))) 1)", pair("deferred nested", "1")),
        (
            "(try (let () (defer (print 'outer)) (try (let () (defer (print 'inner)) (error \"e\")) (fn (e kind) (error \"again\")))) (fn (e kind) (get e :message)))",
            pair("inner outer", "\"again\""),
        ),
    ] {
        assert_eq!(printed(text), wanted, "{text}");
    }
}
