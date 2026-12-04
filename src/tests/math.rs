use super::numbers::left_to_run;
use super::{interpreter, load, loaded_in_turn, module, shown};

fn math(text: &str) -> String {
    loaded_in_turn(&["(require (ashly math))", text])
}

fn each(cases: &[(&str, &str)]) {
    for (text, expected) in cases {
        assert_eq!(math(text), *expected, "{text}");
        if !text.contains(['\'', '{', '"']) {
            assert_eq!(math(&left_to_run(text)), *expected, "{text}");
        }
    }
}

#[test]
fn math_is_loaded_by_a_file_that_asks_for_it() {
    assert_eq!(load("(sin 0)"), "1:1: undefined function: sin");
    assert_eq!(load("(#math/sin 0)"), "1:1: no module math: #math/sin");
    assert_eq!(load("(require (ashly math) :as m) (list (#m/sin 0) (#m/cos 0))"), "(0.0 1.0)");
    assert_eq!(load("(require (ashly math) :as m) (#math/cos 0)"), "1:30: no module math: #math/cos");
    assert_eq!(load("(fn log (x) x) (log 2)"), "2");
}

#[test]
fn pi_is_a_constant_of_math() {
    assert_eq!(
        math("(list #math/pi #math/pi (* 2 #math/pi) '#math/pi)"),
        "(3.141592653589793 3.141592653589793 6.283185307179586 #ashly/math/pi)"
    );
    assert_eq!(
        math("(macro m () '(* 2 #math/pi)) (fn f () #math/pi) (list (m) (f))"),
        "(6.283185307179586 3.141592653589793)"
    );
    assert_eq!(math("(set #math/pi 3)"), "1:1: constant: #ashly/math/pi");
    assert_eq!(math("(const #math/pi 3)"), "1:1: another module's name: #ashly/math/pi");
    assert_eq!(load("(list #math/pi)"), "1:1: no module math: #math/pi");
    assert_eq!(load("(const pi 3) (list pi #pi)"), "(3 3)");
}

#[test]
fn call_reaches_math_once_any_file_has_loaded_it() {
    let mut interpreter = interpreter();
    assert_eq!(shown(interpreter.load("(call '#ashly/math/sin 0)")), "1:1: undefined function: #ashly/math/sin");
    module(&mut interpreter, "lib/angles", "(require (ashly math))").unwrap();
    assert_eq!(shown(interpreter.load("(list (call '#ashly/math/sin 0) (map '#ashly/math/cos '(0)))")), "(0.0 (1.0))");
}

#[test]
fn sines_and_cosines_take_radians_and_give_floats() {
    each(&[
        ("(#math/sin 0)", "0.0"),
        ("(#math/sin (/ #math/pi 2))", "1.0"),
        ("(#math/sin -0.5)", "-0.479425538604203"),
        ("(#math/cos 0)", "1.0"),
        ("(#math/cos #math/pi)", "-1.0"),
        ("(#math/tan 0.0)", "0.0"),
        ("(#math/tan (/ #math/pi 4))", "0.9999999999999999"),
        ("(#math/asin 1)", "1.5707963267948966"),
        ("(#math/asin -1.0)", "-1.5707963267948966"),
        ("(#math/acos -1)", "3.141592653589793"),
        ("(#math/acos 1)", "0.0"),
    ]);
}

#[test]
fn atan_gives_the_angle_of_a_tangent_or_a_point() {
    each(&[
        ("(#math/atan 0)", "0.0"),
        ("(#math/atan 1)", "0.7853981633974483"),
        ("(#math/atan 1 :x 1)", "0.7853981633974483"),
        ("(#math/atan 1 :x -1)", "2.356194490192345"),
        ("(#math/atan -1 :x -1)", "-2.356194490192345"),
        ("(#math/atan 2.0 :x 0)", "1.5707963267948966"),
        ("(#math/atan 0 :x -1)", "3.141592653589793"),
        ("(#math/atan 0 :x 0)", "0.0"),
        ("(#math/atan 0 :x 3)", "0.0"),
    ]);
}

#[test]
fn hyperbolic_functions_give_floats() {
    each(&[
        ("(#math/sinh 0)", "0.0"),
        ("(#math/cosh 0)", "1.0"),
        ("(#math/tanh 1)", "0.7615941559557649"),
        ("(#math/asinh 0)", "0.0"),
        ("(#math/acosh 1)", "0.0"),
        ("(#math/atanh 0)", "0.0"),
        ("(floor (* 1000 (#math/sinh 1)))", "1_175.0"),
        ("(floor (* 1000 (#math/asinh -1)))", "-882.0"),
        ("(floor (* 1000 (#math/acosh 2)))", "1_316.0"),
        ("(floor (* 1000 (#math/atanh 0.5)))", "549.0"),
    ]);
}

#[test]
fn a_number_without_an_angle_or_a_finite_result_is_an_error() {
    for (call, error) in [
        ("(#math/asin 1.5)", "not between -1 and 1: 1.5"),
        ("(#math/acos 2)", "not between -1 and 1: 2"),
        ("(#math/acos -2)", "not between -1 and 1: -2"),
        ("(#math/atanh 1.5)", "not between -1 and 1: 1.5"),
        ("(#math/atanh 1)", "float out of range: #ashly/math/atanh"),
        ("(#math/atanh -1)", "float out of range: #ashly/math/atanh"),
        ("(#math/acosh 0.5)", "below 1: 0.5"),
        ("(#math/acosh -3)", "below 1: -3"),
        ("(#math/sinh 1000)", "float out of range: #ashly/math/sinh"),
        ("(#math/cosh -1000)", "float out of range: #ashly/math/cosh"),
    ] {
        assert_eq!(math(&format!("(list\n  {call})")), format!("2:3: {error}"));
    }
}

#[test]
fn math_and_pow_give_the_libm_crates_last_digit_on_every_system() {
    each(&[
        ("(#math/cosh 0.9008966719419211)", "1.4340074104334788"),
        ("(#math/atanh -0.2971670896697336)", "-0.30640941058233817"),
        ("(#math/log 13.066610859143758)", "2.57006018713529"),
        ("(pow 1.5872014900697418 -1.8859744753210688)", "0.41842059348892124"),
    ]);
}

#[test]
fn trigonometric_functions_take_one_number() {
    for name in ["sin", "cos", "tan", "asin", "acos", "atan", "sinh", "cosh", "tanh", "asinh", "acosh", "atanh"] {
        assert_eq!(math(&format!("(#math/{name} 'a)")), "1:1: not of type :number: a");
        assert_eq!(math(&format!("(#math/{name} \"1\")")), "1:1: not of type :number: \"1\"");
        assert_eq!(math(&format!("(#math/{name})")), format!("1:1: wrong number of arguments: #ashly/math/{name}"));
    }
    assert_eq!(math("(#math/sin 1 2)"), "1:1: wrong number of arguments: #ashly/math/sin");
    assert_eq!(math("(#math/atan 1 2)"), "1:1: not a keyword: 2");
    assert_eq!(math("(#math/atan 1 :x)"), "1:1: no value for keyword: :x");
    assert_eq!(math("(#math/atan 1 :y 2)"), "1:1: unknown keyword: :y");
    assert_eq!(math("(#math/atan 1 :x 'a)"), "1:1: not of type :number: a");
}

#[test]
fn math_gives_a_float32_of_float32s_and_a_float64_otherwise() {
    each(&[
        (
            "(list (#math/sin 1.0f) (#math/sin 1) (#math/sin [:float32 0 1]))",
            "(0.84147096f 0.8414709848078965 [0.0f 0.84147096f])",
        ),
        (
            "(list (#math/log 8.0f :base 2) (#math/log 8.0f :base 2.0) (#math/atan 1.0f :x 2) (#math/atan 1.0f :x 2.0))",
            "(3.0f 3.0 0.4636476f 0.4636476090008061)",
        ),
    ]);
    assert_eq!(math("(list (* 2.0f #math/pi) (#math/cosh 100.0f))"), "1:25: float out of range: #ashly/math/cosh");
}

#[test]
fn an_integer_beside_a_float32_becomes_the_nearest_float32_first() {
    each(&[
        (
            "(list (#math/atan 1.0f :x 305322234) (#math/log 295981921377 :base 2.0f))",
            "(0.000000003275228f 38.106716f)",
        ),
        (
            "(#math/log (pow 10 39) :base 2.0f)",
            "1:1: float out of range: 1_000_000_000_000_000_000_000_000_000_000_000_000_000",
        ),
        (
            "(#math/atan 1.0f :x (pow 10 39))",
            "1:1: float out of range: 1_000_000_000_000_000_000_000_000_000_000_000_000_000",
        ),
    ]);
}

#[test]
fn log_gives_the_natural_logarithm() {
    each(&[
        ("(#math/log 1)", "0.0"),
        ("(#math/log 10)", "2.302585092994046"),
        ("(#math/log 2.718281828459045)", "1.0"),
        ("(#math/log 0.5)", "-0.6931471805599453"),
    ]);
}

#[test]
fn log_takes_a_base() {
    each(&[
        ("(#math/log 8 :base 2)", "3.0"),
        ("(#math/log 1000 :base 10)", "3.0"),
        ("(#math/log 243 :base 3)", "5.0"),
        ("(#math/log 0.25 :base 2)", "-2.0"),
    ]);
    each(&[
        ("(#math/log 8 :base 0.5)", "-3.0"),
        ("(#math/log 2 :base 4)", "0.5"),
        ("(#math/log 1 :base 0.5)", "0.0"),
        ("(#math/log 125 :base 5.0)", "3.0"),
    ]);
    each(&[("(every? (fn (n) (= (#math/log (pow 10 n) :base 10) (float64 n))) 19)", "true")]);
    each(&[("(every? (fn (n) (= (#math/log (pow 2 n) :base 2) (float64 n))) 63)", "true")]);
}

#[test]
fn log_of_what_has_no_logarithm_is_an_error() {
    each(&[
        ("(#math/log 0)", "1:1: logarithm of 0"),
        ("(#math/log -1.5)", "1:1: logarithm of -1.5"),
        ("(#math/log 8 :base 1)", "1:1: logarithm to base 1"),
        ("(#math/log 8 :base 1.0)", "1:1: logarithm to base 1.0"),
        ("(#math/log 8 :base 0)", "1:1: logarithm to base 0"),
        ("(#math/log 8 :base -2)", "1:1: logarithm to base -2"),
        ("(#math/log 'a)", "1:1: not of type :number: a"),
        ("(#math/log 8 :base 'a)", "1:1: not of type :number: a"),
        ("(#math/log 8 2)", "1:1: not a keyword: 2"),
        ("(#math/log)", "1:1: wrong number of arguments: #ashly/math/log"),
    ]);
}

#[test]
fn log_of_an_integer_past_the_greatest_float_is_out_of_range() {
    assert_eq!(math("(#math/log (pow 10 400))"), format!("1:1: float out of range: 10{}", "_000".repeat(133)));
}
