use super::{DEPTH_LIMIT, LONG, interpreter, load, shown};

fn nested(open: &str, close: &str, depth: usize) -> String {
    format!("{}1{}", open.repeat(depth), close.repeat(depth))
}

#[test]
fn a_script_with_no_forms_is_refused() {
    assert_eq!(load(" ; nothing\n"), "1:1: no forms");
}

#[test]
fn a_load_stopped_by_an_error_keeps_what_the_forms_before_it_defined() {
    let mut interpreter = interpreter();
    assert_eq!(shown(interpreter.load("(var a 1) (var b c) (var d 2)")), "1:11: undefined variable: c");
    assert_eq!(shown(interpreter.load("a")), "1");
    assert_eq!(shown(interpreter.load("d")), "1:1: undefined variable: d");
}

#[test]
fn a_reader_error_stops_the_load_after_the_forms_before_it_ran() {
    let mut interpreter = interpreter();
    assert_eq!(shown(interpreter.load("(var a 1)\n(var b")), "2:1: unclosed list");
    assert_eq!(shown(interpreter.load("a")), "1");
}

#[test]
fn the_forms_of_a_top_level_progn_load_one_at_a_time() {
    let mut interpreter = interpreter();
    assert_eq!(shown(interpreter.load("(progn (var a 1) (if a))")), "1:18: malformed if");
    assert_eq!(shown(interpreter.load("a")), "1");
}

#[test]
fn a_progn_needs_a_form() {
    assert_eq!(load("(progn)"), "1:1: malformed progn");
    assert_eq!(load("(if true (progn) 1)"), "1:10: malformed progn");
}

#[test]
fn an_error_in_a_bare_name_names_the_innermost_list_around_it() {
    assert_eq!(load("(fn f ()\n  (if true\n    x 1))\n(f)"), "2:3: undefined variable: x");
}

#[test]
fn an_error_in_a_bare_name_at_top_level_names_the_name() {
    assert_eq!(load("1\n  x"), "2:3: undefined variable: x");
}

#[test]
fn recursion_past_the_depth_limit_is_an_error() {
    assert_eq!(load("(fn f () (f)) (f)"), format!("1:10: recursion deeper than {DEPTH_LIMIT}"));
}

#[test]
fn nesting_past_the_depth_limit_is_refused_at_load() {
    let open = "(flet ((f () ";
    let text = nested(open, ")) 1)", DEPTH_LIMIT + 1);
    assert_eq!(load(&text), format!("1:{}: recursion deeper than {DEPTH_LIMIT}", open.len() * DEPTH_LIMIT + 1));
}

#[test]
fn a_load_after_a_depth_error_has_the_whole_depth_limit() {
    let mut interpreter = interpreter();
    assert!(interpreter.load("(fn f () (f)) (f)").is_err());
    assert_eq!(shown(interpreter.load(&nested("(if true ", " 1)", DEPTH_LIMIT - 1))), "1");
}

#[test]
fn a_long_chain_of_bindings_drops_without_exhausting_the_stack() {
    assert_eq!(load(&format!("(let ({}) a)", "(a 1) ".repeat(LONG))), "1");
}

#[test]
fn a_long_chain_of_closures_lists_and_bindings_drops_without_exhausting_the_stack() {
    let steps = "(set a (step a)) ".repeat(LONG);
    let text = format!("(fn wrap (&rest r) r) (fn step (x) (let ((y (wrap x))) (lambda () y))) (var a 1) {steps}1");
    assert_eq!(load(&text), "1");
}
