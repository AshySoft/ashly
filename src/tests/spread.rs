use super::{DEPTH_LIMIT, LONG, digits, load};

#[test]
fn three_dots_pass_a_lists_elements_as_arguments() {
    let f = "(fn f (args...) args)";
    assert_eq!(
        load(&format!("{f} (let ((l '(1 2))) (list (f l...) (f 0 l... 3) (f l... l...) (f ()...)))")),
        "((1 2) (0 1 2 3) (1 2 1 2) ())"
    );
    assert_eq!(load(&format!("{f} (f (range 1 3)... (first '((4 5)))...)")), "(1 2 3 4 5)");
}

#[test]
fn a_call_to_any_kind_of_function_spreads() {
    assert_eq!(
        load("(list (+ '(1 2 3)...) (list 1 '(2)...) (first '((1))...) (not '(1)...) (chain '((1) (2))))"),
        "(6 (1 2) 1 false (1 2))"
    );
    assert_eq!(load("(flet ((f (a b...) (list a b))) (f '(1 2 3)...))"), "(1 (2 3))");
    assert_eq!(
        load(
            "(let ((f (fn (a b) (list b a)))) (list (call f '(1 2)...) (call 'list '(1 2)...) (call 'call 'list '(1)...)))"
        ),
        "((2 1) (1 2) (1))"
    );
    assert_eq!(load("(list (count '(even? (1 2))...) (map 'list '(2)...))"), "(1 ((0) (1)))");
    assert_eq!(load("(expand '((and a b))...)"), "(if a b false)");
}

#[test]
fn spreading_a_list_is_writing_its_elements_out() {
    let show = "(fn show (first second :separator \" \") (list first second separator))";
    assert_eq!(load(&format!("{show} (show '(1 2)... :separator \"-\")")), "(1 2 \"-\")");
    assert_eq!(load(&format!("{show} (show 1 '(2 :separator \"-\")...)")), "(1 2 \"-\")");
    assert_eq!(load(&format!("{show} (show '(:separator 2)...)")), "(:separator 2 \" \")");
    assert_eq!(load(&format!("{show}\n(show '(1 2 3)... :separator \"-\")")), "2:1: not a keyword: 3");
    assert_eq!(load(&format!("{show}\n(show '(1 2 :separator 3)... :separator 4)")), "2:1: given twice: :separator");
    assert_eq!(load("(fn f (a) a)\n(f '(1 2)...)"), "2:1: wrong number of arguments: f");
    assert_eq!(load("(first ()...)"), "1:1: wrong number of arguments: first");
}

#[test]
fn a_function_passes_on_whatever_it_was_given() {
    let text = "(fn show (first :separator \" \") (list first separator))
        (fn wrap (args...) (show args...))
        (list (wrap 1 :separator \"-\") (wrap :elf) (wrap 1 ':separator 3))";
    assert_eq!(load(text), "((1 \"-\") (:elf \" \") (1 3))");
}

#[test]
fn spreading_anything_but_a_list_a_vector_or_a_table_is_an_error_at_the_call() {
    for value in ["5", "'a", "\"s\"", "false"] {
        let shown = value.trim_start_matches('\'');
        let refused = format!("2:3: not of type :sequence, :table or :set: {shown}");
        assert_eq!(load(&format!("(list\n  (list 1 {value}...))")), refused);
    }
    assert_eq!(load("(record p) (list (p)...)"), "1:12: not of type :sequence, :table or :set: #[p]");
}

#[test]
fn a_table_spreads_into_a_call_as_its_keys_and_values() {
    for (form, shown) in [
        ("(list {:a 1 :b 2}... 3)", "(:a 1 :b 2 3)"),
        ("(list 0 {}... 9)", "(0 9)"),
        ("(let ((t {:b 1 :a 2})) (list (put t :c 3)...))", "(:b 1 :a 2 :c 3)"),
        ("(record px (r :uint8) (g :uint8)) (px {:g 2 :r 1}...)", "#[px :r 1 :g 2]"),
        (
            "(fn build (parts :separator \" \") (list parts separator)) (build '(1 2) {:separator \"-\"}...)",
            "((1 2) \"-\")",
        ),
        ("(call 'list {:a 1}...)", "(:a 1)"),
        ("(list (append '(0) {:a 1}...) (append [1] {2 3}...))", "((0 :a 1) [1 2 3])"),
        ("(record px (r :uint8)) (px {:r 1 :z 2}...)", "1:24: unknown keyword: :z"),
        ("`[1 ,@{2 3}]", "1:7: not of type :sequence: {2 3}"),
        ("`(1 ,@{2 3})", "1:7: not of type :sequence: {2 3}"),
    ] {
        assert_eq!(load(form), shown, "{form}");
    }
}

#[test]
fn three_dots_follow_an_argument() {
    for text in ["(list ...)", "(list ... 1)", "(list 1 ... ...)", "(list 1... ... 2)"] {
        assert_eq!(load(text), "1:1: misplaced ...", "{text}");
    }
}

#[test]
fn special_forms_spread_nothing() {
    for text in [
        "(if true 1...)",
        "(begin 1...)",
        "(let ((a 1)) a...)",
        "(while true 1...)",
        "(for (x 1) x...)",
        "(block b 1...)",
    ] {
        assert!(load(text).ends_with(": misplaced ..."), "{text}: {}", load(text));
    }
}

#[test]
fn a_macro_is_given_three_dots_as_they_stand() {
    assert_eq!(load("(macro m (xs...) `'(,@xs)) (m a b... c)"), "(a b... c)");
    assert_eq!(load("(macro all (xs...) `(list 'all ,@xs)) (let ((l '(1 2))) (all 0 l... 3))"), "(all 0 1 2 3)");
    assert_eq!(
        load("(macro wrap (f) (let ((args (gensym))) `(fn (,args...) (call ,f ,args...)))) (call (wrap 'list) 1 2)"),
        "(1 2)"
    );
}

#[test]
fn a_call_that_spreads_in_tail_position_costs_no_depth() {
    let turns = DEPTH_LIMIT * 3;
    assert_eq!(
        load(&format!("(fn turn (n args...) (if (= n 0) args (turn (- n 1) args...))) (turn {turns} 1 2)")),
        "(1 2)"
    );
    assert_eq!(
        load(&format!("(fn turn (n) (if (= n 0) 'done (call 'turn (list (- n 1))...))) (turn {turns})")),
        "done"
    );
    assert_eq!(
        load(&format!("(flet ((turn (n) (if (= n 0) 'done (turn (list (- n 1))...)))) (turn {turns}))")),
        "done"
    );
}

#[test]
fn a_spread_call_may_be_left_while_its_arguments_are_gathered() {
    assert_eq!(load("(list 1 (block b (list 2 '(3)... (return b 4) 5)) 6)"), "(1 4 6)");
    assert_eq!(
        load("(fn f (l) (list 1 l... (if (empty? l) (return f 'none) 2))) (list (f ()) (f '(9)))"),
        "(none (1 9 2))"
    );
    assert_eq!(load("(list '(1)... (block b (list '(2)... (call (fn () (return b 3))))) '(4)...)"), "(1 3 4)");
}

#[test]
fn spread_calls_nest_and_run_in_order() {
    let text = "(let ((seen ())) (flet ((note (x) (set seen (cons x seen)) x))
        (list (list (note 1) (list (note 2) (list (note 3))...)... (note 4)) seen)))";
    assert_eq!(load(text), "((1 2 3 4) (4 3 2 1))");
}

#[test]
fn for_goes_over_a_spread_zip_or_range() {
    assert_eq!(
        load("(let ((s ()) (ls '((1 2) (3 4)))) (for ((a b) (zip ls...)) (set s (cons (list a b) s))) s)"),
        "((2 4) (1 3))"
    );
    assert_eq!(load("(let ((s ()) (ends '(1 3))) (for (x (range ends...)) (set s (cons x s))) s)"), "(3 2 1)");
}

#[test]
fn a_long_list_spreads() {
    assert_eq!(load(&format!("(length (list (range 1 {LONG})...))")), digits(LONG));
    assert_eq!(load(&format!("(fn f (args...) (length args)) (f (range 1 {LONG})... 0)")), digits(LONG + 1));
}

#[test]
fn an_error_in_a_function_called_with_a_spread_list_stands_where_it_is() {
    assert_eq!(load("(fn f (x)\n  (first x))\n(f '(5)...)"), "2:3: not of type :list: 5");
    assert_eq!(load("(nope '(1)...)"), "1:1: undefined function: nope");
}
