use std::rc::Rc;

use super::{LONG, interpreter, load, loaded_in_turn};
use crate::Value;

const POINT: &str = "(record point x (y :default (* 2 x)))\n";

fn each(cases: &[(&str, &str)]) {
    for (form, shown) in cases {
        assert_eq!(load(&format!("{POINT}{form}")), *shown, "{form}");
    }
}

#[test]
fn a_record_is_made_by_keywords() {
    each(&[
        ("(point :x 3 :y 4)", "#<point x 3 y 4>"),
        ("(point :y 4 :x 3)", "#<point x 3 y 4>"),
        ("(point :x 3)", "#<point x 3 y 6>"),
        ("(call '#point :x 1 :y 'a)", "#<point x 1 y a>"),
        ("(point '(:x 1)...)", "#<point x 1 y 2>"),
        ("(point :y 4)", "2:1: not given: :x"),
        ("(list\n  (point))", "3:3: not given: :x"),
        ("(fn f () (point))\n(list\n  (f))", "2:10: not given: :x"),
        ("(call '#point)", "2:1: not given: :x"),
        ("(point :x 1 :z 2)", "2:1: unknown keyword: :z"),
        ("(point :x 1 :x 2)", "2:1: given twice: :x"),
        ("(point :x)", "2:1: no value for keyword: :x"),
        ("(point 1 2)", "2:1: not a keyword: 1"),
        ("(point :x 'a)", "1:29: not a number: a"),
    ]);
}

#[test]
fn a_definition_gives_its_full_name_and_names_its_fields() {
    for (form, shown) in [
        ("(record point x y)", "#user/point"),
        ("(record #point (x) (y :default 1))", "#user/point"),
        ("(record unit) (list (unit) (= (unit) (unit)) (keys (unit)))", "(#<unit> true ())"),
        ("(record list (parts :default (#/list 1))) (list)", "#<list parts (1)>"),
        ("(record a (default :default 1)) (a)", "#<a default 1>"),
        ("(record a (f :default (fn (x) (+ x 1)))) (call (get (a) 'f) 4)", "5"),
        ("(macro defined (name) `(record ,name x (y :default 1))) (defined q) (q :x 2)", "#<q x 2 y 1>"),
        (
            "(let ((n 0)) (fn next () (set n (+ n 1)))) (record a (n :default (next))) (list (a) (a))",
            "(#<a n 1> #<a n 2>)",
        ),
        (
            "(expand-all '(record p (x :default (inc y)) (z) w (v :t :default (dec y))))",
            "(record p (x :default (set y (+ y 1))) (z) w (v :t :default (set y (- y 1))))",
        ),
    ] {
        assert_eq!(load(form), shown, "{form}");
    }
}

#[test]
fn a_malformed_definition_is_refused() {
    for (form, error) in [
        ("(record)", "1:1: malformed record"),
        ("(record a ())", "1:1: not a name: ()"),
        ("(record a\n  (b :default))", "2:3: malformed record"),
        ("(record a\n  (b 1 2))", "2:3: malformed record"),
        ("(record a (b :default 1 2))", "1:11: malformed record"),
        ("(record a [b])", "1:11: malformed record"),
        ("(record a b b)", "1:1: named twice: b"),
        ("(record a _)", "1:1: not a name: _"),
        ("(record a :b)", "1:1: not a name: :b"),
        ("(record a b...)", "1:1: not a name: ..."),
        ("(record a #b)", "1:1: a field can't take a full name: #user/b"),
        ("(record a &b)", "1:1: not a name: &b"),
        ("(record 5 a)", "1:1: not a name: 5"),
        ("(record if a)", "1:1: reserved name: if, write #if to define your own"),
        ("(fn record () 1)", "1:1: reserved name: record, write #record to define your own"),
        ("(let () (record a b))", "1:9: misplaced record"),
        ("(fn f () (record a b))", "1:10: misplaced record"),
        ("(record a b) (fn a () 1)", "1:14: defined twice: a"),
        ("(record a b) (record a b)", "1:14: defined twice: a"),
        ("(list 1) (record list a)", "1:10: already used as core's: list, write #/list there"),
    ] {
        assert_eq!(load(form), error, "{form}");
    }
}

#[test]
fn a_record_is_read_by_its_fields_names() {
    each(&[
        ("(get (point :x 3) 'y)", "6"),
        ("(get-each (point :x 3) 'y 'x)", "(6 3)"),
        (
            "(let ((p (point :x 3))) (list (has-key? p 'x) (has-key? p 'z) (has-key? p :x) (has-key? p '(x))))",
            "(true false false false)",
        ),
        ("(let ((p (point :x 3))) (list (pairs p) (keys p) (values p)))", "(((x 3) (y 6)) (x y) (3 6))"),
        ("(table (chain (pairs (point :x 3)))...)", "{x 3 y 6}"),
        ("(get (point :x 3) 'z)", "2:1: no such key: z"),
        ("(get (point :x 3) :x)", "2:1: no such key: :x"),
        ("(get-each (point :x 3) 'x 'z)", "2:1: no such key: z"),
    ]);
}

#[test]
fn put_gives_a_record_with_a_value_in_a_field() {
    each(&[
        ("(put (point :x 3) 'y \"a\")", "#<point x 3 y \"a\">"),
        ("(let ((p (point :x 3)) (q (put p 'x 1))) (list p q))", "(#<point x 3 y 6> #<point x 1 y 6>)"),
        ("(var p (point :x 3)) (var q p) (set p (put p 'x 1)) (list p q)", "(#<point x 1 y 6> #<point x 3 y 6>)"),
        ("(let ((p (point :x 3))) (set p (put p 'x p)) p)", "#<point x #<point x 3 y 6> y 6>"),
        ("(put (point :x 3) 'z 1)", "2:1: no such key: z"),
        ("(put (point :x 3) :x 1)", "2:1: no such key: :x"),
    ]);
}

#[test]
fn put_writes_over_a_record_nothing_else_holds() {
    let mut interpreter = interpreter();
    let place = |value: Value| match value {
        Value::Record(record) => Rc::as_ptr(&record),
        _ => panic!("a record"),
    };
    let first = place(interpreter.load("(record point x y) (var p (point :x 1 :y 2)) p").unwrap());
    let next = place(interpreter.load("(for (i 5) (set p (put p 'x i))) p").unwrap());
    assert_eq!(first, next);
}

#[test]
fn records_are_equal_when_their_types_and_fields_are() {
    each(&[
        ("(list (= (point :x 1) (point :x 1.0)) (= (point :x 1) (point :x 1 :y 3)))", "(true false)"),
        (
            "(let ((p (point :x 1 :y 2))) (list (= p {x 1 y 2}) (= p '(x 1 y 2)) (= p '(1 2)) (= p 'point)))",
            "(false false false false)",
        ),
        ("(record other x y) (= (point :x 1 :y 2) (other :x 1 :y 2))", "false"),
        ("(= (point :x '(1 {a 2}) :y 1) (point :x '(1 {a 2.0}) :y 1))", "true"),
        (
            "(distinct (list (point :x 1) (point :x 1.0) (point :x 2) {x 1 y 2}))",
            "(#<point x 1 y 2> #<point x 2 y 4> {x 1 y 2})",
        ),
        (
            "(list (position (is (point :x 2)) (list 1 (point :x 2))) (has? (list (point :x 1)) (point :x 1)))",
            "(1 true)",
        ),
    ]);
}

#[test]
fn a_type_is_its_name_and_its_fields() {
    let twice =
        |second: &str, form: &str| loaded_in_turn(&["(record point x y) (var p (point :x 1 :y 2))", second, form]);
    assert_eq!(twice("(record point x (y :default 2))", "(= p (point :x 1))"), "true");
    assert_eq!(twice("(record point y x)", "(= p (point :x 1 :y 2))"), "false");
    assert_eq!(
        twice("(record point x z)", "(list p (get p 'y) (= (type p) (type (point :x 1 :z 2))))"),
        "(#<point x 1 y 2> 2 true)"
    );
    assert_eq!(twice("(fn point (x) (put p 'x x))", "(point 5)"), "#<point x 5 y 2>");
}

#[test]
fn type_gives_a_records_full_name() {
    each(&[
        ("(type (point :x 1))", "#user/point"),
        ("(= (type (point :x 1)) '#point)", "true"),
        ("(map (fn (x) (case (type x) (#point 'point) (int 'int))) (list 1 (point :x 1)))", "(int point)"),
        (
            "(list (list? (point :x 1)) (table? (point :x 1)) (fn? (point :x 1)) (alist? (point :x 1)))",
            "(false false false false)",
        ),
    ]);
}

#[test]
fn nothing_else_goes_into_a_record() {
    each(&[
        (
            "(for (x (point :x 1)) x)",
            "2:6: not a list, a vector, a table, a string, an integer or a generator: #<point x 1 y 2>",
        ),
        (
            "(map 'identity (point :x 1))",
            "2:1: not a list, a vector, a table, a string, an integer or a generator: #<point x 1 y 2>",
        ),
        ("(let (((x y) (point :x 1))) x)", "2:7: does not match its pattern: #<point x 1 y 2>"),
        ("(list (point :x 1)...)", "2:1: not a list or a vector: #<point x 1 y 2>"),
        ("(with {x 2} (point :x 1))", "2:1: not a table: #<point x 1 y 2>"),
        ("(without (point :x 1) 'x)", "2:1: not a list or a table: #<point x 1 y 2>"),
        ("(only (point :x 1) 'x)", "2:1: not a list or a table: #<point x 1 y 2>"),
        ("(has? (point :x 1) 1)", "2:1: not a list, a vector or a table: #<point x 1 y 2>"),
        ("(length (point :x 1))", "2:1: not a list, a vector, a table or a string: #<point x 1 y 2>"),
        ("(empty? (point :x 1))", "2:1: not a list, a vector, a table or a string: #<point x 1 y 2>"),
        ("(table (point :x 1) 2)", "2:1: not a key: #<point x 1 y 2>"),
        ("(sort (list (point :x 1) (point :x 2)))", "2:1: can't be ordered: #<point x 1 y 2>"),
        ("(+ (point :x 1) 1)", "2:1: not a number: #<point x 1 y 2>"),
    ]);
}

#[test]
fn a_record_stands_in_no_code() {
    each(&[
        ("(macro m () (point :x 1))\n(m)", "3:1: record in code: #<point x 1 y 2>"),
        ("(macro m () (list 'quote (list 1 {a 2} (point :x 1))))\n(m)", "3:1: record in code: #<point x 1 y 2>"),
        ("(macro m () (list 'quote (table 'a (point :x 1))))\n(m)", "3:1: record in code: #<point x 1 y 2>"),
    ]);
}

#[test]
fn a_record_prints_its_types_plain_name_and_its_fields() {
    each(&[
        (
            "(list {a (point :x 1000 :y '(\"a\" b))} (point :x ()  :y (point :x 1)))",
            "({a #<point x 1_000 y (\"a\" b)>} #<point x () y #<point x 1 y 2>>)",
        ),
        ("(string (point :x 1000 :y 'a) 1)", "\"#<point x 1000 y a>1\""),
    ]);
}

#[test]
fn records_held_deep_in_each_other_are_compared_printed_and_freed() {
    let deep = format!("(record r inner) (fn deep () (let ((r ())) (for (i {LONG}) (set r (r :inner r))) r))");
    let calls = "(let ((a (deep)) (b (deep))) (list (= a b) (length (string a)) (length (distinct (list a b)))))";
    assert_eq!(load(&format!("{deep} {calls}")), "(true 220_002 1)");
}

#[test]
fn a_cycle_through_a_record_is_freed_when_its_call_returns() {
    let mut interpreter = interpreter();
    let Ok(Value::Function(held)) = interpreter.load("(var held (fn () 1)) held") else { panic!("a function") };
    interpreter.load("(record r f g) (let ((kept held) (a 1)) (set a (r :f 1 :g (fn () a))) 1)").unwrap();
    assert_eq!(Rc::strong_count(&held), 2);
}

#[test]
fn with_gives_a_record_with_a_tables_values_in_its_fields() {
    each(&[
        ("(with (point :x 3) {y 1 x 2})", "#<point x 2 y 1>"),
        ("(with (point :x 3) {y 1} {y 2 x 5} {})", "#<point x 5 y 2>"),
        ("(list (with (point :x 3)) (with (point :x 3) {}))", "(#<point x 3 y 6> #<point x 3 y 6>)"),
        ("(let ((p (point :x 3)) (q (with p {x 1}))) (list p q))", "(#<point x 3 y 6> #<point x 1 y 6>)"),
        ("(with (point :x 3) {x 1 z 2})", "2:1: no such key: z"),
        ("(with (point :x 3) {:x 1})", "2:1: no such key: :x"),
        ("(with (point :x 3) '(x 1))", "2:1: not a table: (x 1)"),
        ("(with (point :x 3) (point :x 1))", "2:1: not a table: #<point x 1 y 2>"),
    ]);
}

#[test]
fn an_error_of_with_leaves_a_record_as_it_was() {
    let mut interpreter = interpreter();
    interpreter.load(&format!("{POINT}(var p (point :x 3))")).unwrap();
    assert!(interpreter.load("(set p (with p {x 1} {z 2}))").is_err());
    assert_eq!(interpreter.load("p").unwrap().to_string(), "#<point x 3 y 6>");
}
