use super::load;
use crate::reader::number;

fn each(cases: &[(&str, &str)]) {
    for (text, expected) in cases {
        assert_eq!(load(text), *expected, "{text}");
        if !text.contains(['\'', '{', '"']) {
            assert_eq!(load(&left_to_run(text)), *expected, "{text}");
        }
    }
}

fn left_to_run(text: &str) -> String {
    let parts = text.split_inclusive([' ', '(', ')']);
    parts
        .map(|part| {
            let token = part.trim_end_matches([' ', '(', ')']);
            if number(token).is_some() {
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
    each(&[("(+ 1 'a)", "1:1: not a number: a"), ("(- 2 1 \"3\")", "1:1: not a number: \"3\"")]);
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
fn abs_of_the_smallest_integer_is_an_error() {
    each(&[
        ("(abs -9223372036854775808)", "1:1: integer out of range: abs"),
        ("(abs -9223372036854775807)", "9223372036854775807"),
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
    each(&[("(round 3)", "3"), ("(round -4.0)", "-4.0"), ("(round 9223372036854775807)", "9223372036854775807")]);
    each(&[("(floor 3)", "3"), ("(ceiling -3)", "-3"), ("(floor -4.0)", "-4.0"), ("(ceiling 4.0)", "4.0")]);
}

#[test]
fn rounding_to_zero_gives_no_negative_zero() {
    each(&[("(ceiling -0.5)", "0.0"), ("(= (round -0.4) 0.0)", "true"), ("(= (ceiling -0.5) 0.0)", "true")]);
}

#[test]
fn abs_ceiling_floor_and_round_take_one_number() {
    each(&[
        ("(abs 'a)", "1:1: not a number: a"),
        ("(floor \"1\")", "1:1: not a number: \"1\""),
        ("(ceiling)", "1:1: wrong number of arguments: ceiling"),
        ("(floor 7 2)", "1:1: wrong number of arguments: floor"),
        ("(round \"1\")", "1:1: not a number: \"1\""),
        ("(round 7 2)", "1:1: wrong number of arguments: round"),
    ]);
}

#[test]
fn int_truncates_a_float_toward_zero_to_an_integer() {
    each(&[("(int 2.7)", "2"), ("(int -2.7)", "-2"), ("(int -0.5)", "0"), ("(int 3.0)", "3")]);
}

#[test]
fn float_gives_an_integer_as_the_nearest_float() {
    each(&[("(float 3)", "3.0"), ("(float -3)", "-3.0"), ("(float 0)", "0.0")]);
    assert_eq!(load("(float 9007199254740993)"), "9007199254740992.0");
}

#[test]
fn int_and_float_return_a_number_already_of_their_kind_as_it_is() {
    each(&[("(int 9223372036854775807)", "9223372036854775807"), ("(float 1.5)", "1.5")]);
}

#[test]
fn int_of_a_float_past_64_bits_is_an_error() {
    each(&[
        ("(int 9223372036854775808.0)", "1:1: integer out of range: int"),
        ("(int -9223372036854775808.0)", "-9223372036854775808"),
        ("(int -9223372036854777856.0)", "1:1: integer out of range: int"),
    ]);
}

#[test]
fn int_and_float_take_one_number() {
    each(&[
        ("(int 'a)", "1:1: not a number: a"),
        ("(float \"1\")", "1:1: not a number: \"1\""),
        ("(int)", "1:1: wrong number of arguments: int"),
        ("(float 1 2)", "1:1: wrong number of arguments: float"),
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
        ("(mod -9223372036854775808 9223372036854775807)", "9223372036854775806"),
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
        ("(mod 'a 2)", "1:1: not a number: a"),
        ("(call 'mod 7 4)", "3"),
        ("(call 'mod 7)", "1:1: wrong number of arguments: mod"),
    ]);
}

#[test]
fn expt_of_two_integers_is_exact() {
    each(&[
        ("(list (expt 2 10) (expt 3 5) (expt 10 18) (expt 7 1) (expt 7 0))", "(1024 243 1000000000000000000 7 1)"),
        ("(list (expt -2 3) (expt -2 4) (expt -1 7) (expt -1 8))", "(-8 16 -1 1)"),
        ("(list (expt 0 0) (expt 0 5) (expt 1 5))", "(1 0 1)"),
        ("(list (expt 2 62) (expt -2 63))", "(4611686018427387904 -9223372036854775808)"),
    ]);
}

#[test]
fn expt_of_two_integers_past_64_bits_is_out_of_range() {
    for (base, power) in [("2", "63"), ("-2", "64"), ("10", "19"), ("3", "9223372036854775807")] {
        assert_eq!(load(&format!("(expt {base} {power})")), "1:1: integer out of range: expt");
    }
    let huge = "9223372036854775807";
    let text = format!("(list (expt 1 {huge}) (expt 0 {huge}) (expt -1 {huge}) (expt -1 9223372036854775806))");
    assert_eq!(load(&text), "(1 0 -1 1)");
}

#[test]
fn expt_of_an_integer_to_a_negative_power_is_an_error() {
    each(&[
        ("(expt 2 -3)", "1:1: integer to a negative power: -3"),
        ("(expt 0 -1)", "1:1: integer to a negative power: -1"),
        ("(expt 1 -1)", "1:1: integer to a negative power: -1"),
    ]);
}

#[test]
fn expt_with_a_float_gives_a_float() {
    each(&[
        ("(list (expt 2.0 3) (expt 2 3.0) (expt 2.0 -3) (expt 2 -3.0))", "(8.0 8.0 0.125 0.125)"),
        ("(list (expt 2.0 0.5) (expt 4 0.5) (expt 9.0 -0.5))", "(1.4142135623730951 2.0 0.3333333333333333)"),
        ("(list (expt -2.0 3) (expt -2.0 3.0) (expt -2 2.0))", "(-8.0 -8.0 4.0)"),
        ("(list (expt 0.0 0) (expt 0.0 2) (expt -5.0 0) (expt 5 0.0) (expt -5 0.0))", "(1.0 0.0 1.0 1.0 1.0)"),
        ("(= (expt 2.0 -53) (/ 1 (expt 2.0 53)))", "true"),
        ("(expt 2.0 -2000)", "0.0"),
    ]);
}

#[test]
fn expt_of_zero_to_a_float_zero_is_an_error() {
    each(&[
        ("(expt 0 0.0)", "1:1: zero to the power 0.0"),
        ("(expt 0.0 0.0)", "1:1: zero to the power 0.0"),
        ("(expt 0 -0.0)", "1:1: zero to the power 0.0"),
    ]);
}

#[test]
fn expt_giving_no_finite_float_is_an_error() {
    each(&[
        ("(expt -8.0 0.5)", "1:1: float out of range: expt"),
        ("(expt -8 0.333)", "1:1: float out of range: expt"),
        ("(expt 10.0 400)", "1:1: float out of range: expt"),
        ("(expt 0.0 -1)", "1:1: division by zero"),
        ("(expt 0 -0.5)", "1:1: division by zero"),
    ]);
}

#[test]
fn expt_takes_two_numbers() {
    each(&[
        ("(expt)", "1:1: wrong number of arguments: expt"),
        ("(expt 2)", "1:1: wrong number of arguments: expt"),
        ("(expt 2 3 4)", "1:1: wrong number of arguments: expt"),
        ("(expt 'a 2)", "1:1: not a number: a"),
        ("(expt 2 'a)", "1:1: not a number: a"),
        ("(list (call 'expt 2 3) (map (fn (x) (expt x 2)) 4))", "(8 (0 1 4 9))"),
        ("(fn expt (a) a)", "1:1: reserved name: expt, write #/expt to define your own"),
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
        ("(even? 2.0)", "1:1: not an integer: 2.0"),
        ("(odd? 'a)", "1:1: not an integer: a"),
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
        ("(zero? 'a)", "1:1: not a number: a"),
        ("(minus? ())", "1:1: not a number: ()"),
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
    each(&[("(gcd -9223372036854775808 6)", "2"), ("(gcd -9223372036854775808)", "1:1: integer out of range: gcd")]);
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
        ("(lcm 9223372036854775807 2)", "1:1: integer out of range: lcm"),
        ("(lcm -9223372036854775808)", "1:1: integer out of range: lcm"),
        ("(lcm 9223372036854775807 9223372036854775807)", "9223372036854775807"),
    ]);
}

#[test]
fn gcd_and_lcm_take_integers() {
    for name in ["gcd", "lcm"] {
        each(&[
            (&format!("({name} 4 2.0)"), "1:1: not an integer: 2.0"),
            (&format!("({name} 0 'a)"), "1:1: not an integer: a"),
        ]);
    }
}

#[test]
fn log_gives_the_natural_logarithm() {
    each(&[
        ("(log 1)", "0.0"),
        ("(log 10)", "2.302585092994046"),
        ("(log 2.718281828459045)", "1.0"),
        ("(log 0.5)", "-0.6931471805599453"),
    ]);
}

#[test]
fn log_takes_a_base() {
    each(&[
        ("(log 8 :base 2)", "3.0"),
        ("(log 1000 :base 10)", "3.0"),
        ("(log 243 :base 3)", "5.0"),
        ("(log 0.25 :base 2)", "-2.0"),
    ]);
    each(&[
        ("(log 8 :base 0.5)", "-3.0"),
        ("(log 2 :base 4)", "0.5"),
        ("(log 1 :base 0.5)", "0.0"),
        ("(log 125 :base 5.0)", "3.0"),
    ]);
    each(&[("(every? (fn (n) (= (log (expt 10 n) :base 10) (float n))) 19)", "true")]);
    each(&[("(every? (fn (n) (= (log (expt 2 n) :base 2) (float n))) 63)", "true")]);
}

#[test]
fn log_of_what_has_no_logarithm_is_an_error() {
    each(&[
        ("(log 0)", "1:1: logarithm of 0"),
        ("(log -1.5)", "1:1: logarithm of -1.5"),
        ("(log 8 :base 1)", "1:1: logarithm to base 1"),
        ("(log 8 :base 1.0)", "1:1: logarithm to base 1.0"),
        ("(log 8 :base 0)", "1:1: logarithm to base 0"),
        ("(log 8 :base -2)", "1:1: logarithm to base -2"),
        ("(log 'a)", "1:1: not a number: a"),
        ("(log 8 :base 'a)", "1:1: not a number: a"),
        ("(log 8 2)", "1:1: not a keyword: 2"),
        ("(log)", "1:1: wrong number of arguments: log"),
    ]);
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
    each(&[("(max 9007199254740992.0 9007199254740993)", "9007199254740993")]);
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
    for text in ["42", "-7", "+5", "0", "00012", "1.5", "-0.25", "1.50", "0xff", "0XFF", "0b101", "9223372036854775807"]
    {
        assert_eq!(load(&format!("(= (number \"{text}\") {text})")), "true", "{text}");
        assert_eq!(load(&format!("(= (number \" \n{text}\t \") {text})")), "true", "{text}");
    }
    each(&[("(list (number 5) (number -1.5) (number \"0xffffffffffffffff\"))", "(5 -1.5 -1)")]);
}

#[test]
fn number_of_a_string_that_reads_as_none_is_false() {
    for text in [
        "",
        " ",
        "elf",
        "42 elves",
        "4 2",
        "- 7",
        "--7",
        "1e5",
        ".5",
        "5.",
        "1.5.2",
        "1,000",
        "42...",
        "1/2",
        "0x",
        "0xzz",
        "-0x1",
        "0b2",
        "99999999999999999999",
        "0x10000000000000000",
        "inf",
        "NaN",
        "true",
        "(42)",
        "42)",
        "'42",
        "42;",
        "\u{662}",
        "\u{ff12}",
        "1_000",
        "+",
        "-",
    ] {
        assert_eq!(load(&format!("(number \"{text}\")")), "false", "{text}");
    }
    assert_eq!(load(&format!("(number \"{}.0\")", "9".repeat(400))), "false");
}

#[test]
fn number_takes_a_number_or_a_string() {
    for value in ["()", "true", "false", "{a 1}", ":42"] {
        each(&[(&format!("(number {value})"), &format!("1:1: not a number or a string: {value}"))]);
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
        ("(rem 'a 2)", "1:1: not a number: a"),
        ("(rem 2 :a)", "1:1: not a number: :a"),
    ]);
}

#[test]
fn sign_gives_one_of_three_of_the_same_kind() {
    each(&[("(sign -7)", "-1"), ("(sign 0)", "0"), ("(sign 42)", "1"), ("(sign -9223372036854775808)", "-1")]);
    each(&[("(sign -2.5)", "-1.0"), ("(sign 0.0)", "0.0"), ("(sign 0.001)", "1.0"), ("(sign (- 0.0))", "0.0")]);
    each(&[
        ("(sign 'a)", "1:1: not a number: a"),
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
        ("(sqrt 'a)", "1:1: not a number: a"),
        ("(sqrt)", "1:1: wrong number of arguments: sqrt"),
        ("(sqrt 1 2)", "1:1: wrong number of arguments: sqrt"),
    ]);
}

#[test]
fn nearly_equal_numbers_differ_within_a_tolerance() {
    each(&[
        ("(~= (+ 0.1 0.2) 0.3)", "true"),
        ("(~= (sin pi) 0)", "true"),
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
fn nearly_equal_takes_two_numbers_and_tolerances_not_below_zero() {
    each(&[
        ("(~= 1 'a)", "1:1: not a number: a"),
        ("(~= () 1)", "1:1: not a number: ()"),
        ("(~= 1 1 :rel 'a)", "1:1: not a number: a"),
        ("(~= 1 1 :rel -1)", "1:1: below 0: -1"),
        ("(~= 1 1 :abs -0.5)", "1:1: below 0: -0.5"),
        ("(~= 1)", "1:1: wrong number of arguments: ~="),
        ("(~= 1 2 3)", "1:1: not a keyword: 3"),
        ("(~= 1 2 :far 3)", "1:1: unknown keyword: :far"),
    ]);
}
