use super::{DEPTH_LIMIT, in_files, interpreter, load, module, shown, traced};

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
    assert_eq!(load("(let ((n 0)) (and (set n (+ n 1)) false (set n 9)) n)"), "1");
}

#[test]
fn or_stops_at_the_first_form_that_is_not_false_and_evaluates_it_once() {
    assert_eq!(load("(let ((n 0)) (or false (set n (+ n 1)) (set n 9)) n)"), "1");
}

#[test]
fn and_and_or_take_at_least_two_forms() {
    assert_eq!(load("(and)"), "1:1: malformed and");
    assert_eq!(load("(list\n  (and 1))"), "2:3: malformed and");
    assert_eq!(load("(or 1)"), "1:1: malformed or");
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
    assert_eq!(load("(and 1\n  (first 2))"), "2:3: not of type :list: 2");
    assert_eq!(load("(or false\n  (or false (first 2)))"), "2:13: not of type :list: 2");
}

#[test]
fn a_core_macro_is_not_a_function() {
    assert_eq!(load("(call 'and 1 2)"), "1:1: undefined function: and");
}

#[test]
fn loading_core_leaves_the_gensym_count_at_its_start() {
    assert_eq!(shown(interpreter().load("(gensym)")), "#:g1");
}

fn expanded(form: &str) -> String {
    load(&format!("(expand-all '{form})"))
}

#[test]
fn expand_all_expands_a_form_until_it_is_no_macro_call() {
    assert_eq!(expanded("(and a b c)"), "(if a (if b c false) false)");
    assert_eq!(load("(macro m (a) `(and ,a 1)) (expand-all '(m b))"), "(if b 1 false)");
}

#[test]
fn expand_all_expands_the_forms_inside_a_call_or_a_special_form() {
    assert_eq!(expanded("(f (and a b) (g (and c d)))"), "(f (if a b false) (g (if c d false)))");
    assert_eq!(
        expanded("(if (and a b) (begin (and c d)) (set x (and e f)))"),
        "(if (if a b false) (begin (if c d false)) (set x (if e f false)))"
    );
    assert_eq!(expanded("(block and (return and (and a b)))"), "(block and (return and (if a b false)))");
}

#[test]
fn expand_all_leaves_quoted_data_and_templates() {
    assert_eq!(expanded("(f '(and a b) `(and ,(and a b)))"), "(f '(and a b) `(and ,(and a b)))");
}

#[test]
fn expand_all_expands_let_values_and_bodies_and_no_names() {
    assert_eq!(
        expanded("(let ((and (and a b)) (c 1)) (and c d))"),
        "(let ((and (if a b false)) (c 1)) (if c d false))"
    );
}

#[test]
fn expand_all_expands_the_defaults_of_a_lets_pattern_and_no_names() {
    let text = "(let (((and (or c...) :d (and 1 2)) (and a b))) (and c d))";
    assert_eq!(expanded(text), "(let (((and (or c...) :d (if 1 2 false)) (if a b false))) (if c d false))");
    let text = "(let (({:b (and :d (and 1 2)) :a {:c (or e :f (and 3 4))} :v [and or]} t)) 1)";
    assert_eq!(
        expanded(text),
        "(let (({:b (and :d (if 1 2 false)) :a {:c (or e :f (if 3 4 false))} :v [and or]} t)) 1)"
    );
    assert_eq!(expanded("(fn f ({:a (and :d (and 1 2))}) 1)"), "(fn f ({:a (and :d (if 1 2 false))}) 1)");
}

#[test]
fn expand_all_expands_a_fors_value_and_body_and_no_names() {
    let text = "(for ((and :or (and 1 2)) (and a b)) (and c d))";
    assert_eq!(expanded(text), "(for ((and :or (if 1 2 false)) (if a b false)) (if c d false))");
    assert_eq!(expanded("(for (and (and a b)) (and c d))"), "(for (and (if a b false)) (if c d false))");
}

#[test]
fn expand_all_expands_bodies_and_key_defaults_and_no_parameters() {
    assert_eq!(
        expanded("(fn (and :or false :c (and a b)) (and c d))"),
        "(fn (and :or false :c (if a b false)) (if c d false))"
    );
    assert_eq!(expanded("(fn f (a r...) (and a r))"), "(fn f (a r...) (if a r false))");
    assert_eq!(
        expanded("(macro m ((and b :c (and a b)) d) (and c d))"),
        "(macro m ((and b :c (if a b false)) d) (if c d false))"
    );
}

#[test]
fn expand_all_expands_a_typed_keywords_default_and_no_type() {
    let text = "(fn f ((and or : (vector :and)) (:c : (vector :or)) (and a b)) (and c d))";
    assert_eq!(expanded(text), "(fn f ((and or : (vector :and)) (:c : (vector :or)) (if a b false)) (if c d false))");
}

#[test]
fn expand_all_leaves_a_declare_form_whole() {
    let text = "(fn f () (declare (and or :int) :result (vector :int)) (let ((and 1) (or 2)) (and and or)))";
    assert_eq!(
        expanded(text),
        "(fn f () (declare (and or :int) :result (vector :int)) (let ((and 1) (or 2)) (if and or false)))"
    );
}

#[test]
fn expand_all_expands_a_cases_key_and_bodies_and_no_values() {
    assert_eq!(
        expanded("(case (and a b) ((and c) (and d e)) (and 1))"),
        "(case (if a b false) ((and c) (if d e false)) (and 1))"
    );
}

#[test]
fn expand_all_leaves_calls_of_the_local_functions_inside_the_form() {
    let text = "(flet ((and (a :b (and 1 2)) (and a (if (and c) d e)))) (and (and e f) 2))";
    assert_eq!(expanded(text), text);
    let outside = "(f (flet ((and (a) a)) (and 1)) (and 2 3))";
    assert_eq!(expanded(outside), "(f (flet ((and (a) a)) (and 1)) (if 2 3 false))");
}

#[test]
fn expand_all_expands_the_macros_inside_a_local_function() {
    let text = "(flet ((f (a :b (and 1 2)) (and a b))) (and (f 1) 2))";
    assert_eq!(expanded(text), "(flet ((f (a :b (if 1 2 false)) (if a b false))) (if (f 1) 2 false))");
}

#[test]
fn expand_all_expands_the_forms_an_expansion_holds() {
    assert_eq!(expanded("(or a (and b c))"), "(let ((#:value1 a)) (if #:value1 #:value1 (if b c false)))");
}

#[test]
fn expand_all_gives_back_what_holds_no_macro_call() {
    assert_eq!(
        load("(list (expand-all 'a) (expand-all 1) (expand-all ()) (expand-all '(f)) (expand-all '((f) 1)))"),
        "(a 1 () (f) ((f) 1))"
    );
}

#[test]
fn expand_all_leaves_a_malformed_form_as_far_as_it_can_be_read() {
    assert_eq!(expanded("(let a (and b c))"), "(let a (if b c false))");
    assert_eq!(
        expanded("(f (fn) (fn f) (flet g 1) (case 1 2) (let) (flet (g (h)) 1) (and a b))"),
        "(f (fn) (fn f) (flet g 1) (case 1 2) (let) (flet (g (h)) 1) (if a b false))"
    );
    assert_eq!(
        expanded("(flet ((f () 1)) (flet g (and a b)) (f (and c d)))"),
        "(flet ((f () 1)) (flet g (if a b false)) (f (if c d false)))"
    );
}

#[test]
fn expand_all_leaves_a_macro_expanding_to_its_own_call() {
    assert_eq!(load("(macro m () '(m)) (expand-all '(f (m)))"), "(f (m))");
}

#[test]
fn expand_all_of_a_form_runs_as_the_form_does() {
    let form =
        "(let ((x 1) (f (fn (a :b (or false 2)) (and a b)))) (case (and x 1) (1 (list (call f 1) (or false x)))))";
    assert_eq!(load(form), "(2 1)");
    assert_eq!(load(&format!("(macro run (form) (expand-all form)) (run {form})")), "(2 1)");
}

#[test]
fn a_long_form_expands_without_costing_depth() {
    let text = "(and a b) ".repeat(DEPTH_LIMIT * 2);
    assert!(expanded(&format!("(f {text})")).ends_with("(if a b false))"));
}

#[test]
fn an_error_in_core_stands_at_the_call_into_it() {
    assert_eq!(load("(list\n  (expand-all '(f (and 1))))"), "2:3: malformed and");
    assert_eq!(load("(fn f (x) (expand-all x))\n(f '(and 1))"), "1:11: malformed and");
}

#[test]
fn an_error_in_a_macro_core_expands_lists_no_frame_of_core() {
    let expanded = traced(interpreter().load("(macro m (x) (first x))\n(expand-all '(list (m 1)))"));
    assert_eq!(expanded, "1:14: not of type :list: 1\n  in m at 1:14\n  in top level at 2:1");
}

#[test]
fn frames_past_core_are_listed() {
    let mut interpreter = interpreter();
    module(&mut interpreter, "lib", "(macro m (x) (first x)) (export m)").unwrap();
    let loaded = module(&mut interpreter, "main", "(require lib)\n(expand-all '(lib:m 1))");
    let expected = "lib.ash:1:14: not of type :list: 1\n  in m at lib.ash:1:14\n  in top level at main.ash:2:1";
    assert_eq!(in_files(&traced(loaded)), expected);
}

#[test]
fn a_hosts_module_named_core_keeps_its_positions() {
    assert_eq!(in_files(&shown(module(&mut interpreter(), "core", "(first 1)"))), "core.ash:1:1: not of type :list: 1");
}

#[test]
fn recursion_too_deep_in_core_stands_at_the_call_into_it() {
    let nested = "(f ".repeat(DEPTH_LIMIT) + &")".repeat(DEPTH_LIMIT);
    assert_eq!(expanded(&nested), format!("1:1: recursion deeper than {DEPTH_LIMIT}"));
}
