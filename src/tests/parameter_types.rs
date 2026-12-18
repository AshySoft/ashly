use super::{interpreter, load};
use crate::ErrorKind;

#[test]
fn a_group_of_names_a_colon_and_a_type_types_each_name_as_a_required_parameter() {
    let area = "(fn area ((w h : :float64) n) (* w h n))";
    assert_eq!(load(&format!("{area} (area 2.0 3.0 2)")), "12.0");
    assert_eq!(load(&format!("{area}\n(area 2.0 3.0)")), "2:1: wrong number of arguments: area");
    assert_eq!(load(&format!("{area}\n(area 2.0 \"x\" 1)")), "2:1: not of type :float64: \"x\", in parameter h");
    assert_eq!(load(&format!("{area}\n(area 2 3.0 1)")), "2:1: not of type :float64: 2, in parameter w");
}

#[test]
fn a_value_of_the_wrong_type_is_an_error_of_kind_type() {
    let error = interpreter().load("(fn f ((n : :int)) n) (f 'a)").expect_err("a symbol is no integer");
    assert_eq!(error.kind(), ErrorKind::Type);
}

#[test]
fn a_parameters_type_is_a_type_a_group_a_vector_type_or_an_integer_width() {
    let defined = "(record point x) (type-group shape point)";
    let typed = [
        (":number", "1.5", "'a", "not of type :number: a"),
        ("point", "(point :x 1)", "1", "not of type point: 1"),
        ("shape", "(point :x 1)", "\"s\"", "not of type shape: \"s\""),
        ("(vector :float64)", "(vector :float64 1)", "[1 2]", "not of type (vector :float64): [1 2]"),
        (":uint8", "255", "300", "not of type :uint8: 300"),
        (":bigint", "(* int64-max 2)", "1", "not of type :bigint: 1"),
    ];
    for (kind, fits, other, error) in typed {
        let f = format!("{defined} (fn f ((v : {kind})) 'taken)");
        assert_eq!(load(&format!("{f} (f {fits})")), "taken", "{kind}");
        assert_eq!(load(&format!("{f}\n(f {other})")), format!("2:1: {error}, in parameter v"));
    }
}

#[test]
fn a_keyword_parameters_type_is_checked_on_the_value_passed_and_on_its_default() {
    let f = "(fn f (x (:scale : :float64) 1.0) (* x scale))";
    assert_eq!(load(&format!("{f} (list (f 2) (f 2 :scale 3.0))")), "(2.0 6.0)");
    assert_eq!(load(&format!("{f}\n(f 2 :scale 3)")), "2:1: not of type :float64: 3, in parameter scale");
    let defaulted = "(fn g ((:scale : :float64) 1) scale)";
    assert_eq!(
        load(&format!("{defaulted}\n(list (g :scale 2.0) (g))")),
        "2:22: not of type :float64: 1, in parameter scale"
    );
}

#[test]
fn a_set_of_a_typed_parameter_is_checked_before_the_value_is_held() {
    assert_eq!(load("(fn f ((n : :int)) (set n 5) n) (f 1)"), "5");
    assert_eq!(load("(fn f ((n : :int)) (set n 1.5))\n(f 1)"), "1:20: not of type :int: 1.5, in parameter n");
    assert_eq!(load("(fn f ((n : :int)) (inc n :by 0.5))\n(f 1)"), "1:20: not of type :int: 1.5, in parameter n");
    let closed = "(fn f ((n : :int)) (list (fn () (set n 'a)) (fn () n)))";
    assert_eq!(
        load(&format!("{closed}\n(let ((made (f 1))) (try (call (first made)) (fn (_ _) (call (nth made 1)))))")),
        "1"
    );
    assert_eq!(load(&format!("{closed}\n(call (first (f 1)))")), "1:33: not of type :int: a, in parameter n");
}

#[test]
fn flet_and_a_function_object_take_parameter_types() {
    assert_eq!(load("(flet ((g ((n : :int)) n)) (g 'x))"), "1:28: not of type :int: x, in parameter n");
    assert_eq!(load("(call (fn ((n : :int)) n) 'x)"), "1:1: not of type :int: x, in parameter n");
}

#[test]
fn a_methods_keyword_parameters_take_types_and_its_positional_ones_only_brackets() {
    let m = "(method m ([a :int] (:by : :int) 1) (+ a by))";
    assert_eq!(load(&format!("{m} (list (m 1) (m 1 :by 2))")), "(2 3)");
    assert_eq!(load(&format!("{m}\n(m 1 :by 2.0)")), "2:1: not of type :int: 2.0, in parameter by");
    assert_eq!(load("(method m ((a : :int)) a)"), "1:12: malformed method");
}

#[test]
fn a_type_where_none_is_taken_is_its_places_own_error() {
    let refused = [
        ("(fn f ((a (b : :int))) a)", "1:8: malformed pattern"),
        ("(fn f ([a : :int]) a)", "1:8: malformed pattern"),
        ("(fn f ({:a (b : :int)}) b)", "1:12: malformed pattern"),
        ("(let (((a : :int) 1)) a)", "1:8: malformed pattern"),
        ("(macro m ((a : :int)) a)", "1:10: malformed parameter list"),
        ("(macro m ((:a : :int) 1) a)", "1:10: malformed parameter list"),
        ("(fn f ((xs : :list)...) xs)", "1:7: malformed parameter list"),
    ];
    for (text, error) in refused {
        assert_eq!(load(text), error, "{text}");
    }
}

#[test]
fn a_typed_group_holds_names_then_a_lone_colon_and_one_type() {
    let refused = [
        ("((:w :h : :int) 0)", "1:7: malformed parameter list"),
        ("((: :int))", "1:7: malformed parameter list"),
        ("((w :))", "1:7: malformed parameter list"),
        ("((w : :int :x))", "1:7: malformed parameter list"),
        ("((w : : :int))", "1:7: not a name: :"),
        ("((x : :int) (x : :int))", "1:7: named twice: x"),
    ];
    for (parameters, error) in refused {
        assert_eq!(load(&format!("(fn f {parameters} 1)")), error, "{parameters}");
    }
}

#[test]
fn a_parameters_type_is_looked_up_at_load_so_a_record_type_comes_above_its_use() {
    assert_eq!(load("(fn f ((w : nope)) w)"), "1:7: not a type: nope");
    assert_eq!(load("(fn f ((p : point)) p)\n(record point x)"), "1:7: not a type: point");
    let error = interpreter().load("(fn f ((w : nope)) w)").expect_err("nope names no type");
    assert_eq!(error.kind(), ErrorKind::Definition);
}
