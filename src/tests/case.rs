use super::{DEPTH_LIMIT, load};

#[test]
fn case_runs_the_clause_holding_the_keys_value() {
    let text = "(fn f (x) (case x (a 1) ((b c) 2 3) (:k 4))) (list (f 'a) (f 'b) (f 'c) (f :k))";
    assert_eq!(load(text), "(1 3 3 4)");
}

#[test]
fn a_value_is_any_atom_the_reader_reads_matched_by_equal() {
    let text = "(fn f (x) (case x (1 'integer) (1.0 'float) (\"s\" 'string) (true 'true) (false 'false) (() 'empty)))
        (list (f 1) (f 1.0) (f \"s\") (f true) (f false) (f ()))";
    assert_eq!(load(text), "(integer float string true false empty)");
}

#[test]
fn the_empty_list_may_stand_among_a_clauses_values() {
    assert_eq!(load("(case () ((a ()) 1))"), "1");
}

#[test]
fn values_are_not_evaluated() {
    assert_eq!(load("(let ((a 1)) (case 'a (a 2)))"), "2");
    assert_eq!(load("(let ((a 1)) (case 1 (a 2)))"), "1:14: no case for: 1");
}

#[test]
fn the_key_is_evaluated_once() {
    assert_eq!(load("(var n 0) (case (set n (+ n 1)) (2 'two) (3 'three) (1 'one)) n"), "1");
}

#[test]
fn only_the_matching_clause_runs() {
    assert_eq!(load("(var n 0) (case 'b (a (set n 1)) (b (set n (+ n 2))) (c (set n 9))) n"), "2");
}

#[test]
fn the_first_of_two_clauses_holding_a_value_runs() {
    assert_eq!(load("(case 'a ((b a) 1) (a 2))"), "1");
}

#[test]
fn a_key_no_clause_holds_is_an_error_naming_it() {
    assert_eq!(load("(list\n  (case 'dwarf (elf 1)))"), "2:3: no case for: dwarf");
    assert_eq!(load("(case '(a) (a 1))"), "1:1: no case for: (a)");
    assert_eq!(load("(case \"Elf\" (\"elf\" 1))"), "1:1: no case for: \"Elf\"");
}

#[test]
fn otherwise_is_a_value_like_any_other() {
    assert_eq!(load("(case 'a (otherwise 1))"), "1:1: no case for: a");
    assert_eq!(load("(case 'otherwise (otherwise 1))"), "1");
}

#[test]
fn a_clauses_last_form_is_in_tail_position() {
    let turns = DEPTH_LIMIT * 3;
    assert_eq!(load(&format!("(fn f (n) (case (= n 0) (true 'done) (false 1 (f (- n 1))))) (f {turns})")), "done");
}

#[test]
fn a_clause_closes_over_its_surroundings_and_returns_from_them() {
    assert_eq!(
        load(
            "(fn f (x) (list (case x (a (let ((y x)) (call (fn () y)))) (b (return-from f 2))))) (list (f 'a) (f 'b))"
        ),
        "((a) 2)"
    );
    assert_eq!(load("(let ((x 1)) (list x (let ((y 2)) (case y (2 (let ((z 3)) (+ x z))))) x))"), "(1 4 1)");
}

#[test]
fn a_case_needs_a_key_and_a_clause() {
    assert_eq!(load("(case)"), "1:1: malformed case");
    assert_eq!(load("(case 1)"), "1:1: malformed case");
}

#[test]
fn a_clause_is_a_list_of_its_values_and_at_least_one_form() {
    assert_eq!(load("(case 1 (1))"), "1:9: malformed case");
    assert_eq!(load("(case 1 ())"), "1:1: malformed case");
    assert_eq!(load("(case 1 1)"), "1:1: malformed case");
    assert_eq!(load("(case 1 (1 . 2))"), "1:9: malformed case");
}

#[test]
fn a_list_of_values_holds_only_atoms() {
    assert_eq!(load("(case 1 (((a b)) 1))"), "1:9: malformed case");
    assert_eq!(load("(case 1 ((a (b)) 1))"), "1:9: malformed case");
    assert_eq!(load("(case 1 ((a . b) 1))"), "1:9: malformed case");
}

#[test]
fn a_quoted_value_is_refused() {
    assert_eq!(load("(case 1 ('a 1))"), "1:9: malformed case");
    assert_eq!(load("(case 1 ((a 'b) 1))"), "1:9: malformed case");
    assert_eq!(load("(case 1 ((quote a) 1))"), "1:9: malformed case");
}

#[test]
fn an_error_in_a_bare_name_names_its_clause() {
    assert_eq!(load("(case 1\n  (1 x))"), "2:3: undefined variable: x");
}

#[test]
fn case_is_a_reserved_name() {
    assert_eq!(load("(fn case (x) x)"), "1:1: reserved name: case, write #/case to define your own");
}
