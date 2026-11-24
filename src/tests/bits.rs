use super::load;

fn each(cases: &[(&str, &str)]) {
    for (form, shown) in cases {
        assert_eq!(load(form), *shown, "{form}");
    }
}

#[test]
fn bits_are_combined_over_any_number_of_integers() {
    each(&[
        ("(list (bit-not 0) (bit-not -1) (bit-not 5))", "(-1 0 -6)"),
        (
            "(list (bit-and) (bit-and 12) (bit-and 12 10) (bit-and 15 6 3) (bit-and -1 int-min))",
            "(-1 12 8 2 -9223372036854775808)",
        ),
        ("(list (bit-or) (bit-or 12) (bit-or 12 10) (bit-or 1 2 4) (bit-or -8 7))", "(0 12 14 7 -1)"),
        ("(list (bit-xor) (bit-xor 12) (bit-xor 12 10) (bit-xor 1 2 3) (bit-xor -1 5))", "(0 12 6 0 -6)"),
        ("(list (bit-and 0xff00 0x0ff0) (reduce 'bit-or '(1 2 4) 0))", "(3840 7)"),
    ]);
}

#[test]
fn a_shift_drops_bits_past_the_64th_and_keeps_the_sign() {
    each(&[
        (
            "(list (bit-shift 1 4) (bit-shift 5 0) (bit-shift 1 63) (bit-shift 3 63))",
            "(16 5 -9223372036854775808 -9223372036854775808)",
        ),
        ("(list (bit-shift 1 64) (bit-shift -1 64) (bit-shift 1 int-max) (bit-shift -1 1))", "(0 0 0 -2)"),
        ("(list (bit-shift 16 -2) (bit-shift -16 -2) (bit-shift -1 -1) (bit-shift 7 -1))", "(4 -4 -1 3)"),
        ("(list (bit-shift 5 -64) (bit-shift -5 -64) (bit-shift 5 int-min) (bit-shift -5 int-min))", "(0 -1 0 -1)"),
    ]);
}

#[test]
fn bits_are_counted_in_all_64() {
    each(&[
        (
            "(list (bit-count 0) (bit-count 255) (bit-count -1) (bit-count int-min) (bit-count int-max))",
            "(0 8 64 1 63)",
        ),
        ("(list (bit-length 0) (bit-length 1) (bit-length 255) (bit-length 256) (bit-length -1))", "(0 1 8 9 64)"),
        ("(list (bit-length int-max) (bit-length int-min))", "(63 64)"),
    ]);
}

#[test]
fn a_bit_is_set_or_not_at_its_index() {
    each(&[
        ("(list (bit-set? 5 0) (bit-set? 5 1) (bit-set? 5 2) (bit-set? 5 3))", "(true false true false)"),
        (
            "(list (bit-set? -1 63) (bit-set? -1 64) (bit-set? int-min 63) (bit-set? -1 int-max))",
            "(true false true false)",
        ),
        ("(filter (fn (n) (bit-set? 0b101001 n)) 8)", "(0 3 5)"),
    ]);
}

#[test]
fn a_field_is_the_bits_between_two_positions() {
    each(&[
        (
            "(list (bit-field 0xabcd :from 4 :to 12) (bit-field 0xabcd :to 8) (bit-field 0xabcd :from 8))",
            "(188 205 171)",
        ),
        (
            "(list (bit-field -5) (bit-field -1 :from 60) (bit-field -1 :from 1) (bit-field -1 :to 64))",
            "(-5 15 9223372036854775807 -1)",
        ),
        (
            "(list (bit-field -1 :from 64) (bit-field -1 :from 62 :to 99) (bit-field 5 :from 2 :to 2) (bit-field 5 :from 2 :to 0))",
            "(0 3 0 0)",
        ),
        ("(list (bit-field -1 :from int-max) (bit-field -1 :to 0) (bit-field 5 :to 2 :from 1))", "(0 0 0)"),
    ]);
}

#[test]
fn a_string_of_bits_reads_back() {
    each(&[
        (
            "(list (bit-string 10) (bit-string 0) (bit-string 1) (bit-string 10 :length 8))",
            "(\"1010\" \"0\" \"1\" \"00001010\")",
        ),
        (
            "(list (bit-string 10 :length 2) (bit-string 10 :length 0) (length (bit-string -1)) (length (bit-string -4 :length 70)))",
            "(\"1010\" \"1010\" 64 70)",
        ),
        ("(bit-string -4)", &format!("\"{}00\"", "1".repeat(62))),
        (
            "(map (fn (n) (= n (number (join (list \"0b\" (bit-string n)))))) (list 0 5 -4 int-min int-max))",
            "(true true true true true)",
        ),
    ]);
}

#[test]
fn an_integer_wraps_to_fewer_bits() {
    each(&[
        ("(list (uint8 300) (uint8 -1) (uint8 255) (uint8 256) (uint8 int-min))", "(44 255 255 0 0)"),
        ("(list (uint16 65536) (uint16 -2) (uint32 -1) (uint32 int-max))", "(0 65534 4294967295 4294967295)"),
        ("(list (int8 200) (int8 127) (int8 128) (int8 -129) (int8 int-max))", "(-56 127 -128 127 -1)"),
        ("(list (int16 65535) (int16 32768) (int32 2147483648) (int32 4294967296))", "(-1 -32768 -2147483648 0)"),
        ("(every? (fn (n) (= (uint8 n) (bit-and n uint8-max))) (range -600 600))", "true"),
        ("(every? (fn (n) (= (int8 n) (- (uint8 (+ n (+ int8-max 1))) (+ int8-max 1)))) (range -600 600))", "true"),
    ]);
    for name in ["uint8", "uint16", "uint32", "int8", "int16", "int32"] {
        each(&[
            (&format!("({name} 1.5)"), "1:1: not an integer: 1.5"),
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
fn a_rotation_moves_the_lowest_bits_around() {
    each(&[
        ("(map (fn (n) (bit-rotate 0b10000001 n :length 8)) '(0 1 -1 8 9 -9))", "(129 3 192 129 3 192)"),
        (
            "(list (bit-rotate 1 -1) (bit-rotate int-min 1) (bit-rotate 1 63) (bit-rotate -2 64) (bit-rotate 5 0))",
            "(-9223372036854775808 1 -9223372036854775808 -2 5)",
        ),
        (
            "(list (bit-rotate -1 3 :length 8) (bit-rotate 0x1ff 4 :length 8) (bit-rotate 5 1 :length 3) (bit-rotate 3 7 :length 1))",
            "(255 255 3 1)",
        ),
        (
            "(list (bit-rotate 6 int-max :length 4) (bit-rotate 6 int-min :length 4) (int8 (bit-rotate 64 1 :length 8)))",
            "(3 6 -128)",
        ),
        ("(every? (fn (n) (= n (bit-rotate (bit-rotate n 5 :length 12) -5 :length 12))) 4096)", "true"),
    ]);
}

#[test]
fn a_wide_product_is_its_low_and_high_half() {
    each(&[
        (
            "(list (wide* 255 255 :length 8) (wide* 10 20 :length 8) (wide* 257 2 :length 8) (wide* -1 2 :length 8))",
            "((1 254) (200 0) (2 0) (254 1))",
        ),
        (
            "(list (wide* int-max 4) (wide* -1 -1) (wide* 0 -1) (wide* 3 5) (wide* int-min 2))",
            "((-4 1) (1 -2) (0 0) (15 0) (0 1))",
        ),
        (
            "(list (wide* 10 (bit-field -1 :from 1) :length 63) (wide* -1 -1 :length 63))",
            "((9223372036854775798 9) (1 9223372036854775806))",
        ),
        (
            "(list (wide* 3 3 :length 1) (wide* 7 5 :length 3) (wide* uint32-max uint32-max :length 32))",
            "((1 0) (3 4) (1 4294967294))",
        ),
        ("(let (((low high) (wide* 10 7 :length 3))) (list low high))", "(6 1)"),
    ]);
}

#[test]
fn arithmetic_wraps_at_64_bits() {
    each(&[
        (
            "(list (wrap+) (wrap+ 5) (wrap+ 1 2 3) (wrap+ int-max 1) (wrap+ int-min int-min))",
            "(0 5 6 -9223372036854775808 0)",
        ),
        (
            "(list (wrap- 5) (wrap- int-min) (wrap- 10 1 2) (wrap- int-min 1))",
            "(-5 -9223372036854775808 7 9223372036854775807)",
        ),
        (
            "(list (wrap*) (wrap* 5) (wrap* 3 5 7) (wrap* int-max 2) (wrap* int-min -1))",
            "(1 5 105 -2 -9223372036854775808)",
        ),
        ("(list (uint32 (wrap* uint32-max uint32-max)) (int8 (wrap+ 100 100)) (uint8 (wrap- 3 5)))", "(1 -56 254)"),
        ("(= (wrap* 0x9e3779b97f4a7c15 12345) (first (wide* 0x9e3779b97f4a7c15 12345)))", "true"),
        ("(list (reduce 'wrap+ '(1 2 3) 0) (wrap+ int-max int-max 2))", "(6 0)"),
    ]);
}

#[test]
fn bit_operators_take_integers() {
    for (call, error) in [
        ("(bit-not 1.0)", "not an integer: 1.0"),
        ("(bit-and 1 1.0)", "not an integer: 1.0"),
        ("(bit-or 'a)", "not an integer: a"),
        ("(bit-xor 1 \"1\")", "not an integer: \"1\""),
        ("(bit-shift 1 0.5)", "not an integer: 0.5"),
        ("(bit-rotate 1 0.5)", "not an integer: 0.5"),
        ("(bit-rotate 'a 1)", "not an integer: a"),
        ("(bit-rotate 1 3 :length 0)", "not from 1 to 64: 0"),
        ("(bit-rotate 1 3 :length 65)", "not from 1 to 64: 65"),
        ("(bit-rotate 1 3 :length -8)", "not from 1 to 64: -8"),
        ("(bit-rotate 1 3 :length 'a)", "not an integer: a"),
        ("(bit-rotate 1)", "wrong number of arguments: bit-rotate"),
        ("(bit-rotate 1 2 8)", "not a keyword: 8"),
        ("(wrap+ 1 0.5)", "not an integer: 0.5"),
        ("(wrap- 'a)", "not an integer: a"),
        ("(wrap- 1 'a)", "not an integer: a"),
        ("(wrap* 'a)", "not an integer: a"),
        ("(wrap-)", "wrong number of arguments: wrap-"),
        ("(wide* 1 0.5)", "not an integer: 0.5"),
        ("(wide* 'a 1)", "not an integer: a"),
        ("(wide* 1 3 :length 0)", "not from 1 to 64: 0"),
        ("(wide* 1 3 :size 8)", "unknown keyword: :size"),
        ("(wide* 1)", "wrong number of arguments: wide*"),
        ("(bit-count ())", "not an integer: ()"),
        ("(bit-length 'a)", "not an integer: a"),
        ("(bit-set? 1 'a)", "not an integer: a"),
        ("(bit-set? 1 -1)", "below 0: -1"),
        ("(bit-field 1 :from -1)", "below 0: -1"),
        ("(bit-field 1 :to -1)", "below 0: -1"),
        ("(bit-field 1 :from 'a)", "not an integer: a"),
        ("(bit-field 1 :at 2)", "unknown keyword: :at"),
        ("(bit-field 1 :to 2 :to 3)", "given twice: :to"),
        ("(bit-field 1 2)", "not a keyword: 2"),
        ("(bit-field 1 :from)", "no value for keyword: :from"),
        ("(bit-string 1.0)", "not an integer: 1.0"),
        ("(bit-string 1 :length -1)", "count below 0: -1"),
        ("(bit-not)", "wrong number of arguments: bit-not"),
        ("(bit-shift 1)", "wrong number of arguments: bit-shift"),
        ("(bit-count 1 2)", "wrong number of arguments: bit-count"),
        ("(bit-length)", "wrong number of arguments: bit-length"),
        ("(bit-set? 1)", "wrong number of arguments: bit-set?"),
        ("(bit-field)", "wrong number of arguments: bit-field"),
        ("(bit-string)", "wrong number of arguments: bit-string"),
    ] {
        assert_eq!(load(&format!("(list\n  {call})")), format!("2:3: {error}"), "{call}");
    }
}
