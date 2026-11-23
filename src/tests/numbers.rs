use super::load;

fn each(cases: &[(&str, &str)]) {
    for (text, expected) in cases {
        assert_eq!(load(text), *expected, "{text}");
    }
}

#[test]
fn plus_and_times_of_no_arguments_give_their_identity() {
    each(&[("(+)", "0"), ("(*)", "1")]);
}

#[test]
fn minus_negates_and_divide_inverts_a_single_argument() {
    each(&[("(- 5)", "-5"), ("(/ 2)", "0"), ("(/ 2.0)", "0.5"), ("(+ 5)", "5"), ("(* 1.5)", "1.5")]);
}

#[test]
fn arithmetic_folds_its_arguments_from_the_left() {
    each(&[("(+ 1 2 3)", "6"), ("(- 10 1 2)", "7"), ("(* 2 3 4)", "24"), ("(/ 100 2 5)", "10")]);
}

#[test]
fn dividing_an_integer_by_an_integer_truncates_toward_zero() {
    each(&[("(/ 7 2)", "3"), ("(/ -7 2)", "-3")]);
}

#[test]
fn a_float_anywhere_makes_every_argument_a_float_before_the_first_step() {
    each(&[("(/ 7 2 1.0)", "3.5"), ("(+ 1 1.0)", "2.0")]);
}

#[test]
fn dividing_by_zero_is_an_error() {
    each(&[
        ("(/ 1 0)", "1:1: division by zero"),
        ("(/ 1.0 0)", "1:1: division by zero"),
        ("(/ 0.0)", "1:1: division by zero"),
    ]);
}

#[test]
fn an_integer_result_past_64_bits_is_an_error() {
    each(&[
        ("(+ 9223372036854775807 1)", "1:1: integer out of range: +"),
        ("(- -9223372036854775808)", "1:1: integer out of range: -"),
        ("(* 4294967296 4294967296)", "1:1: integer out of range: *"),
        ("(/ -9223372036854775808 -1)", "1:1: integer out of range: /"),
    ]);
}

#[test]
fn a_float_result_that_would_be_infinite_is_an_error() {
    let big = format!("1{}.0", "0".repeat(300));
    assert_eq!(load(&format!("(* {big} {big})")), "1:1: float out of range: *");
}

#[test]
fn a_negative_zero_result_becomes_zero() {
    each(&[("(* -1.0 0.0)", "0.0"), ("(/ 0.0 -1.0)", "0.0"), ("(- 0.0)", "0.0")]);
}

#[test]
fn arithmetic_and_comparisons_take_only_numbers() {
    each(&[("(+ 1 'a)", "1:1: not a number: a"), ("(< 2 1 \"3\")", "1:1: not a number: \"3\"")]);
}

#[test]
fn comparisons_hold_between_each_argument_and_the_next() {
    let text = "(list (< 1 2 3) (< 1 3 2) (<= 1 1 2) (> 3 2 1) (>= 2 2 3) (= 1 1 1) (< 1))";
    assert_eq!(load(text), "(true false true true false true true)");
}

#[test]
fn comparisons_compare_integers_and_floats_by_value() {
    let text = "(list (= 1 1.0) (< 1 1.5) (> -1 -1.5) (= 9007199254740993 9007199254740992.0) (> 9007199254740993 9007199254740992.0))";
    assert_eq!(load(text), "(true true true false true)");
}

#[test]
fn comparisons_of_two_integers_hold_by_their_order() {
    let text = "(list (= 1 1) (= 1 2) (< 1 2) (< 1 1) (> 2 1) (> 1 1) (<= 1 1) (<= 2 1) (>= 1 1) (>= 1 2))";
    assert_eq!(load(text), "(true false true false true false true false true false)");
}
