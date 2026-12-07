use super::{LONG, digits, in_files, interpreter, load, module, traced};

#[test]
fn count_gives_how_many_elements_a_function_returns_anything_but_false_for() {
    assert_eq!(load("(count (fn (x) (< x 3)) '(1 5 2 7))"), "2");
    assert_eq!(load("(count (fn (x) x) '(1 () false a))"), "3");
    assert_eq!(load("(count (fn (x) x) ())"), "0");
}

#[test]
fn count_calls_its_function_once_on_each_element_in_order() {
    assert_eq!(load("(let ((seen ())) (count (fn (x) (set seen (cons x seen))) '(1 2 3)) seen)"), "(3 2 1)");
}

#[test]
fn count_takes_a_symbol_naming_a_global_or_built_in_function() {
    assert_eq!(load("(fn elf? (x) (= x 'elf)) (count 'elf? '(elf dwarf elf))"), "2");
    assert_eq!(load("(count 'not '(false 1 false))"), "2");
}

#[test]
fn a_symbol_names_no_local_function_of_the_caller() {
    assert_eq!(load("(flet ((one? (x) (= x 1))) (count 'one? '(1)))"), "1:28: undefined function: one?");
    assert_eq!(load("(flet ((one? (x) (= x 1))) (count (fn (x) (one? x)) '(1 2 1)))"), "2");
}

#[test]
fn count_walks_a_long_list_without_costing_depth() {
    let text = format!(
        "(fn build (n x) (if (= n 0) x (build (- n 1) (cons n x)))) (count (fn (x) (> x 10)) (build {LONG} ()))"
    );
    assert_eq!(load(&text), digits(LONG - 10));
}

#[test]
fn counts_function_may_count_and_return_from_outside() {
    assert_eq!(load("(count (fn (l) (= (count 'not l) 1)) '((false) (false false) (1 false)))"), "2");
    assert_eq!(
        load("(fn f (l) (list (block found (count (fn (x) (if (= x 2) (return found x) false)) l)))) (f '(1 2 3))"),
        "(2)"
    );
}

#[test]
fn count_of_what_is_no_series_is_an_error() {
    assert_eq!(load("(list\n  (count 'not 'a))"), "2:3: not of type :series: a");
}

#[test]
fn an_error_in_counts_function_stands_where_it_is_and_lists_no_frame_of_core() {
    assert_eq!(load("(count (fn (x)\n  (first x)) '(1))"), "2:3: not of type :list: 1");
    let mut interpreter = interpreter();
    module(&mut interpreter, "lib", "(fn f (x) (first x)) (export f)").unwrap();
    let loaded = module(&mut interpreter, "main", "(require lib)\n(count 'lib:f '(1))");
    let expected = "lib.ash:1:11: not of type :list: 1\n  in f at lib.ash:1:11\n  in top level at main.ash:2:1";
    assert_eq!(in_files(&traced(loaded)), expected);
}

#[test]
fn a_function_count_cannot_call_is_an_error_at_the_count() {
    assert_eq!(load("(list\n  (count 'nothing '(1)))"), "2:3: undefined function: nothing");
    assert_eq!(load("(list\n  (count 5 '(1)))"), "2:3: not of type :fn, :stream or :symbol: 5");
    assert_eq!(load("(list\n  (count (fn () 1) '(1)))"), "2:3: wrong number of arguments: fn");
    assert_eq!(load("(list\n  (count (fn (:k false) k) '(1)))"), "2:3: not a keyword: 1");
}

#[test]
fn count_takes_a_function_and_a_list() {
    assert_eq!(load("(count 'not)"), "1:1: wrong number of arguments: count");
    assert_eq!(load("(count 'not () ())"), "1:1: wrong number of arguments: count");
}

#[test]
fn length_gives_how_many_elements_a_list_has() {
    assert_eq!(load("(list (length ()) (length '(a)) (length '(a (b c) d)))"), "(0 1 3)");
}

#[test]
fn length_gives_how_many_keys_a_table_has() {
    assert_eq!(
        load(
            "(list (length {}) (length {:a 1 :b 2}) (length (with {:a 1} {:a 2 :b 3})) (length (without {:a 1 :b 2} :a :c)))"
        ),
        "(0 2 2 1)"
    );
}

#[test]
fn length_gives_how_many_characters_a_string_has() {
    let strings = [("", 0), ("abc", 3), ("a b", 3), ("é", 1), ("e\u{301}", 2), ("日本", 2), ("🐟", 1)];
    for (string, length) in strings {
        assert_eq!(load(&format!("(length \"{string}\")")), length.to_string(), "{string}");
    }
    assert_eq!(load(r#"(length "\"\\")"#), "2");
}

#[test]
fn length_of_anything_but_a_proper_list_or_a_table_is_an_error() {
    assert_eq!(load("(length 5)"), "1:1: not of type :collection: 5");
    assert_eq!(load("(length 'a)"), "1:1: not of type :collection: a");
    assert_eq!(load("(length () ())"), "1:1: wrong number of arguments: length");
}

#[test]
fn filter_keeps_the_elements_a_function_holds_for_and_remove_the_others() {
    let text = "(list (filter 'even? '(1 2 3 4)) (remove 'even? '(1 2 3 4)))";
    assert_eq!(load(text), "((2 4) (1 3))");
    assert_eq!(
        load("(list (filter (fn (x) x) '(1 () false a)) (remove (fn (x) x) '(1 () false a)))"),
        "((1 () a) (false))"
    );
    assert_eq!(
        load("(list (filter 'even? ()) (remove 'even? ()) (filter 'even? '(1)) (remove 'even? '(2)))"),
        "(() () () ())"
    );
}

#[test]
fn filter_and_remove_call_their_function_once_on_each_element_in_order() {
    for name in ["filter", "remove"] {
        let text = format!("(let ((seen ())) ({name} (fn (x) (set seen (cons x seen))) '(1 2 3)) seen)");
        assert_eq!(load(&text), "(3 2 1)", "{name}");
    }
}

#[test]
fn filter_and_remove_leave_their_list_as_it_was() {
    assert_eq!(load("(let ((l '(1 2 3))) (list (filter 'odd? l) (remove 'odd? l) l))"), "((1 3) (2) (1 2 3))");
}

#[test]
fn filter_and_remove_walk_a_long_list_without_costing_depth() {
    let build = "(fn build (n x) (if (= n 0) x (build (- n 1) (cons n x))))";
    for name in ["filter", "remove"] {
        let text = format!("{build} (length ({name} 'even? (build {LONG} ())))");
        assert_eq!(load(&text), digits(LONG / 2), "{name}");
    }
}

#[test]
fn an_error_in_filter_and_remove_stands_at_their_call_or_in_the_function() {
    for name in ["filter", "remove"] {
        assert_eq!(load(&format!("(list\n  ({name} 'even? 'a))")), "2:3: not of type :series: a");
        assert_eq!(load(&format!("({name} 'even? '(a))")), "1:1: not of type :int: a");
        assert_eq!(load(&format!("({name} (fn (x)\n  (first x)) '(1))")), "2:3: not of type :list: 1");
        assert_eq!(load(&format!("({name} 'nothing '(1))")), "1:1: undefined function: nothing");
        assert_eq!(load(&format!("({name} (fn () 1) '(1))")), "1:1: wrong number of arguments: fn");
        assert_eq!(load(&format!("({name} 'even?)")), format!("1:1: wrong number of arguments: {name}"));
    }
}

#[test]
fn filter_and_remove_may_be_left_early_and_nest() {
    let text =
        "(fn f (l) (list (block found (filter (fn (x) (if (= x 2) (return found 'early) true)) l)))) (f '(1 2 3))";
    assert_eq!(load(text), "(early)");
    assert_eq!(load("(filter (fn (l) (empty? (remove 'even? l))) '((2 4) (1 2) ()))"), "((2 4) ())");
}

#[test]
fn distinct_gives_the_first_of_each_of_a_lists_elements_in_order() {
    assert_eq!(load("(distinct '(elf dwarf elf orc dwarf))"), "(elf dwarf orc)");
    assert_eq!(load("(list (distinct ()) (distinct '(a)) (distinct '(a a a)))"), "(() (a) (a))");
}

#[test]
fn distinct_tells_elements_apart_by_equality() {
    let text = "(distinct '(1 1.0 1.5 1 \"a\" \"A\" \"a\" a :a a () false () true 1.0))";
    assert_eq!(load(text), "(1 1.5 \"a\" \"A\" a :a () false true)");
    assert_eq!(load("(distinct '((1 2) (3) (1 2) (1 (2)) (1 (2))))"), "((1 2) (3) (1 (2)))");
    assert_eq!(
        load("(distinct (list {:a 1 :b 2} {:b 2 :a 1} {:a 1} {:a 1.0} {:a '(1)} {:a '(2)} {:a '(1.0)}))"),
        "({:a 1 :b 2} {:a 1} {:a (1)} {:a (2)})"
    );
    assert_eq!(load("(let ((f (fn () 1)) (g (gensym))) (length (distinct (list f f (fn () 1) g g (gensym)))))"), "4");
    assert_eq!(load("(distinct '(`(a ,b) `(a ,c) `(a ,b) `(a ,@b)))"), "(`(a ,b) `(a ,c) `(a ,@b))");
}

#[test]
fn distinct_leaves_its_list_as_it_was() {
    assert_eq!(load("(let ((l '(1 1 2))) (list (distinct l) l))"), "((1 2) (1 1 2))");
}

#[test]
fn distinct_of_a_stream_gives_a_stream_of_the_items_not_given_before() {
    for (form, shown) in [
        ("(distinct (stream '(1 2)))", "#[stream in distinct]"),
        ("(collect (distinct (stream '(1 2 1.0 3 2 a a \"s\" \"S\" \"s\"))))", "(1 2 3 a \"s\" \"S\")"),
        (
            "(collect (distinct (stream (list '(1) '(1) {a 1} {a 1.0} [1] [1.0] () () true true))))",
            "((1) {a 1} [1] () true)",
        ),
        ("(collect (take (distinct (cycle '(1 2 3))) 3))", "(1 2 3)"),
        ("(let ((asked 0)) (list (next (distinct (produce (begin (set asked (+ asked 1)) 7)))) asked))", "(7 1)"),
        (
            "(collect (distinct (map (fn (x) (mod x 1000)) (stream 30000))) :as (vector :int64))",
            &format!("[{}]", (0..1000).map(digits).collect::<Vec<_>>().join(" ")),
        ),
        ("(distinct \"aab\")", "1:1: not of type :sequence: \"aab\""),
    ] {
        assert_eq!(load(form), shown, "{form}");
    }
}

#[test]
fn distinct_takes_time_with_the_size_of_its_list() {
    let build = "(fn build (n make x) (if (= n 0) x (build (- n 1) make (cons (call make n) (cons (call make n) x)))))";
    for make in ["(fn (n) n)", "(fn (n) (list 'npc n))", "(fn (n) {:kind 'npc :id n})"] {
        assert_eq!(load(&format!("{build} (length (distinct (build 3000 {make} ())))")), "3_000", "{make}");
    }
}

#[test]
fn distinct_compares_elements_nested_past_the_stacks_reach() {
    let build = "(fn build (n x) (if (= n 0) x (build (- n 1) (list x))))";
    assert_eq!(
        load(&format!("{build} (length (distinct (list (build {LONG} 1) (build {LONG} 2) (build {LONG} 1))))")),
        "2"
    );
}

#[test]
fn distinct_takes_one_list_or_vector() {
    assert_eq!(load("(list\n  (distinct 5))"), "2:3: not of type :sequence: 5");
    assert_eq!(load("(distinct {})"), "1:1: not of type :sequence: {}");
    assert_eq!(load("(distinct () ())"), "1:1: wrong number of arguments: distinct");
}

#[test]
fn range_gives_the_integers_from_one_to_another_both_included() {
    assert_eq!(load("(list (range 3 7) (range 3 3) (range -2 1) (range 7 3))"), "((3 4 5 6 7) (3) (-2 -1 0 1) ())");
}

#[test]
fn ranges_step_comes_after_by() {
    assert_eq!(
        load("(list (range 3 7 :by 2) (range 3 8 :by 2) (range 3 4 :by 2) (range 1 10 :by 100))"),
        "((3 5 7) (3 5 7) (3) (1))"
    );
    assert_eq!(
        load("(list (range 7 3 :by -1) (range 7 2 :by -2) (range 3 7 :by -1) (range 3 3 :by -5))"),
        "((7 6 5 4 3) (7 5 3) () (3))"
    );
    assert_eq!(load("(range 1 5 :by 2 :by 3)"), "1:1: given twice: :by");
    assert_eq!(load("(for (x (range 1 5 :by 2 :by 3)) x)"), "1:9: given twice: :by");
}

#[test]
fn range_reaches_the_ends_of_the_integers() {
    assert_eq!(
        load("(range 9223372036854775805 9223372036854775807 :by 2)"),
        "(9_223_372_036_854_775_805 9_223_372_036_854_775_807)"
    );
    assert_eq!(
        load("(range -9223372036854775808 9223372036854775807 :by 9223372036854775807)"),
        "(-9_223_372_036_854_775_808 -1 9_223_372_036_854_775_806)"
    );
    assert_eq!(load("(let ((n 0)) (for (x (range 9223372036854775806 9223372036854775807)) (set n (+ n 1))) n)"), "2");
    assert_eq!(
        load("(let ((n 0)) (for (x (range -9223372036854775807 -9223372036854775808 :by -1)) (set n (+ n 1))) n)"),
        "2"
    );
}

#[test]
fn range_takes_two_integers_and_a_step() {
    for (call, error) in [
        ("(range 1)", "wrong number of arguments: range"),
        ("(range 1 2.0)", "not of type :int: 2.0"),
        ("(range 'a 2)", "not of type :int: a"),
        ("(range 1 2 :by 0)", "step of 0"),
        ("(range 1 2 :by 0.5)", "not of type :int: 0.5"),
        ("(range 1 2 :step 1)", "unknown keyword: :step"),
        ("(range 1 2 :by)", "no value for keyword: :by"),
        ("(range 1 2 3)", "not a keyword: 3"),
        ("(range 1 2 3 4)", "not a keyword: 3"),
    ] {
        assert_eq!(load(&format!("(list\n  {call})")), format!("2:3: {error}"));
        assert_eq!(load(&format!("(for (x\n  {call}) x)")), format!("2:3: {error}"));
    }
}

#[test]
fn for_over_a_range_goes_over_what_the_list_holds() {
    for range in ["(range 3 7)", "(range 3 8 :by 2)", "(range 7 3 :by -2)", "(range 7 3)", "(range -1 -1)"] {
        let text = format!(
            "(fn over (list) (let ((seen ())) (for (x list) (set seen (cons x seen))) seen)) (let ((seen ())) (for (x {range}) (set seen (cons x seen))) (= seen (over {range})))"
        );
        assert_eq!(load(&text), "true", "{range}");
    }
    assert_eq!(
        load(
            "(let ((low 2) (high 4) (seen ())) (for (x (range low (+ high 1) :by (- high 3))) (set seen (cons x seen))) seen)"
        ),
        "(5 4 3 2)"
    );
}

#[test]
fn for_over_a_range_makes_no_list() {
    assert_eq!(load("(block b (for (x (range 0 9223372036854775807)) (if (= x 3) (return b x) ())))"), "3");
}

#[test]
fn map_gives_a_list_of_what_a_function_returns() {
    assert_eq!(
        load("(list (map (fn (x) (* x 2)) '(1 2 3)) (map 'not '(1 false)) (map 'not ()))"),
        "((2 4 6) (false true) ())"
    );
    assert_eq!(load("(map (fn (pair) (let (((name age) pair)) (table name age))) '((a 1) (b 2)))"), "({a 1} {b 2})");
}

#[test]
fn the_list_functions_go_over_the_numbers_below_an_integer() {
    assert_eq!(
        load("(list (map (fn (x) (* x x)) 4) (filter 'even? 5) (remove 'even? 5) (count 'even? 5) (map 'not 0))"),
        "((0 1 4 9) (0 2 4) (1 3) 3 ())"
    );
}

#[test]
fn the_list_functions_go_over_a_tables_pairs_one_at_a_time() {
    let text = "(const t {:a 1 :b 2 :c 3}) (fn big? (pair) (let (((_ value) pair)) (> value 1)))
        (list (map 'first t) (filter 'big? t) (remove 'big? t) (count 'big? t))";
    assert_eq!(load(text), "((:a :b :c) {:b 2 :c 3} {:a 1} 2)");
}

#[test]
fn map_calls_its_function_once_on_each_item_in_order() {
    assert_eq!(load("(let ((seen ())) (map (fn (x) (set seen (cons x seen))) '(1 2 3)) seen)"), "(3 2 1)");
}

#[test]
fn map_goes_over_a_range_and_a_long_list_without_costing_depth() {
    assert_eq!(load("(map (fn (x) (- x)) (range 3 1 :by -1))"), "(-3 -2 -1)");
    assert_eq!(load(&format!("(length (map 'not {LONG}))")), digits(LONG));
}

#[test]
fn an_error_in_map_stands_at_its_call_or_in_the_function() {
    assert_eq!(load("(list\n  (map 'not 1.5))"), "2:3: not of type :series: 1.5");
    assert_eq!(load("(map (fn (x)\n  (first x)) '(1))"), "2:3: not of type :list: 1");
    assert_eq!(load("(list\n  (map 'nothing '(1)))"), "2:3: undefined function: nothing");
    assert_eq!(load("(list\n  (map (fn () 1) '(1)))"), "2:3: wrong number of arguments: fn");
    assert_eq!(load("(map 'not)"), "1:1: wrong number of arguments: map");
}

#[test]
fn map_may_be_left_early_and_nest() {
    assert_eq!(load("(block b (map (fn (x) (if (= x 2) (return b 'early) x)) 5))"), "early");
    assert_eq!(load("(map (fn (row) (map (fn (x) (+ x row)) 2)) 2)"), "((0 1) (1 2))");
}

#[test]
fn nth_gives_the_element_at_an_index_counted_from_zero() {
    assert_eq!(load("(list (nth '(a b c) 0) (nth '(a b c) 2) (nth '(a (b) c) 1))"), "(a c (b))");
    assert_eq!(load(&format!("(nth (range 1 {LONG}) {})", LONG - 1)), digits(LONG));
}

#[test]
fn an_index_a_list_does_not_reach_is_an_error() {
    for (call, index) in [("(nth '(a b c) 3)", 3), ("(nth () 0)", 0), ("(nth '(a b) -1)", -1), ("(nth () -1)", -1)] {
        assert_eq!(load(&format!("(list\n  {call})")), format!("2:3: no such element: {index}"));
    }
}

#[test]
fn nth_takes_an_integer_and_a_list() {
    assert_eq!(load("(nth '(a b) 1.0)"), "1:1: not of type :int: 1.0");
    assert_eq!(load("(nth 1 '(a b))"), "1:1: not of type :int: (a b)");
    assert_eq!(load("(nth 5 0)"), "1:1: not of type :sequence: 5");
    assert_eq!(load("(nth {:a 1} 0)"), "1:1: not of type :sequence: {:a 1}");
    assert_eq!(load("(nth ())"), "1:1: wrong number of arguments: nth");
}

#[test]
fn empty_tells_whether_a_list_a_table_or_a_string_is_empty() {
    assert_eq!(load("(list (empty? ()) (empty? '(1)) (empty? '(())) (empty? '(1 2)))"), "(true false false false)");
    assert_eq!(
        load("(list (empty? {}) (empty? {a 1}) (empty? (without {a 1} 'a)) (empty? (table)))"),
        "(true false true true)"
    );
    assert_eq!(load("(list (empty? \"\") (empty? \"a\") (empty? \" \"))"), "(true false false)");
    assert_eq!(load("(list (map 'empty? (list () {a 1} \"\")) (call 'empty? ()))"), "((true false true) true)");
}

#[test]
fn a_value_has_a_first_element_when_it_is_a_list_and_not_empty() {
    let text = "(fn full? (x) (and (list? x) (not (empty? x)))) (map 'full? (list '(1) '(()) () 1 {a 1} \"s\"))";
    assert_eq!(load(text), "(true true false false false false)");
}

#[test]
fn empty_of_anything_else_is_an_error() {
    for value in ["1", "0", "1.5", "a", ":a", "true", "false"] {
        let error = format!("not of type :collection: {value}");
        assert_eq!(load(&format!("(list\n  (empty? '{value}))")), format!("2:3: {error}"));
        assert_eq!(load(&format!("(map 'empty? '({value}))")), format!("1:1: {error}"));
    }
    assert_eq!(load("(empty? (fn () 1))"), "1:1: not of type :collection: #[function]");
    assert_eq!(load("(fn f (x) (empty? x))\n(f 1)"), "1:11: not of type :collection: 1");
}

#[test]
fn find_gives_the_first_item_its_function_accepts_or_false() {
    assert_eq!(load("(list (find 'even? '(1 3 4 5 6)) (find 'even? '(1 3 5)) (find 'even? ()))"), "(4 false false)");
    assert_eq!(
        load("(list (find 'empty? '((1) () (2))) (find 'zero? '(3 0 2)) (find 'not '(1 false)))"),
        "(() 0 false)"
    );
    assert_eq!(load("(fn big? (x) (> x 2)) (list (find 'big? '(1 2 3 4)) (find (fn (x) (= x 'b)) '(a b)))"), "(3 b)");
    assert_eq!(load("(if (find 'even? '(1 3)) 'yes 'no)"), "no");
}

#[test]
fn find_goes_over_what_for_does() {
    assert_eq!(load("(list (find (fn (x) (> x 2)) 9) (find (fn (x) (zero? (mod 1001 x))) (range 2 1001)))"), "(3 7)");
    assert_eq!(load("(find (fn (pair) (let (((_ v) pair)) (> v 100))) {elf 75 orc 600})"), "(orc 600)");
    assert_eq!(load("(find (fn (row) (= (first row) 'b)) (zip '(a b c) (range 0 2)))"), "(b 1)");
}

#[test]
fn find_stops_at_the_first_it_accepts() {
    assert_eq!(load("(let ((n 0)) (list (find (fn (x) (set n (+ n 1)) (= x 3)) 1000) n))"), "(3 4)");
    assert_eq!(load("(find (fn (x) (= x 3)) 9223372036854775807)"), "3");
}

#[test]
fn finds_function_may_find_and_return_from_outside() {
    assert_eq!(load("(find (fn (l) (find 'even? l)) '((1 3) (5 6) (7 8)))"), "(5 6)");
    assert_eq!(
        load("(fn f (l) (list (block b (find (fn (x) (if (= x 2) (return b 'out) false)) l)))) (f '(1 2 3))"),
        "(out)"
    );
}

#[test]
fn an_error_in_find_any_and_every_stands_at_their_call_or_in_the_function() {
    for name in ["find", "any?", "every?"] {
        assert_eq!(load(&format!("(list\n  ({name} 'even? 'a))")), "2:3: not of type :series: a");
        assert_eq!(load(&format!("({name} 'even? '(a))")), "1:1: not of type :int: a");
        assert_eq!(load(&format!("({name} (fn (x)\n  (first x)) '(1))")), "2:3: not of type :list: 1");
        assert_eq!(load(&format!("({name} 5 '(1))")), "1:1: not of type :fn, :stream or :symbol: 5");
        assert_eq!(load(&format!("({name} (fn () 1) '(1))")), "1:1: wrong number of arguments: fn");
        assert_eq!(load(&format!("({name} 'even?)")), format!("1:1: wrong number of arguments: {name}"));
    }
}

#[test]
fn any_tells_whether_its_function_accepts_something_and_stops_there() {
    assert_eq!(load("(list (any? 'even? '(1 2 3)) (any? 'even? '(1 3)) (any? 'even? ()))"), "(true false false)");
    assert_eq!(
        load("(list (any? 'not '(1 false)) (any? 'not '(1 ())) (any? (fn (x) 'yes) '(1)))"),
        "(true false true)"
    );
    assert_eq!(
        load("(list (any? 'zero? 3) (any? 'zero? 0) (any? (fn (pair) (= (first pair) 'b)) {a 1 b 2}))"),
        "(true false true)"
    );
    assert_eq!(load("(let ((n 0)) (list (any? (fn (x) (set n (+ n 1)) (= x 3)) 1000) n))"), "(true 4)");
}

#[test]
fn every_tells_whether_its_function_accepts_everything_and_stops_at_one_it_does_not() {
    assert_eq!(load("(list (every? 'even? '(2 4)) (every? 'even? '(2 3)) (every? 'even? ()))"), "(true false true)");
    assert_eq!(
        load("(list (every? 'not '(false false)) (every? (fn (x) ()) '(1 2)) (every? 'identity '(1 false)))"),
        "(true true false)"
    );
    assert_eq!(
        load("(list (every? 'zero? 1) (every? 'zero? 2) (every? (fn (pair) (= (first pair) 'b)) {b 2}))"),
        "(true false true)"
    );
    assert_eq!(load("(let ((n 0)) (list (every? (fn (x) (set n (+ n 1)) (< x 3)) 1000) n))"), "(false 4)");
}

#[test]
fn has_tells_whether_a_list_holds_a_value() {
    assert_eq!(load("(list (has? '(1 2 3) 2) (has? '(1 2 3) 4) (has? () 1))"), "(true false false)");
    assert_eq!(load("(list (has? '(true false) false) (has? '(a () b) ()) (has? '(a b) ()))"), "(true true false)");
    assert_eq!(
        load(
            "(list (has? '(1) 1.5) (has? '(1) 1.0) (has? '(\"a\") \"a\") (has? '((1 2) {a 1}) '(1 2)) (has? '((1 2) {a 1}) {a 1}))"
        ),
        "(false true true true true)"
    );
    assert_eq!(load("(let ((f (fn () 1))) (list (has? (list f) f) (has? (list f) (fn () 1))))"), "(true false)");
    assert_eq!(load(&format!("(has? (range 1 {LONG}) {LONG})")), "true");
}

#[test]
fn has_of_anything_but_a_list_or_a_table_is_an_error() {
    assert_eq!(load("(list\n  (has? 5 1))"), "2:3: not of type :sequence, :table or :set: 5");
    assert_eq!(load("(has? \"abc\" \"a\")"), "1:1: not of type :sequence, :table or :set: \"abc\"");
}

#[test]
fn listed_gives_a_list_back_and_a_list_of_anything_else() {
    assert_eq!(load("(map 'listed '((5) () ((1)) 5 \"a\" {a 1} false))"), "((5) () ((1)) (5) (\"a\") ({a 1}) (false))");
    assert_eq!(load("(listed)"), "1:1: wrong number of arguments: listed");
}

#[test]
fn repeat_gives_a_stream_of_its_value_without_end() {
    assert_eq!(
        load(
            "(list (collect (take (repeat 0) 3)) (collect (take (repeat '(a b)) 2)) (collect (take (repeat {a 1}) 1)) (collect (take (repeat 'a) 0)))"
        ),
        "((0 0 0) ((a b) (a b)) ({a 1}) ())"
    );
    assert_eq!(
        load("(list (repeat 'a) (collect (zip '(x y) (repeat 0))) (collect (take (repeat 7) 2) :as (vector :uint8)))"),
        "(#[stream in repeat] ((x 0) (y 0)) [7 7])"
    );
    assert_eq!(load(&format!("(length (collect (take (repeat 'a) {LONG})))")), digits(LONG));
    for (call, error) in
        [("(repeat 'a :n 2)", "wrong number of arguments: repeat"), ("(repeat)", "wrong number of arguments: repeat")]
    {
        assert_eq!(load(&format!("(list\n  {call})")), format!("2:3: {error}"));
    }
}

#[test]
fn produce_gives_a_stream_evaluating_its_form_for_each_item() {
    for (form, shown) in [
        ("(collect (take (produce 1) 3))", "(1 1 1)"),
        ("(let ((n 0)) (collect (take (produce (set n (+ n 1))) 4)))", "(1 2 3 4)"),
        ("(let ((n 0) (g (produce (set n (+ n 1))))) (list n (next g) n))", "(0 1 1)"),
        ("(let ((g (stream '(a b c)))) (collect (take (produce (next g)) 2)))", "(a b)"),
        ("(let (((a b) (collect (take (produce 5) 2)))) (+ a b))", "10"),
        ("(fn f () (call (produce (return f 7)) 0)) (f)", "7"),
        ("(let ((end 9)) (collect (take (produce end) 2)))", "(9 9)"),
        ("(shadow (reverse) :as base) (fn reverse (x) 'mine) (collect (take (produce 1) 2))", "(1 1)"),
    ] {
        assert_eq!(load(form), shown, "{form}");
    }
    for call in ["(produce 1 :n 2)", "(produce)", "(produce 1 2)"] {
        assert_eq!(load(&format!("(list\n  {call})")), "2:3: malformed produce", "{call}");
    }
}

#[test]
fn reverse_gives_a_list_or_a_string_from_its_end() {
    assert_eq!(
        load("(list (reverse '(1 (2) 3)) (reverse ()) (reverse \"élan\") (reverse \"\"))"),
        "((3 (2) 1) () \"nalé\" \"\")"
    );
    assert_eq!(load("(let ((l '(1 2))) (list (reverse l) l))"), "((2 1) (1 2))");
    assert_eq!(load("(list\n  (reverse {a 1}))"), "2:3: not of type :sequence or :string: {a 1}");
    assert_eq!(load(&format!("(first (reverse (range 1 {LONG})))")), digits(LONG));
}

#[test]
fn a_list_reversed_where_nothing_else_holds_its_cells_keeps_what_others_share() {
    let shared = "(let ((tail '(3 4)) (l (cons 1 (cons 2 tail)))) (list (reverse l) tail))";
    assert_eq!(load(shared), "((4 3 2 1) (3 4))");
    assert_eq!(load("(let ((l (list 1 2 3)) (m (reverse l))) (list m (reverse m)))"), "((3 2 1) (1 2 3))");
}

#[test]
fn filter_and_remove_give_the_kind_they_were_given() {
    let big = "(fn big? ((k v)) (> v 1))";
    assert_eq!(
        load(&format!("{big} (list (filter 'big? {{a 1 b 2 c 3}}) (remove 'big? {{a 1 b 2 c 3}}))")),
        "({b 2 c 3} {a 1})"
    );
    assert_eq!(load(&format!("{big} (list (filter 'big? {{}}) (filter 'big? {{a 1}}))")), "({} {})");
    let vowel = "(fn vowel? (c) (has? '(\"a\" \"é\") c))";
    assert_eq!(
        load(&format!("{vowel} (list (filter 'vowel? \"élan\") (remove 'vowel? \"élan\") (filter 'vowel? \"\"))")),
        "(\"éa\" \"ln\" \"\")"
    );
    assert_eq!(
        load("(list (filter 'even? '(1 2)) (filter 'even? 5) (remove 'even? 5) (filter 'even? ()))"),
        "((2) (0 2 4) (1 3) ())"
    );
    assert_eq!(
        load("(let ((t {a 1 b 2})) (list (= t (filter 'list? t)) (with (filter 'list? t) {c 3}) t))"),
        "(true {a 1 b 2 c 3} {a 1 b 2})"
    );
}

#[test]
fn separate_gives_what_filter_and_remove_would() {
    for series in ["'(1 2 3 4)", "'()", "5", "{a 1 b 2}", "{}", "\"abc\"", "\"\""] {
        for f in ["(fn (x) (has? '(2 4 (b 2) \"a\" \"c\") x))", "(fn (x) true)", "(fn (x) false)"] {
            let text = format!("(= (separate {f} {series}) (list (filter {f} {series}) (remove {f} {series})))");
            assert_eq!(load(&text), "true", "{text}");
        }
    }
    assert_eq!(load("(separate (fn ((_ v)) (> v 1)) {a 1 b 2 c 3})"), "({b 2 c 3} {a 1})");
    assert_eq!(load("(let ((n 0)) (separate (fn (x) (set n (+ n 1)) false) '(1 2 3)) n)"), "3");
    assert_eq!(load("(list\n  (separate 'even? 'a))"), "2:3: not of type :series: a");
}

#[test]
fn reduce_makes_one_value_of_the_items() {
    assert_eq!(
        load("(list (reduce '+ '(1 2 3) 10) (reduce '- '(1 2) 10) (reduce (fn (l x) (cons x l)) '(1 2) ()))"),
        "(16 7 (2 1))"
    );
    assert_eq!(
        load("(list (reduce '+ () 0) (reduce 'nothing {} 'start) (reduce '+ 4 0) (reduce 'list \"ab\" ()))"),
        "(0 start 6 ((() \"a\") \"b\"))"
    );
    assert_eq!(load("(reduce (fn (t (k v)) (with t (table v k))) {a 1 b 2} {})"), "{1 a 2 b}");
    assert_eq!(
        load(
            "(list (reduce '+ (slice (stream (always 2)) :to 3) 0) (block b (reduce (fn (n x) (if (> n 9) (return b n) (+ n x))) (stream (always 3)) 0)))"
        ),
        "(6 12)"
    );
    assert_eq!(load(&format!("(reduce '+ {LONG} 0)")), digits(LONG * (LONG - 1) / 2));
    assert_eq!(load("(list\n  (reduce '+ 'a 0))"), "2:3: not of type :series: a");
    assert_eq!(load("(reduce '+ '(1))"), "1:1: wrong number of arguments: reduce");
}

#[test]
fn position_tells_where_the_first_item_accepted_is() {
    assert_eq!(
        load("(list (position 'even? '(1 3 4 6)) (position 'even? '(2)) (position 'even? '(1 3)))"),
        "(2 0 false)"
    );
    assert_eq!(
        load("(list (position 'even? ()) (position (is false) '(1 false)) (position 'not '(1)))"),
        "(false 1 false)"
    );
    assert_eq!(load("(list (position (is \"-\") \"élf-king\") (position (is 3) 5))"), "(3 3)");
    assert_eq!(load("(position (fn ((_ value)) (= value 2)) {a 1 b 2})"), "1");
    assert_eq!(load(&format!("(position (is {LONG}) (range 0 {LONG}))")), digits(LONG));
}

#[test]
fn position_goes_over_a_stream_once_and_no_further() {
    assert_eq!(load("(let ((g (stream '(1 4 5 6)))) (list (position 'even? g) (collect g)))"), "(1 (5 6))");
    assert_eq!(load("(position 'even? (stream '(1 3)))"), "false");
}

#[test]
fn position_takes_a_function_and_a_series() {
    assert_eq!(load("(list\n  (position 'even? 'a))"), "2:3: not of type :series: a");
    assert_eq!(load("(position '(1 2) 1)"), "1:1: not of type :fn, :stream or :symbol: (1 2)");
    assert_eq!(load("(position 'even?)"), "1:1: wrong number of arguments: position");
    assert_eq!(load("(position 'even? '(1) 2)"), "1:1: wrong number of arguments: position");
}
