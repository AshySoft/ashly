use super::{DEPTH_LIMIT, LONG, interpreter, load, shown};
use crate::builtins::{BITS, CORE, MATH};

#[test]
fn call_calls_a_function_object_with_the_arguments_after_it() {
    assert_eq!(load("(call (fn (a b) b) 1 2)"), "2");
}

#[test]
fn call_resolves_a_symbol_to_its_global_function() {
    assert_eq!(load("(fn f () 'global) (call 'f)"), "global");
    assert_eq!(load("(fn f () 'global) (flet ((f () 'local)) (call 'f))"), "global");
}

#[test]
fn call_resolves_a_symbol_naming_a_builtin_function() {
    assert_eq!(load("(call '+ 1 2)"), "3");
}

#[test]
fn call_refuses_a_value_that_names_no_function() {
    for (function, error) in [
        ("1", "not of type :fn, :stream or :symbol: 1"),
        (":first", "not of type :fn, :stream or :symbol: :first"),
        ("'f", "undefined function: f"),
        ("'/f", "undefined function: /f"),
        ("'other/f", "undefined function: other/f"),
    ] {
        assert_eq!(load(&format!("(call {function})")), format!("1:1: {error}"));
    }
}

#[test]
fn a_chain_of_calls_costs_no_depth() {
    let text = format!("(call '({}list 1)...)", "call ".repeat(DEPTH_LIMIT + 1));
    assert_eq!(load(&text), "(1)");
}

#[test]
fn return_from_a_block_that_has_exited_is_an_error() {
    assert_eq!(load("(fn f () (fn () (return f 1))) (call (f))"), "1:17: block already exited: f");
}

#[test]
fn a_builtin_functions_error_names_the_form_that_called_it() {
    assert_eq!(load("(begin\n  (first 1))"), "2:3: not of type :list: 1");
    assert_eq!(load("(fn f (x) (call 'first x))\n(f 1)"), "1:11: not of type :list: 1");
}

#[test]
fn an_error_naming_a_value_or_a_name_prints_it_whole() {
    let whole = format!("({})", "elf ".repeat(100).trim_end());
    assert_eq!(load(&format!("(+ '{whole})")), format!("1:1: not of type :number: {whole}"));
    let name = "a".repeat(200);
    assert_eq!(load(&format!("({name})")), format!("1:1: undefined function: {name}"));
}

#[test]
fn an_error_naming_a_value_shows_each_line_break_as_one_character_written_backslash_n() {
    assert_eq!(load("(first \"one\ntwo\")"), r#"1:1: not of type :list: "one\ntwo""#);
}

#[test]
fn each_builtin_function_refuses_a_wrong_number_of_arguments() {
    let calls = [
        "(call)",
        "(error)",
        "(cons 1)",
        "(first)",
        "(rest 1 2)",
        "(=)",
        "(not)",
        "(-)",
        "(/)",
        "(=)",
        "(<)",
        "(>)",
        "(<=)",
        "(>=)",
        "(int?)",
        "(float? 1 2)",
        "(list?)",
        "(boolean?)",
        "(keyword? :a :b)",
        "(empty? 1 2)",
    ];
    for call in calls {
        let name = call[1..].split([' ', ')']).next().unwrap();
        assert_eq!(load(call), format!("1:1: wrong number of arguments: {name}"));
    }
}

#[test]
fn error_stops_the_script_with_its_message() {
    let mut interpreter = interpreter();
    assert_eq!(shown(interpreter.load("(const a 1)\n(begin (error \"bad elf\") (set a 2))")), "2:8: bad elf");
    assert_eq!(shown(interpreter.load("a")), "1");
}

#[test]
fn error_takes_only_a_string() {
    assert_eq!(load("(error 'oops)"), "1:1: not of type :string: oops");
}

#[test]
fn cons_car_and_cdr_build_and_take_apart_a_pair() {
    assert_eq!(load("(list (cons 1 ()) (cons 1 '(2)) (cons () ()) (cons '(1) '(2)))"), "((1) (1 2) (()) ((1) 2))");
    assert_eq!(load("(first '(1 2))"), "1");
    assert_eq!(load("(rest '(1 2))"), "(2)");
}

#[test]
fn car_and_cdr_of_the_empty_list_are_errors() {
    assert_eq!(load("(first ())"), "1:1: first of ()");
    assert_eq!(load("(rest ())"), "1:1: rest of ()");
}

#[test]
fn list_builds_a_list_of_its_arguments() {
    assert_eq!(load("(list 1 'a \"b\")"), "(1 a \"b\")");
    assert_eq!(load("(list)"), "()");
}

#[test]
fn not_is_true_only_of_false() {
    assert_eq!(load("(list (not false) (not ()) (not 0))"), "(true false false)");
}

#[test]
fn true_and_false_predicates_are_true_of_those_booleans_alone() {
    assert_eq!(
        load(
            "(list (true? true) (true? 1) (true? ()) (true? false) (false? false) (false? ()) (false? 0) (false? true))"
        ),
        "(true false false false true false false false)"
    );
    assert_eq!(
        load(
            "(let ((flags (list true 1 true false ()))) (list (count 'true? flags) (count 'false? flags) (count 'not flags)))"
        ),
        "(2 1 1)"
    );
    assert_eq!(load("(true?)"), "1:1: wrong number of arguments: true?");
    assert_eq!(load("(false? 1 2)"), "1:1: wrong number of arguments: false?");
}

#[test]
fn apply_is_a_name_like_any_other() {
    assert_eq!(load("(apply 'list '(1))"), "1:1: undefined function: apply");
    assert_eq!(load("(fn apply (f list) (call f list...)) (apply 'list '(1 2))"), "(1 2)");
}

#[test]
fn cons_onto_anything_but_a_list_is_an_error() {
    for value in ["2", "1.5", "a", ":a", "\"s\"", "{a 1}", "true", "false"] {
        let error = format!("1:1: not of type :list: {value}");
        assert_eq!(load(&format!("(cons 1 '{value})")), error);
        assert_eq!(load(&format!("(call 'cons 1 '{value})")), error);
    }
    assert_eq!(load("(fn f (x)\n  (cons 1 x))\n(f 2)"), "2:3: not of type :list: 2");
}

#[test]
fn list_predicate_is_true_of_a_quoted_form_and_false_of_a_table() {
    assert_eq!(load("(list (list? {}) (list? ''a) (map 'list? (list () 1)))"), "(false true (true false))");
}

#[test]
fn each_predicate_is_true_only_of_its_own_kind() {
    let values = ["'(1)", "()", "'a", ":a", "1", "1.5", "\"s\"", "(fn () 1)", "true", "false", "(stream 1)"];
    let predicates = [
        ("symbol?", "(false false true true false false false false false false false)"),
        ("number?", "(false false false false true true false false false false false)"),
        ("int?", "(false false false false true false false false false false false)"),
        ("float?", "(false false false false false true false false false false false)"),
        ("list?", "(true true false false false false false false false false false)"),
        ("boolean?", "(false false false false false false false false true true false)"),
        ("keyword?", "(false false false true false false false false false false false)"),
        ("string?", "(false false false false false false true false false false false)"),
        ("fn?", "(false false false false false false false true false false false)"),
        ("stream?", "(false false false false false false false false false false true)"),
    ];
    for (predicate, expected) in predicates {
        let calls: Vec<_> = values.iter().map(|value| format!("({predicate} {value})")).collect();
        assert_eq!(load(&format!("(list {})", calls.join(" "))), expected);
    }
}

#[test]
fn gensym_gives_fresh_symbols_counted_per_interpreter() {
    let mut interpreter = interpreter();
    assert_eq!(shown(interpreter.load("(list (gensym) (gensym))")), "(#:g1 #:g2)");
    assert_eq!(shown(interpreter.load("(gensym)")), "#:g3");
    assert_eq!(load("(gensym)"), "#:g1");
}

#[test]
fn gensym_names_a_symbol_after_its_prefix_counted_on_its_own() {
    assert_eq!(
        load(
            "(list (gensym :prefix 'value) (gensym :prefix \"Item\") (gensym :prefix :k) (gensym :prefix 'value) (gensym))"
        ),
        "(#:value1 #:item1 #:k1 #:value2 #:g1)"
    );
}

#[test]
fn a_prefix_is_a_symbol_or_a_string_that_with_a_count_reads_as_a_plain_name() {
    assert_eq!(load("(gensym :prefix \"a b\")"), "1:1: not a name: \"a b\"");
    assert_eq!(load("(gensym :prefix \"\")"), "1:1: not a name: \"\"");
    for made in ["symbol", "keyword"] {
        let named = format!("({made} (string \"a\" (character 27)))");
        assert_eq!(load(&named), r#"1:1: not a name: "a\u001b""#);
    }
    assert_eq!(load("(gensym :prefix '-)"), "1:1: not a name: -");
    assert_eq!(load("(gensym :prefix 1)"), "1:1: not of type :symbol, :keyword or :string: 1");
    assert_eq!(load("(gensym 1)"), "1:1: not a keyword: 1");
}

#[test]
fn an_uninterned_symbol_means_only_itself_whatever_its_name() {
    assert_eq!(
        load("(for (_ 7) (gensym :prefix 'int)) (call (gensym :prefix 'int) 300)"),
        "1:35: undefined function: #:int8"
    );
    assert_eq!(load("(macro m () (list (gensym :prefix 'if) 1 2 3)) (m)"), "1:48: undefined function: #:if1");
    assert_eq!(load("(macro v () (gensym :prefix 'float64-max)) (v)"), "1:44: undefined variable: #:float64-max1");
    assert_eq!(load("(list (let ((#:if 1)) 2) (flet ((#:list () 3)) 4))"), "(2 4)");
}

#[test]
fn a_gensym_is_equal_only_to_itself() {
    assert_eq!(load("(let ((g (gensym))) (list (= g g) (= g 'g1) (= g (gensym))))"), "(true false false)");
}

#[test]
fn numbers_are_equal_by_their_exact_value() {
    assert_eq!(load("(list (= 1 1) (= 1 1.0) (= 1.5 1.5) (= 1 2) (= 1 1.5))"), "(true true true false false)");
    let big = "(list (= 9007199254740992 9007199254740992.0) (= 9007199254740993 9007199254740992.0) (= 1.0 1 1 1.0))";
    assert_eq!(load(big), "(true false true)");
}

#[test]
fn symbols_keywords_and_constants_are_equal_only_to_themselves() {
    let text = "(list (= 'a 'a) (= 'a :a) (= :a :a) (= () false) (= true true) (= () ()))";
    assert_eq!(load(text), "(true false true false true true)");
}

#[test]
fn lists_are_equal_element_by_element() {
    assert_eq!(load("(= '(1 (a \"b\") c) (cons 1 (cons (list 'a \"b\") '(c))))"), "true");
    assert_eq!(load("(list (= '(1) '(1.0)) (= '(1 2) '(1 (2))) (= '(1) '(1 2)))"), "(true false false)");
}

#[test]
fn values_of_different_kinds_are_never_equal() {
    assert_eq!(
        load("(list (= 1 \"1\") (= 'a \"a\") (= 'a 1) (= {a 1} '(a 1)) (= 'a 'a 'b))"),
        "(false false false false false)"
    );
    assert_eq!(load("(list (= 'a) (= {a 1}) (= 'a 'a 'a) (= \"x\" \"x\" \"x\"))"), "(true true true true)");
}

#[test]
fn strings_are_equal_character_by_character_with_case() {
    assert_eq!(load("(list (= \"elf\" \"elf\") (= \"Elf\" \"elf\"))"), "(true false)");
}

#[test]
fn functions_are_equal_only_to_themselves() {
    assert_eq!(load("(let ((f (fn () 1))) (list (= f f) (= f (fn () 1))))"), "(true false)");
}

#[test]
fn backquote_forms_are_equal_by_their_contents() {
    assert_eq!(load("(list (= '`(a ,b ,@c) '`(a ,b ,@c)) (= '`,a '`,@a))"), "(true false)");
}

#[test]
fn append_adds_elements_at_the_end() {
    for (form, shown) in [
        ("(append '(a b) 'c)", "(a b c)"),
        ("(append '(a) 'b () '(c d) 5)", "(a b () (c d) 5)"),
        ("(list (append () 1) (append '(a)) (append ()) (append () ()))", "((1) (a) () (()))"),
        ("(append '(a) '(b c)... 'd ()... [1 2]... '(e)...)", "(a b c d 1 2 e)"),
        (
            "(list (append '(a) '(b c)...) (append () '(a)...) (append '(a) ()...) (append () (vector :int64)...))",
            "((a b c) (a) (a) ())",
        ),
        ("(append '(a (b))...)", "1:1: not of type :sequence: a"),
        ("(append '((a b) c d)...)", "(a b c d)"),
        (
            "(list (call 'append '(a) 'b) (call 'append '(a) '(b c)...) (reduce 'append '(1 2 3) ()))",
            "((a b) (a b c) (1 2 3))",
        ),
        ("(fn f (l more...) (append l more...)) (list (f '(a) 'b 'c) (f '(a)))", "((a b c) (a))"),
        ("(= (append '(1) (range 2 100)... (range 101 200)...) (range 1 200))", "true"),
        (
            "(let ((l '(a))) (list (append l 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20 21 22 23 24 25 26 27 28 29 30 31 32 33 l...) (append l l... l...)))",
            "((a 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20 21 22 23 24 25 26 27 28 29 30 31 32 33 a) (a a a))",
        ),
    ] {
        assert_eq!(load(form), shown, "{form}");
    }
}

#[test]
fn append_leaves_the_lists_it_joins_unchanged() {
    assert_eq!(load("(let ((a '(1)) (b '(2))) (list (append a b...) (append b a...) a b))"), "((1 2) (2 1) (1) (2))");
    assert_eq!(
        load("(let ((a (list 1)) (b a)) (set a (append a 2)) (set a (append a 3)) (list a b))"),
        "((1 2 3) (1))"
    );
    assert_eq!(load("(let ((a (list 1)) (b (append '(0) a...))) (set a (append a 2)) (list a b))"), "((1 2) (0 1))");
    assert_eq!(load("(let ((a (list 1))) (set a (append a a... a)) a)"), "(1 1 (1))");
}

#[test]
fn append_takes_a_list_or_a_vector_and_spreads_lists_and_vectors() {
    assert_eq!(load("(append 1 'a)"), "1:1: not of type :sequence: 1");
    assert_eq!(load("(append {a 1} 'b)"), "1:1: not of type :sequence: {a 1}");
    assert_eq!(load("(append \"ab\" \"c\")"), "1:1: not of type :sequence: \"ab\"");
    assert_eq!(load("(append '(a) 'b... 'c)"), "1:1: not of type :sequence, :table or :set: b");
    assert_eq!(load("(append '(a) '(b)... {c 1}... 5...)"), "1:1: not of type :sequence, :table or :set: 5");
    assert_eq!(load("(append)"), "1:1: wrong number of arguments: append");
}

#[test]
fn lists_nested_past_the_stacks_reach_are_compared() {
    let wrap = |name| format!("{}{name}{}", "(list ".repeat(50), ")".repeat(50));
    let steps = format!("(set a {} b {}) ", wrap("a"), wrap("b")).repeat(LONG / 50);
    assert_eq!(load(&format!("(let ((a 1) (b 1)) {steps}(= a b))")), "true");
}

#[test]
fn identity_gives_back_its_one_argument() {
    assert_eq!(load("(list (identity 'a) (identity '(1 2)) (identity false))"), "(a (1 2) false)");
    assert_eq!(load("(list (map 'identity 3) (filter 'identity '(1 false ())))"), "((0 1 2) (1 ()))");
    assert_eq!(load("(identity)"), "1:1: wrong number of arguments: identity");
    assert_eq!(load("(identity 1 2)"), "1:1: wrong number of arguments: identity");
}

#[test]
fn is_gives_a_test_for_an_equal_value() {
    assert_eq!(
        load("(list (call (is 'a) 'a) (call (is 'a) 'b) (call (is '(1 {a 2})) '(1 {a 2})))"),
        "(true false true)"
    );
    assert_eq!(load("(list (call (is 1) 1.5) (call (is false) false) (call (is ()) false))"), "(false true false)");
    assert_eq!(load("(list (remove (is 'b) '(a b c)) (count (is \"a\") \"banana\"))"), "((a c) 3)");
    assert_eq!(load("(list (drop-until (is \" \") \"elf king\") (find (is 4) '(1 4)))"), "(\"king\" 4)");
    assert_eq!(load("(list (fn? (is 1)) (any? (is 'z) '(a b)) (every? (is 1) '(1 1)))"), "(true false true)");
    assert_eq!(load("(is)"), "1:1: wrong number of arguments: is");
    assert_eq!(load("(is 1 2)"), "1:1: wrong number of arguments: is");
}

#[test]
fn always_gives_a_function_that_gives_its_value() {
    assert_eq!(load("(let ((f (always '(1)))) (list (call f) (call f 2) (call f 2 :k 3)))"), "((1) (1) (1))");
    assert_eq!(
        load("(list (map (always 0) '(a b)) (zip '(a b) (stream (always 0))) (find 'zero? (stream (always 0))))"),
        "((0 0) ((a 0) (b 0)) 0)"
    );
    assert_eq!(load("(always)"), "1:1: wrong number of arguments: always");
}

#[test]
fn type_gives_a_keyword_for_a_values_kind() {
    for (value, kind) in [
        ("2.5", ":float64"),
        ("\"a\"", ":string"),
        ("'elf", ":symbol"),
        ("(gensym)", ":symbol"),
        (":elf", ":keyword"),
        ("true", ":boolean"),
        ("false", ":boolean"),
        ("()", ":list"),
        ("'(1)", ":list"),
        ("{a 1}", ":table"),
        ("[1 2]", "(vector :int64)"),
        ("(vector :uint8)", "(vector :uint8)"),
        ("(fn () 1)", ":fn"),
        ("(always 1)", ":fn"),
        ("(stream 1)", ":stream"),
        ("(first (nth '`(,a) 1))", ":comma"),
    ] {
        assert_eq!(load(&format!("(type {value})")), kind, "{value}");
    }
    assert_eq!(load("(list (= (type 5) :uint8) (map 'type '(1 a \"b\")))"), "(true (:uint8 :symbol :string))");
    assert_eq!(load("(case (type 2.5) ((:int :float64) 'number) (:string 'text))"), "number");
    assert_eq!(load("(case (type 'elf) (:string 'text))"), "1:1: no case for: :symbol");
    assert_eq!(load("(let ((type 3)) (list type (type type)))"), "(3 :uint8)");
    assert_eq!(load("(type)"), "1:1: wrong number of arguments: type");
    assert_eq!(load("(type 1 2)"), "1:1: wrong number of arguments: type");
}

#[test]
fn an_integers_type_is_the_narrowest_width_keeping_its_sign() {
    for (value, kind) in [
        ("0", ":uint8"),
        ("255", ":uint8"),
        ("256", ":uint16"),
        ("65_536", ":uint32"),
        ("4_294_967_296", ":int64"),
        ("-1", ":int8"),
        ("-129", ":int16"),
        ("-32_769", ":int32"),
        ("-2_147_483_649", ":int64"),
        ("int64-max", ":int64"),
        ("uint64-max", ":bigint"),
        ("(- int64-min 1)", ":bigint"),
    ] {
        assert_eq!(load(&format!("(type {value})")), kind, "{value}");
    }
}

#[test]
fn each_predicate_tells_what_type_tells_of_its_type() {
    let values = "'(5 2.5 \"a\" elf :elf true () (1) {a 1})";
    let told = "(every? (fn (p) (every? (fn (v) (= (call (symbol (string p \"?\")) v) (type? v (keyword p))))";
    let names = "'(int float string keyword boolean list table))";
    assert_eq!(load(&format!("{told} {values})) {names}")), "true");
}

#[test]
fn once_calls_its_function_the_first_time_alone() {
    let counted = "(let ((n 0)) (fn f (x) (set n (+ n 1)) (list x n)) (fn calls () n)) (const g (once 'f))";
    assert_eq!(
        load(&format!("{counted} (list (calls) (call g 'a) (call g 'b) (call g) (calls))")),
        "(0 (a 1) (a 1) (a 1) 1)"
    );
    assert_eq!(load("(let ((g (once (fn () false)))) (list (call g) (call g)))"), "(false false)");
    assert_eq!(load("(let ((n 0) (g (once (fn () (set n (+ n 1)) false)))) (call g) (call g) n)"), "1");
    assert_eq!(
        load("(let ((n 0) (g (once (fn () (set n (+ n 1)) n))) (h (once g))) (list (call h) (call g) n))"),
        "(1 1 1)"
    );
}

#[test]
fn a_first_call_that_gives_no_value_is_made_again() {
    let left = "(block out (set g (once (fn () (set n (+ n 1)) (if (= n 1) (return out 'left) n)))) (call g))";
    assert_eq!(load(&format!("(let ((n 0) (g ())) (list {left} (call g) (call g)))")), "(left 2 2)");
}

#[test]
fn once_takes_one_function() {
    assert_eq!(load("(call (once 5))"), "1:1: not of type :fn, :stream or :symbol: 5");
    assert_eq!(load("(call (once (fn (x) x)))"), "1:1: wrong number of arguments: fn");
    assert_eq!(load("(once)"), "1:1: wrong number of arguments: once");
    assert_eq!(load("(once 'f 'g)"), "1:1: wrong number of arguments: once");
}

#[test]
fn compose_calls_its_functions_from_right_to_left() {
    assert_eq!(load("(filter (compose not zero?) [0 1 0 2 0 3])"), "[1 2 3]");
    assert_eq!(load("(list (call (compose - +) 1 2) (call (compose list abs) -4))"), "(-3 (4))");
}

#[test]
fn composes_last_function_takes_every_argument() {
    assert_eq!(
        load("(list (call (compose not =) 1 2) (call (compose not =) 1 1.0) (call (compose list +)))"),
        "(true false (0))"
    );
}

#[test]
fn a_composed_name_is_a_function_as_its_file_reads_it_called_directly() {
    assert_eq!(load("(expand '(compose not zero?))"), "(fn (#:arguments1...) (not (zero? #:arguments1...)))");
    assert_eq!(load("(fn double (x) (* x 2)) (map (compose double abs) '(-3 4))"), "(6 8)");
    assert_eq!(load("(flet ((twice (x) (* x 2))) (map (compose twice abs) '(-3 4)))"), "(6 8)");
    assert_eq!(load("(let ((f 'abs)) (call (compose not f) -1))"), "1:23: undefined function: f");
}

#[test]
fn a_composed_form_is_evaluated_once_in_order_and_called_through_call() {
    assert_eq!(
        load("(expand '(compose not (is 3)))"),
        "(let ((#:function1 (is 3))) (fn (#:arguments1...) (not (call #:function1 #:arguments1...))))"
    );
    let once = "(let ((made 0)) (let ((f (compose not (begin (set made (+ made 1)) (is 3))))) (list (filter f '(1 3 3)) (filter f '(3)) made)))";
    assert_eq!(load(once), "((1) () 1)");
    let order = "(let ((order ())) (compose (begin (set order (cons 'a order)) 'not) (begin (set order (cons 'b order)) 'zero?)) (reverse order))";
    assert_eq!(load(order), "(a b)");
    assert_eq!(load("(filter (compose 'not 'zero?) [0 1])"), "[1]");
}

#[test]
fn compose_calls_cores_call_whatever_the_file_defines() {
    assert_eq!(
        load("(shadow (call) :as base) (fn call (x...) 'mine) (map (compose not (is 3)) '(1 3))"),
        "(true false)"
    );
}

#[test]
fn partial_calls_its_function_with_its_arguments_before_those_it_is_given() {
    assert_eq!(
        load(
            "(list (call (partial * 3) 4) (map (partial * 3) '(1 2)) (call (partial - 10) 3) (call (partial abs) -3))"
        ),
        "(12 (3 6) 7 3)"
    );
    assert_eq!(load("(map (partial map 'abs) '((-1 2) (-3)))"), "((1 2) (3))");
}

#[test]
fn partials_constants_stand_in_its_call_as_written() {
    assert_eq!(load("(expand '(partial * 3))"), "(fn (#:arguments1...) (* 3 #:arguments1...))");
    assert_eq!(
        load("(expand '(partial list 'a \"s\" :k true () 1.5))"),
        "(fn (#:arguments1...) (list 'a \"s\" :k true () 1.5 #:arguments1...))"
    );
}

#[test]
fn partials_other_forms_are_evaluated_once_in_order_when_it_is_made() {
    assert_eq!(load("(let ((n 2)) (let ((f (partial * n))) (set n 5) (call f 3)))"), "6");
    let order = "(let ((order ())) (partial (begin (set order (cons 'a order)) '+) (begin (set order (cons 'b order)) 1) (begin (set order (cons 'c order)) 2)) (reverse order))";
    assert_eq!(load(order), "(a b c)");
    let once =
        "(let ((made 0)) (let ((f (partial + (begin (set made (+ made 1)) 1)))) (list (call f 1) (call f 2) made)))";
    assert_eq!(load(once), "(2 3 1)");
    assert_eq!(
        load("(list (call (partial (compose not =) 3) 3) (call (partial (compose not =) 3) 4))"),
        "(false true)"
    );
}

#[test]
fn partials_function_is_named_as_its_file_reads_it_or_called_through_cores_call() {
    assert_eq!(load("(flet ((twice (x y) (* x y 2))) (call (partial twice 3) 4))"), "24");
    assert_eq!(load("(shadow (call) :as base) (fn call (x...) 'mine) (map (partial (is 3)) '(3 4))"), "(true false)");
    assert_eq!(load("(partial)"), "1:1: malformed partial");
}

#[test]
fn compose_takes_one_function_or_more() {
    assert_eq!(load("(compose)"), "1:1: malformed compose");
}

#[test]
fn a_keyword_given_compose_or_partial_as_a_function_is_refused_at_load() {
    assert_eq!(load("(list\n  (compose not :zero))"), "2:3: not a name: :zero");
    assert_eq!(load("(list\n  (partial :max 3))"), "2:3: not a name: :max");
}

const REFUSALS: [&str; 4] = ["wrong number of arguments", "not a keyword", "no value for keyword", "unknown keyword"];

#[test]
fn every_named_built_in_refuses_exactly_the_positional_counts_outside_its_arity() {
    let mut interpreter = interpreter();
    interpreter.load("(require (ashly bits)) (require (ashly math))").unwrap();
    let core = CORE.iter().map(|&(name, builtin)| (name.to_owned(), builtin));
    let bits = BITS.iter().map(|&(name, builtin)| (format!("bits:{name}"), builtin));
    let math = MATH.iter().map(|&(name, builtin)| (format!("math:{name}"), builtin));
    for (name, builtin) in core.chain(bits).chain(math) {
        let (least, most) = builtin.arity().unwrap_or_else(|| panic!("{name} has no arity"));
        for count in 0..=5 {
            let refused = [" 1", " \"s\""].iter().any(|given| {
                let called = interpreter.load(&format!("(call '{name}{})", given.repeat(count)));
                called.is_err_and(|error| REFUSALS.iter().any(|refusal| error.message().starts_with(refusal)))
            });
            assert_eq!(refused, count < least || most.is_some_and(|most| count > most), "{name} of {count}");
        }
    }
}

#[test]
fn a_shown_error_escapes_control_characters_a_handler_gets_as_raised() {
    let raised = "(error (string \"bad \" (character 27) \"[2J\"))";
    assert_eq!(load(raised), r"1:1: bad \u001b[2J");
    let caught = format!("(try {raised} (fn (e kind) (= (get e :message) (string \"bad \" (character 27) \"[2J\"))))");
    assert_eq!(load(&caught), "true");
}
