use super::load;

fn each(cases: &[(&str, &str)]) {
    for (form, shown) in cases {
        assert_eq!(load(form), *shown, "{form}");
    }
}

#[test]
fn a_typed_field_left_out_takes_its_types_zero() {
    let fields = "(x :uint8) (f :float64) (g :float) (i :int) (s :string) (l :list) (t :table) (b :boolean)";
    let vectors = "(v (vector :uint8)) (w (vector :uint8 3)) (n (vector :int8 n0 n1))";
    assert_eq!(
        load(&format!("(record p {fields} {vectors}) (p)")),
        "#[user/p :x 0 :f 0.0 :g 0.0 :i 0 :s \"\" :l () :t {} :b false :v [:uint8] :w [:uint8 0 0 0] :n [:int8 0 0]]"
    );
    assert_eq!(load("(record p (n (vector :int8 n0 n1))) (p :n1 5)"), "#[user/p :n [:int8 0 5]]");
}

#[test]
fn a_field_of_a_type_without_a_zero_is_required() {
    each(&[
        ("(record p (s :symbol)) (p)", "1:24: not given: :s"),
        ("(record p (g :generator)) (p)", "1:27: not given: :g"),
        ("(record p (n :number)) (list (p :n 1) (p :n 1.5) (p))", "1:50: not given: :n"),
        ("(record q y) (record p (a q)) (p)", "1:31: not given: :a"),
        ("(record p (x :bigint))", "1:11: not a field's type: :bigint, write :int"),
    ]);
}

#[test]
fn a_held_field_refuses_a_value_its_type_refuses() {
    each(&[
        ("(record p (s :string)) (list (p :s \"a\") (p :s 5))", "1:41: not of type :string: 5, in field :s"),
        ("(record p (s :string)) (list (put (p) :s \"a\") (with (p) {:s 5}))", "1:47: not of type :string: 5"),
        ("(record p (i :int)) (list (p :i (expt 2 70)) (p :i 1.5))", "1:46: not of type :int: 1.5, in field :i"),
        ("(record p (f :float)) (list (p :f 2.5) (p :f 1))", "1:40: not of type :float: 1, in field :f"),
        (
            "(record p (g :generator)) (list (p :g (generator 1)) (p :g (fn (x) x)))",
            "1:54: not of type :generator: #[function], in field :g",
        ),
        (
            "(record p (v (vector :uint8))) (list (p :v [:uint8 1]) (p :v [1]))",
            "1:56: not of type (vector :uint8): [1], in field :v",
        ),
    ]);
}

#[test]
fn a_field_takes_a_record_type_not_of_numbers_and_a_group() {
    let types = "(record orc (hp :default 1)) (record elf) (type-group creature orc elf)";
    each(&[
        (
            &format!("{types} (record p (o orc)) (list (p) (p :o (orc :hp 5)))"),
            "(#[user/p :o #[user/orc :hp 1]] #[user/p :o #[user/orc :hp 5]])",
        ),
        (
            &format!("{types} (record p (c creature)) (list (p :c (elf)) (p :c 5))"),
            "1:116: not of type #user/creature: 5, in field :c",
        ),
    ]);
}

#[test]
fn a_field_of_a_record_type_takes_the_record_its_defaults_make() {
    let next = "(let ((k 0)) (fn next () (set k (+ k 1))))";
    each(&[
        (
            "(record q (y :uint8)) (record p (a q) (b (vector q 2))) (p)",
            "#[user/p :a #[user/q :y 0] :b [#user/q #[:y 0] #[:y 0]]]",
        ),
        (
            &format!("{next} (record q (y :uint8 :default (next))) (record p (a q)) (list (p) (p))"),
            "(#[user/p :a #[user/q :y 1]] #[user/p :a #[user/q :y 2]])",
        ),
    ]);
}

#[test]
fn a_constant_default_is_checked_at_definition_and_a_computed_one_where_it_runs() {
    each(&[
        ("(record p (x :uint8 :default (+ 200 100)))", "1:11: out of range for uint8: 300, in field :x"),
        ("(record p (x :string :default 5))", "1:11: not of type :string: 5, in field :x"),
        (
            "(record p (x :uint8) (y :uint8 :default (+ x 300))) (p :x 1)",
            "1:53: out of range for uint8: 301, in field :y",
        ),
    ]);
}
