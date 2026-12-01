use super::load;

fn each(cases: &[(&str, &str)]) {
    for (form, shown) in cases {
        assert_eq!(load(form), *shown, "{form}");
    }
}

#[test]
fn s_writes_any_value_as_the_printer_does() {
    each(&[
        ("(format \"%s\" \"hi\")", "\"\\\"hi\\\"\""),
        ("(format \"%s\" 'symbol)", "\"symbol\""),
        ("(format \"%s\" (string 'symbol))", "\"\\\"symbol\\\"\""),
        ("(format \"%s\" :keyword)", "\":keyword\""),
        ("(format \"%s\" (string :keyword))", "\"\\\"keyword\\\"\""),
        ("(format \"%s\" (list 1000000 1_000.5))", "\"(1000000 1000.5)\""),
        ("(format \"%s and %s\" '(1 \"x\") [:uint8 2])", "\"(1 \\\"x\\\") and [:uint8 2]\""),
    ]);
}

#[test]
fn d_writes_an_integer_and_f_a_float() {
    each(&[
        ("(format \"%d\" 1000000)", "\"1000000\""),
        ("(format \"%d\" (expt 2 70))", "\"1180591620717411303424\""),
        ("(format \"%f\" 3.14159)", "\"3.14159\""),
        ("(format \"%f\" 3.0)", "\"3.0\""),
        ("(format \"%.2f\" 3.14159)", "\"3.14\""),
        ("(format \"%.2f\" 2.675)", "\"2.67\""),
        ("(format \"%.0f\" 2.5)", "\"2\""),
        ("(format \"%.2f\" 3.0)", "\"3.00\""),
    ]);
}

#[test]
fn x_and_b_write_an_integer_in_hexadecimal_and_binary_after_its_sign() {
    each(&[
        ("(format \"%x\" 255)", "\"ff\""),
        ("(format \"%x\" -255)", "\"-ff\""),
        ("(format \"%x\" 0)", "\"0\""),
        ("(format \"%x\" (expt 2 64))", "\"10000000000000000\""),
        ("(format \"%b\" 15)", "\"1111\""),
        ("(format \"%b\" -2)", "\"-10\""),
        ("(format \"%b\" 0)", "\"0\""),
    ]);
}

#[test]
fn percent_and_n_write_a_percent_sign_and_a_newline() {
    each(&[
        ("(format \"%%\")", "\"%\""),
        ("(format \"%n\")", "\"\n\""),
        ("(format \"100%% of %d%n\" 3)", "\"100% of 3\n\""),
    ]);
}

#[test]
fn a_width_fills_with_spaces_or_with_zeros_after_the_sign() {
    each(&[
        ("(format \"%05d\" 42)", "\"00042\""),
        ("(format \"%05d\" -42)", "\"-0042\""),
        ("(format \"%5d|\" 42)", "\"   42|\""),
        ("(format \"%5s\" :k)", "\"   :k\""),
        ("(format \"%8.3f\" -2.5)", "\"  -2.500\""),
        ("(format \"%04x\" -255)", "\"-0ff\""),
        ("(format \"%2d\" 12345)", "\"12345\""),
    ]);
}

#[test]
fn a_comma_groups_the_integral_digits_of_d_and_f_in_threes() {
    each(&[
        ("(format \"%,d\" 12000)", "\"12,000\""),
        ("(format \"%,d\" -1234567)", "\"-1,234,567\""),
        ("(format \"%,d\" 999)", "\"999\""),
        ("(format \"%,.2f\" 1234567.891)", "\"1,234,567.89\""),
        ("(format \"%,f\" 1234567.5)", "\"1,234,567.5\""),
        ("(format \"%,.0f\" 1234567.5)", "\"1,234,568\""),
        ("(format \"%,012d\" -1234567)", "\"-001,234,567\""),
        ("(format \"%0,12d\" -1234567)", "\"-001,234,567\""),
    ]);
}

#[test]
fn a_directive_and_its_value_must_agree() {
    each(&[
        ("(format \"%d\" 1.5)", "1:1: not of type :int: 1.5"),
        ("(format \"%x\" \"ff\")", "1:1: not of type :int: \"ff\""),
        ("(format \"%f\" 'a)", "1:1: not of type :float: a"),
        ("(format \"%f\" 3)", "1:1: not of type :float: 3"),
        ("(format \"%.2f\" (expt 2 70))", "1:1: not of type :float: 1_180_591_620_717_411_303_424"),
        ("(format \"%d\" 1.5f)", "1:1: not of type :int: 1.5f"),
        ("(format \"%d\" 1000000.5)", "1:1: not of type :int: 1_000_000.5"),
        ("(format 1.5f)", "1:1: not of type :string: 1.5f"),
    ]);
}

#[test]
fn every_directive_takes_one_value_and_every_value_one_directive() {
    each(&[
        ("(format \"%d %d\" 1)", "1:1: no value for: %d"),
        ("(format \"%d\" 1 2)", "1:1: no directive for: 2"),
        ("(format \"%d\" 1 2.5f)", "1:1: no directive for: 2.5f"),
        ("(format \"plain\" \"left\")", "1:1: no directive for: \"left\""),
        ("(format \"\")", "\"\""),
    ]);
}

#[test]
fn a_percent_before_anything_but_a_directive_is_an_error() {
    each(&[
        ("(format \"%q\" 1)", "1:1: not a directive: %q"),
        ("(format \"ends with %\")", "1:1: not a directive: %"),
        ("(format \"%,x\" 1)", "1:1: not a directive: %,x"),
        ("(format \"%05s\" 1)", "1:1: not a directive: %05s"),
        ("(format \"%.2d\" 1)", "1:1: not a directive: %.2d"),
        ("(format \"%.f\" 1.5)", "1:1: not a directive: %.f"),
        ("(format \"%5%\")", "1:1: not a directive: %5%"),
        ("(format \"%,,d\" 1)", "1:1: not a directive: %,,"),
        ("(format \"%-3d\" 1)", "1:1: not a directive: %-"),
    ]);
}

#[test]
fn the_template_is_a_string() {
    assert_eq!(load("(format 'x)"), "1:1: not of type :string: x");
}
