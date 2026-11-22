use super::{DEPTH_LIMIT, LONG, load};

#[test]
fn a_macro_call_runs_the_form_its_macro_returns() {
    assert_eq!(load("(macro twice (x) `(progn ,x ,x)) (var n 0) (twice (set n (+ n 1))) n"), "2");
}

#[test]
fn macro_stands_only_at_top_level() {
    assert_eq!(load("(progn (macro m () 1) (m))"), "1");
    assert_eq!(load("(let () (macro m () 1))"), "1:9: misplaced macro");
    assert_eq!(load("(fn f () (macro m () 1))"), "1:10: misplaced macro");
}

#[test]
fn a_top_level_macro_calls_expansion_loads_as_top_level_forms() {
    assert_eq!(load("(macro m () '(progn (macro n () 1) (var v (n)))) (m) v"), "1");
}

#[test]
fn a_function_and_a_macro_share_one_name() {
    assert_eq!(load("(fn f () 'function) (macro f () ''macro) (f)"), "macro");
    assert_eq!(load("(macro f () ''macro) (fn f () 'function) (f)"), "function");
}

#[test]
fn call_does_not_resolve_a_macro() {
    assert_eq!(load("(macro m () 1) (call 'm)"), "1:16: undefined function: m");
}

#[test]
fn a_local_function_hides_a_global_macro() {
    assert_eq!(load("(macro f () ''macro) (flet ((f () 'local)) (f))"), "local");
    assert_eq!(load("(macro f () ''macro) (flet ((f (n) (if n (f false) 'local))) (f true))"), "local");
}

#[test]
fn a_macro_may_not_be_named_after_a_builtin_function() {
    assert_eq!(load("(macro car () 1)"), "1:1: reserved name: car");
}

#[test]
fn a_macro_body_has_a_block_named_after_it() {
    assert_eq!(load("(macro m () (return-from m 1) 2) (m)"), "1");
}

#[test]
fn a_nested_parameter_list_holds_rest_and_key_parameters_and_may_stand_for_the_rest() {
    assert_eq!(load("(macro m ((a &rest r) &rest (&key k)) `'(,a ,r ,k)) (m (1 2 3) :k 4)"), "(1 (2 3) 4)");
}

#[test]
fn an_argument_that_does_not_fit_its_nested_parameter_list_is_an_error() {
    assert_eq!(load("(macro m ((a b)) a)\n(m x)"), "2:1: not a list: x");
    assert_eq!(load("(macro m ((a b)) a)\n(m (x))"), "2:1: wrong number of arguments: m");
}

#[test]
fn a_parameter_is_named_once_across_nested_parameter_lists() {
    assert_eq!(load("(macro m ((a b) a) 1)"), "1:10: named twice: a");
}

#[test]
fn a_parameter_list_nested_past_the_depth_limit_is_refused_at_load() {
    let text = format!("(macro m {}a{} 1)", "(".repeat(DEPTH_LIMIT + 1), ")".repeat(DEPTH_LIMIT + 1));
    assert_eq!(load(&text), format!("1:{}: recursion deeper than {DEPTH_LIMIT}", DEPTH_LIMIT + 9));
}

#[test]
fn backquote_fills_in_commas_and_splices_comma_ats() {
    assert_eq!(load("(let ((x 1) (y '(2 3))) `(a ,x ,@y b . ,x))"), "(a 1 2 3 b . 1)");
}

#[test]
fn a_comma_in_an_inner_backquote_reaches_one_level_outward() {
    assert_eq!(load("(let ((x 'y)) `(a `(b ,(c ,x) ,,x ,@,x)))"), "(a `(b ,(c y) ,y ,@y))");
}

#[test]
fn a_comma_before_a_comma_at_spreads_over_the_spliced_values() {
    assert_eq!(load("(let ((x '(p q))) `(a `(b ,,@x)))"), "(a `(b ,p ,q))");
}

#[test]
fn a_macro_can_write_a_macro() {
    let text = "(macro def-unary (name op) `(macro ,name (x) `(,',op ,x))) (def-unary first car) (first '(1 2))";
    assert_eq!(load(text), "1");
}

#[test]
fn a_malformed_backquote_is_refused_at_load() {
    assert_eq!(load("(backquote a b)"), "1:1: malformed backquote");
    assert_eq!(load("`,@x"), "1:1: malformed backquote");
    assert_eq!(load("`(a . ,@x)"), "1:2: malformed backquote");
}

#[test]
fn a_comma_at_splices_only_a_list() {
    assert_eq!(load("(let ((x 1)) `(a ,@x))"), "1:15: not a list: 1");
}

#[test]
fn a_template_nested_past_the_depth_limit_is_refused_at_load() {
    let text = format!("`{}1{}", "(".repeat(DEPTH_LIMIT), ")".repeat(DEPTH_LIMIT));
    assert_eq!(load(&text), format!("1:{}: recursion deeper than {DEPTH_LIMIT}", DEPTH_LIMIT + 1));
}

#[test]
fn a_long_template_builds_without_exhausting_the_stack() {
    assert_eq!(load(&format!("(car `({}))", "a ".repeat(LONG))), "a");
}

#[test]
fn a_long_chain_of_commas_drops_without_exhausting_the_stack() {
    let steps = "(set a (wrap a)) ".repeat(LONG);
    let text = format!("(fn wrap (v) (car (cdr ``,,v))) (var a 1) {steps}1");
    assert_eq!(load(&text), "1");
}

#[test]
fn an_error_in_a_form_a_macro_built_names_the_macro_call() {
    assert_eq!(load("(macro m () `(car 1))\n(m)"), "2:1: not a list: 1");
    assert_eq!(load("(macro m () '(if))\n(m)"), "2:1: malformed if");
    assert_eq!(load("(macro m () '(let ((a)) a))\n(m)"), "2:1: malformed let");
}

#[test]
fn quoted_text_a_macro_passes_to_another_macro_names_the_outer_call() {
    assert_eq!(load("(macro inner (x) x) (macro outer () '(inner (car 1)))\n(outer)"), "2:1: not a list: 1");
}

#[test]
fn a_form_passed_to_a_macro_keeps_its_own_place() {
    assert_eq!(load("(macro m (x) `(progn ,x))\n(m\n  (car 1))"), "3:3: not a list: 1");
    assert_eq!(load("(macro m ((x)) x)\n(m\n  ((car 1)))"), "3:4: not a list: 1");
    assert_eq!(load("(macro inner (x) x) (macro outer (x) `(inner ,x))\n(outer\n  (car 1))"), "3:3: not a list: 1");
}

#[test]
fn a_function_object_in_a_form_a_macro_built_is_refused() {
    assert_eq!(load("(macro m () (lambda () 1))\n(m)"), "2:1: function object in code");
    assert_eq!(load("(macro m () `'(,(lambda () 1)))\n(m)"), "2:1: function object in code");
}

#[test]
fn a_macro_expanding_to_its_own_call_stops_at_the_depth_limit() {
    assert_eq!(load("(macro m () '(m)) (m)"), format!("1:13: recursion deeper than {DEPTH_LIMIT}"));
}
