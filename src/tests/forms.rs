use super::{DEPTH_LIMIT, interpreter, load, loaded_in_turn, shown};
use crate::analyzer::RESERVED;

#[test]
fn atoms_other_than_symbols_evaluate_to_themselves() {
    for atom in ["42", "1.5", "\"elf\"", ":title", "true", "false", "()"] {
        assert_eq!(load(atom), atom);
    }
}

#[test]
fn quote_takes_exactly_one_form() {
    assert_eq!(load("(quote)"), "1:1: malformed quote");
    assert_eq!(load("(quote a b)"), "1:1: malformed quote");
}

#[test]
fn if_tests_only_false_as_false() {
    assert_eq!(load("(if () 'yes 'no)"), "yes");
    assert_eq!(load("(if false 'yes 'no)"), "no");
}

#[test]
fn if_needs_its_else_branch_and_no_more() {
    assert_eq!(load("(if true 1)"), "1:1: malformed if");
    assert_eq!(load("(if a b c d)"), "1:1: malformed if");
}

#[test]
fn begin_gives_back_its_last_forms_value() {
    assert_eq!(load("(if true (begin 1 2) 3)"), "2");
}

#[test]
fn a_dot_in_a_form_is_refused() {
    assert_eq!(load("(if true 1 . 2)"), "1:12: unreadable token: .");
}

#[test]
fn a_list_whose_head_is_not_a_name_is_refused() {
    assert_eq!(load("((fn (x) x) 1)"), "1:1: not a name: (fn (x) x)");
    assert_eq!(load("(:f 1)"), "1:1: not a name: :f");
}

#[test]
fn every_body_needs_a_form() {
    for (form, text) in [("let", "(let ())"), ("flet", "(flet ())"), ("block", "(block b)"), ("fn", "(fn f ())")] {
        assert_eq!(load(text), format!("1:1: malformed {form}"));
    }
    assert_eq!(load("(fn ())"), "1:1: malformed fn");
}

#[test]
fn set_assigns_pairs_in_order_and_gives_back_the_last_value() {
    assert_eq!(load("(let ((a 1) (b 2)) (list (set a 'x b a) a b))"), "(x x x)");
}

#[test]
fn set_takes_name_and_value_pairs() {
    assert_eq!(load("(set)"), "1:1: malformed set");
    assert_eq!(load("(let ((a 1)) (set a 2 a))"), "1:14: malformed set");
    assert_eq!(load("(set :a 1)"), "1:1: not a name: :a");
}

#[test]
fn set_assigns_only_a_binding_that_exists() {
    assert_eq!(load("(set a 1)"), "1:1: undefined variable: a");
}

#[test]
fn set_assigns_the_innermost_binding_of_its_name() {
    assert_eq!(load("(let ((a 1)) (list (let ((a 2)) (set a 3) a) a))"), "(3 1)");
}

#[test]
fn let_binds_in_sequence() {
    assert_eq!(load("(let ((a 'x) (b a)) b)"), "x");
}

#[test]
fn each_let_binding_needs_a_name_and_a_value() {
    assert_eq!(load("(let ((a)) a)"), "1:7: malformed let");
    assert_eq!(load("(let (a) a)"), "1:6: malformed let");
    assert_eq!(load("(let ((:a 1)) 1)"), "1:7: not a name: :a");
}

#[test]
fn flet_functions_call_themselves_and_each_other() {
    assert_eq!(load("(flet ((a (n) (if n (a false) (b))) (b () 'done)) (a true))"), "done");
}

#[test]
fn a_local_function_hides_a_global_one_only_inside_its_flet() {
    let mut interpreter = interpreter();
    assert_eq!(shown(interpreter.load("(fn f () 'global) (flet ((f () 'local)) (f))")), "local");
    assert_eq!(shown(interpreter.load("(f)")), "global");
}

#[test]
fn a_global_function_does_not_see_its_callers_local_functions() {
    assert_eq!(load("(fn g () 'global) (fn f () (g)) (flet ((g () 'local)) (f))"), "global");
}

#[test]
fn flet_binds_a_special_or_defining_forms_name_in_its_body_alone() {
    let text = "(list (if true 0 9) (flet ((if (x) (list x))) (if 1)) (flet ((if (x) x)) (if 2)) (if false 9 4))";
    assert_eq!(load(text), "(0 (1) 2 4)");
    for name in ["fn", "let", "load", "quote"] {
        assert_eq!(load(&format!("(flet (({name} (x) (list x))) ({name} 1))")), "(1)", "{name}");
    }
}

#[test]
fn flet_may_not_name_one_function_twice() {
    assert_eq!(load("(flet ((f () 1) (f () 2)) 1)"), "1:17: named twice: f");
}

#[test]
fn return_from_leaves_the_innermost_block_of_its_name() {
    assert_eq!(load("(block b (block b (return b 'inner)) 'outer)"), "outer");
}

#[test]
fn return_reaches_an_enclosing_block_from_a_local_function() {
    assert_eq!(load("(block b (flet ((g () (return b 'out))) (g) 'after))"), "out");
}

#[test]
fn return_names_an_enclosing_block_and_a_value() {
    assert_eq!(load("(return b 1)"), "1:1: no enclosing block: b");
    for text in ["(block b (return b))", "(block b (return))", "(block b (return 1))", "(block b (return b 1 2))"] {
        assert_eq!(load(text), "1:10: malformed return");
    }
}

#[test]
fn a_function_has_a_block_named_after_it() {
    assert_eq!(load("(fn f () (return f 'early) 'late) (f)"), "early");
    assert_eq!(load("(flet ((g () (return g 'early) 'late)) (g))"), "early");
}

#[test]
fn a_key_default_stands_outside_its_functions_block() {
    assert_eq!(load("(fn f (:a (return f 1)) a)"), "1:11: no enclosing block: f");
}

#[test]
fn progn_is_a_name_like_any_other() {
    assert_eq!(load("(fn progn (a b) (list a b)) (progn 1 2)"), "(1 2)");
    assert_eq!(load("(progn 1 2)"), "1:1: undefined function: progn");
}

#[test]
fn three_dots_name_nothing() {
    for text in ["...", "(if true 1...)", "(... 1)", "(begin 1...)"] {
        assert!(load(text).ends_with(": misplaced ..."), "{text}: {}", load(text));
    }
    for text in
        ["(fn ... () 1)", "(const ... 1)", "(let ((... 1)) 1)", "(block ... 1)", "(set ... 1)", "(flet ((... () 1)) 1)"]
    {
        assert!(load(text).ends_with(": not a name: ..."), "{text}: {}", load(text));
    }
}

#[test]
fn a_lone_colon_names_nothing() {
    assert_eq!(load(":"), "1:1: undefined variable: :");
    for text in [
        "(fn : () 1)",
        "(const : 1)",
        "(let ((: 1)) 1)",
        "(block : 1)",
        "(set : 1)",
        "(flet ((: () 1)) 1)",
        "(fn f (:) 1)",
    ] {
        assert!(load(text).ends_with(": not a name: :"), "{text}: {}", load(text));
    }
}

#[test]
fn a_keyword_is_refused_wherever_a_name_stands() {
    for (text, culprit) in [("(fn :f () 1)", ":f"), ("(const :v 1)", ":v"), ("(block :b 1)", ":b")] {
        assert_eq!(load(text), format!("1:1: not a name: {culprit}"));
    }
}

#[test]
fn a_defining_form_gives_back_the_symbol_it_defines() {
    assert_eq!(load("(fn greet () 'hi)"), "greet");
    assert_eq!(load("(const title 1)"), "title");
    assert_eq!(load("(macro m () 1)"), "m");
}

#[test]
fn defining_a_function_in_a_later_load_replaces_it() {
    assert_eq!(loaded_in_turn(&["(fn f () 1) (fn g () (f))", "(fn f () 2) (g)"]), "2");
}

#[test]
fn defining_one_name_twice_in_one_load_is_an_error() {
    let refused = [
        ("(fn f () 1)\n(fn f () 2)", "2:1: defined twice: f"),
        ("(macro f () 1)\n(macro f () 2)", "2:1: defined twice: f"),
        ("(fn f () 1)\n(macro f () 2)", "2:1: defined twice: f"),
        ("(macro f () 1)\n(fn f () 2)", "2:1: defined twice: f"),
        ("(const f 1)\n(const f 2)", "2:1: defined twice: f"),
        ("(fn f () 1)\n(let ((a 1)) (fn f () a))", "2:14: defined twice: f"),
        ("(fn f () 1)\n(fn f () 2)", "2:1: defined twice: f"),
        ("(begin (const v 1) (const v 2))", "1:20: defined twice: v"),
        ("(shadow (max) :as base)\n(fn max () 1)\n(fn max () 2)", "3:1: defined twice: max"),
    ];
    for (text, error) in refused {
        assert_eq!(load(text), error);
    }
    assert_eq!(load("(fn f () 'function) (const f 'variable) (list (f) f)"), "(function variable)");
}

#[test]
fn a_function_may_call_one_defined_after_it() {
    assert_eq!(load("(fn f () (g)) (fn g () 'g) (f)"), "g");
}

#[test]
fn a_module_shadowing_a_special_or_defining_forms_name_defines_it_for_itself() {
    for name in RESERVED {
        let text = format!("(shadow ({name}) :as base) (base:fn {name} (x) (list 'mine x)) ({name} 1)");
        assert_eq!(load(&text), "(mine 1)", "{name}");
    }
    let text = "(shadow (let) :as base) (macro let (a) `(list ,a)) (list (let 1) (base:let ((b 2)) b))";
    assert_eq!(load(text), "((1) 2)");
    assert_eq!(load("(shadow (if) :as base) (record if a) (if :a 1)"), "#[if :a 1]");
}

#[test]
fn a_definition_naming_a_special_or_defining_form_is_refused() {
    for name in ["if", "let", "fn", "quote", "shadow"] {
        assert_eq!(load(&format!("(fn {name} (a) a)")), format!("1:1: core's name: {name}"));
    }
}

#[test]
fn the_as_name_reaches_a_special_form_the_module_shadows() {
    let text =
        "(shadow (if let) :as base) (fn if (a b c) 'mine) (list (if 1 2 3) (base:if true 4 5) (base:let ((a 6)) a))";
    assert_eq!(load(text), "(mine 4 6)");
    assert_eq!(load("(call 'if 1 2 3)"), "1:1: undefined function: if");
}

#[test]
fn reader_syntax_means_cores_forms_whatever_the_module_shadows() {
    let text = "(shadow (quote backquote) :as base) (macro quote (x) 9) (macro backquote (x) 8)
        (fn vector-of (x) 7) (macro m (x) `(list ',x [,x 2]))";
    assert_eq!(
        load(&format!("{text} (list 'a `(b ,(+ 1 1)) [1 2] (quote q) (backquote q) (vector-of 1) (m 3) (expand ''x))")),
        "(a (b 2) [1 2] 9 8 7 (3 [3 2]) 'x)"
    );
}

#[test]
fn cores_macros_keep_cores_forms_in_a_file_defining_their_names() {
    let square = "(macro square (x) (once-only (x) `(* ,x ,x)))";
    let text = format!(
        "(shadow (if let) :as base) {square} (fn if (a b c) 'mine) (fn let (a) a) (list (and true 2) (square 3))"
    );
    assert_eq!(load(&text), "(2 9)");
}

#[test]
fn fn_in_a_let_closes_over_the_lets_bindings() {
    let mut interpreter = interpreter();
    interpreter.load("(let ((n 'a)) (fn now () n) (fn store (v) (set n v)))").unwrap();
    assert_eq!(shown(interpreter.load("(store 'b) (now)")), "b");
}

#[test]
fn fn_stands_at_top_level_or_in_the_body_of_a_let_standing_where_fn_may() {
    assert_eq!(load("(begin (let () (let () (fn f () 1))) (f))"), "1");
    assert_eq!(load("(let ((a (fn f () 1))) a)"), "1:10: misplaced fn");
    assert_eq!(load("(let () (begin (fn f () 1)))"), "1:16: misplaced fn");
    assert_eq!(load("(fn g () (let () (fn f () 1)))"), "1:18: misplaced fn");
}

#[test]
fn a_later_load_defines_a_constant_afresh_for_the_code_compiled_after_it() {
    assert_eq!(loaded_in_turn(&["(const a 1)", "(fn f () a)", "(const a 3)", "(list (f) a)"]), "(1 3)");
}

#[test]
fn const_takes_a_name_and_a_value() {
    assert_eq!(load("(const a)"), "1:1: malformed const");
    assert_eq!(load("(const a 1 2)"), "1:1: malformed const");
}

#[test]
fn const_stands_only_at_top_level() {
    assert_eq!(load("(begin (const a 1) a)"), "1");
    assert_eq!(load("(let () (const a 1))"), "1:9: misplaced const");
    assert_eq!(load("(if true (const a 1) 2)"), "1:10: misplaced const");
}

#[test]
fn if_takes_the_value_after_its_first_test_that_is_not_false() {
    let text =
        "(fn f (x) (if (< x 0) 'negative (= x 0) 'zero (< x 10) 'small 'large)) (list (f -1) (f 0) (f 5) (f 50))";
    assert_eq!(load(text), "(negative zero small large)");
}

#[test]
fn if_evaluates_no_test_or_value_past_the_one_it_takes() {
    let text = "(let ((n 0)) (fn add (x) (set n (+ n x))) (if (begin (add 1) false) (add 10) true (add 100) (add 1000) (add 10000) (add 100000)) n)";
    assert_eq!(load(text), "101");
}

#[test]
fn every_value_of_an_if_is_in_tail_position() {
    let turns = DEPTH_LIMIT * 3;
    let text =
        format!("(fn f (n m) (if (= n 0) m (= m 1) (f (- n 1) 2) (= m 2) (f (- n 1) 3) (f (- n 1) 1))) (f {turns} 1)");
    assert_eq!(load(&text), "1");
}

#[test]
fn an_if_with_several_tests_is_a_form_like_any_other() {
    assert_eq!(
        load("(let ((a 2)) (list 1 (if (= a 1) 'one (= a 2) (let ((b 3)) (+ a b)) 'none) (if false 1 false 2 a) 4))"),
        "(1 5 2 4)"
    );
}

#[test]
fn an_if_has_an_odd_number_of_parts_of_at_least_three() {
    for parts in ["", " 1", " 1 2", " 1 2 3 4", " 1 2 3 4 5 6"] {
        assert_eq!(load(&format!("(if{parts})")), "1:1: malformed if");
    }
}

#[test]
fn fn_without_a_name_makes_a_function_object_wherever_a_form_may_stand() {
    assert_eq!(
        load("(list (call (fn (x) (+ x 1)) 2) (call (fn () 5)) (call (fn (a :b 2) (list a b)) 1))"),
        "(3 5 (1 2))"
    );
    assert_eq!(load("(fn (x) x)"), "#[function]");
}

#[test]
fn fn_with_a_name_stands_only_at_top_level_or_in_a_let() {
    assert_eq!(load("(list (fn f () 1))"), "1:7: misplaced fn");
    assert_eq!(load("(fn f () (fn g () 1))"), "1:10: misplaced fn");
    assert_eq!(load("(let ((a 1)) (fn f () a)) (f)"), "1");
}

#[test]
fn a_fn_without_a_name_needs_a_parameter_list_and_a_form() {
    for text in ["(fn)", "(fn (x))", "(fn ())", "(fn f (x))"] {
        assert_eq!(load(text), "1:1: malformed fn", "{text}");
    }
    assert_eq!(load("(fn 1 (x) x)"), "1:1: not a name: 1");
    assert_eq!(load("(fn \"f\" (x) x)"), "1:1: not a name: \"f\"");
}

#[test]
fn an_error_calling_a_function_without_a_name_calls_it_fn() {
    assert_eq!(load("(call (fn (x) x))"), "1:1: wrong number of arguments: fn");
}

#[test]
fn lambda_is_a_name_like_any_other() {
    assert_eq!(load("(fn lambda (lambda) lambda) (lambda 1)"), "1");
    assert_eq!(load("(call (lambda (x) 1) 1)"), "1:15: undefined function: x");
}
