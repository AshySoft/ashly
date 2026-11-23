use super::{DEPTH_LIMIT, interpreter, load, shown};

#[test]
fn and_returns_its_last_value_unless_one_is_false() {
    assert_eq!(
        load("(list (and 1 2) (and 1 2 3) (and () 'a) (and 1 false 3) (and false 2) (and 1 false))"),
        "(2 3 a false false false)"
    );
}

#[test]
fn or_returns_its_first_value_that_is_not_false() {
    assert_eq!(
        load("(list (or 1 2) (or false 2 3) (or () 1) (or false false 3) (or false false))"),
        "(1 2 () 3 false)"
    );
}

#[test]
fn and_stops_at_the_first_false_form() {
    assert_eq!(load("(var n 0) (and (set n (+ n 1)) false (set n 9)) n"), "1");
}

#[test]
fn or_stops_at_the_first_form_that_is_not_false_and_evaluates_it_once() {
    assert_eq!(load("(var n 0) (or false (set n (+ n 1)) (set n 9)) n"), "1");
}

#[test]
fn and_and_or_take_at_least_two_forms() {
    assert_eq!(load("(and)"), "1:1: wrong number of arguments: and");
    assert_eq!(load("(list\n  (and 1))"), "2:3: wrong number of arguments: and");
    assert_eq!(load("(or 1)"), "1:1: wrong number of arguments: or");
}

#[test]
fn the_last_form_of_and_and_or_is_in_tail_position() {
    let turns = DEPTH_LIMIT * 3;
    assert_eq!(load(&format!("(fn f (n) (and true (if (= n 0) 'done (f (- n 1))))) (f {turns})")), "done");
    assert_eq!(load(&format!("(fn f (n) (or (= n 0) false (f (- n 1)))) (f {turns})")), "true");
}

#[test]
fn a_form_of_or_sees_no_variable_of_the_macros_own() {
    assert_eq!(load("(let ((value 1) (a 2)) (or false (list value a)))"), "(1 2)");
}

#[test]
fn an_error_in_a_form_of_and_or_or_names_that_form() {
    assert_eq!(load("(and 1\n  (car 2))"), "2:3: not a list: 2");
    assert_eq!(load("(or false\n  (or false (car 2)))"), "2:13: not a list: 2");
}

#[test]
fn a_prelude_macro_cannot_be_defined_again() {
    assert_eq!(load("(macro and (a) a)"), "1:1: reserved name: and");
    assert_eq!(load("(fn or (a) a)"), "1:1: reserved name: or");
}

#[test]
fn a_local_function_hides_a_prelude_macro() {
    assert_eq!(load("(flet ((and (a) (list a))) (and 1))"), "(1)");
}

#[test]
fn a_prelude_macro_is_not_a_function() {
    assert_eq!(load("(call 'and 1 2)"), "1:1: undefined function: and");
}

#[test]
fn the_prelude_leaves_the_gensym_count_at_its_start() {
    assert_eq!(shown(interpreter().load("(gensym)")), "g1");
}
