use super::{interpreter, load};
use crate::ErrorKind;

#[test]
fn a_declared_local_is_checked_wherever_a_value_takes_it() {
    let bound = "(fn f (v) (declare (n :int)) (let ((n v)) n))";
    assert_eq!(load(&format!("{bound} (f 1)")), "1");
    assert_eq!(load(&format!("{bound}\n(f 'a)")), "1:36: not of type :int: a, in variable n");
    let walked = "(fn g (xs) (declare (x :int)) (for (x xs) x) 'done)";
    assert_eq!(load(&format!("{walked} (g '(1 2))")), "done");
    assert_eq!(load(&format!("{walked}\n(g '(1 a))")), "1:36: not of type :int: a, in variable x");
    let taken = "(fn h (p) (declare (a b :int)) (let (((a b) p)) (+ a b)))";
    assert_eq!(load(&format!("{taken} (h '(1 2))")), "3");
    assert_eq!(load(&format!("{taken}\n(h '(1 x))")), "1:38: not of type :int: x, in variable b");
    let set = "(fn k () (declare (n :int)) (let ((n 1)) (set n 2) (set n 1.5)))";
    assert_eq!(load(&format!("{set}\n(k)")), "1:52: not of type :int: 1.5, in variable n");
    let error = interpreter().load(&format!("{bound} (f 'a)")).expect_err("a symbol is no integer");
    assert_eq!(error.kind(), ErrorKind::Type);
}

#[test]
fn a_declared_type_covers_each_binding_of_the_name_in_the_body_and_its_defers_and_none_in_nested_functions() {
    assert_eq!(
        load("(fn f () (declare (x :int)) (let ((x 1)) (let ((x 'a)) x)))\n(f)"),
        "1:48: not of type :int: a, in variable x"
    );
    assert_eq!(
        load("(fn f () (declare (x :int)) (defer (let ((x 'a)) x)) (let ((x 1)) x))\n(f)"),
        "1:42: not of type :int: a, in variable x"
    );
    let nested =
        "(fn f () (declare (x :int)) (let ((x 1)) (list (call (fn (x) x) 'a) (flet ((g () (let ((x 'b)) x))) (g)))))";
    assert_eq!(load(&format!("{nested} (f)")), "(a b)");
}

#[test]
fn a_result_is_checked_at_the_last_form_against_a_width_or_a_group() {
    let last = "(fn f (x) (declare :result :int) (let ((y x)) (if y 'a (list y))))";
    assert_eq!(load(&format!("{last}\n(f false)")), "1:34: not of type :int: (false), in result of f");
    assert_eq!(
        load("(fn f () (declare :result :uint8) (+ 299 1))\n(f)"),
        "1:35: not of type :uint8: 300, in result of f"
    );
    assert_eq!(load("(fn f (x) (declare :result :number) (if x 1 2.5)) (list (f true) (f false))"), "(1 2.5)");
}

#[test]
fn every_way_a_declaring_function_returns_checks_its_result_at_the_return_or_last_form() {
    let ends = [
        ("(return f 'a)", 33),
        ("(return f (if true 'a 1)) 2", 33),
        ("(return f (case 1 (1 'a))) 2", 33),
        ("(block b (return b (if true 'a 1)))", 42),
        ("(try (return f 'a) (fn (e k) 1)) 2", 38),
        ("(try (call (fn () (return f 'a))) (fn (e k) 1)) 2", 51),
        ("(try (let (((x :k (return f 'a)) '(1))) x) (fn (e k) 1)) 2", 51),
        ("(block b (try (return b 'a) (fn (e k) 1)))", 33),
        ("(block b (try (call (fn () (return b 'a))) (fn (e k) 1)))", 33),
        ("(try (block b (begin (defer 1) (return b 'a))) (fn (e k) 1))", 33),
        ("(+ 1 (return f 'a))", 38),
        ("`(1 ,(return f 'a))", 38),
        ("(block b `(1 ,(return b 'a)))", 33),
        ("(map (fn (x) (return f 'a)) '(1)) 1", 46),
        ("(defer 1) (return f 'a)", 43),
        ("(block b (return b 'a))", 42),
        ("(block b (+ 1 (return b 'a)))", 47),
        ("(block b (call (fn () (return b 'a))))", 33),
        ("(block b (defer 1) (return b 'a))", 33),
        ("(if true (block b (return b 'a)) 1)", 51),
        ("(if false 1 (block b (return b 'a)))", 54),
        ("(case 1 (1 (block b (return b 'a))))", 53),
        ("(let ((x 1)) (block b (return b 'a)))", 55),
        ("(flet ((g () 1)) (block b (return b 'a)))", 59),
        ("(begin (block b (return b 'a)))", 49),
        ("(try (block b (return b 'a)) (fn (e k) 1))", 33),
        ("(try (error \"x\") (fn (e k) 'a))", 33),
        ("(typecase 1 (:int (block b (return b 'a))))", 60),
        ("(and true (block b (return b 'a)))", 52),
        ("(or false (block b (return b 'a)))", 52),
        ("(if true 'a 1)", 33),
        ("(case 1 (1 'a))", 33),
        ("(let ((x 'a)) x)", 33),
        ("(flet ((g () 1)) 'a)", 33),
        ("(block b 'a)", 33),
        ("(begin 'a)", 33),
        ("(try 'a (fn (e k) 1))", 33),
    ];
    for (body, column) in ends {
        let text = format!("(fn f () (declare :result :int) {body})\n(f)");
        assert_eq!(load(&text), format!("1:{column}: not of type :int: a, in result of f"), "{body}");
    }
}

#[test]
fn a_result_error_names_an_anonymous_function_as_a_backtrace_does() {
    assert_eq!(load("(call (fn () (declare :result :int) 'a))"), "1:37: not of type :int: a, in result of fn");
    assert_eq!(
        load("(fn spin () (call (fn () (declare :result :int) 'a)))\n(spin)"),
        "1:49: not of type :int: a, in result of fn in spin"
    );
}

#[test]
fn the_bodies_of_fn_method_flet_and_test_take_a_declare_form() {
    assert_eq!(
        load("(method m ([a :int]) (declare :result :int) (* a 1.5))\n(m 2)"),
        "1:45: not of type :int: 3.0, in result of m"
    );
    assert_eq!(load("(flet ((g () (declare :result :int) 'a)) (g))"), "1:37: not of type :int: a, in result of g");
    assert_eq!(load("(test t (declare (x :int)) (let ((x 'a)) x))\n(t)"), "1:34: not of type :int: a, in variable x");
}

#[test]
fn a_declare_form_anywhere_but_the_start_of_such_a_body_is_misplaced() {
    let misplaced = [
        ("(macro m () (declare :result :int) 1)", "1:13"),
        ("(fn f () (defer (declare :result :int)) 1)", "1:17"),
        ("(fn f () 1 (declare :result :int))", "1:12"),
        ("(fn f () (let ((x 1)) (declare (x :int)) x))", "1:23"),
        ("(fn f () (begin (declare :result :int) 1))", "1:17"),
        ("(declare :result :int)", "1:1"),
    ];
    for (text, at) in misplaced {
        assert_eq!(load(text), format!("{at}: misplaced declare"), "{text}");
    }
    let error = interpreter().load("(declare :result :int)").expect_err("a declare form stands in a body");
    assert_eq!(error.kind(), ErrorKind::Form);
}

#[test]
fn a_macro_call_at_the_start_of_a_body_expanding_to_a_declare_form_declares_and_expands_once() {
    let macros = "(macro typing () '(declare :result :int)) (macro more () '(typing))";
    assert_eq!(load(&format!("{macros}\n(fn f () (typing) 'a) (f)")), "2:19: not of type :int: a, in result of f");
    assert_eq!(load(&format!("{macros}\n(fn f () (more) 'a) (f)")), "2:17: not of type :int: a, in result of f");
    let counted = "(let ((count 0)) (fn bump () (set count (+ count 1))) (fn counted () count))";
    let once = format!("{counted} (macro m () (bump) ''done) (fn f () (m)) (list (f) (counted))");
    assert_eq!(load(&once), "(done 1)");
}

#[test]
fn a_declare_form_naming_a_parameter_a_name_never_bound_or_a_name_twice_is_refused_at_load() {
    let refused = [
        ("(fn f (x) (declare (x :int)) x)", "1:11: typed in its parameter list: x"),
        ("(fn f (:k 1) (declare (k :int)) k)", "1:14: typed in its parameter list: k"),
        ("(fn f (r...) (declare (r :list)) r)", "1:14: typed in its parameter list: r"),
        ("(fn f ((a b)) (declare (b :int)) a)", "1:15: typed in its parameter list: b"),
        ("(method m ([a :int]) (declare (a :int)) a)", "1:22: typed in its parameter list: a"),
        ("(fn f () (declare (x :int)) 1)", "1:10: not a local: x"),
        ("(fn f () (declare (x :int)) (call (fn (x) x) 1))", "1:10: not a local: x"),
        ("(fn f () (declare (x y :int) (x :float)) (let ((x 1) (y 2)) x))", "1:10: named twice: x"),
    ];
    for (text, error) in refused {
        assert_eq!(load(text), error, "{text}");
        assert_eq!(interpreter().load(text).expect_err(text).kind(), ErrorKind::Form, "{text}");
    }
}

#[test]
fn a_declare_form_holds_its_groups_then_each_option_once() {
    let malformed = [
        "(declare)",
        "(declare :result :int (x :int))",
        "(declare :result :int :result :int)",
        "(declare :inline true :inline false)",
        "(declare :debug true :debug true)",
        "(declare :inline 1)",
        "(declare :debug :full)",
        "(declare :speed 3)",
        "(declare :result)",
        "(declare (x))",
        "(declare (x :int) 1)",
    ];
    for declared in malformed {
        assert_eq!(load(&format!("(fn f () {declared} (let ((x 1)) x))")), "1:10: malformed declare", "{declared}");
    }
    assert_eq!(load("(fn f () (declare (:x :int)) 1)"), "1:10: not a name: :x");
    assert_eq!(load("(fn f () (declare :result :int))"), "1:1: malformed fn");
    let accepted = "(fn f () (declare (x :int) :result :int :inline false :debug true) (let ((x 1)) x)) (f)";
    assert_eq!(load(accepted), "1");
}

#[test]
fn a_declared_type_is_any_type_type_takes_looked_up_at_load() {
    assert_eq!(load("(record p x) (fn f () (declare (q p)) (let ((q (p :x 1))) 'held)) (f)"), "held");
    assert_eq!(load("(fn f () (declare (q p)) (let ((q 1)) q))\n(record p x)"), "1:10: not a type: p");
    let error = interpreter().load("(fn f () (declare :result nope) 1)").expect_err("nope names no type");
    assert_eq!(error.kind(), ErrorKind::Definition);
}

#[test]
fn a_tail_call_stays_one_and_its_frame_checks_each_result_type_it_took_innermost_first() {
    assert_eq!(load("(fn f (n) (declare :result :int) (if (= n 0) 1 (f (- n 1)))) (f 1000)"), "1");
    let away = "(fn g (n) (if (= n 0) 'done (g (- n 1))))\n(fn f () (declare :result :int) (g 1000))";
    assert_eq!(load(&format!("{away}\n(f)")), "2:33: not of type :int: done, in result of f");
    let chain = |value: &str| {
        let h = format!("(fn h () {value})");
        load(&format!("{h}\n(fn g () (declare :result :number) (h))\n(fn f () (declare :result :int) (g))\n(f)"))
    };
    assert_eq!(chain("'x"), "2:36: not of type :number: x, in result of g");
    assert_eq!(chain("1.5"), "3:33: not of type :int: 1.5, in result of f");
    assert_eq!(chain("1"), "1");
}
