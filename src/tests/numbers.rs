use num_bigint::BigUint;

use super::load;
use crate::gcd::gcd;
use crate::reader::number;

fn each(cases: &[(&str, &str)]) {
    for (text, expected) in cases {
        assert_eq!(load(text), *expected, "{text}");
        if !text.contains(['\'', '{', '"']) {
            assert_eq!(load(&left_to_run(text)), *expected, "{text}");
        }
    }
}

pub(super) fn left_to_run(text: &str) -> String {
    let parts = text.split_inclusive([' ', '(', ')']);
    let mut inside = 0_usize;
    parts
        .map(|part| {
            let token = part.trim_end_matches([' ', '(', ')']);
            let bracketed = inside > 0;
            inside = (inside + part.matches('[').count()).saturating_sub(part.matches(']').count());
            if number(token).is_some() && !bracketed {
                part.replacen(token, &format!("(identity {token})"), 1)
            } else {
                part.to_owned()
            }
        })
        .collect()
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
fn an_integer_result_past_64_bits_is_exact() {
    each(&[
        ("(+ 9223372036854775807 1)", "9_223_372_036_854_775_808"),
        ("(- -9223372036854775808)", "9_223_372_036_854_775_808"),
        ("(* 4294967296 4294967296)", "18_446_744_073_709_551_616"),
        ("(/ -9223372036854775808 -1)", "9_223_372_036_854_775_808"),
        ("(* 1000000000000 1000000000000 1000000000000)", "1_000_000_000_000_000_000_000_000_000_000_000_000"),
        ("(- (+ 9223372036854775807 10) 10)", "9_223_372_036_854_775_807"),
        ("(- 18446744073709551616 18446744073709551615)", "1"),
        ("(/ 18446744073709551616 4294967296)", "4_294_967_296"),
    ]);
}

#[test]
fn division_past_64_bits_rounds_as_below() {
    each(&[
        (
            "(list (/ 100000000000000000007 10) (/ -100000000000000000007 10))",
            "(10_000_000_000_000_000_000 -10_000_000_000_000_000_000)",
        ),
        ("(list (mod 100000000000000000007 10) (mod -100000000000000000007 10))", "(7 3)"),
        ("(list (mod 100000000000000000007 -10) (rem -100000000000000000007 10))", "(-3 -7)"),
        ("(list (mod 5 100000000000000000000) (mod -5 100000000000000000000))", "(5 99_999_999_999_999_999_995)"),
        ("(list (mod 100000000000000000000 10) (rem -100000000000000000000 -10))", "(0 0)"),
    ]);
    for operator in ["/", "mod", "rem"] {
        each(&[(&format!("({operator} 100000000000000000000 0)"), "1:1: division by zero")]);
    }
}

#[test]
fn an_integer_past_a_million_bits_is_an_error() {
    let most = "(let ((n (pow 2 999999)) (most (+ n (- n 1))))";
    for (form, expected) in [
        (format!("{most} (- most most))"), "0"),
        (format!("{most} (+ most 1))"), "1:48: integer too large: +"),
        (format!("{most} (- (- most) 1))"), "1:48: integer too large: -"),
        (format!("{most} (* most 2))"), "1:48: integer too large: *"),
        (format!("{most} (lcm most n))"), "1:48: integer too large: lcm"),
        (
            format!(
                "(require (ashly bits)) {most} (list (zero? (lcm most n 0)) (= (bits:and most n) n) (= (abs (- most)) most)))"
            ),
            "(true true true)",
        ),
    ] {
        assert_eq!(load(&form), expected, "{form}");
    }
}

#[test]
fn integers_and_floats_compare_exactly_past_64_bits() {
    each(&[
        ("(= 18446744073709551616 18446744073709551616.0 (pow 2 64))", "true"),
        (
            "(list (= 18446744073709551617 18446744073709551616.0) (< 18446744073709551616.0 18446744073709551617))",
            "(false true)",
        ),
        (
            "(list (< 1 18446744073709551616) (> 1.5 18446744073709551616) (> -1 -18446744073709551616))",
            "(true false true)",
        ),
        (
            "(list (< -18446744073709551616 -1.5) (<= 18446744073709551616 18446744073709551616) (>= 2 18446744073709551616))",
            "(true true false)",
        ),
        (
            "(list (< (pow 10 400) float64-max) (> (- (pow 10 400)) float64-min) (< float64-max (pow 10 400)))",
            "(false false true)",
        ),
        (
            "(list (max 1 18446744073709551616 2.5) (min 1 -18446744073709551616 2.5) (sort '(1 18446744073709551616 -18446744073709551616 2.5)))",
            "(18_446_744_073_709_551_616 -18_446_744_073_709_551_616 (-18_446_744_073_709_551_616 1 2.5 18_446_744_073_709_551_616))",
        ),
        ("(list (zero? (pow 2 70)) (plus? (pow 2 70)) (minus? (- (pow 2 70))))", "(false true true)"),
    ]);
}

#[test]
fn integers_past_64_bits_compare_by_sign_then_length_then_digits_from_the_most_significant() {
    each(&[
        (
            "(list (< (pow 2 64) (pow 2 128)) (< (- (pow 2 128)) (- (pow 2 64))) (< (- (pow 2 128)) (pow 2 64)) (< (+ (pow 2 127) 1) (+ (pow 2 127) (pow 2 64))))",
            "(true true true true)",
        ),
        (
            "(list (= (pow 2 100) (* (pow 2 50) (pow 2 50))) (= (pow 2 100) (- (pow 2 100))) (= (pow 2 100) (+ (pow 2 100) 1)))",
            "(true false false)",
        ),
    ]);
}

#[test]
fn an_integer_past_64_bits_a_float_holds_exactly_hashes_as_that_float_whichever_limbs_hold_its_bits() {
    each(&[(
        "(map (fn (n) (length (distinct (list (list n) (list (float64 n)))))) (list (+ (pow 2 100) (pow 2 48)) (- (+ (pow 2 127) (pow 2 75))) (pow 2 1023)))",
        "(1 1 1)",
    )]);
}

#[test]
fn an_integer_past_the_greatest_float_is_out_of_range_for_one() {
    for form in [
        "(+ 1.0 (pow 10 400))",
        "(/ 1.0 (pow 10 400))",
        "(sqrt (pow 10 400))",
        "(float64 (pow 10 400))",
        "(pow 2.0 (pow 10 400))",
    ] {
        assert_eq!(load(form), format!("1:1: float out of range: 10{}", "_000".repeat(133)), "{form}");
    }
    each(&[
        ("(+ 1.0 100000000000000000000)", "100_000_000_000_000_000_000.0"),
        (
            "(list (float64 9007199254740993000000000000) (float64 -18446744073709551616) (sqrt 100000000000000000000))",
            "(9_007_199_254_740_993_000_000_000_000.0 -18_446_744_073_709_552_000.0 10_000_000_000.0)",
        ),
        ("(pow 1.5 (pow 10 300))", "1:1: float out of range: pow"),
    ]);
}

#[test]
fn numbers_past_64_bits_are_integers() {
    each(&[
        (
            "(list (type 18446744073709551616) (int? 18446744073709551616) (number? 18446744073709551616) (float? 18446744073709551616))",
            "(:bigint true true false)",
        ),
        (
            "(list (even? 18446744073709551616) (odd? 18446744073709551617) (even? -18446744073709551617))",
            "(true true false)",
        ),
        (
            "(list (sign (pow 10 30)) (sign (- (pow 10 30))) (floor (pow 10 30)) (round (- (pow 10 30))))",
            "(1 -1 1_000_000_000_000_000_000_000_000_000_000 -1_000_000_000_000_000_000_000_000_000_000)",
        ),
        (
            "(list (decimals (pow 10 30) 2) (string (- (pow 10 30))) (number \"18446744073709551616\"))",
            "(\"1000000000000000000000000000000.00\" \"-1000000000000000000000000000000\" 18_446_744_073_709_551_616)",
        ),
    ]);
}

#[test]
fn a_number_past_64_bits_is_a_key_as_its_float_is() {
    each(&[
        ("(get '{18446744073709551616 a} 18446744073709551616.0)", "a"),
        ("(get '{18446744073709551616.0 a} (pow 2 64))", "a"),
        ("(has-key? '{18446744073709551617 a} 18446744073709551616.0)", "false"),
        (
            "(list (distinct (list (pow 3 90) (float64 (pow 2 90)) (pow 2 90) (pow 3 90))) (case (pow 2 64) (18446744073709551616 'yes)))",
            "((8_727_963_568_087_712_425_891_397_479_476_727_340_041_449 1_237_940_039_285_380_300_000_000_000.0) yes)",
        ),
        ("(length (distinct (list '(18446744073709551616) '(18446744073709551616.0))))", "1"),
    ]);
}

#[test]
fn going_over_integers_past_64_bits_is_as_below() {
    each(&[
        (
            "(range 9223372036854775806 9223372036854775809)",
            "(9_223_372_036_854_775_806 9_223_372_036_854_775_807 9_223_372_036_854_775_808 9_223_372_036_854_775_809)",
        ),
        (
            "(range (pow 2 64) (- (pow 2 64) 4) :by -2)",
            "(18_446_744_073_709_551_616 18_446_744_073_709_551_614 18_446_744_073_709_551_612)",
        ),
        ("(range 0 (pow 2 64) :by (pow 2 63))", "(0 9_223_372_036_854_775_808 18_446_744_073_709_551_616)"),
        ("(range 9223372036854775807 9223372036854775807)", "(9_223_372_036_854_775_807)"),
        (
            "(list (range 1 0) (range (pow 2 64) 0) (range 0 (- (pow 2 64))) (range (pow 2 64) (pow 2 64)))",
            "(() () () (18_446_744_073_709_551_616))",
        ),
        (
            "(let ((seen ())) (for (n (range (pow 2 64) (+ (pow 2 64) 1))) (set seen (cons n seen))) seen)",
            "(18_446_744_073_709_551_617 18_446_744_073_709_551_616)",
        ),
        ("(list (take (pow 2 64) 3) (take (- (pow 2 64)) 3) (find (fn (n) (> n 5)) (pow 2 64)))", "((0 1 2) () 6)"),
        (
            "(list (mismatch (pow 2 64) '(0 1 5)) (collect (take (stream (pow 2 64)) 2)) (zip '(1 2) (pow 2 64)))",
            "(2 (0 1) ((1 18_446_744_073_709_551_616) (2 18_446_744_073_709_551_616)))",
        ),
    ]);
}

#[test]
fn positions_and_counts_past_64_bits_are_past_every_end() {
    each(&[
        (
            "(list (take '(1 2) (pow 2 64)) (take '(1 2) (- (pow 2 64))) (drop '(1 2) (pow 2 64)) (slice '(1 2) :to (pow 2 64)))",
            "((1 2) (1 2) () (1 2))",
        ),
        ("(nth '(1 2) (pow 2 64))", "1:1: no such element: 18_446_744_073_709_551_616"),
        ("(fill :uint8 (- (pow 2 64)))", "1:1: count below 0: -18_446_744_073_709_551_616"),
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
    each(&[("(+ 1 'a)", "1:1: not of type :number: a"), ("(- 2 1 \"3\")", "1:1: not of type :number: \"3\"")]);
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

#[test]
fn abs_gives_the_size_of_a_number_of_either_kind() {
    each(&[("(abs -3)", "3"), ("(abs 3)", "3"), ("(abs -2.5)", "2.5"), ("(abs 0)", "0"), ("(abs 0.0)", "0.0")]);
}

#[test]
fn abs_of_the_smallest_integer_of_64_bits_is_past_them() {
    each(&[
        ("(abs -9223372036854775808)", "9_223_372_036_854_775_808"),
        ("(abs -9223372036854775807)", "9_223_372_036_854_775_807"),
        (
            "(list (abs -18446744073709551616) (abs 18446744073709551616))",
            "(18_446_744_073_709_551_616 18_446_744_073_709_551_616)",
        ),
    ]);
}

#[test]
fn floor_rounds_toward_negative_infinity_and_ceiling_toward_positive() {
    each(&[("(floor 2.7)", "2.0"), ("(floor -2.5)", "-3.0"), ("(ceiling 2.1)", "3.0"), ("(ceiling -2.5)", "-2.0")]);
}

#[test]
fn round_goes_to_the_nearest_whole_number() {
    each(&[("(round 2.3)", "2.0"), ("(round 2.7)", "3.0"), ("(round -2.7)", "-3.0"), ("(round -2.3)", "-2.0")]);
    each(&[("(round 0.49999999999999994)", "0.0"), ("(round 2.5000000000000004)", "3.0")]);
}

#[test]
fn round_takes_a_half_to_the_even_number() {
    each(&[("(round 0.5)", "0.0"), ("(round 1.5)", "2.0"), ("(round 2.5)", "2.0"), ("(round 3.5)", "4.0")]);
    each(&[("(round -0.5)", "0.0"), ("(round -1.5)", "-2.0"), ("(round -2.5)", "-2.0")]);
}

#[test]
fn floor_ceiling_and_round_leave_a_whole_number_as_it_is() {
    each(&[("(round 3)", "3"), ("(round -4.0)", "-4.0"), ("(round 9223372036854775807)", "9_223_372_036_854_775_807")]);
    each(&[("(floor 3)", "3"), ("(ceiling -3)", "-3"), ("(floor -4.0)", "-4.0"), ("(ceiling 4.0)", "4.0")]);
}

#[test]
fn rounding_to_zero_gives_no_negative_zero() {
    each(&[("(ceiling -0.5)", "0.0"), ("(= (round -0.4) 0.0)", "true"), ("(= (ceiling -0.5) 0.0)", "true")]);
}

#[test]
fn abs_ceiling_floor_and_round_take_one_number() {
    each(&[
        ("(abs 'a)", "1:1: not of type :number: a"),
        ("(floor \"1\")", "1:1: not of type :number: \"1\""),
        ("(ceiling)", "1:1: wrong number of arguments: ceiling"),
        ("(floor 7 2)", "1:1: wrong number of arguments: floor"),
        ("(round \"1\")", "1:1: not of type :number: \"1\""),
        ("(round 7 2)", "1:1: wrong number of arguments: round"),
    ]);
}

#[test]
fn int_truncates_a_float_toward_zero_to_an_integer() {
    each(&[("(int 2.7)", "2"), ("(int -2.7)", "-2"), ("(int -0.5)", "0"), ("(int 3.0)", "3")]);
}

#[test]
fn float_gives_an_integer_as_the_nearest_float() {
    each(&[("(float64 3)", "3.0"), ("(float64 -3)", "-3.0"), ("(float64 0)", "0.0")]);
    assert_eq!(load("(float64 9007199254740993)"), "9_007_199_254_740_992.0");
}

#[test]
fn int_and_float_return_a_number_already_of_their_kind_as_it_is() {
    each(&[("(int 9223372036854775807)", "9_223_372_036_854_775_807"), ("(float64 1.5)", "1.5")]);
}

#[test]
fn int_of_a_float_is_exact() {
    each(&[
        ("(int 9223372036854775808.0)", "9_223_372_036_854_775_808"),
        ("(int -9223372036854775808.0)", "-9_223_372_036_854_775_808"),
        ("(int -9223372036854777856.0)", "-9_223_372_036_854_777_856"),
        (
            "(list (int (pow 2.0 100)) (= (int float64-max) float64-max) (int (pow 2 100)))",
            "(1_267_650_600_228_229_401_496_703_205_376 true 1_267_650_600_228_229_401_496_703_205_376)",
        ),
    ]);
}

#[test]
fn int_and_float_take_one_number() {
    each(&[
        ("(int 'a)", "1:1: not of type :number: a"),
        ("(float64 \"1\")", "1:1: not of type :number: \"1\""),
        ("(int)", "1:1: wrong number of arguments: int"),
        ("(float64 1 2)", "1:1: wrong number of arguments: float64"),
    ]);
}

#[test]
fn mod_gives_what_is_left_with_the_sign_of_the_divisor() {
    each(&[("(mod 7 3)", "1"), ("(mod -7 3)", "2"), ("(mod 7 -3)", "-2"), ("(mod -7 -3)", "-1"), ("(mod -1 5)", "4")]);
    each(&[("(mod 6 3)", "0"), ("(mod -6 3)", "0"), ("(mod 0 -3)", "0")]);
}

#[test]
fn mod_with_a_float_gives_a_float() {
    each(&[("(mod 5.5 2)", "1.5"), ("(mod -5.5 2)", "0.5"), ("(mod 5 -1.5)", "-1.0"), ("(mod -4 2.0)", "0.0")]);
}

#[test]
fn mod_of_the_smallest_integer_stays_in_range() {
    each(&[
        ("(mod -9223372036854775808 -1)", "0"),
        ("(mod -9223372036854775808 9223372036854775807)", "9_223_372_036_854_775_806"),
    ]);
}

#[test]
fn mod_by_zero_is_an_error() {
    each(&[("(mod 1 0)", "1:1: division by zero"), ("(mod 1 0.0)", "1:1: division by zero")]);
}

#[test]
fn mod_takes_two_numbers() {
    each(&[
        ("(mod)", "1:1: wrong number of arguments: mod"),
        ("(mod 1)", "1:1: wrong number of arguments: mod"),
        ("(mod 7 4 2)", "1:1: wrong number of arguments: mod"),
        ("(mod 'a 2)", "1:1: not of type :number: a"),
        ("(call 'mod 7 4)", "3"),
        ("(call 'mod 7)", "1:1: wrong number of arguments: mod"),
    ]);
}

#[test]
fn pow_of_two_integers_is_exact() {
    each(&[
        ("(list (pow 2 10) (pow 3 5) (pow 10 18) (pow 7 1) (pow 7 0))", "(1_024 243 1_000_000_000_000_000_000 7 1)"),
        ("(list (pow -2 3) (pow -2 4) (pow -1 7) (pow -1 8))", "(-8 16 -1 1)"),
        ("(list (pow 0 0) (pow 0 5) (pow 1 5))", "(1 0 1)"),
        ("(list (pow 2 62) (pow -2 63))", "(4_611_686_018_427_387_904 -9_223_372_036_854_775_808)"),
    ]);
}

#[test]
fn pow_of_two_integers_past_64_bits_is_exact() {
    each(&[
        (
            "(list (pow 2 63) (pow -2 63) (pow -2 64) (pow 10 19))",
            "(9_223_372_036_854_775_808 -9_223_372_036_854_775_808 18_446_744_073_709_551_616 10_000_000_000_000_000_000)",
        ),
        (
            "(list (pow 10000000000000000000 2) (pow -10000000000000000000 3))",
            "(100_000_000_000_000_000_000_000_000_000_000_000_000 -1_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000_000)",
        ),
        ("(require (ashly bits)) (bits:length (pow 2 999999))", "1_000_000"),
    ]);
    for (base, power) in [
        ("2", "1_000_000"),
        ("3", "9_223_372_036_854_775_807"),
        ("2", "18_446_744_073_709_551_616"),
        ("18_446_744_073_709_551_616", "15625"),
    ] {
        assert_eq!(load(&format!("(pow {base} {power})")), "1:1: integer too large: pow");
    }
    for huge in ["9_223_372_036_854_775_807", "18446744073709551617"] {
        let text = format!("(list (pow 1 {huge}) (pow 0 {huge}) (pow -1 {huge}) (pow -1 (- {huge} 1)))");
        assert_eq!(load(&text), "(1 0 -1 1)");
    }
    each(&[("(pow 5 -18446744073709551616)", "1:1: integer to a negative power: -18_446_744_073_709_551_616")]);
}

#[test]
fn pow_of_an_integer_to_a_negative_power_is_an_error() {
    each(&[
        ("(pow 2 -3)", "1:1: integer to a negative power: -3"),
        ("(pow 0 -1)", "1:1: integer to a negative power: -1"),
        ("(pow 1 -1)", "1:1: integer to a negative power: -1"),
    ]);
}

#[test]
fn pow_with_a_float_gives_a_float() {
    each(&[
        ("(list (pow 2.0 3) (pow 2 3.0) (pow 2.0 -3) (pow 2 -3.0))", "(8.0 8.0 0.125 0.125)"),
        ("(list (pow 2.0 0.5) (pow 4 0.5) (pow 9.0 -0.5))", "(1.4142135623730951 2.0 0.3333333333333333)"),
        ("(list (pow -2.0 3) (pow -2.0 3.0) (pow -2 2.0))", "(-8.0 -8.0 4.0)"),
        ("(list (pow 0.0 0) (pow 0.0 2) (pow -5.0 0) (pow 5 0.0) (pow -5 0.0))", "(1.0 0.0 1.0 1.0 1.0)"),
        ("(= (pow 2.0 -53) (/ 1 (pow 2.0 53)))", "true"),
        ("(pow 2.0 -2000)", "0.0"),
    ]);
}

#[test]
fn pow_of_zero_to_a_float_zero_is_an_error() {
    each(&[
        ("(pow 0 0.0)", "1:1: zero to the power 0.0"),
        ("(pow 0.0 0.0)", "1:1: zero to the power 0.0"),
        ("(pow 0 -0.0)", "1:1: zero to the power 0.0"),
    ]);
}

#[test]
fn pow_giving_no_finite_float_is_an_error() {
    each(&[
        ("(pow -8.0 0.5)", "1:1: no real result: pow"),
        ("(pow -8 0.333)", "1:1: no real result: pow"),
        ("(pow 10.0 400)", "1:1: float out of range: pow"),
        ("(pow 0.0 -1)", "1:1: division by zero"),
        ("(pow 0 -0.5)", "1:1: division by zero"),
    ]);
}

#[test]
fn pow_takes_two_numbers() {
    each(&[
        ("(pow)", "1:1: wrong number of arguments: pow"),
        ("(pow 2)", "1:1: wrong number of arguments: pow"),
        ("(pow 2 3 4)", "1:1: wrong number of arguments: pow"),
        ("(pow 'a 2)", "1:1: not of type :number: a"),
        ("(pow 2 'a)", "1:1: not of type :number: a"),
        ("(list (call 'pow 2 3) (map (fn (x) (pow x 2)) 4))", "(8 (0 1 4 9))"),
    ]);
}

#[test]
fn even_and_odd_tell_integers_apart() {
    each(&[("(list (even? 0) (even? 3) (even? -4) (even? -3))", "(true false true false)")]);
    each(&[("(list (odd? 0) (odd? 3) (odd? -4) (odd? -3))", "(false true false true)")]);
}

#[test]
fn even_and_odd_take_one_integer() {
    each(&[
        ("(even? 2.0)", "1:1: not of type :int: 2.0"),
        ("(odd? 'a)", "1:1: not of type :int: a"),
        ("(even?)", "1:1: wrong number of arguments: even?"),
        ("(odd? 1 2)", "1:1: wrong number of arguments: odd?"),
    ]);
}

#[test]
fn zero_minus_and_plus_tell_where_a_number_of_either_kind_stands() {
    for (name, expected) in [
        ("zero?", "(false false true true false false)"),
        ("minus?", "(true true false false false false)"),
        ("plus?", "(false false false false true true)"),
    ] {
        let text = format!("(list ({name} -2) ({name} -0.5) ({name} 0) ({name} -0.0) ({name} 0.5) ({name} 2))");
        assert_eq!(load(&text), expected, "{name}");
    }
}

#[test]
fn zero_minus_and_plus_take_one_number() {
    each(&[
        ("(zero? 'a)", "1:1: not of type :number: a"),
        ("(minus? ())", "1:1: not of type :number: ()"),
        ("(plus?)", "1:1: wrong number of arguments: plus?"),
        ("(zero? 1 2)", "1:1: wrong number of arguments: zero?"),
    ]);
}

#[test]
fn gcd_gives_the_greatest_common_divisor() {
    each(&[
        ("(gcd 12 18)", "6"),
        ("(gcd 12 18 4)", "2"),
        ("(gcd 7 9)", "1"),
        ("(gcd 12 -18)", "6"),
        ("(gcd -12)", "12"),
    ]);
    each(&[("(gcd)", "0"), ("(gcd 0)", "0"), ("(gcd 0 0)", "0"), ("(gcd 0 5)", "5"), ("(gcd '(12 18)...)", "6")]);
    each(&[("(gcd -9223372036854775808 6)", "2"), ("(gcd -9223372036854775808)", "9_223_372_036_854_775_808")]);
}

#[test]
fn gcd_of_large_integers_gives_what_remainders_alone_give() {
    let mut seed = 42_u64;
    let mut drawn = |words: usize| {
        let mut draw = || {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (seed >> 32) as u32
        };
        BigUint::new((0..words).map(|_| draw()).collect())
    };
    let fibonacci = |count: usize| {
        (0..count).fold((BigUint::ZERO, BigUint::from(1_u8)), |(one, other), _| (other.clone(), one + other))
    };
    let mut pairs: Vec<_> = (0..400).map(|at| (drawn(at % 23), drawn(at % 31))).collect();
    pairs.extend((1..60).map(|at| (drawn(at), drawn(at) * drawn(7))));
    pairs.extend((1..60).map(|at| (drawn(at) * drawn(9), drawn(at / 2) * drawn(9))));
    pairs.extend((80..600).step_by(13).map(fibonacci));
    pairs.extend((60..300).step_by(7).map(|at| ((BigUint::from(1_u8) << at) - 1_u8, BigUint::from(1_u8) << (at - 1))));
    for (one, other) in pairs {
        for shared in [BigUint::from(1_u8), drawn(5)] {
            let (one, other) = (&one * &shared, &other * &shared);
            let (mut large, mut small) = (one.clone(), other.clone());
            while small != BigUint::ZERO {
                (large, small) = (small.clone(), large % small);
            }
            assert_eq!(gcd(&one, &other), large, "{one} {other}");
        }
    }
}

#[test]
fn lcm_gives_the_least_common_multiple() {
    each(&[
        ("(lcm 4 6)", "12"),
        ("(lcm 4 6 10)", "60"),
        ("(lcm 4 -6)", "12"),
        ("(lcm -4)", "4"),
        ("(lcm '(4 6)...)", "12"),
    ]);
    each(&[("(lcm)", "1"), ("(lcm 0)", "0"), ("(lcm 0 5)", "0"), ("(lcm 9223372036854775807 2 0)", "0")]);
    each(&[
        ("(lcm 9223372036854775807 2)", "18_446_744_073_709_551_614"),
        ("(lcm -9223372036854775808)", "9_223_372_036_854_775_808"),
        (
            "(list (gcd (pow 6 40) (pow 10 40)) (gcd 0 (- (pow 2 70))) (gcd (pow 2 70) 24))",
            "(1_099_511_627_776 1_180_591_620_717_411_303_424 8)",
        ),
        ("(list (= (lcm (pow 2 70) (- (pow 3 50))) (* (pow 2 70) (pow 3 50))) (lcm (pow 2 70) 0))", "(true 0)"),
        ("(lcm 9223372036854775807 9223372036854775807)", "9_223_372_036_854_775_807"),
    ]);
}

#[test]
fn gcd_and_lcm_take_integers() {
    for name in ["gcd", "lcm"] {
        each(&[
            (&format!("({name} 4 2.0)"), "1:1: not of type :int: 2.0"),
            (&format!("({name} 0 'a)"), "1:1: not of type :int: a"),
        ]);
    }
}

#[test]
fn min_and_max_give_the_least_and_the_greatest() {
    each(&[
        ("(min 3 1 2)", "1"),
        ("(max 3 1 2)", "3"),
        ("(min 5)", "5"),
        ("(max -1.5)", "-1.5"),
        ("(max '(3 1 2)...)", "3"),
    ]);
    each(&[("(min 2 1.5 3)", "1.5"), ("(max 2 1.5 3)", "3"), ("(min 1 1.0)", "1"), ("(max 1.0 1)", "1.0")]);
    each(&[("(max 9007199254740992.0 9007199254740993)", "9_007_199_254_740_993")]);
}

#[test]
fn min_and_max_take_values_of_one_kind() {
    for name in ["min", "max"] {
        each(&[
            (&format!("({name} 1 'a)"), "1:1: can't be ordered: a"),
            (&format!("({name} {{a 1}})"), "1:1: can't be ordered: {a 1}"),
            (&format!("({name})"), &format!("1:1: wrong number of arguments: {name}")),
        ]);
    }
}

#[test]
fn number_gives_what_a_string_reads_as() {
    for text in [
        "42",
        "-7",
        "+5",
        "0",
        "00012",
        "1.5",
        "-0.25",
        "1.50",
        "0xff",
        "0xFF",
        "0b101",
        "1_000",
        "-1_000.5",
        "0xffff_ffff",
        "9223372036854775807",
        "9_223_372_036_854_775_808",
    ] {
        assert_eq!(load(&format!("(= (number \"{text}\") {text})")), "true", "{text}");
        assert_eq!(load(&format!("(= (number \" \n{text}\t \") {text})")), "true", "{text}");
    }
    each(&[("(list (number 5) (number -1.5) (number \"0xffffffffffffffff\"))", "(5 -1.5 18_446_744_073_709_551_615)")]);
}

#[test]
fn number_of_a_string_that_reads_as_none_is_false() {
    for text in [
        "", " ", "elf", "42 elves", "4 2", "- 7", "--7", "1e5", ".5", "5.", "1.5.2", "1,000", "42...", "1/2", "0x",
        "0xzz", "-0x1", "0b2", "inf", "NaN", "true", "(42)", "42)", "'42", "42;", "\u{662}", "\u{ff12}", "10_00", "+",
        "-",
    ] {
        assert_eq!(load(&format!("(number \"{text}\")")), "false", "{text}");
    }
    assert_eq!(load(&format!("(number \"{}.0\")", "9".repeat(400))), "false");
}

#[test]
fn number_takes_a_number_or_a_string() {
    for value in ["()", "true", "false", "{a 1}", ":42"] {
        each(&[(&format!("(number {value})"), &format!("1:1: not of type :number or :string: {value}"))]);
    }
    each(&[
        ("(number)", "1:1: wrong number of arguments: number"),
        ("(number \"1\" \"2\")", "1:1: wrong number of arguments: number"),
    ]);
}

#[test]
fn number_tells_digits() {
    each(&[
        ("(number (take-while 'number \"42 elves\"))", "42"),
        ("(number (take-while 'number \"elves\"))", "false"),
        ("(map 'number \"a01 \")", "(false 0 1 false)"),
        ("(or (number \"elf\") 0)", "0"),
    ]);
}

#[test]
fn rem_gives_what_a_truncating_division_leaves() {
    each(&[("(rem 7 3)", "1"), ("(rem -7 3)", "-1"), ("(rem 7 -3)", "1"), ("(rem -7 -3)", "-1"), ("(rem -1 5)", "-1")]);
    each(&[("(rem 6 3)", "0"), ("(rem -6 3)", "0"), ("(rem 0 -3)", "0"), ("(rem -9223372036854775808 -1)", "0")]);
    each(&[("(rem 5.5 2)", "1.5"), ("(rem -5.5 2)", "-1.5"), ("(rem 5 -1.5)", "0.5"), ("(rem -4 2.0)", "0.0")]);
    each(&[("(let ((a -17) (b 5)) (+ (* b (/ a b)) (rem a b)))", "-17")]);
}

#[test]
fn rem_takes_two_numbers() {
    each(&[
        ("(rem 1 0)", "1:1: division by zero"),
        ("(rem 1 0.0)", "1:1: division by zero"),
        ("(rem)", "1:1: wrong number of arguments: rem"),
        ("(rem 1)", "1:1: wrong number of arguments: rem"),
        ("(rem 7 4 2)", "1:1: wrong number of arguments: rem"),
        ("(rem 'a 2)", "1:1: not of type :number: a"),
        ("(rem 2 :a)", "1:1: not of type :number: :a"),
    ]);
}

#[test]
fn sign_gives_one_of_three_of_the_same_kind() {
    each(&[("(sign -7)", "-1"), ("(sign 0)", "0"), ("(sign 42)", "1"), ("(sign -9223372036854775808)", "-1")]);
    each(&[("(sign -2.5)", "-1.0"), ("(sign 0.0)", "0.0"), ("(sign 0.001)", "1.0"), ("(sign (- 0.0))", "0.0")]);
    each(&[
        ("(sign 'a)", "1:1: not of type :number: a"),
        ("(sign)", "1:1: wrong number of arguments: sign"),
        ("(sign 1 2)", "1:1: wrong number of arguments: sign"),
    ]);
}

#[test]
fn sqrt_gives_a_float() {
    each(&[("(sqrt 16)", "4.0"), ("(sqrt 2)", "1.4142135623730951"), ("(sqrt 0.25)", "0.5"), ("(sqrt 0)", "0.0")]);
    each(&[
        ("(sqrt -1)", "1:1: below 0: -1"),
        ("(sqrt -0.5)", "1:1: below 0: -0.5"),
        ("(sqrt 'a)", "1:1: not of type :number: a"),
        ("(sqrt)", "1:1: wrong number of arguments: sqrt"),
        ("(sqrt 1 2)", "1:1: wrong number of arguments: sqrt"),
    ]);
}

#[test]
fn nearly_equal_numbers_differ_within_a_tolerance() {
    each(&[
        ("(~= (+ 0.1 0.2) 0.3)", "true"),
        ("(~= (- (* 3 0.1) 0.3) 0)", "true"),
        ("(~= 1 1.0001)", "false"),
        ("(~= 1 1)", "true"),
    ]);
    each(&[("(~= 1 1.0001 :rel 0.001)", "true"), ("(~= 100 101 :abs 1)", "true"), ("(~= 100 101 :abs 0.5)", "false")]);
    each(&[
        ("(~= 0 0 :rel 0 :abs 0)", "true"),
        ("(~= 0.1 0.1 :rel 0 :abs 0)", "true"),
        ("(~= 1 2 :rel 0 :abs 0)", "false"),
    ]);
    each(&[("(~= 1000000000 1000000001)", "true"), ("(~= -5 5)", "false"), ("(~= 0.0000001 0)", "true")]);
    each(&[("(~= -9223372036854775808 9223372036854775807)", "false"), ("(~= 1000000000000.0 1000000000001)", "true")]);
    let big = format!("1{}.0", "0".repeat(308));
    each(&[(&format!("(~= {big} -{big})"), "false"), (&format!("(~= {big} {big})"), "true")]);
}

#[test]
fn nearly_equal_compares_exactly_when_a_number_is_past_the_greatest_float() {
    each(&[
        ("(~= (pow 2 2000) (pow 2 2000))", "true"),
        ("(~= (pow 2 2000) (+ (pow 2 2000) 1))", "true"),
        ("(~= (pow 2 2000) (+ (pow 2 2000) 1) :rel 0 :abs 0)", "false"),
        ("(~= (pow 2 2000) (+ (pow 2 2000) 1) :rel 0 :abs 1)", "true"),
        ("(~= (pow 2 2000) (+ (pow 2 2000) 1) :rel 0 :abs 0.5)", "false"),
        ("(~= (- (pow 2 2000)) (pow 2 2000))", "false"),
        ("(~= 1 (pow 10 400))", "false"),
        ("(~= float64-max (pow 10 400))", "false"),
        ("(~= (pow 10 400) (+ (pow 10 400) (pow 10 395)))", "false"),
        ("(~= (pow 10 400) (+ (pow 10 400) (pow 10 393)))", "true"),
        ("(~= 0.1 0.1000001 :rel 0 :abs (pow 10 400))", "true"),
        ("(~= 0 0 :rel (pow 10 400) :abs 0)", "true"),
        ("(~= (pow 10 400) (+ (pow 10 400) 1) :rel 0 :abs (pow 0.5 1074))", "false"),
        ("(~= (pow 10 400) (pow 10 400) :rel 0 :abs (pow 0.5 1074))", "true"),
        ("(~= 1.5 -2.25 :rel (pow 10 400) :abs 0)", "true"),
        ("(~= 0.0000001 0 :rel (pow 10 400) :abs 0)", "true"),
        ("(~= 0.000001 0.000002 :rel 0 :abs (pow 10 400))", "true"),
        ("(~= [1.0 2.0] [1.5 2.0] :abs (pow 10 400))", "true"),
        ("(~= [1.0 2.0] [1.5 2.0] :rel 0 :abs (pow 2 2000))", "true"),
        ("(~= [1.0 2.0] [1.0 2.0 3.0] :abs (pow 10 400))", "false"),
        ("(~= 1 1 :rel (- (pow 10 400)))", &format!("1:1: below 0: -10{}", "_000".repeat(133))),
    ]);
}

#[test]
fn nearly_equal_takes_two_numbers_and_tolerances_not_below_zero() {
    each(&[
        ("(~= 1 'a)", "1:1: not of type :number: a"),
        ("(~= () 1)", "1:1: not of type :number: ()"),
        ("(~= 1 1 :rel 'a)", "1:1: not of type :number: a"),
        ("(~= 1 1 :rel -1)", "1:1: below 0: -1"),
        ("(~= 1 1 :abs -0.5)", "1:1: below 0: -0.5"),
        ("(~= 1)", "1:1: wrong number of arguments: ~="),
        ("(~= 1 2 3)", "1:1: not a keyword: 3"),
        ("(~= 1 2 :far 3)", "1:1: unknown keyword: :far"),
    ]);
}

#[test]
fn an_integer_wraps_to_fewer_bits() {
    each(&[
        ("(list (uint8 300) (uint8 -1) (uint8 255) (uint8 256) (uint8 int64-min))", "(44 255 255 0 0)"),
        ("(list (uint16 65536) (uint16 -2) (uint32 -1) (uint32 int64-max))", "(0 65_534 4_294_967_295 4_294_967_295)"),
        ("(list (int8 200) (int8 127) (int8 128) (int8 -129) (int8 int64-max))", "(-56 127 -128 127 -1)"),
        ("(list (int16 65535) (int16 32768) (int32 2147483648) (int32 4294967296))", "(-1 -32_768 -2_147_483_648 0)"),
        ("(every? (fn (n) (= (uint8 n) (mod n 256))) (range -600 600))", "true"),
        (
            "(list (uint64 -1) (uint64 5) (uint64 int64-min) (int64 uint64-max) (int64 0x9e3779b97f4a7c15))",
            "(18_446_744_073_709_551_615 5 9_223_372_036_854_775_808 -1 -7_046_029_254_386_353_131)",
        ),
        (
            "(list (uint8 (pow 10 30)) (int64 (- (pow 10 30))) (uint64 (- 3 (pow 2 64))) (int32 (- (pow 2 90) 1)))",
            "(0 -5_076_944_270_305_263_616 3 -1)",
        ),
        ("(every? (fn (n) (= (int8 n) (- (uint8 (+ n (+ int8-max 1))) (+ int8-max 1)))) (range -600 600))", "true"),
    ]);
    for name in ["uint8", "uint16", "uint32", "uint64", "int8", "int16", "int32", "int64"] {
        each(&[
            (&format!("({name} 1.5)"), "1:1: not of type :int: 1.5"),
            (&format!("({name})"), &format!("1:1: wrong number of arguments: {name}")),
            (&format!("({name} 1 2)"), &format!("1:1: wrong number of arguments: {name}")),
            (
                &format!("(list (= {name}-min ({name} (+ {name}-max 1))) ({name} {name}-max))"),
                &format!("(true {})", load(&format!("{name}-max"))),
            ),
        ]);
    }
}

#[test]
fn lerp_gives_its_ends_and_the_points_on_their_line() {
    each(&[
        ("(list (lerp 0 10 0.25) (lerp 0 10 0) (lerp 0 10 1) (lerp 0 10 2) (lerp 1 4 -1))", "(2.5 0 10 20 -2)"),
        ("(= (lerp 0 (pow 10 30) 3) (* 3 (pow 10 30)))", "true"),
        ("(list (lerp 0.5f 1 0.5f) (lerp 1 2 0.25f) (lerp 1.0f 2 0.5))", "(0.75f 1.25f 1.5)"),
        ("(lerp [0 10] 20 0.5)", "[10.0 15.0]"),
        ("(lerp [0 10] 20 2)", "[40 30]"),
    ]);
}

#[test]
fn a_float_lerp_is_exact_at_its_ends_and_never_passes_them() {
    each(&[
        ("(list (lerp -3 -0.9 1.0) (lerp -3 -0.9 0.0) (lerp 1.0 2.0 0.2) (lerp 0.1 0.1 0.3))", "(-0.9 -3.0 1.2 0.1)"),
        ("(list (lerp 2.0 -1.0 1.0) (lerp -2.0 1.0 0.5) (lerp 0.1 0.7 1.0) (lerp 0.7 0.1 1.0))", "(-1.0 -0.5 0.7 0.1)"),
        (
            "(let ((points (map (fn (step) (lerp 0.1 0.3 (/ step 255.0))) (range 0 255)))) (= points (sort points)))",
            "true",
        ),
    ]);
}

#[test]
fn lerp_takes_three_numbers_and_a_float_past_its_range_is_an_error() {
    each(&[
        ("(lerp 1 2 'a)", "1:1: not of type :number: a"),
        ("(lerp 1 2)", "1:1: wrong number of arguments: lerp"),
        ("(lerp float64-max float64-min 2.0)", "1:1: float out of range: lerp"),
        ("(lerp float32-max 0 -1.0f)", "1:1: float out of range: lerp"),
    ]);
}

#[test]
fn clamp_keeps_a_value_between_its_bounds() {
    each(&[
        ("(list (clamp 5 1 3) (clamp -1 1 3) (clamp 2 1 3) (clamp 2 2 2))", "(3 1 2 2)"),
        ("(list (clamp 1.0 1 2) (clamp 2.0 1 2) (clamp 3 1 2.0) (clamp 0 1.0 2))", "(1.0 2.0 2.0 1.0)"),
        ("(list (clamp \"q\" \"a\" \"m\") (clamp :b :a :c))", "(\"m\" :b)"),
        (
            "(list (clamp [300 -5 7] 0 255) (clamp [1 5] [2 0] [3 4]) (clamp (vector :uint8 1 200) 10 100))",
            "([255 0 7] [2 4] [10 100])",
        ),
    ]);
}

#[test]
fn clamp_takes_ordered_values_of_one_kind_with_its_low_not_above_its_high() {
    each(&[
        ("(clamp 5 3 1)", "1:1: low above high: 3, 1"),
        ("(clamp \"b\" \"z\" \"a\")", "1:1: low above high: \"z\", \"a\""),
        ("(clamp [1 2] [0 3] [2 2])", "1:1: low above high: 3, 2"),
        ("(clamp 1 \"a\" \"b\")", "1:1: can't be ordered: \"a\""),
        ("(clamp 1 2)", "1:1: wrong number of arguments: clamp"),
    ]);
}

#[test]
fn div_rounds_its_quotient_toward_negative_infinity() {
    each(&[
        ("(list (div 7 2) (div -7 2) (div 7 -2) (div -7 -2) (div 6 3) (div -6 3))", "(3 -4 -4 3 2 -2)"),
        (
            "(list (div int64-min -1) (div (pow 10 30) -7))",
            "(9_223_372_036_854_775_808 -142_857_142_857_142_857_142_857_142_858)",
        ),
        ("(every? (fn (x) (every? (fn (y) (= x (+ (* y (div x y)) (mod x y)))) '(-3 -2 2 3))) (range -9 9))", "true"),
        ("(list (div [7 -7] 2) (div (vector :uint8 7 9) 2) (div [7 -7] 2.0))", "([3 -4] [3 4] [3.0 -4.0])"),
    ]);
}

#[test]
fn div_of_a_float_gives_a_whole_float_as_python_floor_division_does() {
    each(&[
        ("(list (div 7.0 0.1) (div -7.5 2) (div 7 2.0) (div 7.5f 2) (div 7.5f 2.0))", "(69.0 -4.0 3.0 3.0f 3.0)"),
        ("(list (div 1 -0.3) (div -0.5 0.25) (div 0.0 -3))", "(-4.0 -2.0 0.0)"),
        ("(div float64-max 0.5)", "1:1: float out of range: div"),
    ]);
}

#[test]
fn div_takes_two_numbers_and_no_zero_divisor() {
    each(&[
        ("(div 1 0)", "1:1: division by zero"),
        ("(div 1.0 0)", "1:1: division by zero"),
        ("(div (pow 2 70) 0)", "1:1: division by zero"),
        ("(div 'a 1)", "1:1: not of type :number: a"),
        ("(div 1)", "1:1: wrong number of arguments: div"),
        ("(div 1 2 3)", "1:1: wrong number of arguments: div"),
    ]);
}

#[test]
fn isqrt_gives_an_integer_square_root_rounded_down() {
    each(&[
        ("(list (isqrt 17) (isqrt 16) (isqrt 15) (isqrt 1) (isqrt 0) (isqrt int64-max))", "(4 4 3 1 0 3_037_000_499)"),
        ("(list (= (isqrt (pow 10 40)) (pow 10 20)) (= (isqrt (- (pow 10 40) 1)) (- (pow 10 20) 1)))", "(true true)"),
        ("(isqrt (vector :uint8 16 17))", "[4 4]"),
    ]);
}

#[test]
fn isqrt_takes_an_integer_not_below_zero() {
    each(&[
        ("(isqrt -1)", "1:1: below 0: -1"),
        ("(isqrt (- (pow 2 70)))", "1:1: below 0: -1_180_591_620_717_411_303_424"),
        ("(isqrt 4.0)", "1:1: not of type :int: 4.0"),
        ("(isqrt [4.0])", "1:1: not of type :int: 4.0"),
        ("(isqrt 1 2)", "1:1: wrong number of arguments: isqrt"),
    ]);
}
