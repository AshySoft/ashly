use std::rc::Rc;

use super::{LONG, interpreter, load};
use crate::Value;

const BOB: &str = "(record hand (fingers :uint8) (grip :float64 :default 0))
(record arm (length :float64) (hand hand) (marks (vector :int16 m0 m1) :default [0 0]))
(record person name (arms (vector arm left right)) (kept :default {a (list 1 {b 2})}))
(fn ar (n) (arm :length n :hand (hand :fingers n)))
(const bob (person :name {x (ar 9)} :left (ar 1) :right (ar 2)))\n";
const TABLE: &str = "{a {b {c 1}} v [1 2 3] l '(k {x 1} k 5) p '(((1) {y 2})) bob bob 0 (vector '#arm (list (ar 3)))}";

fn each(cases: &[(&str, &str)]) {
    for (form, shown) in cases {
        assert_eq!(load(&format!("{BOB}(const t {TABLE})\n{form}")), *shown, "{form}");
    }
}

#[test]
fn get_with_several_keys_goes_on_from_each_value() {
    each(&[
        (
            "(list (get t 'a 'b 'c) (get t 'v 1) (get t 'l 'k 'x) (get t 'p '(1) 'y) (get t 'bob :name 'x :length))",
            "(1 2 1 2 9.0)",
        ),
        (
            "(list (get bob :left :hand :fingers) (get bob :arms 1 :hand) (get t 0 0 :m1))",
            "(1 #[user/hand :fingers 2 :grip 0.0] 0)",
        ),
        ("(let ((way '(bob :right :length))) (list (get t way...) (get t 'bob (rest way)...)))", "(2.0 2.0)"),
        ("(map (fn (side) (get bob side :length)) '(:left :right))", "(1.0 2.0)"),
        ("(get (get bob :left) :hand :fingers)", "1"),
        ("(get (get bob :arms 0) :hand :fingers)", "1"),
        ("(get t 'a 'z 'c)", "7:1: no such key: z"),
        ("(get t 'a 'b 'c 'd)", "7:1: not of type :sequence, :table or a record: 1"),
        ("(get t 'v 3)", "7:1: no such element: 3"),
        ("(get bob :arms 2 :hand)", "7:1: no such element: 2"),
        ("(get bob :arms 'x)", "7:1: not of type :int: x"),
        ("(get t ()...)", "7:1: wrong number of arguments: get"),
    ]);
}

#[test]
fn has_key_with_several_keys_tells_whether_get_would_find_the_last() {
    each(&[
        (
            "(list (has-key? t 'a 'b 'c) (has-key? t 'a 'b 'z) (has-key? t 'a 'z 'c) (has-key? t 'z 'b 'c))",
            "(true false false false)",
        ),
        (
            "(list (has-key? bob :left :hand :grip) (has-key? bob :left :hand 'x) (has-key? bob :arms 1) (has-key? bob :arms 2 :hand))",
            "(true false true false)",
        ),
        ("(has-key? t 'a 'b 'c 'd)", "7:1: not of type :sequence, :table or a record: 1"),
        ("(has-key? t)", "7:1: wrong number of arguments: has-key?"),
    ]);
}

#[test]
fn put_with_several_keys_changes_what_they_lead_to() {
    each(&[
        (
            "(list (put {a {b 1}} 'a 'b 2) (put {a {b 1}} 'a 'c 2) (put {a [1 2]} 'a 1 9) (put '(a {b 1}) 'a 'b 2))",
            "({a {b 2}} {a {b 1 c 2}} {a [1 9]} (a {b 2}))",
        ),
        (
            "(list (get (put bob :left :hand :fingers 4) :left :hand) (get bob :left :hand :fingers))",
            "(#[user/hand :fingers 4 :grip 0.0] 1)",
        ),
        ("(get (put bob :arms 1 :marks 0 7) :right :marks)", "[:int16 7 0]"),
        ("(get (put bob :arms 1 :m1 7) :right :marks)", "[:int16 0 7]"),
        ("(get (put bob :arms 0 (vector '#arm (list (ar 7) (ar 8)))) :right :length)", "8.0"),
        ("(get (put bob :left :marks [5 6]) :left :m1)", "6"),
        (
            "(get (put t 0 0 :hand :grip 2) 0)",
            "[#user/arm #[:length 3.0 :hand #[user/hand :fingers 3 :grip 2.0] :marks [:int16 0 0]]]",
        ),
        ("(get (put t 'bob :name 'x :hand (hand :fingers 5)) 'bob :name 'x :hand :fingers)", "5"),
        ("(get (put t 'l 'k 'x 2) 'l)", "(k {x 2})"),
        ("(get (put t 'p '(1) 'y 3) 'p)", "(((1) {y 3}))"),
        ("(let ((way '(a b c))) (get (put t way... 5) 'a))", "{b {c 5}}"),
    ]);
}

#[test]
fn an_error_of_put_with_several_keys_leaves_everything_as_it_was() {
    for (form, error) in [
        ("(put t 'a 'z 'c 1)", "no such key: z"),
        ("(put t 'a 'b 'c 'd 1)", "not of type :sequence, :table or a record: 1"),
        ("(put t 'v 3 1)", "no such element: 3"),
        ("(put t 'v 0 'a)", "not of type :number: a"),
        ("(put t 'bob :left :hand :fingers 300)", "out of range for uint8: 300"),
        ("(put t 'bob :left :hand 'x 3)", "no such key: x"),
        ("(put t 'bob :left :hand :fingers 'x 3)", "not of type :sequence, :table or a record: 1"),
        ("(put t 'bob :arms 2 :length 3)", "no such element: 2"),
        ("(put t 'bob :left 5)", "not of type #user/arm: 5"),
        ("(put t 0 0 :length 'a)", "not of type :number: a"),
        ("(put t 'l 'k '(b) 'x)", "not a key: (b)"),
    ] {
        let mut interpreter = interpreter();
        interpreter.load(&format!("{BOB}(let ((t {TABLE}))\n(fn change () (set t {form}))\n(fn held () t))")).unwrap();
        let before = interpreter.load("(held)").unwrap().to_string();
        let shown = interpreter.load("(change)").map_err(|error| error.to_string());
        assert_eq!(shown.err(), Some(format!("7:22: {error}")), "{form}");
        assert_eq!(interpreter.load("(held)").unwrap().to_string(), before, "{form}");
    }
    each(&[
        ("(put '(a {x 1} b) 'a 'x 2)", "7:1: no value for key: b"),
        ("(put t 'a)", "7:1: wrong number of arguments: put"),
        ("(put t ()... 1)", "7:1: wrong number of arguments: put"),
    ]);
}

fn address(value: &Value) -> *const () {
    match value {
        Value::Table(table) => Rc::as_ptr(table).cast(),
        Value::Record(record) => Rc::as_ptr(record).cast(),
        _ => panic!("a table or a record"),
    }
}

#[test]
fn put_with_several_keys_writes_over_what_nothing_else_holds() {
    let mut interpreter = interpreter();
    interpreter.load(BOB).unwrap();
    let w = "(table 'in (table 'x 1) 'r (person :name (table 'y 1) :left (ar 1) :right (ar 2)))";
    let change = "(set w (put w 'in 'x i)) (set w (put w 'r :name 'y i)) (set w (put w 'r :left :m0 i))";
    interpreter.load(&format!("(let ((w {w})) (fn change (i) {change}) (fn held () w))")).unwrap();
    let mut places = |form: &str| {
        interpreter.load(form).unwrap();
        ["(held)", "(get (held) 'in)", "(get (held) 'r)", "(get (held) 'r :name)"]
            .map(|form| address(interpreter.load(form).unwrap().value()))
    };
    let first = places("1");
    let next = places("(for (i 9) (change i))");
    assert_eq!(first, next);
    let kept = interpreter.load("(const k (get (held) 'in)) (change 42) (list k (get (held) 'in))").unwrap();
    assert_eq!(kept.to_string(), "({x 8} {x 42})");
}

fn goes_deep(made: &str) {
    let text = format!(
        "(const d (let ((d {{x 1}})) (for (i {LONG}) (set d {made})) d)) (const way (collect (take (repeat 'x) {LONG})))
        (const e (put d way... 'x 2))
        (list (get d way... 'x) (get e way... 'x) (has-key? e way... 'y) (= d (put e way... 'x 1)))"
    );
    assert_eq!(load(&text), "(1 2 false true)");
}

#[test]
fn a_path_may_be_as_long_as_tables_are_deep() {
    goes_deep("{x d}");
}

#[test]
fn a_path_may_be_as_long_as_lists_are_deep() {
    goes_deep("(list 'x d)");
}
