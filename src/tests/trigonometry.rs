use super::load;

fn each(cases: &[(&str, &str)]) {
    for (form, shown) in cases {
        assert_eq!(load(form), *shown, "{form}");
    }
}

#[test]
fn sines_and_cosines_take_radians_and_give_floats() {
    each(&[
        ("(sin 0)", "0.0"),
        ("(sin (/ pi 2))", "1.0"),
        ("(sin -0.5)", "-0.479425538604203"),
        ("(cos 0)", "1.0"),
        ("(cos pi)", "-1.0"),
        ("(tan 0.0)", "0.0"),
        ("(tan (/ pi 4))", "0.9999999999999999"),
        ("(asin 1)", "1.5707963267948966"),
        ("(asin -1.0)", "-1.5707963267948966"),
        ("(acos -1)", "3.141592653589793"),
        ("(acos 1)", "0.0"),
    ]);
}

#[test]
fn atan_gives_the_angle_of_a_tangent_or_a_point() {
    each(&[
        ("(atan 0)", "0.0"),
        ("(atan 1)", "0.7853981633974483"),
        ("(atan 1 :x 1)", "0.7853981633974483"),
        ("(atan 1 :x -1)", "2.356194490192345"),
        ("(atan -1 :x -1)", "-2.356194490192345"),
        ("(atan 2.0 :x 0)", "1.5707963267948966"),
        ("(atan 0 :x -1)", "3.141592653589793"),
        ("(atan 0 :x 0)", "0.0"),
        ("(atan 0 :x 3)", "0.0"),
    ]);
}

#[test]
fn hyperbolic_functions_give_floats() {
    each(&[
        ("(sinh 0)", "0.0"),
        ("(cosh 0)", "1.0"),
        ("(tanh 1)", "0.7615941559557649"),
        ("(asinh 0)", "0.0"),
        ("(acosh 1)", "0.0"),
        ("(atanh 0)", "0.0"),
        ("(floor (* 1000 (sinh 1)))", "1_175.0"),
        ("(floor (* 1000 (asinh -1)))", "-882.0"),
        ("(floor (* 1000 (acosh 2)))", "1_316.0"),
        ("(floor (* 1000 (atanh 0.5)))", "549.0"),
    ]);
}

#[test]
fn a_number_without_an_angle_or_a_finite_result_is_an_error() {
    for (call, error) in [
        ("(asin 1.5)", "not between -1 and 1: 1.5"),
        ("(acos 2)", "not between -1 and 1: 2"),
        ("(acos -2)", "not between -1 and 1: -2"),
        ("(atanh 1.5)", "not between -1 and 1: 1.5"),
        ("(atanh 1)", "float out of range: atanh"),
        ("(atanh -1)", "float out of range: atanh"),
        ("(acosh 0.5)", "below 1: 0.5"),
        ("(acosh -3)", "below 1: -3"),
        ("(sinh 1000)", "float out of range: sinh"),
        ("(cosh -1000)", "float out of range: cosh"),
    ] {
        assert_eq!(load(&format!("(list\n  {call})")), format!("2:3: {error}"));
    }
}

#[test]
fn trigonometric_functions_take_one_number() {
    for name in ["sin", "cos", "tan", "asin", "acos", "atan", "sinh", "cosh", "tanh", "asinh", "acosh", "atanh"] {
        assert_eq!(load(&format!("({name} 'a)")), "1:1: not a number: a");
        assert_eq!(load(&format!("({name} \"1\")")), "1:1: not a number: \"1\"");
        assert_eq!(load(&format!("({name})")), format!("1:1: wrong number of arguments: {name}"));
    }
    assert_eq!(load("(sin 1 2)"), "1:1: wrong number of arguments: sin");
    assert_eq!(load("(atan 1 2)"), "1:1: not a keyword: 2");
    assert_eq!(load("(atan 1 :x)"), "1:1: no value for keyword: :x");
    assert_eq!(load("(atan 1 :y 2)"), "1:1: unknown keyword: :y");
    assert_eq!(load("(atan 1 :x 'a)"), "1:1: not a number: a");
}
