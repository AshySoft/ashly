use super::{DEPTH_LIMIT, LONG, digits, load};

#[test]
fn let_takes_a_list_apart() {
    assert_eq!(load("(let (((a b) '(1 2))) (list b a))"), "(2 1)");
}

#[test]
fn patterns_and_names_bind_in_order() {
    assert_eq!(load("(let ((a 1) ((b c) (list a 2)) (d (+ b c)) ((e) (list d))) (list a b c d e))"), "(1 1 2 3 3)");
    assert_eq!(load("(let (((a b) '(1 2)) ((b c) (list a b))) (list a b c))"), "(1 1 2)");
}

#[test]
fn a_patterns_value_is_evaluated_before_its_names_are_bound() {
    assert_eq!(load("(let ((a 1) ((a b) (list a a))) (list a b))"), "(1 1)");
}

#[test]
fn a_pattern_binds_the_parts_of_a_list() {
    assert_eq!(load("(let (((key value) (list 1 2))) (list key value))"), "(1 2)");
}

#[test]
fn rest_in_a_pattern_binds_the_list_of_what_is_left() {
    assert_eq!(load("(let (((a b...) '(1 2 3))) (list a b))"), "(1 (2 3))");
    assert_eq!(load("(let (((a b c...) '(1 2))) (list a b c))"), "(1 2 ())");
    assert_eq!(load("(let (((a...) ())) a)"), "()");
}

#[test]
fn rest_in_a_pattern_matches_only_a_list() {
    for value in ["5", "'a", "{a 1}", "\"s\""] {
        assert!(
            load(&format!("(let (((a...) {value})) a)")).starts_with("1:7: does not match its pattern: "),
            "{value}"
        );
        assert!(
            load(&format!("(let (((:a false) {value})) a)")).starts_with("1:7: does not match its pattern: "),
            "{value}"
        );
        assert!(
            load(&format!("(let (((a b...) {value})) a)")).starts_with("1:7: does not match its pattern: "),
            "{value}"
        );
    }
}

#[test]
fn patterns_nest() {
    let text = "(let ((((a b) (c (d)) e f...) '((1 2) (3 (4)) 5 6))) (list a b c d e f))";
    assert_eq!(load(text), "(1 2 3 4 5 (6))");
}

#[test]
fn a_pattern_takes_keyword_arguments() {
    let text = "(fn f (x) (let (((a :size false :color (list a size)) x)) (list a size color)))
        (list (f '(1)) (f '(1 :size 2)) (f '(1 :color red :size 3)))";
    assert_eq!(load(text), "((1 false (1 false)) (1 2 (1 2)) (1 3 red))");
}

#[test]
fn a_value_that_does_not_match_is_an_error_naming_it_at_its_binding() {
    assert_eq!(load("(let ((x 1)\n      ((a b) '(1)))\n  a)"), "2:7: does not match its pattern: (1)");
    assert_eq!(load("(let (((a b) '(1 2 3))) a)"), "1:7: does not match its pattern: (1 2 3)");
    assert_eq!(load("(let (((a b) '(1))) a)"), "1:7: does not match its pattern: (1)");
    assert_eq!(load("(let (((a) 5)) a)"), "1:7: does not match its pattern: 5");
    assert_eq!(load("(let (((a b...) ())) a)"), "1:7: does not match its pattern: ()");
    assert_eq!(load("(let (((a (b)) '(1 (2 3)))) a)"), "1:7: does not match its pattern: (2 3)");
    assert_eq!(load("(let (((a :b false) ())) a)"), "1:7: does not match its pattern: ()");
}

#[test]
fn a_mismatch_in_a_called_function_names_its_own_binding() {
    let text = "(fn f (x)\n  (let (((a) x)) a))\n(list (f 1))";
    assert_eq!(load(text), "2:9: does not match its pattern: 1");
    let key = "(fn f (x :y (let (((a) x)) a)) y)\n(f 1)";
    assert_eq!(load(key), "1:19: does not match its pattern: 1");
}

#[test]
fn a_keyword_error_in_a_pattern_names_its_binding() {
    assert_eq!(load("(let (((a :b false) '(1 :c 2))) a)"), "1:7: unknown keyword: :c");
    assert_eq!(load("(let (((a :b false) '(1 :b))) a)"), "1:7: no value for keyword: :b");
}

#[test]
fn a_macros_nested_pattern_may_take_the_rest() {
    assert_eq!(load("(macro m ((key value...) body...) `(list ',key ',value ,@body)) (m (a b) 1 2)"), "(a (b) 1 2)");
    assert_eq!(load("(macro m ((a b)) a)\n(m (1 2 3))"), "2:1: does not match its pattern: (1 2 3)");
}

#[test]
fn a_pattern_binds_variables_closures_capture_and_set_changes() {
    let text = "(let (((a b) '(1 2))) (let ((f (fn () (set a (+ a b))))) (call f) (call f) a))";
    assert_eq!(load(text), "5");
}

#[test]
fn a_let_with_patterns_is_a_form_like_any_other() {
    assert_eq!(load("(list 1 (let (((a b) '(2 3)) (c 4)) (+ a b c)) 5)"), "(1 9 5)");
    assert_eq!(load("(let (((a) '(1))) (fn f () a)) (f)"), "1");
    let turns = DEPTH_LIMIT * 3;
    assert_eq!(
        load(&format!(
            "(fn f (x) (let (((n y...) x)) (if (= n 0) (first y) (f (cons (- n 1) y))))) (f '({turns} done))"
        )),
        "done"
    );
}

#[test]
fn a_pattern_taking_a_list_apart_costs_no_copy_of_its_tail() {
    let text = format!(
        "(fn build (n x) (if (= n 0) x (build (- n 1) (cons n x))))
        (fn sum (x total) (if (empty? x) total (let (((first others...) x)) (sum others (+ total first)))))
        (sum (build {LONG} ()) 0)"
    );
    assert_eq!(load(&text), digits(LONG * (LONG + 1) / 2));
}

#[test]
fn a_return_in_a_patterns_default_leaves_the_let() {
    let text = "(fn f (x) (list (block b (let (((a :k (return b 'left)) x)) (list a k)))))
        (list (f '(1)) (f '(1 :k 2)))";
    assert_eq!(load(text), "((left) ((1 2)))");
    assert_eq!(
        load("(fn f (x) (let (((a (b :c (return f (list a b)))) x)) c)) (list (f '(1 (2))) (f '(1 (2 :c 3))))"),
        "((1 2) 3)"
    );
    assert_eq!(load("(fn f (x :y false) (let (((:c (return f (list x y))) ())) c)) (list (f 1 :y 2))"), "((1 2))");
}

#[test]
fn a_closure_leaving_a_patterns_default_leaves_the_let() {
    let text = "(fn f (x) (list (block b (let (((a :k (call (fn () (return b 'left)))) x)) (list a k)))))
        (fn g (:y (f '(1))) y) (list (g) (g :y 2))";
    assert_eq!(load(text), "((left) 2)");
}

#[test]
fn a_malformed_pattern_is_refused() {
    assert_eq!(load("(let ((() 1)) 1)"), "1:7: not a name: ()");
    assert_eq!(load("(let (((a 1) 1)) 1)"), "1:8: not a name: 1");
    assert_eq!(load("(let (((a (b)...) 1)) 1)"), "1:8: malformed pattern");
    assert_eq!(load("(let (((a &rest b) 1)) 1)"), "1:8: not a name: &rest");
    assert_eq!(load("(let (((a... b) 1)) 1)"), "1:8: malformed pattern");
    assert_eq!(load("(let (((a . b) 1)) 1)"), "1:11: unreadable token: .");
    assert_eq!(load("(let (((:a) 1)) 1)"), "1:8: malformed pattern");
    assert_eq!(load("(let (((:a 1 b) 1)) 1)"), "1:8: malformed pattern");
    assert_eq!(load("(let (((a (b a)) 1)) 1)"), "1:11: named twice: a");
    assert_eq!(load("(let (((a &optional b) 1)) 1)"), "1:8: not a name: &optional");
}

#[test]
fn functions_take_patterns() {
    assert_eq!(load("(fn area ((w h)) (* w h)) (area '(3 4))"), "12");
    assert_eq!(load("(flet ((f ((a b) c) (list a b c))) (f '(1 2) 3))"), "(1 2 3)");
    assert_eq!(load("(call (fn ((a (b c...)) d) (list a b c d)) '(1 (2 3 4)) 5)"), "(1 2 (3 4) 5)");
    assert_eq!(load("(map (fn ((k v)) (list v k)) {a 1 b 2})"), "((1 a) (2 b))");
    assert_eq!(load("(filter (fn ((name age)) (> age 17)) '((bo 20) (al 5)))"), "((bo 20))");
    assert_eq!(load("(fn f ((a b) c...) (list a b c)) (f '(1 2) 3 4)"), "(1 2 (3 4))");
}

#[test]
fn an_argument_that_does_not_match_a_functions_pattern_is_an_error_at_the_call() {
    assert_eq!(load("(fn area ((w h)) (* w h))\n(area 5)"), "2:1: does not match its pattern: 5");
    assert_eq!(load("(fn area ((w h)) (* w h))\n(list (area '(1 2 3)))"), "2:7: does not match its pattern: (1 2 3)");
    assert_eq!(load("(fn f ((a)) a) (fn g () (f 1))\n(g)"), "1:25: does not match its pattern: 1");
    assert_eq!(load("(map (fn ((k v)) k) '(1))"), "1:1: does not match its pattern: 1");
    assert_eq!(load("(fn f ((a a)) a)"), "1:8: named twice: a");
    assert_eq!(load("(fn f (a (a)) a)"), "1:10: named twice: a");
}

#[test]
fn a_call_in_tail_position_to_a_function_with_a_pattern_costs_no_depth() {
    assert_eq!(
        load("(fn turn ((n total)) (if (= n 0) total (turn (list (- n 1) (+ n total))))) (turn '(1000 0))"),
        "500_500"
    );
}

#[test]
fn a_pattern_a_macro_nests_past_the_readers_limit_is_refused() {
    let text = "(fn nest (n x) (if (= n 0) x (nest (- n 1) (list x)))) (macro m () (list 'let (list (list (nest 1001 'a) 1)) 1))\n(m)";
    assert_eq!(load(text), "2:1: lists nested more than 1_000 deep");
}

#[test]
fn a_pattern_in_braces_a_macro_nests_past_the_readers_limit_is_refused() {
    let nest = "(fn nest (n x) (if (= n 0) x (nest (- n 1) (table :k x))))";
    let text = format!("{nest} (macro m () (list 'let (list (list (nest 1001 'a) 1)) 1))\n(m)");
    assert_eq!(load(&text), "2:1: lists nested more than 1_000 deep");
    let text = format!("{nest} (macro m () (list 'let (list (list (nest 990 'a) (nest 990 1))) 'a))\n(m)");
    assert_eq!(load(&text), "1");
}

#[test]
fn an_underscore_may_be_named_any_number_of_times_and_is_the_last_of_them() {
    assert_eq!(load("(let (((_ v) '(key value))) v)"), "value");
    assert_eq!(load("(let (((_ _ v (_ _)) '(1 2 3 (4 5)))) (list v _))"), "(3 5)");
    assert_eq!(load("(call (fn (_ a _) (list a _)) 1 2 3)"), "(2 3)");
    assert_eq!(load("(flet ((f (_ _ _...) _)) (f 1 2 3))"), "(3)");
    assert_eq!(load("(macro m ((_ a) _) a) (m (1 2) 3)"), "2");
    assert_eq!(load("(let ((_ 1) (_ (+ _ 1))) _)"), "2");
    assert_eq!(load("(let ((((_ a) (b _)) '((1 2) (3 4)))) (call (fn () (list a b _))))"), "(2 3 4)");
}

#[test]
fn a_pattern_in_brackets_takes_a_vector_apart() {
    for (form, shown) in [
        ("(let (([x y] [3 4])) (+ x y))", "7"),
        ("(let (([x rest...] (vector :uint8 1 2 3))) (list x rest))", "(1 [2 3])"),
        ("(let (((x [y z]) (list 1 [2 3]))) (list x y z))", "(1 2 3)"),
        ("(fn f ([x y] c) (list x y c)) (f [1.5 2.5] 3)", "(1.5 2.5 3)"),
        ("(map (fn ([x y]) (* x y)) '([1 2] [3 4]))", "(2 12)"),
        ("(let ((sum 0)) (for ([x y] '([1 2] [3 4])) (set sum (+ sum x y))) sum)", "10"),
        ("(let ((seen ())) (for (([x y] n) (zip '([1 2]) '(5))) (set seen (list x y n))) seen)", "(1 2 5)"),
        ("(macro m ([a b]) `(list ,a ,b)) (m [1 2])", "(1 2)"),
        ("(let (([all...] (vector :int64))) all)", "[]"),
        ("(let (((vector-of x y) [3 4])) y)", "1:7: does not match its pattern: [3 4]"),
        ("(macro m (p) `(let ((,p [3 4])) y)) (m [x y])", "4"),
        (
            "(let (([x more...] (fill :int32 20000 :with 5))) (list x (length more) (vector-type more)))",
            "(5 19_999 :int32)",
        ),
    ] {
        assert_eq!(load(form), shown, "{form}");
    }
    for (form, value) in [
        ("(let (([x y] [3 4 5])) x)", "[3 4 5]"),
        ("(let (([x y] [3])) x)", "[3]"),
        ("(let (([x y more...] [3])) x)", "[3]"),
        ("(let (([x y] '(3 4))) x)", "(3 4)"),
    ] {
        assert_eq!(load(form), format!("1:7: does not match its pattern: {value}"), "{form}");
    }
    assert_eq!(load("(for ([k v] {:a 1}) k)"), "1:6: does not match its pattern: (:a 1)");
    assert_eq!(load("(for ([x y] (zip '(1) '(2))) x)"), "1:6: does not match its pattern: (1 2)");
}

#[test]
fn a_pattern_in_parentheses_refuses_a_vector() {
    assert_eq!(load("(let (((x y) [3 4])) x)"), "1:7: does not match its pattern: [3 4]");
    assert_eq!(load("(let (((all...) (vector :int64))) all)"), "1:7: does not match its pattern: []");
    assert_eq!(load("(fn f ((x y)) x)\n(f [1 2])"), "2:1: does not match its pattern: [1 2]");
    assert_eq!(load("(macro m ((a b)) a) (m [1 2])"), "1:21: does not match its pattern: [1 2]");
}

#[test]
fn a_pattern_in_brackets_takes_patterns_and_no_keyword() {
    for (form, shown) in [
        ("(let (([x (y z)] [1 (2 3)])) (list x y z))", "(1 2 3)"),
        ("(let (([x [y z]] [1 [2 3]])) (list x y z))", "(1 2 3)"),
        ("(let (([{k v} [y] rest...] [{k 1} [2] 3 4])) (list v y rest))", "(1 2 [3 4])"),
        ("(let (([x (y z)] [1 2])) x)", "1:7: does not match its pattern: 2"),
        ("(fn f ([a [b c]]) (list a b c)) (f [1 [2 3]])", "(1 2 3)"),
    ] {
        assert_eq!(load(form), shown, "{form}");
    }
    for form in ["(let (([x :y 1] [1 2])) x)", "(let (([:uint8 x] [1 2])) x)"] {
        assert_eq!(load(form), "1:8: malformed pattern", "{form}");
    }
    assert_eq!(load("(let (([x 1] [1 2])) x)"), "1:8: not a name: 1");
}

#[test]
fn a_pattern_in_braces_takes_a_table_apart_by_key() {
    for (form, shown) in [
        ("(let (({:a a :c c} {:a 1 :b 2 :c 3})) (list a c))", "(1 3)"),
        ("(let (({:c c :a a} {:a 1 :c 3})) (list a c))", "(1 3)"),
        ("(let (({name n \"k\" v 2 w} {name \"elf\" \"k\" 1 2 3})) (list n v w))", "(\"elf\" 1 3)"),
        (
            "(let (({:pos [x y] :stats {:hp hp} :tags (t more...)} {:pos [1 2] :stats {:hp 9} :tags '(a b c)})) (list x y hp t more))",
            "(1 2 9 a (b c))",
        ),
        ("(fn f ({:x x} {:y y}) (+ x y)) (f {:x 1} {:y 2})", "3"),
        (
            "(let ((seen ())) (for ((k {:hp hp}) {orc {:hp 3} elf {:hp 4}}) (set seen (cons (list k hp) seen))) seen)",
            "((elf 4) (orc 3))",
        ),
        ("(macro m ({:a a}) a) (m {:a 7})", "7"),
        ("(let (({:a _ :b _} {:a 1 :b 2})) _)", "2"),
    ] {
        assert_eq!(load(form), shown, "{form}");
    }
    for (form, value) in [("{:a a :d d} {:a 1}", "{:a 1}"), ("{:a a} '(:a 1)", "(:a 1)"), ("{:a a} 5", "5")] {
        assert_eq!(load(&format!("(let (({form})) a)")), format!("1:7: does not match its pattern: {value}"), "{form}");
    }
    assert_eq!(load("(fn f ({:a a}) a)\n(f {:b 1})"), "2:1: does not match its pattern: {:b 1}");
}

#[test]
fn a_pattern_in_braces_holds_a_name_or_a_pattern_under_each_key() {
    assert_eq!(load("(let (({} {:a 1})) 1)"), "1:7: malformed pattern");
    assert_eq!(load("(let (({:a 1} {:a 1})) 1)"), "1:7: not a name: 1");
    assert_eq!(load("(let (({:a a :b a} {:a 1 :b 2})) a)"), "1:7: named twice: a");
}
