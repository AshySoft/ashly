use std::cell::RefCell;
use std::mem::offset_of;
use std::rc::Rc;

use super::{LONG, interpreter, load, loaded_in_turn};
use crate::{HostValue, Value};

const POINT: &str = "(record point x (y :default (* 2 x)))\n";

fn each(cases: &[(&str, &str)]) {
    for (form, shown) in cases {
        assert_eq!(load(&format!("{POINT}{form}")), *shown, "{form}");
    }
}

#[test]
fn a_record_is_made_by_keywords() {
    each(&[
        ("(point :x 3 :y 4)", "#[user/point :x 3 :y 4]"),
        ("(point :y 4 :x 3)", "#[user/point :x 3 :y 4]"),
        ("(point :x 3)", "#[user/point :x 3 :y 6]"),
        ("(call '#point :x 1 :y 'a)", "#[user/point :x 1 :y a]"),
        ("(point '(:x 1)...)", "#[user/point :x 1 :y 2]"),
        ("(point :y 4)", "2:1: not given: :x"),
        ("(list\n  (point))", "3:3: not given: :x"),
        ("(fn f () (point))\n(list\n  (f))", "2:10: not given: :x"),
        ("(call '#point)", "2:1: not given: :x"),
        ("(point :x 1 :z 2)", "2:1: unknown keyword: :z"),
        ("(point :x 1 :x 2)", "2:1: given twice: :x"),
        ("(point :x)", "2:1: no value for keyword: :x"),
        ("(point 1 2)", "2:1: not a keyword: 1"),
        ("(point :x 'a)", "1:29: not of type :number: a"),
    ]);
}

#[test]
fn a_definition_gives_its_full_name_and_names_its_fields() {
    for (form, shown) in [
        ("(record point x y)", "#user/point"),
        ("(record #point (x) (y :default 1))", "#user/point"),
        ("(record unit) (list (unit) (= (unit) (unit)) (keys (unit)))", "(#[user/unit] true ())"),
        ("(record list (parts :default (#/list 1))) (list)", "#[user/list :parts (1)]"),
        ("(record a (default :default 1)) (a)", "#[user/a :default 1]"),
        ("(record a (f :default (fn (x) (+ x 1)))) (call (get (a) :f) 4)", "5"),
        ("(macro defined (name) `(record ,name x (y :default 1))) (defined q) (q :x 2)", "#[user/q :x 2 :y 1]"),
        (
            "(let ((n 0)) (fn next () (set n (+ n 1)))) (record a (n :default (next))) (list (a) (a))",
            "(#[user/a :n 1] #[user/a :n 2])",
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
fn a_maker_named_apart_makes_the_records_of_a_type_its_name_names_alone() {
    let monster = "(record (monster :maker spawn) name (hp :default 10))\n";
    for (form, shown) in [
        ("", "#user/monster"),
        ("(spawn :name 'orc)", "#[user/monster :name orc :hp 10]"),
        ("(list (type (spawn :name 1)) (type? (spawn :name 1) '#monster))", "(#user/monster true)"),
        ("(typecase (spawn :name 1) (#monster 'foe))", "foe"),
        ("(method hit ([m monster]) (get m :hp)) (hit (spawn :name 1))", "10"),
        ("(monster :name 1)", "2:1: undefined function: monster"),
        ("(fn monster (name) (spawn :name name :hp 1)) (monster 'rat)", "#[user/monster :name rat :hp 1]"),
        ("(record (unit)) (unit)", "#[user/unit]"),
        ("(record (list :maker listed) a) (list (listed :a 1) (list 2))", "(#[user/list :a 1] (2))"),
    ] {
        assert_eq!(load(&format!("{monster}{form}")), shown, "{form}");
    }
}

#[test]
fn a_type_and_a_maker_of_one_name_belong_to_two_records() {
    let text = "(record (b :maker c) (y :default 2)) (record (a :maker b) x) (record h (f b)) (list (b :x 1) (c) (h))";
    assert_eq!(load(text), "(#[user/a :x 1] #[user/b :y 2] #[user/h :f #[user/b :y 2]])");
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
        ("(record a (b :default))", "1:11: malformed record"),
        ("(record a (b :uint8 5))", "1:11: malformed record"),
        ("(record a (b :uint8 :default))", "1:11: malformed record"),
        ("(record a (b (:float64 c)))", "1:14: not a type: (:float64 c)"),
        ("(record a (b [:float64 c]))", "1:14: not a type: [:float64 c]"),
        ("(record a (b :foo))", "1:11: not a type: :foo"),
        ("(record a (b \"a\"))", "1:11: not a type: \"a\""),
        ("(record a (b (vector :foo c)))", "1:14: not a type: :foo"),
        ("(record a (b (vector :float64 0)))", "1:14: below 1: 0"),
        ("(record a (b (vector :float64 2 c)))", "1:14: not a name: 2"),
        ("(record a (b (vector :float64 c 2)))", "1:14: not a name: 2"),
        ("(record a (b [1 2]))", "1:11: not a type: [1 2]"),
        ("(record a (b (vector :float64 c b)))", "1:14: named twice: b"),
        ("(record a (b (vector :float64 c)) c)", "1:1: named twice: c"),
        ("(record a (b (vector :float64 c...)))", "1:14: not a name: ..."),
        ("(record a (b (vector :float64 _)))", "1:14: not a name: _"),
        ("(record a b b)", "1:1: named twice: b"),
        ("(record a _)", "1:1: not a name: _"),
        ("(record a :b)", "1:1: not a name: :b"),
        ("(record a b...)", "1:1: not a name: ..."),
        ("(record a #b)", "1:1: a field can't take a full name: #user/b"),
        ("(record a &b)", "1:1: not a name: &b"),
        ("(record 5 a)", "1:1: not a name: 5"),
        ("(let () (record a b))", "1:9: misplaced record"),
        ("(fn f () (record a b))", "1:10: misplaced record"),
        ("(record a b) (fn a () 1)", "1:14: defined twice: a"),
        ("(record a b) (record a b)", "1:14: defined twice: a"),
        ("(list 1) (record list a)", "1:10: already used as core's: list, write #/list there"),
        ("(record ())", "1:1: malformed record"),
        ("(record (a :maker) x)", "1:1: malformed record"),
        ("(record (a :maker b :maker c) x)", "1:1: malformed record"),
        ("(record (a :make b) x)", "1:1: malformed record"),
        ("(record (a :maker 1) x)", "1:1: not a name: 1"),
        ("(record (1 :maker b) x)", "1:1: not a name: 1"),
        ("(record (a :maker #other/b) x)", "1:1: another module's name: #other/b"),
        ("(record (#other/a :maker b) x)", "1:1: another module's name: #other/a"),
        ("(record (a :maker b) x) (fn b () 1)", "1:25: defined twice: b"),
        ("(record (a :maker b) x) (record a y)", "1:25: defined twice: a"),
        ("(list 1) (record (p :maker list) a)", "1:10: already used as core's: list, write #/list there"),
    ] {
        assert_eq!(load(form), error, "{form}");
    }
}

#[test]
fn a_pattern_in_braces_takes_a_record_apart_by_its_fields() {
    let orc = "(record orc (hp :uint8) (name :default \"orc\") (at (vector :float64 x y)))";
    for (form, shown) in [
        ("(let (({:hp h :name n} (orc :hp 5))) (list h n))", "(5 \"orc\")"),
        ("(let (({:x x :y y} (orc :at [1 2]))) (list x y))", "(1.0 2.0)"),
        (
            "(let (({:mp m} (orc))) m)",
            "1:81: does not match its pattern: #[user/orc :hp 0 :name \"orc\" :at [0.0 0.0]]",
        ),
    ] {
        assert_eq!(load(&format!("{orc} {form}")), shown, "{form}");
    }
}

#[test]
fn a_record_is_read_by_its_fields_names() {
    each(&[
        ("(get (point :x 3) :y)", "6"),
        ("(get-each (point :x 3) :y :x)", "(6 3)"),
        (
            "(let ((p (point :x 3))) (list (has-key? p :x) (has-key? p :z) (has-key? p 'x) (has-key? p '(x))))",
            "(true false false false)",
        ),
        ("(let ((p (point :x 3))) (list (pairs p) (keys p) (values p)))", "(((:x 3) (:y 6)) (:x :y) (3 6))"),
        ("(table (chain (pairs (point :x 3)))...)", "{:x 3 :y 6}"),
        ("(get (point :x 3) :z)", "2:1: no such key: :z"),
        ("(get (point :x 3) 'x)", "2:1: no such key: x"),
        ("(get-each (point :x 3) :x :z)", "2:1: no such key: :z"),
    ]);
}

#[test]
fn put_gives_a_record_with_a_value_in_a_field() {
    each(&[
        ("(put (point :x 3) :y \"a\")", "#[user/point :x 3 :y \"a\"]"),
        ("(let ((p (point :x 3)) (q (put p :x 1))) (list p q))", "(#[user/point :x 3 :y 6] #[user/point :x 1 :y 6])"),
        (
            "(let ((p (point :x 3)) (q p)) (set p (put p :x 1)) (list p q))",
            "(#[user/point :x 1 :y 6] #[user/point :x 3 :y 6])",
        ),
        ("(let ((p (point :x 3))) (set p (put p :x p)) p)", "#[user/point :x #[user/point :x 3 :y 6] :y 6]"),
        ("(put (point :x 3) :z 1)", "2:1: no such key: :z"),
        ("(put (point :x 3) 'x 1)", "2:1: no such key: x"),
    ]);
}

#[test]
fn put_writes_over_a_record_nothing_else_holds() {
    let mut interpreter = interpreter();
    let place = |value: Value| match value {
        Value::Record(record) => Rc::as_ptr(&record),
        _ => panic!("a record"),
    };
    let held = "(let ((p (point :x 1 :y 2))) (fn change (i) (set p (put p :x i))) (fn held () p))";
    let first = place(interpreter.load(&format!("(record point x y) {held} (held)")).unwrap().into_value());
    let next = place(interpreter.load("(for (i 5) (change i)) (held)").unwrap().into_value());
    assert_eq!(first, next);
}

#[test]
fn records_are_equal_when_their_types_and_fields_are() {
    each(&[
        ("(list (= (point :x 1) (point :x 1.0)) (= (point :x 1) (point :x 1 :y 3)))", "(true false)"),
        (
            "(let ((p (point :x 1 :y 2))) (list (= p {:x 1 :y 2}) (= p '(x 1 y 2)) (= p '(1 2)) (= p 'point)))",
            "(false false false false)",
        ),
        ("(record other x y) (= (point :x 1 :y 2) (other :x 1 :y 2))", "false"),
        ("(= (point :x '(1 {a 2}) :y 1) (point :x '(1 {a 2.0}) :y 1))", "true"),
        (
            "(distinct (list (point :x 1) (point :x 1.0) (point :x 2) {:x 1 :y 2}))",
            "(#[user/point :x 1 :y 2] #[user/point :x 2 :y 4] {:x 1 :y 2})",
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
        |second: &str, form: &str| loaded_in_turn(&["(record point x y) (const p (point :x 1 :y 2))", second, form]);
    assert_eq!(twice("(record point x (y :default 2))", "(= p (point :x 1))"), "true");
    assert_eq!(twice("(record point y x)", "(= p (point :x 1 :y 2))"), "false");
    assert_eq!(
        twice("(record point x z)", "(list p (get p :y) (= (type p) (type (point :x 1 :z 2))))"),
        "(#[user/point :x 1 :y 2] 2 true)"
    );
    assert_eq!(twice("(fn point (x) (put p :x x))", "(point 5)"), "#[user/point :x 5 :y 2]");
}

#[test]
fn type_gives_a_records_full_name() {
    each(&[
        ("(type (point :x 1))", "#user/point"),
        ("(= (type (point :x 1)) '#point)", "true"),
        ("(map (fn (x) (case (type x) (#point 'point) (:uint8 'int))) (list 1 (point :x 1)))", "(int point)"),
        (
            "(list (list? (point :x 1)) (table? (point :x 1)) (fn? (point :x 1)) (alist? (point :x 1)))",
            "(false false false false)",
        ),
    ]);
}

#[test]
fn nothing_else_goes_into_a_record() {
    each(&[
        ("(for (x (point :x 1)) x)", "2:6: not of type :series: #[user/point :x 1 :y 2]"),
        ("(map 'identity (point :x 1))", "2:1: not of type :series: #[user/point :x 1 :y 2]"),
        ("(let (((x y) (point :x 1))) x)", "2:7: does not match its pattern: #[user/point :x 1 :y 2]"),
        ("(list (point :x 1)...)", "2:1: not of type :sequence or :table: #[user/point :x 1 :y 2]"),
        ("(with {:x 2} (point :x 1))", "2:1: not of type :table: #[user/point :x 1 :y 2]"),
        ("(without (point :x 1) :x)", "2:1: not of type :list or :table: #[user/point :x 1 :y 2]"),
        ("(only (point :x 1) :x)", "2:1: not of type :list or :table: #[user/point :x 1 :y 2]"),
        ("(has? (point :x 1) 1)", "2:1: not of type :sequence or :table: #[user/point :x 1 :y 2]"),
        ("(length (point :x 1))", "2:1: not of type :collection: #[user/point :x 1 :y 2]"),
        ("(empty? (point :x 1))", "2:1: not of type :collection: #[user/point :x 1 :y 2]"),
        ("(table (point :x 1) 2)", "2:1: not a key: #[user/point :x 1 :y 2]"),
        ("(sort (list (point :x 1) (point :x 2)))", "2:1: can't be ordered: #[user/point :x 1 :y 2]"),
        ("(+ (point :x 1) 1)", "2:1: not of type :number: #[user/point :x 1 :y 2]"),
    ]);
}

#[test]
fn a_record_stands_in_no_code() {
    each(&[
        ("(macro m () (point :x 1))\n(m)", "3:1: record in code: #[user/point :x 1 :y 2]"),
        ("(macro m () (list 'quote (list 1 {a 2} (point :x 1))))\n(m)", "3:1: record in code: #[user/point :x 1 :y 2]"),
        ("(macro m () (list 'quote (table 'a (point :x 1))))\n(m)", "3:1: record in code: #[user/point :x 1 :y 2]"),
    ]);
}

#[test]
fn a_record_prints_its_types_full_name_and_its_fields() {
    each(&[
        (
            "(list {a (point :x 1000 :y '(\"a\" b))} (point :x ()  :y (point :x 1)))",
            "({a #[user/point :x 1_000 :y (\"a\" b)]} #[user/point :x () :y #[user/point :x 1 :y 2]])",
        ),
        ("(string (point :x 1000 :y 'a) 1)", "\"#[user/point :x 1000 :y a]1\""),
    ]);
}

#[test]
fn records_held_deep_in_each_other_are_compared_printed_and_freed() {
    let deep = format!("(record r inner) (fn deep () (let ((r ())) (for (i {LONG}) (set r (r :inner r))) r))");
    let calls = "(let ((a (deep)) (b (deep))) (list (= a b) (length (string a)) (length (distinct (list a b)))))";
    assert_eq!(load(&format!("{deep} {calls}")), "(true 340_002 1)");
}

#[test]
fn a_cycle_through_a_record_is_freed_when_its_call_returns() {
    let mut interpreter = interpreter();
    let Ok(Value::Function(held)) = interpreter.load("(const held (fn () 1)) held").map(HostValue::into_value) else {
        panic!("a function")
    };
    interpreter.load("(record r f g) (let ((kept held) (a 1)) (set a (r :f 1 :g (fn () a))) 1)").unwrap();
    assert_eq!(Rc::strong_count(&held), 2);
}

#[test]
fn with_gives_a_record_with_a_tables_values_in_its_fields() {
    each(&[
        ("(with (point :x 3) {:y 1 :x 2})", "#[user/point :x 2 :y 1]"),
        ("(with (point :x 3) {:y 1} {:y 2 :x 5} {})", "#[user/point :x 5 :y 2]"),
        ("(list (with (point :x 3)) (with (point :x 3) {}))", "(#[user/point :x 3 :y 6] #[user/point :x 3 :y 6])"),
        (
            "(let ((p (point :x 3)) (q (with p {:x 1}))) (list p q))",
            "(#[user/point :x 3 :y 6] #[user/point :x 1 :y 6])",
        ),
        ("(with (point :x 3) {:x 1 :z 2})", "2:1: no such key: :z"),
        ("(with (point :x 3) {x 1})", "2:1: no such key: x"),
        ("(with (point :x 3) '(x 1))", "2:1: not of type :table: (x 1)"),
        ("(with (point :x 3) (point :x 1))", "2:1: not of type :table: #[user/point :x 1 :y 2]"),
    ]);
}

#[test]
fn an_error_of_with_leaves_a_record_as_it_was() {
    let mut interpreter = interpreter();
    interpreter.load(&format!("{POINT}(const p (point :x 3))")).unwrap();
    assert!(interpreter.load("(set p (with p {:x 1} {:z 2}))").is_err());
    assert_eq!(interpreter.load("p").unwrap().to_string(), "#[user/point :x 3 :y 6]");
}

const BODY: &str = "(record body name (id :uint32) (at (vector :float64 x y) :default [0 0]) (rgb (vector :uint8 r g b)) (mass :float64 :default (+ x y)))\n";

fn each_body(cases: &[(&str, &str)]) {
    for (form, shown) in cases {
        let text = format!("{BODY}(const b0 (body :name 'a :id 1 :rgb [1 2 3]))\n{form}");
        assert_eq!(load(&text), *shown, "{form}");
    }
}

#[test]
fn a_field_of_a_type_holds_a_number_of_it() {
    each_body(&[
        ("b0", "#[user/body :name a :id 1 :at [0.0 0.0] :rgb [:uint8 1 2 3] :mass 0.0]"),
        ("(list (get b0 :id) (get b0 :mass) (get-each b0 :mass :name))", "(1 0.0 (0.0 a))"),
        (
            "(list (get (put b0 :id 7) :id) (get (put b0 :mass 7) :mass) (get (with b0 {:id 9 :mass 2}) :mass))",
            "(7 7.0 2.0)",
        ),
        ("(body :name 1 :id -2 :rgb [1 2 3])", "3:1: out of range for uint32: -2, in field :id"),
        ("(body :name 1 :id 2.5 :rgb [1 2 3])", "3:1: not of type :int: 2.5, in field :id"),
        ("(body :name 1 :id 'a :rgb [1 2 3])", "3:1: not of type :number: a, in field :id"),
        ("(put b0 :id 4294967296)", "3:1: out of range for uint32: 4_294_967_296"),
        ("(put b0 :mass 'a)", "3:1: not of type :number: a"),
        ("(list (= b0 (put b0 :mass 0)) (= b0 (put b0 :mass 0.5)) (= b0 (put b0 :id 2)))", "(true false false)"),
        ("(length (distinct (list b0 (put b0 :mass 0) (put b0 :id 2))))", "2"),
        (
            "(record other name (id :int32)) (record same name (id :uint32)) (= (other :name 1 :id 1) (same :name 1 :id 1))",
            "false",
        ),
    ]);
}

#[test]
fn a_group_of_numbers_is_given_whole_or_by_its_names() {
    each_body(&[
        (
            "(body :name 1 :id 2 :r 1 :g 2 :b 3 :x 5)",
            "#[user/body :name 1 :id 2 :at [5.0 0.0] :rgb [:uint8 1 2 3] :mass 5.0]",
        ),
        ("(get (body :name 1 :id 2 :rgb [:int16 1 2 3] :at [4 5]) :rgb)", "[:uint8 1 2 3]"),
        ("(get (body :name 1 :id 2 :b 1 :g 2 :r 3 :y 4) :at)", "[0.0 4.0]"),
        ("(get (body :name 1 :id 2 :r 1 :g 2) :rgb)", "[:uint8 1 2 0]"),
        ("(get (body :name 1 :id 2) :rgb)", "[:uint8 0 0 0]"),
        ("(body :name 1 :id 2 :rgb [1 2 3] :g 2)", "3:1: given twice: :g"),
        ("(body :name 1 :id 2 :rgb [1 2 3] :at [1 2] :x 2)", "3:1: given twice: :x"),
        ("(body :name 1 :id 2 :rgb [1 2])", "3:1: lengths differ: 3 and 2, in field :rgb"),
        ("(body :name 1 :id 2 :rgb '(1 2 3))", "3:1: not of type :vector: (1 2 3), in field :rgb"),
        ("(body :name 1 :id 2 :rgb [1 2 300])", "3:1: out of range for uint8: 300, in field :rgb"),
        ("(list\n  (body :name 1 :id 2 :r 1 :g 2 :b 300))", "4:3: out of range for uint8: 300, in field :b"),
        ("(body :name 1 :id 2 :rgb [1 2 3] :x [5 6])", "3:1: not of type :number: [5 6], in field :x"),
    ]);
}

#[test]
fn a_group_is_read_and_put_whole_or_by_its_names() {
    each_body(&[
        ("(list (get b0 :rgb) (get b0 :g) (get-each b0 :b :at :x))", "([:uint8 1 2 3] 2 (3 [0.0 0.0] 0.0))"),
        ("(list (has-key? b0 :rgb) (has-key? b0 :g) (has-key? b0 :z))", "(true true false)"),
        ("(get (put b0 :g 9) :rgb)", "[:uint8 1 9 3]"),
        ("(get (put b0 :rgb [7 8 9]) :b)", "9"),
        ("(get (with b0 {:rgb [7 8 9] :g 0}) :rgb)", "[:uint8 7 0 9]"),
        ("(list (keys b0) (get (put b0 :x 4) :mass))", "((:name :id :at :rgb :mass) 0.0)"),
        ("(values b0)", "(a 1 [0.0 0.0] [:uint8 1 2 3] 0.0)"),
        ("(put b0 :rgb [9 9])", "3:1: lengths differ: 3 and 2"),
        ("(put b0 :rgb 9)", "3:1: not of type :vector: 9"),
        ("(put b0 :x [4])", "3:1: not of type :number: [4]"),
        ("(put b0 :g 256)", "3:1: out of range for uint8: 256"),
        ("(record m (m (vector :float64 a b c d))) (get (m :m (* (get (m :a 1 :b 0 :c 0 :d 1) :m) 2)) :d)", "2.0"),
    ]);
}

#[test]
fn a_field_of_a_size_holds_that_many_numbers_given_whole() {
    let palette = "(record palette (colors (vector :uint8 3)) (n :uint8 :default 0))";
    for (form, shown) in [
        ("(palette :colors [1 2 3])", "#[user/palette :colors [:uint8 1 2 3] :n 0]"),
        ("(get (palette :colors [1 2 3]) :colors 2)", "3"),
        ("(get (put (palette :colors [1 2 3]) :colors 0 9) :colors)", "[:uint8 9 2 3]"),
        ("(keys (palette :colors [1 2 3]))", "(:colors :n)"),
        ("(palette :colors [1 2])", "2:1: lengths differ: 3 and 2, in field :colors"),
        ("(palette)", "#[user/palette :colors [:uint8 0 0 0] :n 0]"),
        ("(palette :colors [1 2 3] :c 1)", "2:1: unknown keyword: :c"),
    ] {
        assert_eq!(load(&format!("{palette}\n{form}")), shown, "{form}");
    }
}

#[test]
fn a_field_of_a_size_past_a_records_bytes_is_too_large() {
    assert_eq!(load("(record a (b (vector :uint8 2_000_000)))"), "1:1: record too large: a");
    assert_eq!(load("(record a (b (vector :uint8 100_000_000_000_000_000_000)))"), "1:1: record too large: a");
}

#[test]
fn a_default_sees_the_numbers_of_the_groups_before_it() {
    for (form, shown) in [
        ("(record a (b (vector :float64 c d)) (e :default (+ c d))) (a :c 1 :d 2)", "#[user/a :b [1.0 2.0] :e 3.0]"),
        ("(record a (b (vector :float64 c d)) (e :default (+ c d))) (a :b [1 2])", "#[user/a :b [1.0 2.0] :e 3.0]"),
        (
            "(record a (b (vector :float64 c d)) (f :default (fn () (list b d)))) (call (get (a :c 1 :d 2) :f))",
            "([1.0 2.0] 2.0)",
        ),
        (
            "(record a (b (vector :float64 c d)) (e (vector :int8 f g) :default (int b))) (a :c 1 :d 2 :g 5)",
            "#[user/a :b [1.0 2.0] :e [:int8 1 5]]",
        ),
        ("(record a (b (vector :float64 c) :default [1 2])) (a)", "1:11: lengths differ: 1 and 2, in field :b"),
        ("(record a (b (vector :float64 c) :default 5)) (a)", "1:11: not of type :vector: 5, in field :b"),
        ("(record a (b (vector :float64 c) :default [1 2])) (a :c 1)", "1:11: lengths differ: 1 and 2, in field :b"),
        ("(record a (b :uint8 :default 300)) (a)", "1:11: out of range for uint8: 300, in field :b"),
        (
            "(let ((n 0)) (fn next () (set n (+ n 1)))) (record a (b (vector :float64 c d) :default (vector :int8 (list (next) 0)))) (list (a :c 5) (a :c 5 :d 6) (a :b [7 8]) (a))",
            "(#[user/a :b [5.0 0.0]] #[user/a :b [5.0 6.0]] #[user/a :b [7.0 8.0]] #[user/a :b [2.0 0.0]])",
        ),
    ] {
        assert_eq!(load(form), shown, "{form}");
    }
}

#[test]
fn put_writes_over_the_numbers_of_a_record_nothing_else_holds() {
    let mut interpreter = interpreter();
    let place = |value: Value| match value {
        Value::Record(record) => (Rc::as_ptr(&record), record.bytes.as_ptr()),
        _ => panic!("a record"),
    };
    let changes =
        "(fn change (i) (set b0 (put b0 :id i)) (set b0 (put b0 :at [1 2]))) (fn put-g (g) (set b0 (put b0 :g g)))";
    let held = format!("(let ((b0 (body :name 'a :id 1 :rgb [1 2 3]))) {changes} (fn held () b0))");
    let first = place(interpreter.load(&format!("{BODY}{held} (held)")).unwrap().into_value());
    let next = place(interpreter.load("(for (i 5) (change i)) (held)").unwrap().into_value());
    assert_eq!(first, next);
    let kept = interpreter.load("(const b1 (held)) (put-g 9) (list (get b1 :g) (get (held) :g))").unwrap();
    assert_eq!(kept.to_string(), "(2 9)");
}

#[test]
fn an_error_in_one_number_of_with_leaves_the_others_as_they_were() {
    let mut interpreter = interpreter();
    interpreter.load(&format!("{BODY}(const b0 (body :name 'a :id 1 :rgb [1 2 3]))")).unwrap();
    assert!(interpreter.load("(set b0 (with b0 {:name b :id 2 :g 300}))").is_err());
    assert_eq!(interpreter.load("(values b0)").unwrap().to_string(), "(a 1 [0.0 0.0] [:uint8 1 2 3] 0.0)");
}

#[repr(C)]
struct Body {
    id: u32,
    at: [f64; 2],
    rgb: [u8; 3],
    mass: f64,
}

#[repr(C)]
struct Mixed {
    a: u8,
    b: u16,
    c: [u8; 3],
    d: i32,
    e: u8,
}

fn bytes(text: &str) -> Vec<u8> {
    match interpreter().load(text).map(HostValue::into_value) {
        Ok(Value::Record(record)) => record.bytes.to_vec(),
        _ => panic!("a record"),
    }
}

#[test]
fn the_numbers_of_a_record_lie_as_those_of_a_c_struct() {
    let held = bytes(&format!("{BODY}(body :name 'a :id 258 :at [1.5 2.5] :rgb [1 2 3] :mass 4)"));
    assert_eq!(held.len(), size_of::<Body>());
    assert_eq!(held[offset_of!(Body, id)..][..4], 258_u32.to_le_bytes());
    assert_eq!(held[offset_of!(Body, at)..][..16], [1.5_f64.to_le_bytes(), 2.5_f64.to_le_bytes()].concat());
    assert_eq!(held[offset_of!(Body, rgb)..][..3], [1, 2, 3]);
    assert_eq!(held[offset_of!(Body, mass)..][..8], 4_f64.to_le_bytes());
}

#[test]
fn small_numbers_of_a_record_lie_as_those_of_a_c_struct() {
    let mixed = "(record m (a :uint8) x (b :uint16) (c (vector :uint8 f g h)) (d :int32) (e :uint8))";
    let held = bytes(&format!("{mixed} (m :a 1 :x 'x :b 515 :c [4 5 6] :d -2 :e 7)"));
    assert_eq!(held.len(), size_of::<Mixed>());
    assert_eq!(held[offset_of!(Mixed, a)], 1);
    assert_eq!(held[offset_of!(Mixed, b)..][..2], 515_u16.to_le_bytes());
    assert_eq!(held[offset_of!(Mixed, c)..][..3], [4, 5, 6]);
    assert_eq!(held[offset_of!(Mixed, d)..][..4], (-2_i32).to_le_bytes());
    assert_eq!(held[offset_of!(Mixed, e)], 7);
}

#[test]
fn a_type_is_also_its_fields_types() {
    let loaded =
        loaded_in_turn(&["(record p (x :float64)) (const p0 (p :x 1))", "(record p (x :int8))", "(= p0 (p :x 1))"]);
    assert_eq!(loaded, "false");
    let loaded = loaded_in_turn(&[
        "(record p (x (vector :int8 y))) (const p0 (p :y 1))",
        "(record p (x (vector :int8 y)))",
        "(= p0 (p :y 1))",
    ]);
    assert_eq!(loaded, "true");
}

#[test]
fn a_call_with_its_keywords_written_out_follows_a_definition_loaded_again() {
    let turn = |again: &str| loaded_in_turn(&["(record r x (y :default 1))", "(fn made () (r :x 5))", again, "(made)"]);
    assert_eq!(turn("(record r x (y :default 1))"), "#[user/r :x 5 :y 1]");
    assert_eq!(turn("(record r x (y :default 1.0))"), "#[user/r :x 5 :y 1.0]");
    assert_eq!(turn("(record r (y :default 2) x)"), "#[user/r :y 2 :x 5]");
    assert_eq!(turn("(record r (x :uint8))"), "#[user/r :x 5]");
    assert_eq!(turn("(record r z)"), "1:13: unknown keyword: :x");
    assert_eq!(turn("(fn r (args...) args)"), "(:x 5)");
    assert_eq!(turn("(macro r (args...) 1)"), "1:13: undefined function: r");
}

#[test]
fn a_call_with_its_keywords_written_out_makes_its_record_at_once() {
    let text = "(record r x (n :uint8 :default 1) (m (vector :float64 a b) :default [0 0]) (d :default (list x)))";
    for (form, makes) in [
        ("(r :x 1 :d 2)", true),
        ("(r :d 1 :b 5 :x 1)", true),
        ("(r :x 1 :m [1 2] :d 4 :n 5)", true),
        ("(r :x 1)", false),
        ("(r :d 1)", false),
        ("(r :x 1 :d 2 :m [1 2] :a 3)", false),
        ("(r :x 1 :d 2 :x 3)", false),
        ("(r :x 1 :d 2 :z 3)", false),
        ("(r ':x 1 ':d 2)", true),
    ] {
        let mut interpreter = interpreter();
        let listing = Rc::new(RefCell::new(String::new()));
        let shown = Rc::clone(&listing);
        interpreter.load(text).unwrap();
        interpreter.disassemble(move |text| shown.borrow_mut().push_str(text));
        interpreter.load(form).ok();
        assert_eq!(listing.borrow().contains("  make #user/r :"), makes, "{form}");
    }
    let mut interpreter = interpreter();
    let listing = Rc::new(RefCell::new(String::new()));
    let shown = Rc::clone(&listing);
    interpreter.load("(record (p :maker new) x)").unwrap();
    interpreter.disassemble(move |text| shown.borrow_mut().push_str(text));
    assert_eq!(super::shown(interpreter.load("(new :x 1)")), "#[user/p :x 1]");
    assert!(listing.borrow().contains("  make #user/new :x"), "{}", listing.borrow());
}

#[test]
fn type_predicate_tells_whether_a_value_is_of_a_type() {
    each(&[
        ("(list (type? (point :x 1) '#point) (type? 5 '#point) (type? (point :x 1) :int))", "(true false false)"),
        (
            "(map (fn (x) (type? x (type x))) (list 1 1.5 \"a\" 'a :a true () '(1) {} [1] (fn () 1) (point :x 1)))",
            "(true true true true true true true true true true true true)",
        ),
        (
            "(list (type? :a :symbol) (type? :a :keyword) (type? 1 :float64) (type? 100000000000000000000 :int))",
            "(false true false true)",
        ),
        (
            "(record vector x) (list (type? [1] :vector) (type? [1] '#vector) (type? (vector :x 1) '#vector) (type? (vector :x 1) :vector))",
            "(true false true false)",
        ),
        ("(type? (point :x 1) 'point)", "2:1: not a type: point"),
        ("(type? 5 '#other)", "2:1: not a type: #user/other"),
        (
            "(list (type? 5 :number) (type? 1.5 :number) (type? (point :x 1) :number) (type? 5 :int))",
            "(true true false true)",
        ),
        ("(type? 5 'record)", "2:1: not a type: record"),
        ("(type? 5 'int)", "2:1: not a type: int"),
        ("(type? 5 '#/int)", "2:1: not a type: #/int"),
        ("(type? 5 \"int\")", "2:1: not a type: \"int\""),
        ("(type? 5)", "2:1: wrong number of arguments: type?"),
    ]);
}

#[test]
fn a_record_is_still_of_its_type_when_another_takes_its_name() {
    let loaded = loaded_in_turn(&["(record p x) (const p0 (p :x 1))", "(record p y)", "(type? p0 '#p)"]);
    assert_eq!(loaded, "true");
}
