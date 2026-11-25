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
            "(list (bit-and) (bit-and 12) (bit-and 12 10) (bit-and 15 6 3) (bit-and -1 int64-min))",
            "(-1 12 8 2 -9_223_372_036_854_775_808)",
        ),
        ("(list (bit-or) (bit-or 12) (bit-or 12 10) (bit-or 1 2 4) (bit-or -8 7))", "(0 12 14 7 -1)"),
        ("(list (bit-xor) (bit-xor 12) (bit-xor 12 10) (bit-xor 1 2 3) (bit-xor -1 5))", "(0 12 6 0 -6)"),
        ("(list (bit-and 0xff00 0x0ff0) (reduce 'bit-or '(1 2 4) 0))", "(3_840 7)"),
    ]);
}

#[test]
fn a_shift_moves_every_bit_and_keeps_the_sign() {
    each(&[
        (
            "(list (bit-shift 1 4) (bit-shift 5 0) (bit-shift 1 63) (bit-shift 3 63) (bit-shift -1 63))",
            "(16 5 9_223_372_036_854_775_808 27_670_116_110_564_327_424 -9_223_372_036_854_775_808)",
        ),
        (
            "(list (bit-shift 1 64) (bit-shift -1 64) (bit-shift 0 (expt 10 30)) (bit-shift -1 1))",
            "(18_446_744_073_709_551_616 -18_446_744_073_709_551_616 0 -2)",
        ),
        ("(list (bit-shift 16 -2) (bit-shift -16 -2) (bit-shift -1 -1) (bit-shift 7 -1))", "(4 -4 -1 3)"),
        ("(list (bit-shift 5 -64) (bit-shift -5 -64) (bit-shift 5 int64-min) (bit-shift -5 int64-min))", "(0 -1 0 -1)"),
        ("(list (bit-shift (expt 2 70) -68) (bit-shift (- (expt 2 70)) -70) (bit-shift (expt 3 50) -100))", "(4 -1 0)"),
        (
            "(list (bit-shift (- (+ (expt 2 70) 1)) -1) (bit-shift (- (expt 10 30)) (- (expt 10 30))))",
            "(-590_295_810_358_705_651_713 -1)",
        ),
        ("(every? (fn (n) (= (bit-shift (bit-shift -12345 n) (- n)) -12345)) 200)", "true"),
    ]);
}

#[test]
fn a_shift_keeps_only_the_lowest_bits_of_a_length() {
    each(&[
        (
            "(list (bit-shift 1 63 :length 64) (bit-shift 3 63 :length 64) (bit-shift 1 64 :length 64))",
            "(-9_223_372_036_854_775_808 -9_223_372_036_854_775_808 0)",
        ),
        ("(list (bit-shift 0xff 4 :length 8) (bit-shift -1 4 :length 8) (bit-shift -1 0 :length 8))", "(240 240 255)"),
        (
            "(list (bit-shift -16 -2 :length 64) (bit-shift -16 -2 :length 8) (bit-shift (expt 2 70) -68 :length 8))",
            "(-4 252 4)",
        ),
        (
            "(list (bit-shift (+ (expt 2 70) 5) 1 :length 64) (bit-shift 7 (expt 10 30) :length 64) (bit-shift 1 64 :length false))",
            "(10 0 18_446_744_073_709_551_616)",
        ),
    ]);
}

#[test]
fn a_shift_is_too_large_past_a_million_bits() {
    each(&[
        ("(bit-length (bit-shift 1 999999))", "1_000_000"),
        ("(bit-shift 1 1000000)", "1:1: integer too large: bit-shift"),
        ("(bit-shift -1 (expt 10 30))", "1:1: integer too large: bit-shift"),
    ]);
}

#[test]
fn bits_are_counted_as_far_as_they_differ_from_the_sign() {
    each(&[
        (
            "(list (bit-count 0) (bit-count 255) (bit-count -1) (bit-count int64-min) (bit-count int64-max))",
            "(0 8 0 63 63)",
        ),
        ("(list (bit-length 0) (bit-length 1) (bit-length 255) (bit-length 256) (bit-length -1))", "(0 1 8 9 0)"),
        (
            "(list (bit-length int64-max) (bit-length int64-min) (bit-length uint64-max) (bit-length -256) (bit-length -257))",
            "(63 63 64 8 9)",
        ),
        (
            "(list (bit-count uint64-max) (bit-count (uint64 -1)) (bit-count (- (expt 2 80))) (bit-count (expt 2 80)))",
            "(64 64 80 1)",
        ),
        ("(list (bit-length (expt 2 80)) (bit-length (- (expt 2 80))) (bit-length (- -1 (expt 2 80))))", "(81 80 81)"),
    ]);
}

#[test]
fn a_bit_is_set_or_not_at_its_index() {
    each(&[
        ("(list (bit-set? 5 0) (bit-set? 5 1) (bit-set? 5 2) (bit-set? 5 3))", "(true false true false)"),
        (
            "(list (bit-set? -1 63) (bit-set? -1 64) (bit-set? int64-min 63) (bit-set? 1 (expt 10 30)) (bit-set? -1 (expt 10 30)))",
            "(true true true false true)",
        ),
        ("(filter (fn (n) (bit-set? 0b101001 n)) 8)", "(0 3 5)"),
        (
            "(list (bit-set? (expt 2 80) 80) (bit-set? (expt 2 80) 79) (bit-set? (- (expt 2 80)) 81))",
            "(true false true)",
        ),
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
            "(18_446_744_073_709_551_611 15 9_223_372_036_854_775_807 18_446_744_073_709_551_615)",
        ),
        (
            "(list (bit-field -1 :from 64) (bit-field -1 :from 62 :to 64) (bit-field 5 :from 2 :to 2) (bit-field 5 :from 2 :to 0))",
            "(0 3 0 0)",
        ),
        ("(list (bit-field -1 :from int64-max) (bit-field -1 :to 0) (bit-field 5 :to 3 :from 2))", "(0 0 1)"),
        (
            "(list (bit-field -1 :from 100 :to 104) (bit-field -1 :from 60 :to 130) (bit-field 5 :to (expt 10 30)))",
            "(15 1_180_591_620_717_411_303_423 5)",
        ),
        (
            "(list (bit-field (expt 10 30) :from 60 :to 70) (= (bit-field (expt 10 30) :to 1000) (expt 10 30)))",
            "(260 true)",
        ),
        ("(bit-field -1 :to 1000001)", "1:1: integer too large: bit-field"),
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
            "(list (bit-string 10 :length 2) (bit-string 10 :length 0) (bit-string 2 :length 3))",
            "(\"1010\" \"1010\" \"010\")",
        ),
        (
            "(list (length (bit-string (uint64 -4))) (bit-string (expt 2 70) :length 72))",
            &format!("(64 \"01{}\")", "0".repeat(70)),
        ),
        (
            "(map (fn (n) (= n (number (join (list \"0b\" (bit-string n)))))) (list 0 5 uint64-max (expt 10 40)))",
            "(true true true true)",
        ),
        ("(bit-string -4)", "1:1: below 0: -4"),
    ]);
}

#[test]
fn an_integer_wraps_to_fewer_bits() {
    each(&[
        ("(list (uint8 300) (uint8 -1) (uint8 255) (uint8 256) (uint8 int64-min))", "(44 255 255 0 0)"),
        ("(list (uint16 65536) (uint16 -2) (uint32 -1) (uint32 int64-max))", "(0 65_534 4_294_967_295 4_294_967_295)"),
        ("(list (int8 200) (int8 127) (int8 128) (int8 -129) (int8 int64-max))", "(-56 127 -128 127 -1)"),
        ("(list (int16 65535) (int16 32768) (int32 2147483648) (int32 4294967296))", "(-1 -32_768 -2_147_483_648 0)"),
        ("(every? (fn (n) (= (uint8 n) (bit-and n uint8-max))) (range -600 600))", "true"),
        (
            "(list (uint64 -1) (uint64 5) (uint64 int64-min) (int64 uint64-max) (int64 0x9e3779b97f4a7c15))",
            "(18_446_744_073_709_551_615 5 9_223_372_036_854_775_808 -1 -7_046_029_254_386_353_131)",
        ),
        (
            "(list (uint8 (expt 10 30)) (int64 (- (expt 10 30))) (uint64 (- 3 (expt 2 64))) (int32 (- (expt 2 90) 1)))",
            "(0 -5_076_944_270_305_263_616 3 -1)",
        ),
        ("(every? (fn (n) (= (int8 n) (- (uint8 (+ n (+ int8-max 1))) (+ int8-max 1)))) (range -600 600))", "true"),
    ]);
    for name in ["uint8", "uint16", "uint32", "uint64", "int8", "int16", "int32", "int64"] {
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
            "(list (bit-rotate 1 -1) (bit-rotate int64-min 1) (bit-rotate 1 63) (bit-rotate -2 64) (bit-rotate 5 0))",
            "(-9_223_372_036_854_775_808 1 -9_223_372_036_854_775_808 -2 5)",
        ),
        (
            "(list (bit-rotate -1 3 :length 8) (bit-rotate 0x1ff 4 :length 8) (bit-rotate 5 1 :length 3) (bit-rotate 3 7 :length 1))",
            "(255 255 3 1)",
        ),
        (
            "(list (bit-rotate 6 int64-max :length 4) (bit-rotate 6 int64-min :length 4) (int8 (bit-rotate 64 1 :length 8)))",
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
            "(list (wide* int64-max 4) (wide* -1 -1) (wide* 0 -1) (wide* 3 5) (wide* int64-min 2))",
            "((-4 1) (1 -2) (0 0) (15 0) (0 1))",
        ),
        (
            "(list (wide* 10 (bit-field -1 :from 1) :length 63) (wide* -1 -1 :length 63))",
            "((9_223_372_036_854_775_798 9) (1 9_223_372_036_854_775_806))",
        ),
        (
            "(list (wide* 3 3 :length 1) (wide* 7 5 :length 3) (wide* uint32-max uint32-max :length 32))",
            "((1 0) (3 4) (1 4_294_967_294))",
        ),
        ("(let (((low high) (wide* 10 7 :length 3))) (list low high))", "(6 1)"),
    ]);
}

#[test]
fn arithmetic_wraps_at_64_bits() {
    each(&[
        (
            "(list (wrap+) (wrap+ 5) (wrap+ 1 2 3) (wrap+ int64-max 1) (wrap+ int64-min int64-min))",
            "(0 5 6 -9_223_372_036_854_775_808 0)",
        ),
        (
            "(list (wrap- 5) (wrap- int64-min) (wrap- 10 1 2) (wrap- int64-min 1))",
            "(-5 -9_223_372_036_854_775_808 7 9_223_372_036_854_775_807)",
        ),
        (
            "(list (wrap*) (wrap* 5) (wrap* 3 5 7) (wrap* int64-max 2) (wrap* int64-min -1))",
            "(1 5 105 -2 -9_223_372_036_854_775_808)",
        ),
        ("(list (uint32 (wrap* uint32-max uint32-max)) (int8 (wrap+ 100 100)) (uint8 (wrap- 3 5)))", "(1 -56 254)"),
        ("(= (wrap* 0x9e3779b97f4a7c15 12345) (first (wide* 0x9e3779b97f4a7c15 12345)))", "true"),
        ("(list (reduce 'wrap+ '(1 2 3) 0) (wrap+ int64-max int64-max 2))", "(6 0)"),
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
        ("(bit-shift 1 2 :length 0)", "not from 1 to 64: 0"),
        ("(bit-shift 1 2 :length 65)", "not from 1 to 64: 65"),
        ("(bit-shift 1 2 64)", "not a keyword: 64"),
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

#[test]
fn bits_past_64_are_combined_as_those_below() {
    each(&[
        (
            "(list (bit-and (expt 2 80) -1) (bit-and (expt 2 80) int64-max) (bit-and (- (expt 2 80)) 0xff))",
            "(1_208_925_819_614_629_174_706_176 0 0)",
        ),
        ("(= (bit-or (expt 2 80) 5) (+ (expt 2 80) 5) (bit-xor (expt 2 80) 5) (bit-or 5 (expt 2 80) 1))", "true"),
        (
            "(list (bit-xor (expt 2 80) (expt 2 80)) (bit-not (bit-not (expt 2 80))) (bit-not (- (expt 2 63))))",
            "(0 1_208_925_819_614_629_174_706_176 9_223_372_036_854_775_807)",
        ),
        (
            "(list (bit-not uint64-max) (bit-and -1 uint64-max) (bit-xor -1 uint64-max))",
            "(-18_446_744_073_709_551_616 18_446_744_073_709_551_615 -18_446_744_073_709_551_616)",
        ),
        (
            "(list (wrap+ uint64-max 1) (wrap* (expt 10 30) 3) (wrap- (expt 2 64) 1) (bit-rotate uint64-max 5))",
            "(0 -3_215_911_262_793_760_768 -1 -1)",
        ),
        (
            "(list (bit-rotate 1 (expt 10 30) :length 7) (bit-rotate 1 (- (expt 10 30)) :length 7) (wide* uint64-max 2))",
            "(2 64 (-2 1))",
        ),
    ]);
}
