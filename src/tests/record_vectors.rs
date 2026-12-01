use super::{load, loaded_in_turn};

const PIXEL: &str = "(record pixel (r :uint8) (gb (vector :uint8 g b) :default [0 0]))
(fn px (n) (pixel :r (mod n 256) :g (mod (* 7 n) 256)))
(const v (vector '#pixel (map '#px 3)))\n";

fn each(cases: &[(&str, &str)]) {
    for (form, shown) in cases {
        assert_eq!(load(&format!("{PIXEL}{form}")), *shown, "{form}");
    }
}

#[test]
fn vector_takes_a_type_of_numbers_and_records_of_it() {
    each(&[
        ("v", "[#user/pixel #[:r 0 :gb [:uint8 0 0]] #[:r 1 :gb [:uint8 7 0]] #[:r 2 :gb [:uint8 14 0]]]"),
        (
            "(list (vector '#pixel ()) (vector-type v) (type v) (vector? v) (length (vector '#pixel v)))",
            "([#user/pixel] #user/pixel (vector #user/pixel) true 3)",
        ),
        ("(vector '#pixel '(1))", "4:1: not of type #user/pixel: 1"),
        (
            "(record other (r :uint8)) (vector '#pixel (list (px 1) (other :r 1)))",
            "4:27: not of type #user/pixel: #[user/other :r 1]",
        ),
        ("(vector '#other 3)", "4:1: not a vector's type: #user/other"),
        ("(vector 'pixel 3)", "4:1: not a vector's type: pixel"),
        ("(record named n (m :uint8)) (vector '#named 3)", "4:29: not a type of numbers: #user/named"),
        ("(record unit) (vector '#unit (list (unit)))", "4:15: not a type of numbers: #user/unit"),
        ("(vector-type '(1))", "4:1: not of type :vector: (1)"),
    ]);
}

#[test]
fn fill_takes_a_record_type_and_a_record_of_it() {
    each(&[
        ("(fill '#pixel 2 :with (px 1))", "[#user/pixel #[:r 1 :gb [:uint8 7 0]] #[:r 1 :gb [:uint8 7 0]]]"),
        ("(= (fill '#pixel 5000 :with (px 3)) (vector '#pixel (repeat (px 3) :n 5000)))", "true"),
        ("(fill '#pixel 1)", "4:1: not of type #user/pixel: 0"),
    ]);
}

#[test]
fn a_vector_of_records_is_read_as_a_vector_is() {
    each(&[
        ("(list (get (nth v 2) :g) (get (get v 1) :r) (has-key? v 2) (has-key? v 3))", "(14 1 true false)"),
        ("(nth v 3)", "4:1: no such element: 3"),
        ("(let ((sum 0)) (for (p v) (set sum (+ sum (get p :g)))) sum)", "21"),
        (
            "(list (map (fn (p) (get p :r)) v) (= (collect v) (map '#px 3)) (let (([a b c] v)) (get c :r)))",
            "((0 1 2) true 2)",
        ),
        ("(list (position (is (px 2)) v) (has? v (px 1)) (has? v 1) (length (list v...)))", "(2 true false 3)"),
        (
            "(list (= v (vector '#pixel (map '#px 3))) (= v (map '#px 3)) (= (vector '#pixel ()) [:int64]) (= v [1 2 3]))",
            "(true false true false)",
        ),
        ("(broadcast (fn (p) (get p :g)) v)", "[0 7 14]"),
        ("(= (broadcast 'identity v) v)", "true"),
    ]);
}

#[test]
fn a_vector_of_records_is_put_into_and_added_to() {
    each(&[
        ("(list (get (nth (put v 1 (px 9)) 1) :g) (get (nth v 1) :g))", "(63 7)"),
        ("(map (fn (p) (get p :r)) (put v 1 (slice v :to 2)))", "(0 0 1)"),
        ("(map (fn (p) (get p :r)) (append v (px 5) v... (list (px 6))...))", "(0 1 2 5 0 1 2 6)"),
        ("(vector-type (append (vector '#pixel ()) (px 5)))", "#user/pixel"),
        ("(put v 0 5)", "4:1: not of type #user/pixel: 5"),
        ("(put v 0 [5])", "4:1: not of type #user/pixel: 5"),
        ("(append v 5)", "4:1: not of type #user/pixel: 5"),
        ("(append v [1]...)", "4:1: not of type #user/pixel: 1"),
        ("(append [1] (px 1))", "4:1: not of type :number: #[user/pixel :r 1 :gb [:uint8 7 0]]"),
    ]);
}

#[test]
fn what_keeps_the_kind_of_a_vector_of_records_gives_one() {
    let shown = |form: &str, rows: &str| {
        let form = format!("(let ((w {form})) (list (vector-type w) (map (fn (p) (get p :r)) w)))");
        assert_eq!(load(&format!("{PIXEL}{form}")), format!("(#user/pixel {rows})"), "{form}");
    };
    shown("(slice v :from 1)", "(1 2)");
    shown("(reverse v)", "(2 1 0)");
    shown("(filter (fn (p) (= (get p :r) 1)) v)", "(1)");
    shown("(sort v :by (fn (p) (- (get p :r))))", "(2 1 0)");
    shown("(distinct (append v v...))", "(0 1 2)");
    shown("(first (partition v 2))", "(0 1)");
}

#[test]
fn arithmetic_and_order_take_no_vector_of_records() {
    each(&[
        (
            "(+ v 1)",
            "4:1: not of type :number: [#user/pixel #[:r 0 :gb [:uint8 0 0]] #[:r 1 :gb [:uint8 7 0]] #[:r 2 :gb [:uint8 14 0]]]",
        ),
        (
            "(+ [1 2 3] v)",
            "4:1: not of type :number: [#user/pixel #[:r 0 :gb [:uint8 0 0]] #[:r 1 :gb [:uint8 7 0]] #[:r 2 :gb [:uint8 14 0]]]",
        ),
        ("(abs (slice v :to 0))", "4:1: not of type :number: [#user/pixel]"),
        ("(gcd [1 2 3] (slice v :to 0))", "4:1: not of type :number: [#user/pixel]"),
        ("(max (slice v :to 0) 1)", "4:1: can't be ordered: [#user/pixel]"),
        ("(~= (slice v :to 0) (slice v :to 0))", "4:1: not of type :number: [#user/pixel]"),
        ("(sort v)", "4:1: can't be ordered: #[user/pixel :r 0 :gb [:uint8 0 0]]"),
        ("(macro m () (list 'quote (slice v :to 0))) (m)", "4:44: record in code: [#user/pixel]"),
        (
            "(table v 1)",
            "4:1: not a key: [#user/pixel #[:r 0 :gb [:uint8 0 0]] #[:r 1 :gb [:uint8 7 0]] #[:r 2 :gb [:uint8 14 0]]]",
        ),
    ]);
}

#[test]
fn a_vector_of_records_of_any_size_holds_what_a_list_would() {
    for (fields, made) in [
        ("(n :uint8) (m (vector :uint8 p q))", ":n (mod i 200) :m (vector :uint8 (list (mod i 7) 1))"),
        ("(n :int32) (m (vector :int16 p q r s))", ":n i :m (vector :int16 (list i 1 2 (- i)))"),
        ("(n :uint8) (m (vector :float p q))", ":n (mod i 200) :m (vector :float (list i 0.5))"),
        (
            "(n :int32) (m (vector :int64 a b c d e f g h i j k l m0 n0 o p q r s t u v w x y z aa ab ac ad ae af))",
            ":n i :m (vector :int64 (repeat i :n 32))",
        ),
    ] {
        let text = format!(
            "(record t {fields}) (fn made (i) (t {made}))
            (const l (map '#made 3000)) (const v (vector '#t l))
            (let ((w (append (slice v :from 5) v... (made 7))) (m (append (slice l :from 5) l... (made 7))))
              (set w (put w 100 (slice v :to 40)) m (append (slice m :to 100) (slice l :to 40)... (slice m :from 140)...))
              (list (= (collect v) l) (= (collect w) m) (= w (vector '#t m)) (= (collect (reverse w)) (reverse m)) (= (nth w 101) (nth m 101))))"
        );
        assert_eq!(load(&text), "(true true true true true)", "{fields}");
    }
}

#[test]
fn a_vector_of_records_keeps_its_type_when_another_takes_its_name() {
    let loaded = loaded_in_turn(&[
        PIXEL,
        "(record pixel (r :uint8))",
        "(list (get (nth v 2) :g) (= (append v (nth v 0)) (append v (slice v :to 1)...)))",
    ]);
    assert_eq!(loaded, "(14 true)");
    let loaded = loaded_in_turn(&[PIXEL, "(record pixel (r :uint8))", "(append v (pixel :r 1))"]);
    assert_eq!(loaded, "1:1: not of type #user/pixel: #[user/pixel :r 1]");
}

#[test]
fn brackets_take_a_record_type_first() {
    each(&[
        (
            "(list ['#pixel] ['#pixel (px 1)] (= ['#pixel v...] v))",
            "([#user/pixel] [#user/pixel #[:r 1 :gb [:uint8 7 0]]] true)",
        ),
        ("['#pixel 5]", "4:1: not of type #user/pixel: 5"),
        ("['pixel (px 1)]", "4:1: not a vector's type: pixel"),
        ("['a]", "4:1: not a vector's type: a"),
    ]);
}

#[test]
fn brackets_hold_records_of_one_type_of_numbers() {
    each(&[
        ("(= [(px 0) (px 1) (px 2)] v)", "true"),
        ("[(px 1)]", "[#user/pixel #[:r 1 :gb [:uint8 7 0]]]"),
        ("(list (vector-type [(px 5) v...]) (length [(px 5) v... (list (px 6))...]))", "(#user/pixel 5)"),
        ("(record team (p (vector pixel a b) :default [(px 1) (px 2)])) (get (team) :b :r)", "2"),
        ("(record other (r :uint8)) [(px 1) (other :r 1)]", "4:27: not all of one kind: #[user/other :r 1]"),
        ("[(px 1) 5]", "4:1: not all of one kind: 5"),
        ("[5 (px 1)]", "4:1: not all of one kind: #[user/pixel :r 1 :gb [:uint8 7 0]]"),
        ("[:uint8 (px 1)]", "4:1: not of type :number: #[user/pixel :r 1 :gb [:uint8 7 0]]"),
        ("(record named n) [(named :n 1)]", "4:18: not a type of numbers: #user/named"),
        ("(broadcast (fn (p) (put p :r 9)) (slice v :to 1))", "[#user/pixel #[:r 9 :gb [:uint8 0 0]]]"),
        ("(broadcast (fn (p) 'a) v)", "4:1: not of type :number or a record: a"),
    ]);
}
