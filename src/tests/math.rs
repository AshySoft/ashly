use super::numbers::left_to_run;
use super::{load, loaded_in_turn};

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
    assert_eq!(load("(math:sin 0)"), "1:2: no module math: math:sin");
    assert_eq!(load("(require (ashly math) :as m) (list (m:sin 0) (m:cos 0))"), "(0.0 1.0)");
    assert_eq!(load("(require (ashly math) :as m) (math:cos 0)"), "1:31: no module math: math:cos");
    assert_eq!(load("(fn log (x) x) (log 2)"), "2");
}

#[test]
fn pi_is_a_constant_of_math() {
    assert_eq!(
        math("(list math:pi math:pi (* 2 math:pi) 'math:pi)"),
        "(3.141592653589793 3.141592653589793 6.283185307179586 math:pi)"
    );
    assert_eq!(
        math("(macro m () '(* 2 math:pi)) (fn f () math:pi) (list (m) (f))"),
        "(6.283185307179586 3.141592653589793)"
    );
    assert_eq!(math("(set math:pi 3)"), "1:1: constant: math:pi");
    assert_eq!(math("(const math:pi 3)"), "1:1: another module's name: math:pi");
    assert_eq!(load("(list math:pi)"), "1:7: no module math: math:pi");
    assert_eq!(load("(const pi 3) (list pi pi)"), "(3 3)");
}

#[test]
fn sines_and_cosines_take_radians_and_give_floats() {
    each(&[
        ("(math:sin 0)", "0.0"),
        ("(math:sin (/ math:pi 2))", "1.0"),
        ("(math:sin -0.5)", "-0.479425538604203"),
        ("(math:cos 0)", "1.0"),
        ("(math:cos math:pi)", "-1.0"),
        ("(math:tan 0.0)", "0.0"),
        ("(math:tan (/ math:pi 4))", "0.9999999999999999"),
        ("(math:asin 1)", "1.5707963267948966"),
        ("(math:asin -1.0)", "-1.5707963267948966"),
        ("(math:acos -1)", "3.141592653589793"),
        ("(math:acos 1)", "0.0"),
    ]);
}

#[test]
fn atan_gives_the_angle_of_a_tangent_or_a_point() {
    each(&[
        ("(math:atan 0)", "0.0"),
        ("(math:atan 1)", "0.7853981633974483"),
        ("(math:atan 1 :x 1)", "0.7853981633974483"),
        ("(math:atan 1 :x -1)", "2.356194490192345"),
        ("(math:atan -1 :x -1)", "-2.356194490192345"),
        ("(math:atan 2.0 :x 0)", "1.5707963267948966"),
        ("(math:atan 0 :x -1)", "3.141592653589793"),
        ("(math:atan 0 :x 0)", "0.0"),
        ("(math:atan 0 :x 3)", "0.0"),
    ]);
}

#[test]
fn hyperbolic_functions_give_floats() {
    each(&[
        ("(math:sinh 0)", "0.0"),
        ("(math:cosh 0)", "1.0"),
        ("(math:tanh 1)", "0.7615941559557649"),
        ("(math:asinh 0)", "0.0"),
        ("(math:acosh 1)", "0.0"),
        ("(math:atanh 0)", "0.0"),
        ("(floor (* 1000 (math:sinh 1)))", "1_175.0"),
        ("(floor (* 1000 (math:asinh -1)))", "-882.0"),
        ("(floor (* 1000 (math:acosh 2)))", "1_316.0"),
        ("(floor (* 1000 (math:atanh 0.5)))", "549.0"),
    ]);
}

#[test]
fn a_number_without_an_angle_or_a_finite_result_is_an_error() {
    for (call, error) in [
        ("(math:asin 1.5)", "not between -1 and 1: 1.5"),
        ("(math:acos 2)", "not between -1 and 1: 2"),
        ("(math:acos -2)", "not between -1 and 1: -2"),
        ("(math:atanh 1.5)", "not between -1 and 1: 1.5"),
        ("(math:atanh 1)", "float out of range: math:atanh"),
        ("(math:atanh -1)", "float out of range: math:atanh"),
        ("(math:acosh 0.5)", "below 1: 0.5"),
        ("(math:acosh -3)", "below 1: -3"),
        ("(math:sinh 1000)", "float out of range: math:sinh"),
        ("(math:cosh -1000)", "float out of range: math:cosh"),
    ] {
        assert_eq!(math(&format!("(list\n  {call})")), format!("2:3: {error}"));
    }
}

#[test]
fn math_and_pow_give_the_libm_crates_last_digit_on_every_system() {
    each(&[
        ("(math:cosh 0.9008966719419211)", "1.4340074104334788"),
        ("(math:atanh -0.2971670896697336)", "-0.30640941058233817"),
        ("(math:log 13.066610859143758)", "2.57006018713529"),
        ("(pow 1.5872014900697418 -1.8859744753210688)", "0.41842059348892124"),
    ]);
}

#[test]
fn trigonometric_functions_take_one_number() {
    for name in ["sin", "cos", "tan", "asin", "acos", "atan", "sinh", "cosh", "tanh", "asinh", "acosh", "atanh"] {
        assert_eq!(math(&format!("(math:{name} 'a)")), "1:1: not of type :number: a");
        assert_eq!(math(&format!("(math:{name} \"1\")")), "1:1: not of type :number: \"1\"");
        assert_eq!(math(&format!("(math:{name})")), format!("1:1: wrong number of arguments: math:{name}"));
    }
    assert_eq!(math("(math:sin 1 2)"), "1:1: wrong number of arguments: math:sin");
    assert_eq!(math("(math:atan 1 2)"), "1:1: not a keyword: 2");
    assert_eq!(math("(math:atan 1 :x)"), "1:1: no value for keyword: :x");
    assert_eq!(math("(math:atan 1 :y 2)"), "1:1: unknown keyword: :y");
    assert_eq!(math("(math:atan 1 :x 'a)"), "1:1: not of type :number: a");
}

#[test]
fn math_gives_a_float32_of_float32s_and_a_float64_otherwise() {
    each(&[
        (
            "(list (math:sin 1.0f) (math:sin 1) (math:sin (vector :float32 0 1)))",
            "(0.84147096f 0.8414709848078965 [0.0f 0.84147096f])",
        ),
        (
            "(list (math:log 8.0f :base 2) (math:log 8.0f :base 2.0) (math:atan 1.0f :x 2) (math:atan 1.0f :x 2.0))",
            "(3.0f 3.0 0.4636476f 0.4636476090008061)",
        ),
    ]);
    assert_eq!(math("(list (* 2.0f math:pi) (math:cosh 100.0f))"), "1:24: float out of range: math:cosh");
}

#[test]
fn an_integer_beside_a_float32_becomes_the_nearest_float32_first() {
    each(&[
        ("(list (math:atan 1.0f :x 305322234) (math:log 295981921377 :base 2.0f))", "(0.000000003275228f 38.106716f)"),
        (
            "(math:log (pow 10 39) :base 2.0f)",
            "1:1: float out of range: 1_000_000_000_000_000_000_000_000_000_000_000_000_000",
        ),
        (
            "(math:atan 1.0f :x (pow 10 39))",
            "1:1: float out of range: 1_000_000_000_000_000_000_000_000_000_000_000_000_000",
        ),
    ]);
}

#[test]
fn log_gives_the_natural_logarithm() {
    each(&[
        ("(math:log 1)", "0.0"),
        ("(math:log 10)", "2.302585092994046"),
        ("(math:log 2.718281828459045)", "1.0"),
        ("(math:log 0.5)", "-0.6931471805599453"),
    ]);
}

#[test]
fn log_takes_a_base() {
    each(&[
        ("(math:log 8 :base 2)", "3.0"),
        ("(math:log 1000 :base 10)", "3.0"),
        ("(math:log 243 :base 3)", "5.0"),
        ("(math:log 0.25 :base 2)", "-2.0"),
    ]);
    each(&[
        ("(math:log 8 :base 0.5)", "-3.0"),
        ("(math:log 2 :base 4)", "0.5"),
        ("(math:log 1 :base 0.5)", "0.0"),
        ("(math:log 125 :base 5.0)", "3.0"),
    ]);
    each(&[("(every? (fn (n) (= (math:log (pow 10 n) :base 10) (float64 n))) 19)", "true")]);
    each(&[("(every? (fn (n) (= (math:log (pow 2 n) :base 2) (float64 n))) 63)", "true")]);
}

#[test]
fn log_of_what_has_no_logarithm_is_an_error() {
    each(&[
        ("(math:log 0)", "1:1: logarithm of 0"),
        ("(math:log -1.5)", "1:1: logarithm of -1.5"),
        ("(math:log 8 :base 1)", "1:1: logarithm to base 1"),
        ("(math:log 8 :base 1.0)", "1:1: logarithm to base 1.0"),
        ("(math:log 8 :base 0)", "1:1: logarithm to base 0"),
        ("(math:log 8 :base -2)", "1:1: logarithm to base -2"),
        ("(math:log 'a)", "1:1: not of type :number: a"),
        ("(math:log 8 :base 'a)", "1:1: not of type :number: a"),
        ("(math:log 8 2)", "1:1: not a keyword: 2"),
        ("(math:log)", "1:1: wrong number of arguments: math:log"),
    ]);
}

#[test]
fn log_of_an_integer_past_the_greatest_float_is_out_of_range() {
    assert_eq!(math("(math:log (pow 10 400))"), format!("1:1: float out of range: 10{}", "_000".repeat(133)));
}

#[test]
fn log_to_base_two_or_ten_computes_as_log2_and_log10() {
    each(&[
        (
            "(list (math:log 10 :base 2) (math:log 3 :base 2) (math:log 12345 :base 2.0))",
            "(3.321928094887362 1.584962500721156 13.591639216030144)",
        ),
        (
            "(list (math:log 2 :base 10) (math:log 5 :base 10.0f) (math:log 0.5 :base 10))",
            "(0.3010299956639812 0.69897f -0.3010299956639812)",
        ),
    ]);
}

#[test]
fn exp_raises_e_to_a_power() {
    each(&[
        (
            "(list (math:exp 0) (math:exp 1) (math:exp -1) (math:exp 1.0f) (math:exp -1000))",
            "(1.0 2.7182818284590455 0.36787944117144233 2.7182817f 0.0)",
        ),
        ("(math:exp (vector :float32 0 1))", "[1.0f 2.7182817f]"),
        ("(math:exp 710)", "1:1: float out of range: math:exp"),
        ("(math:exp 'a)", "1:1: not of type :number: a"),
    ]);
}

#[test]
fn hypot_gives_the_square_root_of_the_sum_of_squares_without_overflowing_midway() {
    each(&[
        (
            "(list (math:hypot 3 4) (math:hypot 1 2 2) (math:hypot -3) (math:hypot 3.0f 4) (math:hypot 0 0))",
            "(5.0 3.0 3.0 5.0f 0.0)",
        ),
        (
            "(list (math:hypot [3 5] [4 12]) (< (math:hypot (/ float64-max 2) (/ float64-max 2)) float64-max))",
            "([5.0 13.0] true)",
        ),
        ("(= (math:hypot 1.5 2 3.25 4) (math:hypot (math:hypot (math:hypot 1.5 2) 3.25) 4))", "true"),
        ("(math:hypot float64-max float64-max)", "1:1: float out of range: math:hypot"),
        ("(math:hypot 1 'a)", "1:1: not of type :number: a"),
        ("(math:hypot)", "1:1: wrong number of arguments: math:hypot"),
    ]);
}

#[test]
fn fma_multiplies_and_adds_rounding_once() {
    each(&[
        (
            "(list (math:fma 2 3 4) (math:fma 0.1 10 -1) (+ (* 0.1 10) -1) (math:fma 1.5f 2 0.25f) (math:fma 1.5f 2 0.25))",
            "(10 0.00000000000000005551115123125783 0.0 3.25f 3.25)",
        ),
        ("(= (math:fma (pow 2 64) (pow 2 64) 1) (+ (pow 2 128) 1))", "true"),
        ("(math:fma [1 2] 3 [1.0 0.5])", "[4.0 6.5]"),
        ("(math:fma float64-max 2 0)", "1:1: float out of range: math:fma"),
        ("(math:fma 1 2 'a)", "1:1: not of type :number: a"),
        ("(math:fma 1 2)", "1:1: wrong number of arguments: math:fma"),
    ]);
}
