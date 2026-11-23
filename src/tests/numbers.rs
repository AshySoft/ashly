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
fn floor_and_ceiling_leave_a_whole_number_as_it_is() {
    each(&[("(floor 3)", "3"), ("(ceiling -3)", "-3"), ("(floor -4.0)", "-4.0"), ("(ceiling 4.0)", "4.0")]);
}

#[test]
fn rounding_up_to_zero_gives_no_negative_zero() {
    each(&[("(ceiling -0.5)", "0.0"), ("(equal (ceiling -0.5) 0.0)", "true")]);
}

#[test]
fn abs_ceiling_and_floor_take_one_number() {
    each(&[
        ("(abs 'a)", "1:1: not a number: a"),
        ("(floor \"1\")", "1:1: not a number: \"1\""),
        ("(ceiling)", "1:1: wrong number of arguments: ceiling"),
        ("(floor 7 2)", "1:1: wrong number of arguments: floor"),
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
