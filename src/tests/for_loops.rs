use std::rc::Rc;

use super::{DEPTH_LIMIT, LONG, digits, interpreter, load};
use crate::Value;

#[test]
fn for_goes_over_a_lists_elements() {
    assert_eq!(load("(let ((result 0)) (for (x '(1 2 3)) (set result (+ result x))) result)"), "6");
    assert_eq!(load("(let ((seen ())) (for (x '(a (b) c)) (set seen (cons x seen))) seen)"), "(c (b) a)");
}

#[test]
fn for_goes_over_the_numbers_below_an_integer_from_zero() {
    assert_eq!(load("(let ((result 0)) (for (x 4) (set result (+ result x))) result)"), "6");
    assert_eq!(load("(let ((seen ())) (for (x 3) (set seen (cons x seen))) seen)"), "(2 1 0)");
    assert_eq!(load("(let ((seen ())) (for (x 0) (set seen 1)) (for (x -2) (set seen 2)) seen)"), "()");
}

#[test]
fn for_goes_over_a_tables_pairs() {
    assert_eq!(load("(let ((result 0)) (for ((k v) {1 2 3 4}) (set result (+ result k v))) result)"), "10");
    assert_eq!(load("(let ((seen ())) (for (pair {:b 1 :a 2}) (set seen (cons pair seen))) seen)"), "((:a 2) (:b 1))");
}

#[test]
fn for_returns_the_empty_list() {
    assert_eq!(load("(list (for (x '(1 2)) x) (for (x ()) x) (for (x 2) x) (for (p {}) p))"), "(() () () ())");
}

#[test]
fn fors_target_may_be_any_pattern() {
    let text = "(let ((seen ())) (for ((a (b c...) :d a) '((1 (2 3)) (4 (5 6) :d 7))) (set seen (cons (list a b c d) seen))) seen)";
    assert_eq!(load(text), "((4 5 (6) 7) (1 2 (3) 1))");
    assert_eq!(load("(let ((n 0)) (for (_ 3) (set n (+ n 1))) n)"), "3");
}

#[test]
fn fors_value_is_evaluated_once_before_its_target_is_bound() {
    assert_eq!(load("(let ((n 0)) (for (x (begin (set n (+ n 1)) '(1 2 3))) x) n)"), "1");
    assert_eq!(load("(let ((x '(1 2)) (sum 0)) (for (x x) (set sum (+ sum x))) (list x sum))"), "((1 2) 3)");
}

#[test]
fn each_turn_binds_afresh() {
    let text = "(let ((made ())) (for (x 3) (set made (cons (fn () (set x (+ x 10))) made)))
        (list (call (first made)) (call (first made)) (call (first (rest made)))))";
    assert_eq!(load(text), "(12 22 11)");
    let set = "(let ((seen ())) (for (x '(1 2)) (set x (+ x 1)) (set seen (cons x seen))) seen)";
    assert_eq!(load(set), "(3 2)");
}

#[test]
fn for_sets_the_variables_around_it() {
    let text = "(fn sum (list) (let ((total 0)) (for (x list) (let ((twice (* x 2))) (set total (+ total twice)))) total)) (sum '(1 2 3))";
    assert_eq!(load(text), "12");
    assert_eq!(load("(fn f () (let ((n 0) (add (fn (x) (set n (+ n x))))) (for (x 4) (call add x)) n)) (f)"), "6");
}

#[test]
fn fors_nest() {
    let text = "(let ((seen ())) (for (x 2) (for (y '(a b)) (set seen (cons (list x y) seen)))) seen)";
    assert_eq!(load(text), "((1 b) (1 a) (0 b) (0 a))");
}

#[test]
fn a_for_may_be_left_early() {
    let find = "(fn first-even (f list) (begin (for (x list) (if (call f x) (return first-even x) ())) 'none))";
    assert_eq!(load(&format!("{find} (list (first-even 'even? '(1 3 4 5 6)) (first-even 'even? '(1 3)))")), "(4 none)");
    let block = "(list 1 (block b (for (x 5) (for (y 5) (if (= (+ x y) 3) (return b (list x y)) ())))) 2)";
    assert_eq!(load(block), "(1 (0 3) 2)");
    assert_eq!(
        load("(fn f (list) (block b (for (x list) (call (fn () (if (= x 2) (return b 'inner) ()))))) ) (f '(1 2 3))"),
        "inner"
    );
}

#[test]
fn a_for_is_a_form_like_any_other() {
    assert_eq!(load("(list 1 (for (x 2) (list x (for (y 2) y))) (let ((a 2)) (for (x 1) x) a))"), "(1 () 2)");
    assert_eq!(load("`(a ,(for (x 2) `(b ,x)) c)"), "(a () c)");
    assert_eq!(load("(fn f (n) (for (x '(1 2)) (if (> n 0) (f (- n 1)) ()))) (f 5)"), "()");
}

#[test]
fn a_for_costs_no_depth_and_its_body_calls_as_deep_as_the_limit() {
    assert_eq!(load(&format!("(let ((n 0)) (for (x {LONG}) (set n (+ n 1))) n)")), digits(LONG));
    let down = "(fn down (n) (if (= n 1) 1 (+ 1 (down (- n 1)))))";
    assert_eq!(
        load(&format!("{down} (let ((n 0)) (for (x 3) (set n (down {DEPTH_LIMIT}))) n)")),
        DEPTH_LIMIT.to_string()
    );
}

#[test]
fn for_of_anything_else_is_an_error_at_its_binding() {
    for value in ["1.5", ":a", "true"] {
        assert_eq!(
            load(&format!("(for\n  (x {value}) x)")),
            format!("2:3: not a list, a vector, a table, a string, an integer or a generator: {value}")
        );
    }
}

#[test]
fn an_element_that_does_not_match_is_an_error_at_the_binding() {
    assert_eq!(load("(for\n  ((k v) '((1 2) (3)))\n  k)"), "2:3: does not match its pattern: (3)");
}

#[test]
fn a_malformed_for_is_refused() {
    for text in ["(for)", "(for (x 1))", "(for x 1)", "(for (x) 1)", "(for (x 1 2) 1)", "(for () 1)"] {
        let error = load(text);
        assert!(error.ends_with(": malformed for"), "{text}: {error}");
    }
    assert_eq!(load("(for (1 2) 3)"), "1:6: not a name: 1");
    assert_eq!(load("(for ((a a) 2) 3)"), "1:7: named twice: a");
    assert_eq!(load("(fn for (x) x)"), "1:1: reserved name: for, write #for to define your own");
}

#[test]
fn a_for_lets_go_of_the_list_it_has_gone_over() {
    let mut interpreter = interpreter();
    let Ok(Value::Function(held)) = interpreter.load("(const held (fn () 1)) held") else { panic!("a function") };
    interpreter.load("(for (x (list held held)) x)").unwrap();
    assert_eq!(Rc::strong_count(&held), 2);
}

#[test]
fn for_goes_over_a_strings_characters() {
    assert_eq!(load("(let ((l ())) (for (c \"élan\") (set l (cons c l))) l)"), "(\"n\" \"a\" \"l\" \"é\")");
    assert_eq!(load("(let ((l ())) (for (c \"\") (set l (cons c l))) l)"), "()");
    assert_eq!(
        load("(let ((l ())) (for ((c n) (zip \"ab\" (range 0 9))) (set l (cons (list c n) l))) l)"),
        "((\"b\" 1) (\"a\" 0))"
    );
    assert_eq!(load(&format!("(count 'string? (join (take (cycle \"ab\") {})))", 2 * LONG)), digits(2 * LONG));
}

#[test]
fn what_goes_over_a_series_goes_over_a_string() {
    assert_eq!(
        load("(list (map 'identity \"ab\") (zip \"ab\" \"cde\") (collect \"ab\") (collect (generator \"ab\")))"),
        "((\"a\" \"b\") ((\"a\" \"cde\") (\"b\" \"cde\")) (\"a\" \"b\") (\"a\" \"b\"))"
    );
    assert_eq!(
        load(
            "(let ((b? (fn (c) (= c \"b\")))) (list (find b? \"abc\") (any? b? \"ac\") (every? b? \"bb\") (count b? \"abb\")))"
        ),
        "(\"b\" false true 2)"
    );
    assert_eq!(load("(join \"abc\" :separator \"-\")"), "\"a-b-c\"");
}
