use super::{load, loaded_in_turn};

fn bits(text: &str) -> String {
    loaded_in_turn(&["(require /bits)", text])
}

fn each(cases: &[(&str, &str)]) {
    for (form, shown) in cases {
        assert_eq!(bits(form), *shown, "{form}");
    }
}

#[test]
fn bits_is_loaded_by_a_file_that_asks_for_it() {
    assert_eq!(load("(bit-and 1 1)"), "1:1: undefined function: bit-and");
    assert_eq!(load("(#/bits/and 3 5)"), "1:1: /bits is not loaded here: #/bits/and");
    assert_eq!(load("(require /bits) (#bits/and 3 5)"), "1:17: no module bits: #bits/and");
    assert_eq!(load("(require /bits :as b) (list (#b/and 3 5) (#/bits/<< 1 2) (reduce '#b/+ '(1 2) 0))"), "(1 4 3)");
    assert_eq!(load("(require /bits) (list (and true 2) (length '(1)) (#/bits/length 4))"), "(2 1 3)");
}

#[test]
fn bits_are_combined_over_any_number_of_integers() {
    each(&[
        ("(list (#/bits/not 0) (#/bits/not -1) (#/bits/not 5))", "(-1 0 -6)"),
        (
            "(list (#/bits/and) (#/bits/and 12) (#/bits/and 12 10) (#/bits/and 15 6 3) (#/bits/and -1 int64-min))",
            "(-1 12 8 2 -9_223_372_036_854_775_808)",
        ),
        ("(list (#/bits/or) (#/bits/or 12) (#/bits/or 12 10) (#/bits/or 1 2 4) (#/bits/or -8 7))", "(0 12 14 7 -1)"),
        (
            "(list (#/bits/xor) (#/bits/xor 12) (#/bits/xor 12 10) (#/bits/xor 1 2 3) (#/bits/xor -1 5))",
            "(0 12 6 0 -6)",
        ),
        ("(list (#/bits/and 0xff00 0x0ff0) (reduce '#/bits/or '(1 2 4) 0))", "(3_840 7)"),
    ]);
}

#[test]
fn a_shift_left_moves_every_bit_up() {
    each(&[
        (
            "(list (#/bits/<< 1 4) (#/bits/<< 5 0) (#/bits/<< 1 63) (#/bits/<< 3 63) (#/bits/<< -1 63))",
            "(16 5 9_223_372_036_854_775_808 27_670_116_110_564_327_424 -9_223_372_036_854_775_808)",
        ),
        (
            "(list (#/bits/<< 1 64) (#/bits/<< -1 64) (#/bits/<< 0 (pow 10 30)) (#/bits/<< -1 1))",
            "(18_446_744_073_709_551_616 -18_446_744_073_709_551_616 0 -2)",
        ),
        ("(every? (fn (n) (= (#/bits/>> (#/bits/<< -12345 n) n) -12345)) 200)", "true"),
    ]);
}

#[test]
fn a_shift_right_moves_every_bit_down_and_keeps_the_sign() {
    each(&[
        ("(list (#/bits/>> 16 2) (#/bits/>> -16 2) (#/bits/>> -1 1) (#/bits/>> 7 1) (#/bits/>> 5 0))", "(4 -4 -1 3 5)"),
        ("(list (#/bits/>> 5 64) (#/bits/>> -5 64) (#/bits/>> 5 int64-max) (#/bits/>> -5 (pow 10 30)))", "(0 -1 0 -1)"),
        ("(list (#/bits/>> (pow 2 70) 68) (#/bits/>> (- (pow 2 70)) 70) (#/bits/>> (pow 3 50) 100))", "(4 -1 0)"),
        (
            "(list (#/bits/>> (- (+ (pow 2 70) 1)) 1) (#/bits/>> (- (pow 10 30)) (pow 10 30)))",
            "(-590_295_810_358_705_651_713 -1)",
        ),
    ]);
}

#[test]
fn a_length_makes_a_shift_one_of_a_word_of_that_many_bits() {
    each(&[
        (
            "(list (#/bits/<< 1 63 :length 64) (#/bits/<< 3 63 :length 64) (#/bits/<< 1 64 :length 64))",
            "(-9_223_372_036_854_775_808 -9_223_372_036_854_775_808 0)",
        ),
        ("(list (#/bits/<< 0xff 4 :length 8) (#/bits/<< -1 4 :length 8) (#/bits/<< -1 0 :length 8))", "(240 240 255)"),
        (
            "(list (#/bits/>> -16 2 :length 64) (#/bits/>> -16 2 :length 8) (#/bits/>> (pow 2 70) 68 :length 8))",
            "(4_611_686_018_427_387_900 60 0)",
        ),
        (
            "(list (#/bits/>> -1 0 :length 64) (#/bits/>> -1 1 :length 64) (#/bits/>> -1 63 :length 64) (#/bits/>> -1 64 :length 64))",
            "(-1 9_223_372_036_854_775_807 1 0)",
        ),
        (
            "(list (#/bits/>> 18446744073709551615 60 :length 64) (#/bits/>> (+ (pow 2 70) 0xf0) 4 :length 8))",
            "(15 15)",
        ),
        ("(list (#/bits/>> [:int8 -16 16] 2 :length 8) (#/bits/>> -16 2))", "([:int8 60 4] -4)"),
        (
            "(list (#/bits/<< (+ (pow 2 70) 5) 1 :length 64) (#/bits/<< 7 (pow 10 30) :length 64) (#/bits/<< 1 64 :length false))",
            "(10 0 18_446_744_073_709_551_616)",
        ),
    ]);
}

#[test]
fn a_shift_is_too_large_past_a_million_bits() {
    each(&[
        ("(#/bits/length (#/bits/<< 1 999999))", "1_000_000"),
        ("(#/bits/<< 1 1000000)", "1:1: integer too large: #/bits/<<"),
        ("(#/bits/<< -1 (pow 10 30))", "1:1: integer too large: #/bits/<<"),
    ]);
}

#[test]
fn bits_are_counted_as_far_as_they_differ_from_the_sign() {
    each(&[
        (
            "(list (#/bits/count 0) (#/bits/count 255) (#/bits/count -1) (#/bits/count int64-min) (#/bits/count int64-max))",
            "(0 8 0 63 63)",
        ),
        (
            "(list (#/bits/length 0) (#/bits/length 1) (#/bits/length 255) (#/bits/length 256) (#/bits/length -1))",
            "(0 1 8 9 0)",
        ),
        (
            "(list (#/bits/length int64-max) (#/bits/length int64-min) (#/bits/length uint64-max) (#/bits/length -256) (#/bits/length -257))",
            "(63 63 64 8 9)",
        ),
        (
            "(list (#/bits/count uint64-max) (#/bits/count (uint64 -1)) (#/bits/count (- (pow 2 80))) (#/bits/count (pow 2 80)))",
            "(64 64 80 1)",
        ),
        (
            "(list (#/bits/length (pow 2 80)) (#/bits/length (- (pow 2 80))) (#/bits/length (- -1 (pow 2 80))))",
            "(81 80 81)",
        ),
    ]);
}

#[test]
fn a_bit_is_set_or_not_at_its_index() {
    each(&[
        ("(list (#/bits/set? 5 0) (#/bits/set? 5 1) (#/bits/set? 5 2) (#/bits/set? 5 3))", "(true false true false)"),
        (
            "(list (#/bits/set? -1 63) (#/bits/set? -1 64) (#/bits/set? int64-min 63) (#/bits/set? 1 (pow 10 30)) (#/bits/set? -1 (pow 10 30)))",
            "(true true true false true)",
        ),
        ("(filter (fn (n) (#/bits/set? 0b101001 n)) 8)", "(0 3 5)"),
        (
            "(list (#/bits/set? (pow 2 80) 80) (#/bits/set? (pow 2 80) 79) (#/bits/set? (- (pow 2 80)) 81))",
            "(true false true)",
        ),
    ]);
}

#[test]
fn a_field_is_the_bits_between_two_positions() {
    each(&[
        (
            "(list (#/bits/field 0xabcd :from 4 :to 12) (#/bits/field 0xabcd :to 8) (#/bits/field 0xabcd :from 8))",
            "(188 205 171)",
        ),
        (
            "(list (#/bits/field -5) (#/bits/field -1 :from 60) (#/bits/field -1 :from 1) (#/bits/field -1 :to 64))",
            "(18_446_744_073_709_551_611 15 9_223_372_036_854_775_807 18_446_744_073_709_551_615)",
        ),
        (
            "(list (#/bits/field -1 :from 64) (#/bits/field -1 :from 62 :to 64) (#/bits/field 5 :from 2 :to 2) (#/bits/field 5 :from 2 :to 0))",
            "(0 3 0 0)",
        ),
        ("(list (#/bits/field -1 :from int64-max) (#/bits/field -1 :to 0) (#/bits/field 5 :to 3 :from 2))", "(0 0 1)"),
        (
            "(list (#/bits/field -1 :from 100 :to 104) (#/bits/field -1 :from 60 :to 130) (#/bits/field 5 :to (pow 10 30)))",
            "(15 1_180_591_620_717_411_303_423 5)",
        ),
        (
            "(list (#/bits/field (pow 10 30) :from 60 :to 70) (= (#/bits/field (pow 10 30) :to 1000) (pow 10 30)))",
            "(260 true)",
        ),
        ("(#/bits/field -1 :to 1000001)", "1:1: integer too large: #/bits/field"),
    ]);
}

#[test]
fn a_string_of_bits_reads_back() {
    each(&[
        (
            "(list (#/bits/string 10) (#/bits/string 0) (#/bits/string 1) (#/bits/string 10 :length 8))",
            "(\"1010\" \"0\" \"1\" \"00001010\")",
        ),
        (
            "(list (#/bits/string 10 :length 2) (#/bits/string 10 :length 0) (#/bits/string 2 :length 3))",
            "(\"1010\" \"1010\" \"010\")",
        ),
        (
            "(list (length (#/bits/string (uint64 -4))) (#/bits/string (pow 2 70) :length 72))",
            &format!("(64 \"01{}\")", "0".repeat(70)),
        ),
        (
            "(map (fn (n) (= n (number (join (list \"0b\" (#/bits/string n)))))) (list 0 5 uint64-max (pow 10 40)))",
            "(true true true true)",
        ),
        ("(#/bits/string -4)", "1:1: below 0: -4"),
        ("(#/bits/string 1 :length int64-max)", "1:1: string too long"),
    ]);
}

#[test]
fn a_rotation_moves_the_lowest_bits_around() {
    each(&[
        ("(map (fn (n) (#/bits/rotate-left 0b10000001 n :length 8)) '(0 1 8 9))", "(129 3 129 3)"),
        ("(map (fn (n) (#/bits/rotate-right 0b10000001 n :length 8)) '(0 1 8 9))", "(129 192 129 192)"),
        (
            "(list (#/bits/rotate-right 1 1) (#/bits/rotate-left int64-min 1) (#/bits/rotate-left 1 63) (#/bits/rotate-left -2 64) (#/bits/rotate-left 5 0))",
            "(-9_223_372_036_854_775_808 1 -9_223_372_036_854_775_808 -2 5)",
        ),
        (
            "(list (#/bits/rotate-right 5 0) (#/bits/rotate-right 1 64) (#/bits/rotate-right 1 65) (#/bits/rotate-right 1 1 :length 8))",
            "(5 1 -9_223_372_036_854_775_808 128)",
        ),
        (
            "(list (#/bits/rotate-left -1 3 :length 8) (#/bits/rotate-left 0x1ff 4 :length 8) (#/bits/rotate-left 5 1 :length 3) (#/bits/rotate-left 3 7 :length 1))",
            "(255 255 3 1)",
        ),
        (
            "(list (#/bits/rotate-left 6 int64-max :length 4) (#/bits/rotate-right 6 (pow 2 63) :length 4) (int8 (#/bits/rotate-left 64 1 :length 8)))",
            "(3 6 -128)",
        ),
        ("(every? (fn (n) (= n (#/bits/rotate-right (#/bits/rotate-left n 5 :length 12) 5 :length 12))) 4096)", "true"),
    ]);
}

#[test]
fn a_wide_product_is_its_low_and_high_half() {
    each(&[
        (
            "(list (#/bits/wide* 255 255 :length 8) (#/bits/wide* 10 20 :length 8) (#/bits/wide* 257 2 :length 8) (#/bits/wide* -1 2 :length 8))",
            "((1 254) (200 0) (2 0) (254 1))",
        ),
        (
            "(list (#/bits/wide* int64-max 4) (#/bits/wide* -1 -1) (#/bits/wide* 0 -1) (#/bits/wide* 3 5) (#/bits/wide* int64-min 2))",
            "((-4 1) (1 -2) (0 0) (15 0) (0 1))",
        ),
        (
            "(list (#/bits/wide* 10 (#/bits/field -1 :from 1) :length 63) (#/bits/wide* -1 -1 :length 63))",
            "((9_223_372_036_854_775_798 9) (1 9_223_372_036_854_775_806))",
        ),
        (
            "(list (#/bits/wide* 3 3 :length 1) (#/bits/wide* 7 5 :length 3) (#/bits/wide* uint32-max uint32-max :length 32))",
            "((1 0) (3 4) (1 4_294_967_294))",
        ),
        ("(let (((low high) (#/bits/wide* 10 7 :length 3))) (list low high))", "(6 1)"),
    ]);
}

#[test]
fn arithmetic_wraps_at_64_bits() {
    each(&[
        (
            "(list (#/bits/+) (#/bits/+ 5) (#/bits/+ 1 2 3) (#/bits/+ int64-max 1) (#/bits/+ int64-min int64-min))",
            "(0 5 6 -9_223_372_036_854_775_808 0)",
        ),
        (
            "(list (#/bits/- 5) (#/bits/- int64-min) (#/bits/- 10 1 2) (#/bits/- int64-min 1))",
            "(-5 -9_223_372_036_854_775_808 7 9_223_372_036_854_775_807)",
        ),
        (
            "(list (#/bits/*) (#/bits/* 5) (#/bits/* 3 5 7) (#/bits/* int64-max 2) (#/bits/* int64-min -1))",
            "(1 5 105 -2 -9_223_372_036_854_775_808)",
        ),
        (
            "(list (uint32 (#/bits/* uint32-max uint32-max)) (int8 (#/bits/+ 100 100)) (uint8 (#/bits/- 3 5)))",
            "(1 -56 254)",
        ),
        ("(= (#/bits/* 0x9e3779b97f4a7c15 12345) (first (#/bits/wide* 0x9e3779b97f4a7c15 12345)))", "true"),
        ("(list (reduce '#/bits/+ '(1 2 3) 0) (#/bits/+ int64-max int64-max 2))", "(6 0)"),
    ]);
}

#[test]
fn bit_operators_take_integers() {
    for (call, error) in [
        ("(#/bits/not 1.0)", "not of type :int: 1.0"),
        ("(#/bits/and 1 1.0)", "not of type :int: 1.0"),
        ("(#/bits/or 'a)", "not of type :int: a"),
        ("(#/bits/xor 1 \"1\")", "not of type :int: \"1\""),
        ("(#/bits/<< 1 0.5)", "not of type :int: 0.5"),
        ("(#/bits/<< 1 -1)", "below 0: -1"),
        ("(#/bits/>> 1 -1)", "below 0: -1"),
        ("(#/bits/>> 1 (- (pow 10 30)))", "below 0: -1_000_000_000_000_000_000_000_000_000_000"),
        ("(#/bits/<< 1 2 :length 0)", "not from 1 to 64: 0"),
        ("(#/bits/>> 1 2 :length 65)", "not from 1 to 64: 65"),
        ("(#/bits/<< 1 2 64)", "not a keyword: 64"),
        ("(#/bits/rotate-left 1 0.5)", "not of type :int: 0.5"),
        ("(#/bits/rotate-left 'a 1)", "not of type :int: a"),
        ("(#/bits/rotate-left 1 -1)", "below 0: -1"),
        ("(#/bits/rotate-right 1 (- (pow 10 30)))", "below 0: -1_000_000_000_000_000_000_000_000_000_000"),
        ("(#/bits/rotate-left 1 3 :length 0)", "not from 1 to 64: 0"),
        ("(#/bits/rotate-right 1 3 :length 65)", "not from 1 to 64: 65"),
        ("(#/bits/rotate-left 1 3 :length -8)", "not from 1 to 64: -8"),
        ("(#/bits/rotate-left 1 3 :length 'a)", "not of type :int: a"),
        ("(#/bits/rotate-left 1)", "wrong number of arguments: #/bits/rotate-left"),
        ("(#/bits/rotate-right 1)", "wrong number of arguments: #/bits/rotate-right"),
        ("(#/bits/rotate-right 1 2 8)", "not a keyword: 8"),
        ("(#/bits/+ 1 0.5)", "not of type :int: 0.5"),
        ("(#/bits/- 'a)", "not of type :int: a"),
        ("(#/bits/- 1 'a)", "not of type :int: a"),
        ("(#/bits/* 'a)", "not of type :int: a"),
        ("(#/bits/-)", "wrong number of arguments: #/bits/-"),
        ("(#/bits/wide* 1 0.5)", "not of type :int: 0.5"),
        ("(#/bits/wide* 'a 1)", "not of type :int: a"),
        ("(#/bits/wide* 1 3 :length 0)", "not from 1 to 64: 0"),
        ("(#/bits/wide* 1 3 :size 8)", "unknown keyword: :size"),
        ("(#/bits/wide* 1)", "wrong number of arguments: #/bits/wide*"),
        ("(#/bits/count ())", "not of type :int: ()"),
        ("(#/bits/length 'a)", "not of type :int: a"),
        ("(#/bits/set? 1 'a)", "not of type :int: a"),
        ("(#/bits/set? 1 -1)", "below 0: -1"),
        ("(#/bits/field 1 :from -1)", "below 0: -1"),
        ("(#/bits/field 1 :to -1)", "below 0: -1"),
        ("(#/bits/field 1 :from 'a)", "not of type :int: a"),
        ("(#/bits/field 1 :at 2)", "unknown keyword: :at"),
        ("(#/bits/field 1 :to 2 :to 3)", "given twice: :to"),
        ("(#/bits/field 1 2)", "not a keyword: 2"),
        ("(#/bits/field 1 :from)", "no value for keyword: :from"),
        ("(#/bits/string 1.0)", "not of type :int: 1.0"),
        ("(#/bits/string 1 :length -1)", "count below 0: -1"),
        ("(#/bits/not)", "wrong number of arguments: #/bits/not"),
        ("(#/bits/<< 1)", "wrong number of arguments: #/bits/<<"),
        ("(#/bits/>> 1)", "wrong number of arguments: #/bits/>>"),
        ("(#/bits/count 1 2)", "wrong number of arguments: #/bits/count"),
        ("(#/bits/length)", "wrong number of arguments: #/bits/length"),
        ("(#/bits/set? 1)", "wrong number of arguments: #/bits/set?"),
        ("(#/bits/field)", "wrong number of arguments: #/bits/field"),
        ("(#/bits/string)", "wrong number of arguments: #/bits/string"),
    ] {
        assert_eq!(bits(&format!("(list\n  {call})")), format!("2:3: {error}"), "{call}");
    }
}

#[test]
fn bits_past_64_are_combined_as_those_below() {
    each(&[
        (
            "(list (#/bits/and (pow 2 80) -1) (#/bits/and (pow 2 80) int64-max) (#/bits/and (- (pow 2 80)) 0xff))",
            "(1_208_925_819_614_629_174_706_176 0 0)",
        ),
        ("(= (#/bits/or (pow 2 80) 5) (+ (pow 2 80) 5) (#/bits/xor (pow 2 80) 5) (#/bits/or 5 (pow 2 80) 1))", "true"),
        (
            "(list (#/bits/xor (pow 2 80) (pow 2 80)) (#/bits/not (#/bits/not (pow 2 80))) (#/bits/not (- (pow 2 63))))",
            "(0 1_208_925_819_614_629_174_706_176 9_223_372_036_854_775_807)",
        ),
        (
            "(list (#/bits/not uint64-max) (#/bits/and -1 uint64-max) (#/bits/xor -1 uint64-max))",
            "(-18_446_744_073_709_551_616 18_446_744_073_709_551_615 -18_446_744_073_709_551_616)",
        ),
        (
            "(list (#/bits/+ uint64-max 1) (#/bits/* (pow 10 30) 3) (#/bits/- (pow 2 64) 1) (#/bits/rotate-left uint64-max 5))",
            "(0 -3_215_911_262_793_760_768 -1 -1)",
        ),
        (
            "(list (#/bits/rotate-left 1 (pow 10 30) :length 7) (#/bits/rotate-right 1 (pow 10 30) :length 7) (#/bits/wide* uint64-max 2))",
            "(2 64 (-2 1))",
        ),
    ]);
}
