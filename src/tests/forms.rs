use super::{interpreter, load, shown};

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
fn progn_gives_back_its_last_forms_value() {
    assert_eq!(load("(if true (progn 1 2) 3)"), "2");
}

#[test]
fn a_dotted_form_is_refused() {
    assert_eq!(load("(if true 1 . 2)"), "1:1: malformed if");
    assert_eq!(load("(f 1 . 2)"), "1:1: malformed call");
    assert_eq!(load("(macro m (&rest r) 1) (m 1 . 2)"), "1:23: malformed call");
}

#[test]
fn a_list_whose_head_is_not_a_name_is_refused() {
    assert_eq!(load("((lambda (x) x) 1)"), "1:1: not a name: (lambda (x) x)");
    assert_eq!(load("(:f 1)"), "1:1: not a name: :f");
}

#[test]
fn every_body_needs_a_form() {
    for (form, text) in [("let", "(let ())"), ("flet", "(flet ())"), ("block", "(block b)"), ("fn", "(fn f ())")] {
        assert_eq!(load(text), format!("1:1: malformed {form}"));
    }
    assert_eq!(load("(lambda ())"), "1:1: malformed lambda");
}

#[test]
fn set_assigns_pairs_in_order_and_gives_back_the_last_value() {
    let mut interpreter = interpreter();
    assert_eq!(shown(interpreter.load("(var a 1) (var b 2) (set a 'x b a)")), "x");
    assert_eq!(shown(interpreter.load("b")), "x");
}

#[test]
fn set_takes_name_and_value_pairs() {
    assert_eq!(load("(set)"), "1:1: malformed set");
    assert_eq!(load("(var a 1) (set a 2 a)"), "1:11: malformed set");
    assert_eq!(load("(set :a 1)"), "1:1: not a name: :a");
}

#[test]
fn set_assigns_only_a_binding_that_exists() {
    assert_eq!(load("(set a 1)"), "1:1: undefined variable: a");
}

#[test]
fn set_assigns_the_innermost_binding_of_its_name() {
    let mut interpreter = interpreter();
    assert_eq!(shown(interpreter.load("(var a 1) (let ((a 2)) (set a 3) a)")), "3");
    assert_eq!(shown(interpreter.load("a")), "1");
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
fn flet_may_not_name_a_special_or_defining_form() {
    assert_eq!(load("(flet ((if () 1)) 1)"), "1:8: reserved name: if");
}

#[test]
fn flet_may_hide_a_builtin_function() {
    assert_eq!(load("(flet ((car (x) 'mine)) (list (car 1) (call 'car 1)))"), "(mine mine)");
}

#[test]
fn flet_may_not_name_one_function_twice() {
    assert_eq!(load("(flet ((f () 1) (f () 2)) 1)"), "1:17: named twice: f");
}

#[test]
fn return_from_leaves_the_innermost_block_of_its_name() {
    assert_eq!(load("(block b (block b (return-from b 'inner)) 'outer)"), "outer");
}

#[test]
fn return_from_reaches_an_enclosing_block_from_a_local_function() {
    assert_eq!(load("(block b (flet ((g () (return-from b 'out))) (g) 'after))"), "out");
}

#[test]
fn return_from_names_an_enclosing_block_and_a_value() {
    assert_eq!(load("(return-from b 1)"), "1:1: no enclosing block: b");
    assert_eq!(load("(block b (return-from b))"), "1:10: malformed return-from");
}

#[test]
fn a_function_has_a_block_named_after_it() {
    assert_eq!(load("(fn f () (return-from f 'early) 'late) (f)"), "early");
    assert_eq!(load("(flet ((g () (return-from g 'early) 'late)) (g))"), "early");
}

#[test]
fn a_key_default_stands_outside_its_functions_block() {
    assert_eq!(load("(fn f (&key (a (return-from f 1))) a)"), "1:16: no enclosing block: f");
}

#[test]
fn a_keyword_is_refused_wherever_a_name_stands() {
    for (text, culprit) in [("(fn :f () 1)", ":f"), ("(var :v 1)", ":v"), ("(block :b 1)", ":b")] {
        assert_eq!(load(text), format!("1:1: not a name: {culprit}"));
    }
}

#[test]
fn fn_and_var_give_back_the_name_they_define() {
    assert_eq!(load("(fn greet () 'hi)"), "greet");
    assert_eq!(load("(var title 1)"), "title");
    assert_eq!(load("(macro m () 1)"), "m");
}

#[test]
fn defining_a_function_again_replaces_it() {
    assert_eq!(load("(fn f () 1) (fn f () 2) (f)"), "2");
}

#[test]
fn a_function_may_call_one_defined_after_it() {
    assert_eq!(load("(fn f () (g)) (fn g () 'g) (f)"), "g");
}

#[test]
fn a_function_may_not_be_named_after_a_special_or_defining_form() {
    let reserved = [
        "quote",
        "backquote",
        "lambda",
        "if",
        "progn",
        "set",
        "let",
        "flet",
        "block",
        "return-from",
        "fn",
        "var",
        "macro",
    ];
    for name in reserved {
        assert_eq!(load(&format!("(fn {name} () 1)")), format!("1:1: reserved name: {name}"));
    }
}

#[test]
fn a_function_may_not_be_named_after_a_builtin_function() {
    assert_eq!(load("(fn car (x) x)"), "1:1: reserved name: car");
}

#[test]
fn fn_in_a_let_closes_over_the_lets_bindings() {
    let mut interpreter = interpreter();
    interpreter.load("(let ((n 'a)) (fn get () n) (fn put (v) (set n v)))").unwrap();
    assert_eq!(shown(interpreter.load("(put 'b) (get)")), "b");
}

#[test]
fn fn_stands_at_top_level_or_in_the_body_of_a_let_standing_where_fn_may() {
    assert_eq!(load("(progn (let () (let () (fn f () 1))) (f))"), "1");
    assert_eq!(load("(let ((a (fn f () 1))) a)"), "1:10: misplaced fn");
    assert_eq!(load("(let () (progn (fn f () 1)))"), "1:16: misplaced fn");
    assert_eq!(load("(fn g () (let () (fn f () 1)))"), "1:18: misplaced fn");
}

#[test]
fn var_assigns_every_time_it_runs() {
    assert_eq!(load("(var a 1) (var a 2) a"), "2");
}

#[test]
fn var_takes_a_name_and_a_value() {
    assert_eq!(load("(var a)"), "1:1: malformed var");
    assert_eq!(load("(var a 1 2)"), "1:1: malformed var");
}

#[test]
fn var_stands_only_at_top_level() {
    assert_eq!(load("(progn (var a 1) a)"), "1");
    assert_eq!(load("(let () (var a 1))"), "1:9: misplaced var");
    assert_eq!(load("(if true (var a 1) 2)"), "1:10: misplaced var");
}

#[test]
fn a_list_where_a_name_belongs_is_cut_after_40_characters_in_its_error() {
    let list = format!("({})", "x ".repeat(30));
    assert_eq!(load(&format!("(fn {list} () 1)")), format!("1:1: not a name: {}...", &list[..40]));
}

#[test]
fn an_undefined_name_is_cut_after_40_characters_in_its_error() {
    let name = "a".repeat(200);
    assert_eq!(load(&format!("({name})")), format!("1:1: undefined function: {}...", &name[..40]));
}
