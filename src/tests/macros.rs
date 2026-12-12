use super::{DEPTH_LIMIT, LONG, load, loaded_in_turn};

const NEST: &str = "(fn nest (n x) (if (= n 0) x (nest (- n 1) (list x))))";

#[test]
fn a_macro_call_runs_the_form_its_macro_returns() {
    assert_eq!(load("(macro twice (x) `(begin ,x ,x)) (let ((n 0)) (twice (set n (+ n 1))) n)"), "2");
}

#[test]
fn macro_stands_only_at_top_level() {
    assert_eq!(load("(begin (macro m () 1) (m))"), "1");
    assert_eq!(load("(let () (macro m () 1))"), "1:9: misplaced macro");
    assert_eq!(load("(fn f () (macro m () 1))"), "1:10: misplaced macro");
}

#[test]
fn a_top_level_macro_calls_expansion_loads_as_top_level_forms() {
    assert_eq!(load("(macro m () '(begin (macro n () 1) (const v (n)))) (m) v"), "1");
}

#[test]
fn a_function_and_a_macro_share_one_name() {
    assert_eq!(loaded_in_turn(&["(fn f () 'function)", "(macro f () ''macro) (f)"]), "macro");
    assert_eq!(loaded_in_turn(&["(macro f () ''macro)", "(fn f () 'function) (f)"]), "function");
}

#[test]
fn a_macro_never_replaces_a_definition_of_the_file_using_it() {
    let define = "(macro define () '(fn helper () 'macro))";
    assert_eq!(load(&format!("{define} (fn helper () 'mine)\n(define)")), "2:1: defined twice: helper");
    assert_eq!(load(&format!("{define} (define)\n(fn helper () 'mine)")), "2:1: defined twice: helper");
    let generated = "(macro define (name) (let ((g (gensym))) `(begin (fn ,g () 'macro) (fn ,name () (,g)))))";
    assert_eq!(load(&format!("{generated} (define a) (define b) (list (a) (b))")), "(macro macro)");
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
fn a_macro_body_has_a_block_named_after_it() {
    assert_eq!(load("(macro m () (return m 1) 2) (m)"), "1");
}

#[test]
fn a_nested_parameter_list_holds_rest_and_keyword_parameters() {
    assert_eq!(load("(macro m ((a r...) :k false) `'(,a ,r ,k)) (m (1 2 3) :k 4)"), "(1 (2 3) 4)");
}

#[test]
fn an_argument_that_does_not_fit_its_nested_parameter_list_is_an_error() {
    assert_eq!(load("(macro m ((a b)) a)\n(m x)"), "2:1: does not match its pattern: x");
    assert_eq!(load("(macro m ((a b)) a)\n(m (x))"), "2:1: does not match its pattern: (x)");
}

#[test]
fn a_parameter_is_named_once_across_nested_parameter_lists() {
    assert_eq!(load("(macro m ((a b) a) 1)"), "1:10: named twice: a");
}

#[test]
fn a_parameter_list_a_macro_nests_past_the_readers_limit_is_refused() {
    let text = format!("{NEST}(macro define () (list 'macro 'm (nest 1001 'a) 1))\n(define)");
    assert_eq!(load(&text), "2:1: lists nested more than 1_000 deep");
}

#[test]
fn backquote_fills_in_commas_and_splices_comma_ats() {
    assert_eq!(load("(let ((x 1) (y '(2 3))) `(a ,x ,@y b (,x)))"), "(a 1 2 3 b (1))");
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
    let text = "(macro def-unary (name op) `(macro ,name (x) `(,',op ,x))) (def-unary start first) (start '(1 2))";
    assert_eq!(load(text), "1");
}

#[test]
fn a_malformed_backquote_is_refused_at_load() {
    assert_eq!(load("(backquote a b)"), "1:1: malformed backquote");
    assert_eq!(load("`,@x"), "1:1: malformed backquote");
}

#[test]
fn a_macro_may_generate_a_rest_parameters_name() {
    let text = "(macro counting (name body...)
          (let ((args (gensym)))
            `(fn ,name (,args...) (list (length ,args) ,@body))))
        (const args 'mine) (counting f args) (f 1 2 3)";
    assert_eq!(load(text), "(3 mine)");
}

#[test]
fn a_comma_at_splices_only_a_list() {
    assert_eq!(load("(let ((x 1)) `(a ,@x))"), "1:15: not of type :sequence: 1");
}

#[test]
fn a_template_a_macro_nests_past_the_readers_limit_is_refused() {
    let text = format!("{NEST}(macro build () (list 'backquote (nest 1001 'a)))\n(build)");
    assert_eq!(load(&text), "2:1: lists nested more than 1_000 deep");
}

#[test]
fn a_long_template_builds_without_exhausting_the_stack() {
    assert_eq!(load(&format!("(first `({}))", "a ".repeat(LONG))), "a");
}

#[test]
fn a_long_chain_of_commas_drops_without_exhausting_the_stack() {
    let steps = "(set a (wrap a)) ".repeat(LONG);
    let text = format!("(fn wrap (v) (first (rest ``,,v))) (let ((a 1)) {steps}1)");
    assert_eq!(load(&text), "1");
}

#[test]
fn an_error_in_a_form_a_macro_built_names_the_macro_call() {
    assert_eq!(load("(macro m () `(first 1))\n(m)"), "2:1: not of type :list: 1");
    assert_eq!(load("(macro m () '(if))\n(m)"), "2:1: malformed if");
    assert_eq!(load("(macro m () '(let ((a)) a))\n(m)"), "2:1: malformed let");
}

#[test]
fn quoted_text_a_macro_passes_to_another_macro_names_the_outer_call() {
    assert_eq!(load("(macro inner (x) x) (macro outer () '(inner (first 1)))\n(outer)"), "2:1: not of type :list: 1");
}

#[test]
fn a_form_passed_to_a_macro_keeps_its_own_place() {
    assert_eq!(load("(macro m (x) `(begin ,x))\n(m\n  (first 1))"), "3:3: not of type :list: 1");
    assert_eq!(load("(macro m ((x)) x)\n(m\n  ((first 1)))"), "3:4: not of type :list: 1");
    assert_eq!(
        load("(macro inner (x) x) (macro outer (x) `(inner ,x))\n(outer\n  (first 1))"),
        "3:3: not of type :list: 1"
    );
}

#[test]
fn a_function_object_in_a_form_a_macro_built_is_refused() {
    assert_eq!(load("(macro m () (fn () 1))\n(m)"), "2:1: function object in code");
    assert_eq!(load("(macro m () `'(,(fn () 1)))\n(m)"), "2:1: function object in code");
}

#[test]
fn a_macro_expanding_to_its_own_call_stops_at_the_readers_limit() {
    assert_eq!(load("(macro m () '(m)) (m)"), "1:19: lists nested more than 1_000 deep");
}

#[test]
fn expand_gives_what_a_macro_makes_of_a_form() {
    assert_eq!(load("(expand '(and a b))"), "(if a b false)");
    assert_eq!(load("(macro m ((a b) c...) `(list ,b ,a ,@c)) (expand '(m (1 2) 3 4))"), "(list 2 1 3 4)");
}

#[test]
fn expand_expands_once_and_nothing_inside() {
    assert_eq!(load("(expand '(and a b c))"), "(if a (and b c) false)");
    assert_eq!(load("(macro m (a) `(and ,a 1)) (expand '(m (and 2 3)))"), "(and (and 2 3) 1)");
}

#[test]
fn expand_gives_back_a_form_that_is_not_a_macro_call() {
    assert_eq!(
        load("(list (expand 'a) (expand 1) (expand ()) (expand '(if a b c)) (expand '(list a)) (expand '(1 2)))"),
        "(a 1 () (if a b c) (list a) (1 2))"
    );
    assert_eq!(load("(expand '(call 'and))"), "(call 'and)");
}

#[test]
fn expand_runs_no_form_it_expands() {
    assert_eq!(load("(macro m (a) `(begin ,a ,a)) (let ((n 0)) (expand '(m (set n 1))) n)"), "0");
}

#[test]
fn expand_sees_a_global_macro_a_local_function_hides() {
    assert_eq!(load("(macro m (a) `(list ,a)) (flet ((m (a) a)) (expand '(m 1)))"), "(list 1)");
}

#[test]
fn expand_is_called_through_call() {
    assert_eq!(load("(call 'expand '(and a b))"), "(if a b false)");
}

#[test]
fn expand_in_tail_position_costs_no_depth() {
    let turns = DEPTH_LIMIT * 3;
    let text = format!("(macro m (n) (if (= n 0) 'done (expand (list 'm (- n 1))))) (expand '(m {turns}))");
    assert_eq!(load(&text), "done");
}

#[test]
fn an_error_while_expanding_names_the_expand() {
    assert_eq!(load("(list\n  (expand '(and 1)))"), "2:3: malformed and");
}

#[test]
fn expand_takes_one_form() {
    assert_eq!(load("(expand)"), "1:1: wrong number of arguments: expand");
    assert_eq!(load("(expand 1 2)"), "1:1: wrong number of arguments: expand");
}

#[test]
fn with_gensyms_names_fresh_symbols() {
    let swap = "(macro swap (a b) (with-gensyms (held) `(let ((,held ,a)) (set ,a ,b ,b ,held))))";
    assert_eq!(load(&format!("{swap} (let ((held 1) (y 2)) (swap held y) (list held y))")), "(2 1)");
    assert_eq!(load("(with-gensyms (a b) (list (symbol? a) (= a b) (= a a)))"), "(true false true)");
    assert_eq!(load("(with-gensyms () 1 2)"), "2");
    assert_eq!(load("(let ((n 0)) (with-gensyms (a) (set n 1) (set n (+ n 1)) n))"), "2");
}

#[test]
fn once_only_evaluates_forms_once_and_in_order() {
    let square = "(macro square (x) (once-only (x) `(* ,x ,x)))";
    assert_eq!(load(&format!("{square} (let ((n 3)) (list (square (set n (+ n 1))) n))")), "(16 4)");
    let least = "(macro least (a b) (once-only (a b) `(if (< ,b ,a) ,b ,a)))";
    let calls = "(let ((said ())) (fn say (x) (set said (cons x said)) x) (fn said () said))";
    assert_eq!(load(&format!("{least} {calls} (list (least (say 2) (say 1)) (said))")), "(1 (1 2))");
    assert_eq!(
        load(&format!("{square} (list (square 5) (let ((g1 2)) (square g1)) (square (square 2)))")),
        "(25 4 16)"
    );
}

#[test]
fn once_only_gives_its_last_form_around_fresh_symbols() {
    assert_eq!(load("(macro m (x) (once-only (x) (list x) `(list ,x ,x))) (m (+ 1 2))"), "(3 3)");
    assert_eq!(load("(macro m () (once-only () '(+ 1 2))) (list (expand '(m)) (m))"), "((let () (+ 1 2)) 3)");
    let taken = "(let (((_ ((symbol form)) (_ x y)) (expand '(m (f) (g))))) (list form x (= symbol y)))";
    assert_eq!(load(&format!("(macro m (x y) (once-only (y) `(list ,x ,y))) {taken}")), "((g) (f) true)");
}

#[test]
fn names_for_fresh_symbols_are_names() {
    assert_eq!(load("(with-gensyms (1) 2)"), "1:1: not a name: 1");
    assert_eq!(load("(once-only (1) 2)"), "1:1: not of type :symbol, :keyword or :string: 1");
    for name in ["with-gensyms", "once-only"] {
        assert_eq!(load(&format!("({name} ())")), format!("1:1: malformed {name}"));
        assert_eq!(load(&format!("({name} a 2)")), format!("1:1: malformed {name}"));
    }
}

#[test]
fn inc_and_dec_add_to_a_variable_and_give_its_value() {
    assert_eq!(load("(let ((n 0)) (list (inc n) (inc n) n (dec n) n))"), "(1 2 2 1 1)");
    assert_eq!(load("(let ((n 10)) (list (dec n :by 3) (inc n :by 0.5) (inc n :by (* 2 n))))"), "(7 7.5 22.5)");
    assert_eq!(load("(let ((n 1)) (fn f () (inc n :by 2)) (list (f) (f) n))"), "(3 5 5)");
    assert_eq!(load("(let ((n 0)) (for (_ 3) (inc n)) n)"), "3");
    assert_eq!(load("(let ((n 1)) (inc n :by (set n 5)) n)"), "6");
}

#[test]
fn inc_and_dec_take_a_variables_name() {
    for name in ["inc", "dec"] {
        assert_eq!(load(&format!("({name} 5)")), "1:1: not a name: 5");
        assert_eq!(load(&format!("({name} (first x))")), "1:1: not a name: (first x)");
        assert_eq!(load(&format!("({name} n)")), "1:1: undefined variable: n");
        assert_eq!(load(&format!("(let ((n 'a)) ({name} n))")), "1:15: not of type :number: a");
        assert_eq!(load(&format!("({name} float64-max)")), "1:1: constant: float64-max");
        assert_eq!(load(&format!("(const n 1) ({name} n)")), "1:13: constant: n");
        assert_eq!(load(&format!("({name})")), format!("1:1: malformed {name}"));
        assert_eq!(load(&format!("(let ((n 1)) ({name} n 5))")), format!("1:14: malformed {name}"));
        assert_eq!(load(&format!("(let ((n 1)) ({name} n :by))")), format!("1:14: malformed {name}"));
        assert_eq!(load(&format!("(let ((n 1)) ({name} n :to 1))")), format!("1:14: malformed {name}"));
    }
}

#[test]
fn a_macro_takes_any_number_of_arguments() {
    let big = "(macro big () (cons 'm (map (fn (i) 1) (range 1 70000))))";
    assert_eq!(load(&format!("(macro m (xs...) (length xs)) {big} (big)")), "70_000");
}

#[test]
fn a_quote_a_macro_builds_from_shared_parts_keeps_them_shared() {
    let built = "(macro m () (let ((x '(1))) (for (i 60) (set x (list x x))) (list 'quote x))) (length (m))";
    assert_eq!(load(built), "2");
}
