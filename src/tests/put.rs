use std::rc::Rc;

use super::{interpreter, load, loaded_in_turn, shown};
use crate::{HostValue, Value};

fn each(cases: &[(&str, &str)]) {
    for (form, shown) in cases {
        assert_eq!(load(form), *shown, "{form}");
    }
}

#[test]
fn put_gives_a_vector_with_a_number_at_a_position() {
    each(&[
        (
            "(list (put [1 2 3] 0 9) (put [1 2 3] 2 -1) (put (vector :uint8 1) 0 255) (put [1.5] 0 2))",
            "([9 2 3] [1 2 -1] [255] [2.0])",
        ),
        ("(put [1 2] 2 5)", "1:1: no such element: 2"),
        ("(put [1 2] -1 5)", "1:1: no such element: -1"),
        ("(put [1 2] 'a 5)", "1:1: not of type :int: a"),
        ("(put [1 2] 0 'a)", "1:1: not of type :number: a"),
        ("(put [1 2] 0 2.5)", "1:1: not of type :int: 2.5"),
        ("(put (vector :uint8 1) 0 300)", "1:1: out of range for uint8: 300"),
        ("(put (vector :int64) 0 1)", "1:1: no such element: 0"),
    ]);
}

#[test]
fn put_gives_a_table_with_a_value_under_a_key() {
    each(&[
        ("(list (put {a 1} 'b 2) (put {a 1 b 2} 'a 3) (put {} 1 ()))", "({a 1 b 2} {a 3 b 2} {1 ()})"),
        ("(let ((t {a 1})) (list (put t 'a 2) (put t 'b 3) t))", "({a 2} {a 1 b 3} {a 1})"),
        ("(put {a 1} '(b) 2)", "1:1: not a key: (b)"),
        ("(put \"ab\" 0 \"c\")", "1:1: not of type :sequence, :table or a record: \"ab\""),
        ("(put {a 1} 'b)", "1:1: wrong number of arguments: put"),
        ("(put)", "1:1: wrong number of arguments: put"),
        ("(put {} 1)", "1:1: wrong number of arguments: put"),
        ("(list (call 'put [1] 0 2) (call 'put '([1] 0 3)...) (put '({} a 1)...))", "([2] [3] {a 1})"),
    ]);
}

#[test]
fn what_something_holds_never_changes() {
    each(&[
        ("(let ((a [1 2 3]) (b a)) (list (put a 0 9) a b))", "([9 2 3] [1 2 3] [1 2 3])"),
        ("(let ((a [1 2 3]) (b a)) (set a (put a 0 9)) (set a (put a 1 8)) (list a b))", "([9 8 3] [1 2 3])"),
        ("(let ((a {x 1}) (b a)) (set a (put a 'x 9)) (set a (with a {y 2})) (list a b))", "({x 9 y 2} {x 1})"),
        ("(fn f (v) (put v 0 9)) (let ((a [1 2])) (list (f a) a))", "([9 2] [1 2])"),
        ("(fn f () (let ((v [1 2])) (set v (put v 0 9)) v)) (list (f) (f))", "([9 2] [9 2])"),
        ("(fn f () (put [1 2] 0 (+ 1 (get [1 2] 0)))) (list (f) (f))", "([2 2] [2 2])"),
        (
            "(let ((v [1]) (seen ())) (for (i 3) (set seen (cons v seen)) (set v (append v i))) (list v seen))",
            "([1 0 1 2] ([1 0 1] [1 0] [1]))",
        ),
        ("(let ((v [1 2])) (list (append v v...) (set v (append v v...)) v))", "([1 2 1 2] [1 2 1 2] [1 2 1 2])"),
        ("(let ((t {a 1})) (set t (with t t {b 2})) (set t (put t 'c t)) t)", "{a 1 b 2 c {a 1 b 2}}"),
        ("(let ((l (list [1] [2]))) (list (put (first l) 0 9) l))", "([9] ([1] [2]))"),
        ("(let ((v [1 2]) (f (fn () v))) (set v (put v 0 9)) (list (call f) v))", "([9 2] [9 2])"),
        (
            "(let ((v [1 2])) (let ((f (let ((w v)) (fn () w)))) (set v (put v 0 9)) (list (call f) v)))",
            "([1 2] [9 2])",
        ),
    ]);
}

#[test]
fn what_is_read_again_is_still_there() {
    each(&[
        ("(fn f (v) (list (put v 0 (get v 1)) v)) (f [1 2])", "([2 2] [1 2])"),
        ("(fn f (v) (put v 0 (+ (get v 0) (get v 1)))) (f [1 2])", "[3 2]"),
        ("(let ((v [1 2])) (block b (set v (call (fn (x f) (call f)) v (fn () (return b 1))))) v)", "[1 2]"),
        ("(let ((v [1 2])) (block b (set v (put v 0 (return b 1)))) v)", "[1 2]"),
        ("(let ((v [1 2])) (block b (set v (put v 0 (call (fn () (return b 1)))))) v)", "[1 2]"),
        ("(let ((v [1 2])) (for (i 2) (block b (set v (put v i (if (= i 0) (return b 1) 7))))) v)", "[1 7]"),
        ("(let ((v [1 2]) (n 0)) (while (< n 3) (set n (+ n 1)) (if (= n 2) (set v (put v 0 n)) v)) v)", "[2 2]"),
        (
            "(let ((v [1 2]) (n 0)) (while (< (get v 0) 4) (set n (get v 0)) (set v (put v 0 (+ n 1)))) (list v n))",
            "([4 2] 3)",
        ),
        ("(let ((v [1 2])) (for (i 2) (for (j v) (set v (put v i (+ j (get v i)))))) v)", "[4 8]"),
        ("(fn f (v :w (put v 0 9)) (list v w)) (list (f [1]) (f [1] :w 2))", "(([1] [9]) ([1] 2))"),
        ("(fn f (v (a :b (put a 0 9))) (list v a b)) (f 1 (list [1]))", "(1 [1] [9])"),
        ("(let ((v [1])) (case 1 (1 (put v 0 2)) (2 v)) v)", "[1]"),
        ("(let ((v [1])) (put v 0 2) (block a (block b (call (fn () (return b 1))) (return a 2)) v))", "[1]"),
        ("(let ((v [1])) (if (get v 0) (if false v (put v 0 2)) v))", "[2]"),
        ("(fn f (l) (if (let ((h (first l))) (if h h (= h false))) 1 2)) (f (list false))", "1"),
        ("(let ((v [1])) `(,(put v 0 2) ,v ,@(list v)))", "([2] [1] [1])"),
        ("(let ((v [1])) (list {a (put v 0 2) b v} (list (list v)...)))", "({a [2] b [1]} ([1]))"),
        ("(let ((v [1])) (flet ((f (w) (put w 0 2))) (list (f v) v (f v))))", "([2] [1] [2])"),
        ("(let ((v [1])) (begin (set v (put v 0 2) v (put v 0 (+ 1 (get v 0)))) v))", "[3]"),
        ("(let ((v [1 2]) (g (fn () (set v (put v 0 9)) 1))) (try (set v (put v 9 (call g))) (fn (e k) v)))", "[9 2]"),
        ("(let ((v [1]) (v (put v 0 2)) (w (put v 0 3))) (list v w))", "([2] [3])"),
    ]);
}

#[test]
fn a_holder_one_branch_leaves_unread_is_whole_where_another_reads_it() {
    let counted = "(fn f (t k) (put t k (if (has-key? t k) (+ 1 (get t k)) 0)))";
    let calls = "(let ((t0 {a 1})) (list (f t0 'a) (f t0 'b) t0 (f {a 5} 'a)))";
    assert_eq!(load(&format!("{counted} {calls}")), "({a 2} {a 1 b 0} {a 1} {a 6})");
}

#[test]
fn accumulating_gives_what_copying_would() {
    each(&[
        (
            "(let ((v (collect 2000 :as (vector :int64)))) (for (i 2000) (set v (put v i (* i i)))) (= v (vector :int64 (map (fn (i) (* i i)) 2000)...)))",
            "true",
        ),
        (
            "(let ((v (vector :int64))) (for (i 2000) (set v (append v i))) (= v (collect 2000 :as (vector :int64))))",
            "true",
        ),
        (
            "(let ((t {})) (for (i 50) (set t (put t (mod (* i 7) 50) i))) (list (length t) (get t 7) (get t 49)))",
            "(50 1 7)",
        ),
        (
            "(fn filled (v n) (if (= n 0) v (filled (put v (- n 1) n) (- n 1)))) (filled (collect 5 :as (vector :int8)) 5)",
            "[1 2 3 4 5]",
        ),
        (
            "(let ((v (collect 3 :as (vector :int8)))) (list (reduce (fn (v i) (put v i 7)) 3 v) v))",
            "([7 7 7] [0 1 2])",
        ),
        ("(let ((v [0 0])) (map (fn (i) (set v (put v i 5)) v) 2))", "([5 0] [5 5])"),
    ]);
}

#[test]
fn a_variable_keeps_its_value_when_putting_in_it_is_an_error() {
    assert_eq!(kept_after_an_error("[1 2]", "(put v 5 1)"), "[1 2]");
    assert_eq!(kept_after_an_error("[1 2]", "(append v 3 2.5)"), "[1 2]");
    assert_eq!(kept_after_an_error("{a 1}", "(with v {b 2} 5)"), "{a 1}");
    assert_eq!(kept_after_an_error("'(1)", "(append v 2 5...)"), "(1)");
    let held = "(const f (let ((v [1 2])) (fn (i) (if (= i 9) v (set v (put v i 5))))))";
    assert_eq!(after_an_error(&[held, "(call f 7)", "(call f 9)"]), "[1 2]");
    assert_eq!(loaded_in_turn(&[held, "(call f 1)", "(call f 9)"]), "[1 5]");
}

fn kept_after_an_error(value: &str, change: &str) -> String {
    let held = format!("(let ((v {value})) (fn change () (set v {change})) (fn held () v))");
    after_an_error(&[&held, "(change)", "(held)"])
}

fn after_an_error(texts: &[&str; 3]) -> String {
    let mut interpreter = interpreter();
    assert!(interpreter.load(texts[0]).is_ok());
    assert!(interpreter.load(texts[1]).is_err());
    shown(interpreter.load(texts[2]))
}

#[test]
fn a_value_nothing_else_holds_is_written_over() {
    for (value, put) in [
        ("(collect 3000 :as (vector :int64))", "(put v 500 7)"),
        ("(table 'a 1)", "(put v 'a 2)"),
        ("(collect 9 :as (vector :int8))", "(append v 1)"),
        ("(table 'a 1)", "(with v {b 2})"),
        ("(collect 3000 :as [])", "(put v 500 'a)"),
        ("(collect 40 :as [])", "(append v [1])"),
        ("(fill :any 70 :with [1])", "(put v 69 0 2)"),
    ] {
        let mut interpreter = interpreter();
        let address = |value: Result<HostValue, _>| match value.map(HostValue::into_value) {
            Ok(Value::Vector(_, vector)) => Rc::as_ptr(&vector).addr(),
            Ok(Value::Table(_, table)) => Rc::as_ptr(&table).addr(),
            _ => panic!("a vector or a table"),
        };
        let before = address(
            interpreter.load(&format!("(let ((v {value})) (fn change () (set v {put})) (fn held () v)) (held)")),
        );
        assert_eq!(address(interpreter.load("(change)")), before, "{put}");
        let held = interpreter.load("(held)").unwrap();
        let shown_before = held.to_string();
        interpreter.load("(change)").unwrap();
        assert_eq!(held.to_string(), shown_before, "{put}");
    }
}

#[test]
fn put_over_a_shared_vector_copies_only_the_way_to_its_element() {
    let mut interpreter = interpreter();
    let long = interpreter.load("(const v (collect 40000 :as (vector :int32))) v");
    assert_eq!(
        shown(interpreter.load(
            "(const w (put (put v 3 -1) 39999 -2)) (list (get w 3) (get w 39999) (get v 3) (get v 39999) (length w))"
        )),
        "(-1 -2 3 39_999 40_000)"
    );
    assert_eq!(shown(interpreter.load("(= w (put (put v 39999 -2) 3 -1))")), "true");
    drop(long);
    let long = interpreter.load("(const a (collect 40000 :as [])) a");
    assert_eq!(
        shown(interpreter.load(
            "(const b (put (put a 3 'x) 39999 [1])) (list (get b 3) (get b 39999) (get a 3) (get a 39999) (length b))"
        )),
        "(x [1] 3 39_999 40_000)"
    );
    drop(long);
}

#[test]
fn put_of_a_vector_puts_its_numbers_one_after_another() {
    each(&[
        ("(list (put [1 2 3 4 5] 2 [42 43]) (put [1 2] 0 [3 4]) (put [1 2] 1 [9]))", "([1 2 42 43 5] [3 4] [1 9])"),
        (
            "(list (put [1 2] 0 (vector :int64)) (put [1 2] 2 (vector :int64)) (put (vector :int64) 0 (vector :int64)) (put [1 2] 1 (vector :float64)))",
            "([1 2] [1 2] [] [1 2])",
        ),
        (
            "(list (put (vector :uint8 1 2 3) 1 [8 9]) (put [1.5 2.5] 0 [1 2]) (put (vector :int32 1 2) 0 (vector :uint64 7)))",
            "([1 8 9] [1.0 2.0] [7 2])",
        ),
        (
            "(let ((v [1 2 3 4 5])) (list (put v 1 (slice v :to 3)) (put v 0 (drop v 2)) (put v 0 v) v))",
            "([1 1 2 3 5] [3 4 5 4 5] [1 2 3 4 5] [1 2 3 4 5])",
        ),
        ("(let ((v [1 2 3 4 5])) (set v (put v 2 (+ (slice v :from 2 :to 5) 100))) v)", "[1 2 103 104 105]"),
        ("(put [1 2 3 4 5] 4 [42 43])", "1:1: no such element: 5"),
        ("(put [1 2] 3 (vector :int64))", "1:1: no such element: 3"),
        ("(put [1 2] -1 [5])", "1:1: no such element: -1"),
        ("(put [1 2] 'a [5])", "1:1: not of type :int: a"),
        ("(put (vector :uint8 1 2) 0 [300])", "1:1: out of range for uint8: 300"),
        ("(put [1 2] 0 [2.5])", "1:1: not of type :int: 2.5"),
        ("(put [1 2] 0 '(5))", "1:1: not of type :number: (5)"),
        ("(put {a 1} 'a [1 2])", "{a [1 2]}"),
    ]);
}

#[test]
fn put_of_a_long_vector_reaches_across_leaves() {
    each(&[
        (
            "(let ((v (collect 30000 :as (vector :int16))) (w (put v 1000 (collect 20000 :as (vector :int16))))) (list (get w 999) (get w 1000) (get w 20999) (get w 21000) (get v 1000)))",
            "(999 0 19_999 21_000 1_000)",
        ),
        (
            "(= (put (fill :uint8 30000) 9000 (fill :uint8 15000 :with 9)) (append (fill :uint8 9000) (collect (take (repeat 9) 15000))... (collect (take (repeat 0) 6000))...))",
            "true",
        ),
        (
            "(let ((v (collect 3000 :as (vector :int64)))) (every? (fn (n) (= (append (slice v :to n) (slice v :from n)...) v)) (range 0 3000 :by 16)))",
            "true",
        ),
        (
            "(list (length (collect (take (cycle [1 2 3]) 3000) :as (vector :uint8))) (slice [1 2] :from 5) (slice [1 2 3] :from 2 :to 1))",
            "(3_000 [] [])",
        ),
    ]);
}

#[test]
fn put_nth_gives_a_list_or_a_vector_with_a_value_at_a_position() {
    each(&[
        (
            "(list (put-nth '(a b c) 1 'x) (put-nth '(a b c) 0 '(1 2)) (put-nth '(a b c) 2 ()) (put-nth '(a) 0 [1]))",
            "((a x c) ((1 2) b c) (a b ()) ([1]))",
        ),
        (
            "(list (put-nth [1 2 3] 1 9) (put-nth [1 2 3] 1 [8 9]) (put-nth (vector :uint8 1) 0 2))",
            "([1 9 3] [1 8 9] [2])",
        ),
        (
            "(let ((l '(a b c)) (m l)) (list (put-nth l 1 'x) l m (rest (put-nth l 0 'y))))",
            "((a x c) (a b c) (a b c) (b c))",
        ),
        ("(let ((l (list 1 2 3)) (tail (rest l))) (set l (put-nth l 2 9)) (list l tail))", "((1 2 9) (2 3))"),
        ("(let ((l (list 1 2 3))) (for (i 3) (set l (put-nth l i (* i 10)))) l)", "(0 10 20)"),
        ("(let ((l (list 1 2))) (set l (put-nth l 0 l)) l)", "((1 2) 2)"),
        (
            "(fn f (l n) (if (= n 0) l (f (put-nth l (- n 1) n) (- n 1)))) (let ((l '(a b c))) (list (f l 3) l))",
            "((1 2 3) (a b c))",
        ),
        ("(put-nth '(a b) 2 'x)", "1:1: no such element: 2"),
        ("(put-nth '(a b) -1 'x)", "1:1: no such element: -1"),
        ("(put-nth () 0 'x)", "1:1: no such element: 0"),
        ("(put-nth '(a) (pow 2 64) 'x)", "1:1: no such element: 18_446_744_073_709_551_616"),
        ("(put-nth '(a) 'b 'x)", "1:1: not of type :int: b"),
        ("(put-nth [1] 1 2)", "1:1: no such element: 1"),
        ("(put-nth [1] 0 'a)", "1:1: not of type :number: a"),
        ("(put-nth {a 1} 0 'x)", "1:1: not of type :sequence: {a 1}"),
        ("(put-nth \"ab\" 0 \"c\")", "1:1: not of type :sequence: \"ab\""),
        ("(put-nth '(a) 0)", "1:1: wrong number of arguments: put-nth"),
        ("(list (call 'put-nth '(a b) 0 'x) (put-nth '((a b) 1 c)...))", "((x b) (a c))"),
    ]);
}

#[test]
fn cells_nothing_else_holds_are_written_over() {
    let mut interpreter = interpreter();
    let address = |value: Result<HostValue, _>| match value.map(HostValue::into_value) {
        Ok(Value::Cons(cell)) => Rc::as_ptr(&cell).addr(),
        _ => panic!("a list"),
    };
    let before = address(
        interpreter.load("(let ((l (list 1 2 3))) (fn change (n) (set l (put-nth l 2 n))) (fn held () l)) (held)"),
    );
    assert_eq!(address(interpreter.load("(change 9)")), before);
    let held = interpreter.load("(held)");
    assert_ne!(address(interpreter.load("(change 8)")), before);
    assert_eq!(shown(held), "(1 2 9)");
    assert_eq!(kept_after_an_error("(list 1 2)", "(put-nth v 5 1)"), "(1 2)");
}

#[test]
fn a_cycle_through_a_list_put_into_is_freed_when_its_call_returns() {
    let mut interpreter = interpreter();
    let Ok(Value::Function(held)) = interpreter.load("(const held (fn () 1)) held").map(HostValue::into_value) else {
        panic!("a function")
    };
    interpreter.load("(let ((kept held) (l (list 1 2))) (set l (put-nth l 0 (fn () (list l kept)))) 1)").unwrap();
    assert_eq!(Rc::strong_count(&held), 2);
}

#[test]
fn put_gives_a_list_of_keys_and_values_with_a_value_under_a_key() {
    each(&[
        (
            "(list (put '(:size 3) :color 'red) (put '(a 1 b 2) 'a 9) (put '(a 1) 'b '(x y)))",
            "((:size 3 :color red) (a 9 b 2) (a 1 b (x y)))",
        ),
        (
            "(list (put '((a 1) (b 2)) 'b 9) (put '((a 1)) 'c ()) (put '(((0 1) wall)) '(0 1) 'door) (put '((a 1)) '(0 0) 2))",
            "(((a 1) (b 9)) ((a 1) (c ())) (((0 1) door)) ((a 1) ((0 0) 2)))",
        ),
        (
            "(list (put '(a 1 b 2 a 3) 'a 9) (put '((a 1) (b 2) (a 3)) 'c 4) (with '(a 1 b 2 a 3) '(a 9)))",
            "((a 9 b 2) ((a 1) (b 2) (c 4)) (a 9 b 2))",
        ),
        (
            "(let ((l '(a 1))) (set l (put l 'b 2)) (list l (get l 'b) (= l (with '(a 1) '(b 2)))))",
            "((a 1 b 2) 2 true)",
        ),
        ("(put () 'a 1)", "1:1: neither keys and values in turn nor pairs: ()"),
        ("(put '(a 1) '(x) 2)", "1:1: not a key: (x)"),
        ("(put '(a 1 b) 'c 2)", "1:1: no value for key: b"),
        ("(put '((a 1) b) 'c 2)", "1:1: not a pair: b"),
        ("(put '(a 1) 'b)", "1:1: wrong number of arguments: put"),
    ]);
}
