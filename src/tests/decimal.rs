use super::loaded_in_turn;

fn decimal(text: &str) -> String {
    loaded_in_turn(&["(require (ashly decimal))", text])
}

fn each(cases: &[(&str, &str)]) {
    for (text, expected) in cases {
        assert_eq!(decimal(text), *expected, "{text}");
    }
}

fn shown(text: &str) -> String {
    format!("(decimal:string {text})")
}

#[test]
fn a_decimal_is_made_from_a_string_an_integer_or_a_decimal() {
    each(&[
        ("(decimal:decimal \"19.99\")", "#[decimal:decimal :digits 1_999 :places 2]"),
        ("(decimal:decimal \" -0.50 \")", "#[decimal:decimal :digits -5 :places 1]"),
        ("(decimal:decimal 42)", "#[decimal:decimal :digits 42 :places 0]"),
        ("(decimal:decimal (decimal:decimal \"007.250\"))", "#[decimal:decimal :digits 725 :places 2]"),
        ("(decimal:decimal \"-0.000\")", "#[decimal:decimal :digits 0 :places 0]"),
        (
            &shown("(decimal:decimal \"123456789012345678901234567890.123456789\")"),
            "\"123456789012345678901234567890.123456789\"",
        ),
    ]);
}

#[test]
fn a_decimal_string_is_a_sign_digits_and_a_point_and_nothing_else() {
    for text in ["1e5", ".5", "5.", "+1", "1_000", "-", "", "1.2.3", "0x10", "1.5f", "- 1"] {
        each(&[(&format!("(decimal:decimal \"{text}\")"), &format!("1:1: not a decimal: \"{text}\""))]);
    }
}

#[test]
fn a_float_makes_no_decimal() {
    each(&[
        ("(decimal:decimal 0.15)", "1:1: not of type :int, :string or decimal: 0.15"),
        ("(decimal:decimal 'a)", "1:1: not of type :int, :string or decimal: a"),
        ("(decimal:+ 1 0.5)", "1:1: not of type :int or decimal: 0.5"),
        ("(decimal:* \"2\")", "1:1: not of type :int or decimal: \"2\""),
        ("(try (decimal:decimal 0.15) (fn (e kind) kind))", ":type"),
    ]);
}

#[test]
fn a_decimal_keeps_no_zero_after_its_point() {
    each(&[
        ("(= (decimal:decimal \"1.50\") (decimal:decimal \"1.5\"))", "true"),
        ("(= (decimal:decimal \"2.0\") (decimal:decimal 2))", "true"),
        ("(= (decimal:decimal 2) 2)", "false"),
        ("(decimal:* (decimal:decimal \"0.5\") 4)", "#[decimal:decimal :digits 2 :places 0]"),
    ]);
}

#[test]
fn sums_differences_and_products_are_exact() {
    each(&[
        (&shown("(decimal:+ (decimal:decimal \"0.1\") (decimal:decimal \"0.2\"))"), "\"0.3\""),
        (&shown("(decimal:- 1 (decimal:decimal \"0.75\") (decimal:decimal \"0.25\"))"), "\"0\""),
        (&shown("(decimal:- (decimal:decimal \"0.05\"))"), "\"-0.05\""),
        (&shown("(decimal:* (decimal:decimal \"1.5\") (decimal:decimal \"1.5\") 2)"), "\"4.5\""),
        (&shown("(decimal:* (decimal:decimal \"0.1\") (pow 10 30))"), "\"100000000000000000000000000000\""),
        ("(list (decimal:string (decimal:+)) (decimal:string (decimal:*)))", "(\"0\" \"1\")"),
        ("(decimal:-)", "1:1: wrong number of arguments: decimal:-"),
    ]);
}

#[test]
fn division_is_exact_or_an_error_unless_places_are_given() {
    each(&[
        (
            "(map 'decimal:string (list (decimal:/ 10 4) (decimal:/ 1 8) (decimal:/ -1 4) (decimal:/ (decimal:decimal \"0.3\") (decimal:decimal \"-0.06\"))))",
            "(\"2.5\" \"0.125\" \"-0.25\" \"-5\")",
        ),
        ("(decimal:/ 10 3)", "1:1: no exact quotient: 10 / 3"),
        ("(decimal:/ (decimal:decimal \"0.1\") (decimal:decimal \"0.3\"))", "1:1: no exact quotient: 0.1 / 0.3"),
        ("(try (decimal:/ 10 3) (fn (e kind) kind))", ":arithmetic"),
        (
            "(map 'decimal:string (list (decimal:/ 10 3 :places 2) (decimal:/ 2 3 :places 2) (decimal:/ -2 3 :places 0)))",
            "(\"3.33\" \"0.67\" \"-1\")",
        ),
        (&shown("(decimal:/ 2 3 :places 2 :rounding :down)"), "\"0.66\""),
        ("(decimal:/ 1 0)", "1:1: division by zero"),
        ("(try (decimal:/ 1 (decimal:decimal \"0.00\") :places 2) (fn (e kind) kind))", ":arithmetic"),
    ]);
}

#[test]
fn round_takes_places_and_a_rounding() {
    let rounded = |text: &str| {
        format!(
            "(map (fn (how) (decimal:string (decimal:round (decimal:decimal \"{text}\") :rounding how))) '(:half-even :half-up :down :floor :ceiling))"
        )
    };
    each(&[
        (&rounded("2.5"), "(\"2\" \"3\" \"2\" \"2\" \"3\")"),
        (&rounded("-2.5"), "(\"-2\" \"-3\" \"-2\" \"-3\" \"-2\")"),
        (&rounded("3.5"), "(\"4\" \"4\" \"3\" \"3\" \"4\")"),
        (&rounded("-2.7"), "(\"-3\" \"-3\" \"-2\" \"-3\" \"-2\")"),
        (&rounded("2.1"), "(\"2\" \"2\" \"2\" \"2\" \"3\")"),
        (&shown("(decimal:round (decimal:decimal \"1.005\") :places 2)"), "\"1\""),
        (&shown("(decimal:round (decimal:decimal \"1.015\") :places 2)"), "\"1.02\""),
        (&shown("(decimal:round (decimal:decimal \"1.5\") :places 3)"), "\"1.5\""),
        (&shown("(decimal:round 7)"), "\"7\""),
    ]);
}

#[test]
fn places_and_roundings_are_checked() {
    each(&[
        ("(decimal:round 1 :rounding :up)", "1:1: not a rounding: :up"),
        ("(decimal:/ 1 3 :places -1)", "1:1: below 0: -1"),
        ("(decimal:/ 1 3 :places 1.5)", "1:1: not of type :int: 1.5"),
        ("(decimal:string 1 :places -2)", "1:1: below 0: -2"),
        ("(try (decimal:round 1 :places -1) (fn (e kind) kind))", ":value"),
    ]);
}

#[test]
fn comparisons_go_by_exact_value() {
    each(&[
        ("(decimal:< 1 (decimal:decimal \"1.5\") 2)", "true"),
        ("(list (decimal:< 1) (decimal:<= 1 1) (decimal:> 2 1 1) (decimal:>= 2 1 1))", "(true true false true)"),
        ("(decimal:< (decimal:decimal \"0.30000000000000000001\") (decimal:decimal \"0.3\"))", "false"),
        ("(decimal:< 2 1 0.5)", "1:1: not of type :int or decimal: 0.5"),
    ]);
}

#[test]
fn string_writes_at_least_its_places() {
    each(&[
        (
            "(list (decimal:string (decimal:decimal \"1.5\") :places 2) (decimal:string (decimal:decimal \"1.234\") :places 2))",
            "(\"1.50\" \"1.234\")",
        ),
        (
            "(list (decimal:string (decimal:decimal \"-0.05\") :places 3) (decimal:string 42 :places 2) (decimal:string -3))",
            "(\"-0.050\" \"42.00\" \"-3\")",
        ),
    ]);
}

#[test]
fn float64_and_int_turn_a_decimal_back_into_a_number() {
    each(&[
        (
            "(list (decimal:float64 (decimal:decimal \"19.99\")) (decimal:float64 (decimal:decimal \"0.1\")) (decimal:float64 5))",
            "(19.99 0.1 5.0)",
        ),
        (
            "(list (decimal:int (decimal:decimal \"-7.9\")) (decimal:int (decimal:decimal \"7.9\")) (decimal:int 3))",
            "(-7 7 3)",
        ),
        (
            "(try (decimal:float64 (decimal:* (decimal:decimal \"1.5\") (pow 10 400))) (fn (e kind) kind))",
            ":arithmetic",
        ),
        (
            "(try (decimal:float64 (decimal:+ (pow 10 400) (decimal:decimal \"0.5\"))) (fn (e kind) kind))",
            ":arithmetic",
        ),
    ]);
}
