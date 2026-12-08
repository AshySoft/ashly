use super::{interpreter, load, read};
use crate::error::Fault;
use crate::reader::{DEPTH_LIMIT, number};
use crate::{HostValue, Value};

const LONG_LIST: usize = 100_000;

fn elements(text: &str) -> Vec<String> {
    let read = interpreter().read(text).unwrap().remove(0);
    read.elements().unwrap().iter().map(ToString::to_string).collect()
}

#[test]
fn integers_read_with_an_optional_sign() {
    assert_eq!(read("42 -7 +5 -0"), "42 -7 5 0");
}

#[test]
fn floats_read_with_digits_on_both_sides_of_a_point() {
    assert_eq!(read("1.5 -2.25 +0.5"), "1.5 -2.25 0.5");
}

#[test]
fn a_token_other_than_a_sign_and_digits_reads_as_a_symbol() {
    assert_eq!(read("1+ - .5 1e5 1.5.2"), "1+ - .5 1e5 1.5.2");
}

#[test]
fn hexadecimal_and_binary_digits_read_as_the_integer_of_their_bits() {
    assert_eq!(read("0xff 0xfF 0x0 0b101 0b11 0b0"), "255 255 0 5 3 0");
    assert_eq!(read("0x7fffffffffffffff 0x8000000000000000"), "9_223_372_036_854_775_807 9_223_372_036_854_775_808");
    assert_eq!(read("0xffffffffffffffff 0x9E3779B97F4A7C15"), "18_446_744_073_709_551_615 11_400_714_819_323_198_485");
    assert_eq!(read(&format!("0b{} 0x{}ff", "1".repeat(64), "0".repeat(40))), "18_446_744_073_709_551_615 255");
    assert_eq!(read("(0xa 0xb) '0b10 {0x1 0x2}"), "(10 11) '2 {1 2}");
}

#[test]
fn digits_are_grouped_by_underscores() {
    for (tokens, digits) in [
        ("1_000 +1_000 -1_000 12_345 123_456 1_000_000 000_001", "1000 1000 -1000 12345 123456 1000000 1"),
        ("1_000.5 -12_345.25 1_000_000.0", "1000.5 -12345.25 1000000.0"),
        ("18_446_744_073_709_551_616", "18446744073709551616"),
        ("0x89_ab_cd_ef 0x89ab_cdef 0x1_00 0x1_0000 0x123_4567", "2309737967 2309737967 256 65536 19088743"),
        ("0b1111_0000 0b11110000_11001010 0b11_0000 0b1_00000000 0b1_0000_0000", "240 61642 48 256 256"),
        ("0b1111_00001111 0x89_abcd", "3855 9022413"),
        ("(list 1_000)'1_000;\n", "(list 1000) '1000"),
    ] {
        assert_eq!(load(&format!("(string '({tokens}))")), format!("\"({digits})\""));
    }
}

#[test]
fn digits_grouped_any_other_way_are_refused() {
    for token in [
        "10_00",
        "1_000000",
        "1000_000",
        "1_0000",
        "1_00",
        "1_",
        "1__000",
        "1_000_",
        "0_0",
        "-10_00",
        "+1_00",
        "1_000x",
        "1_a",
        "1.000_5",
        "10_00.5",
        "1_000.",
        "1_000.5_0",
        "1_000.5.5",
        "0x89_ab_cdef",
        "0x8_9",
        "0x89_",
        "0x_89",
        "0x89__ab",
        "0xabc_de",
        "0x1_000",
        "0b11_00",
        "0b1_",
        "0b_1111",
        "0b11111_0000",
        "0b1_000",
    ] {
        assert_eq!(read(token), format!("1:1: unreadable token: {token}"));
        assert_eq!(load(&format!("(number \"{token}\")")), "false", "{token}");
        assert_eq!(load(&format!("(symbol \"{token}\")")), format!("1:1: not a name: \"{token}\""), "{token}");
    }
    assert_eq!(read("_1 a_1 -_1 1-0 x1_000"), "_1 a_1 -_1 1-0 x1_000");
}

#[test]
fn integers_read_past_64_bits() {
    assert_eq!(
        read("0x10000000000000000 -18446744073709551616 +18446744073709551616 00000000000000000000000000000000000007"),
        "18_446_744_073_709_551_616 -18_446_744_073_709_551_616 18_446_744_073_709_551_616 7"
    );
    assert_eq!(
        read("(a 9_223_372_036_854_775_808) -9_223_372_036_854_775_808"),
        "(a 9_223_372_036_854_775_808) -9_223_372_036_854_775_808"
    );
}

#[test]
fn an_integer_past_a_million_bits_is_refused() {
    let too_large = |token: String| matches!(number(&token), Some(Err(Fault::IntegerTooLarge(_))));
    assert!(!too_large(format!("0b1{}", "0".repeat(999_999))));
    assert!(!too_large(format!("0x8{}", "0".repeat(249_999))));
    assert!(!too_large(format!("{}1", "0".repeat(400_000))));
    assert!(too_large(format!("0b1{}", "0".repeat(1_000_000))));
    assert!(too_large(format!("0x1{}", "0".repeat(250_000))));
    assert!(too_large(format!("-1{}", "0".repeat(301_030))));
    assert!(too_large("9".repeat(400_000)));
}

#[test]
fn any_other_token_starting_as_a_hexadecimal_or_binary_integer_is_refused() {
    for token in [
        "0x", "0b", "0xfg", "0b2", "0b12", "-0xff", "+0b1", "0xff.0", "0bar", "0x/a", "0x-1", "0x+1", "0Xa", "0B101",
        "0X", "-0XFF",
    ] {
        assert_eq!(read(token), format!("1:1: unreadable token: {token}"));
    }
    assert_eq!(read("x0xff 00xff a0b1 0 0o7 1x2"), "x0xff 00xff a0b1 0 0o7 1x2");
}

#[test]
fn a_float_past_the_finite_range_is_refused() {
    let huge = format!("1{}.0", "0".repeat(f64::MAX_10_EXP as usize + 1));
    assert_eq!(read(&huge), format!("1:1: float out of range: {huge}"));
}

#[test]
fn negative_zero_reads_as_zero() {
    assert_eq!(read("-0.0"), "0.0");
}

#[test]
fn symbols_read_downcased() {
    assert_eq!(read("Elf ELF Élan"), "elf elf élan");
}

#[test]
fn names_differing_in_case_read_as_one_symbol() {
    let forms = interpreter().read("elf Elf").unwrap().into_iter().map(HostValue::into_value).collect::<Vec<_>>();
    let [Value::Symbol(lower), Value::Symbol(mixed)] = forms.as_slice() else { panic!("two symbols") };
    assert!(lower == mixed);
}

#[test]
fn true_and_false_read_as_values_rather_than_symbols() {
    let forms = interpreter().read("TRUE false").unwrap().into_iter().map(HostValue::into_value).collect::<Vec<_>>();
    assert!(matches!(forms.as_slice(), [Value::True, Value::False]));
}

#[test]
fn a_token_starting_with_a_colon_reads_as_a_downcased_keyword() {
    let forms = interpreter().read(":Title").unwrap().into_iter().map(HostValue::into_value).collect::<Vec<_>>();
    assert!(matches!(forms.as_slice(), [Value::Keyword(name)] if name.name() == "title"));
}

#[test]
fn a_lone_colon_is_refused() {
    assert_eq!(read("(a :)"), "1:4: keyword with no name");
}

#[test]
fn no_token_holds_a_colon_but_a_keywords_leading_one() {
    for token in
        ["::elf", "::", ":::::::elf", "::42", "::a/b", ":a:b", ":a::", "a::b", "a:", "foo::::::bar", "a:b:c", "os:1"]
    {
        assert_eq!(read(&format!("(a {token})")), format!("1:4: unreadable token: {token}"));
        assert_eq!(read(&format!("{{{token} 1}}")), format!("1:2: unreadable token: {token}"));
    }
    assert_eq!(read("::..."), "1:1: unreadable token: ::");
}

#[test]
fn an_empty_list_reads_whatever_space_it_holds() {
    let forms = interpreter().read("() ( )").unwrap().into_iter().map(HostValue::into_value).collect::<Vec<_>>();
    assert!(matches!(forms.as_slice(), [Value::Empty, Value::Empty]));
}

#[test]
fn a_token_ending_in_three_dots_reads_as_two() {
    assert_eq!(load("(= '(a b...) '(a b ...))"), "true");
    let text = "(map (fn (x) (= x '...)) '(a... 1... 1.5... :k... \"s\"... (b)... {c 1}... ...))";
    assert_eq!(load(text), format!("({}true)", "false true ".repeat(7)));
    assert_eq!(read("a... ... (...)"), "a ... ... (...)");
    assert_eq!(read(":... "), "1:1: keyword with no name");
}

#[test]
fn a_name_ending_in_a_dot_is_refused() {
    for token in ["x.", "1.", "..", "....", ":.", ":x.", "#:x."] {
        assert_eq!(read(token), format!("1:1: unreadable token: {token}"));
    }
    assert_eq!(read("(a x....)"), "1:4: unreadable token: x.");
    assert_eq!(load("(symbol \"x.\")"), "1:1: not a name: \"x.\"");
    assert_eq!(load("(keyword \"x.\")"), "1:1: not a name: \"x.\"");
}

#[test]
fn a_comma_takes_only_what_three_dots_follow() {
    assert_eq!(load("(let ((x 'y)) `(a ,x... b))"), "(a y... b)");
}

#[test]
fn a_dot_by_itself_is_refused() {
    for (text, column) in
        [(".", 1), ("(. a)", 2), ("(a . b)", 4), ("(a . )", 4), ("'(a .(b))", 5), ("`(a . ,b)", 5), ("{a . 1}", 4)]
    {
        assert_eq!(read(text), format!("1:{column}: unreadable token: ."));
    }
    assert_eq!(read("... a.b .5"), "... a.b .5");
}

#[test]
fn a_string_reads_a_newline_escaped_or_as_itself() {
    assert_eq!(load(r#"(list (length "a\nb") (length "a\\nb") (= "\n" (string "\n")))"#), "(3 4 true)");
    assert_eq!(load("(list (= \"a\nb\" \"a\\nb\") (length \"a\nb\"))"), "(true 3)");
}

#[test]
fn a_carriage_return_before_a_newline_reads_as_nothing() {
    let windows = "(fn f ()\r\n  (list \"a\r\nb\" #\"c\\\r\nd\" \"e\rf\"))\r\n; a comment\r\n(map 'length (f))";
    assert_eq!(load(windows), "(3 4 3)");
    assert_eq!(load(windows), load(&windows.replace("\r\n", "\n")));
    assert_eq!(load("(+ 1\r\n  (first ()))"), "2:3: first of ()");
}

#[test]
fn a_string_reads_its_quote_and_backslash_escapes() {
    let forms = interpreter()
        .read(r#""say \"hi\" \\ now""#)
        .unwrap()
        .into_iter()
        .map(HostValue::into_value)
        .collect::<Vec<_>>();
    assert!(
        matches!(forms.as_slice(), [string @ Value::String(..)] if *string.as_text().unwrap() == *r#"say "hi" \ now"#)
    );
}

#[test]
fn a_backslash_before_any_other_character_is_refused() {
    assert_eq!(read(r#""a\tb""#), r"1:3: unknown escape: \t");
}

#[test]
fn a_backslash_u_reads_the_character_its_four_hexadecimal_digits_name() {
    assert_eq!(read(r#""\u0041\u00e9\u00E9\u4e2d""#), r#""Aéé中""#);
    assert_eq!(read(r#""\u001b""#), r#""\u001b""#);
    for (written, refused) in [("\\u12", "\\u12"), ("\\u00zz", "\\u00"), ("\\ud800", "\\ud800"), ("\\U0041", "\\U")] {
        assert_eq!(read(&format!("\"a{written}\"")), format!("1:3: unknown escape: {refused}"));
    }
}

#[test]
fn a_token_holding_a_control_character_is_unreadable() {
    for token in ["a\u{1b}b", ":a\u{1b}", "#:a\u{7f}", "\u{9b}"] {
        let shown = token.replace('\u{1b}', "\\u001b").replace('\u{7f}', "\\u007f").replace('\u{9b}', "\\u009b");
        assert_eq!(read(&format!("(x {token})")), format!("1:4: unreadable token: {shown}"));
    }
}

#[test]
fn an_unclosed_string_is_refused_where_it_opens() {
    assert_eq!(read("(a \"bc)"), "1:4: unclosed string");
}

#[test]
fn a_raw_string_keeps_each_backslash_with_the_character_after_it() {
    let forms = interpreter()
        .read(
            r#"#"\d+\"x\\" #"" #"a
b""#,
        )
        .unwrap()
        .into_iter()
        .map(HostValue::into_value)
        .collect::<Vec<_>>();
    let strings: Vec<String> = forms
        .iter()
        .map(|form| match form {
            Value::String(..) => form.as_text().unwrap().to_owned(),
            _ => panic!("not a string"),
        })
        .collect();
    assert_eq!(strings, [r#"\d+\"x\\"#, "", "a\nb"]);
}

#[test]
fn a_raw_string_is_an_ordinary_string_once_read() {
    assert_eq!(load(r#"(list #"\d" (= #"\d" "\\d") '(#"\s" 1) {:w #"\w"})"#), r#"("\\d" true ("\\s" 1) {:w "\\w"})"#);
}

#[test]
fn an_unclosed_raw_string_is_refused_at_its_hash() {
    assert_eq!(read(r#"(a #"b\")"#), "1:4: unclosed string");
    assert_eq!(read(r#"#"\"#), "1:1: unclosed string");
    assert_eq!(read(r#"# "a""#), "1:1: unreadable token: #");
}

#[test]
fn an_unclosed_list_is_refused_where_it_opens() {
    assert_eq!(read("(a (b) (c"), "1:8: unclosed list");
}

#[test]
fn a_close_paren_with_no_open_list_is_refused() {
    assert_eq!(read("a )"), "1:3: unmatched )");
}

#[test]
fn positions_count_lines_and_columns_from_one_with_a_tab_as_one_column() {
    assert_eq!(read("a\n\t)"), "2:2: unmatched )");
    assert_eq!(read("\"a\nb\" )"), "2:4: unmatched )");
}

#[test]
fn a_comment_runs_to_the_end_of_its_line() {
    assert_eq!(read("a ; b )\nc ;"), "a c");
}

#[test]
fn a_quote_reads_as_a_list_headed_by_quote() {
    assert_eq!(elements("'x"), ["quote", "x"]);
}

#[test]
fn a_backquote_reads_as_a_list_headed_by_backquote() {
    assert_eq!(elements("`x"), ["backquote", "x"]);
}

#[test]
fn blanks_and_comments_may_stand_between_a_quote_and_its_form() {
    assert_eq!(read("' ; c\n x"), "'x");
}

#[test]
fn a_quote_with_no_form_after_it_is_refused() {
    assert_eq!(read("(a ')"), "1:4: nothing after '");
    assert_eq!(read("`"), "1:1: nothing after `");
    assert_eq!(read("`(,@)"), "1:3: nothing after ,@");
}

#[test]
fn a_comma_reads_as_a_marker_around_its_form() {
    assert_eq!(elements("`,b"), ["backquote", ",b"]);
    assert_eq!(elements("`,@b"), ["backquote", ",@b"]);
}

#[test]
fn backquotes_nest_with_each_comma_reaching_one_outward() {
    assert_eq!(read("``(a ,,b ,,@c ,',d)"), "``(a ,,b ,,@c ,',d)");
}

#[test]
fn a_comma_outside_any_backquote_is_refused() {
    assert_eq!(read("(a ,b)"), "1:4: comma outside a backquote");
    assert_eq!(read("`(a ,,b)"), "1:6: comma outside a backquote");
}

#[test]
fn a_plain_name_may_hold_slashes() {
    assert_eq!(read("/ /= // a/b /a/b n/a 1/2 a/ ..."), "/ /= // a/b /a/b n/a 1/2 a/ ...");
}

#[test]
fn a_hash_and_a_colon_before_a_plain_name_read_as_an_uninterned_symbol_of_its_own() {
    assert_eq!(read("#:Value #:rest... '#:a"), "#:value #:rest ... '#:a");
    assert_eq!(
        load("(list (= '#:a 'a) (= '#:a '#:a) (let ((s '#:a)) (= s s)) (string '#:a) (keyword '#:a))"),
        "(false false true \"a\" :a)"
    );
    assert_eq!(load("(let ((#:a 1)) #:a)"), "1:1: undefined variable: #:a");
}

#[test]
fn a_hash_and_a_colon_before_anything_but_a_plain_name_are_refused() {
    for token in ["#:", "#:1", "#:#a", "#:a:b", "#::a", "#:#/a", "#:true"] {
        assert_eq!(read(token), format!("1:1: unreadable token: {token}"), "{token}");
    }
}

#[test]
fn what_cannot_be_read_back_prints_within_hash_brackets_that_the_reader_refuses() {
    assert_eq!(load("(record point x) (list (point :x 1) (fn () 1))"), "(#[point :x 1] #[function])");
    assert_eq!(read("#[function]"), "1:1: unreadable token: #");
    assert_eq!(read("(#[point :x 1])"), "1:2: unreadable token: #");
}

#[test]
fn an_uninterned_quote_prints_as_a_list() {
    assert_eq!(load("'(#:quote x)"), "(#:quote x)");
}

#[test]
fn a_hash_and_a_quote_read_as_a_function_reference() {
    assert_eq!(read("(call #'car x) '#'car #'(a b) #'#:g"), "(call (fn car) x) '(fn car) (fn (a b)) (fn #:g)");
    assert_eq!(read("(list #')"), "1:7: nothing after #'");
    assert_eq!(read("#'"), "1:1: nothing after #'");
}

#[test]
fn a_hash_before_anything_but_a_name_is_refused() {
    for token in [
        "#|",
        "##foo",
        "##/foo",
        "#\\a",
        "#4",
        "#1.5",
        "#99999999999999999999",
        "#true",
        "#.",
        "#/1",
        "#/:a",
        "#/#a",
        "#/.",
        "#foo",
        "#/map",
        "#os/time",
        "#a/2",
        "#//",
    ] {
        assert_eq!(read(token), format!("1:1: unreadable token: {token}"));
    }
}

#[test]
fn lists_nest_up_to_the_depth_limit() {
    let text = format!("{}{}", "(".repeat(DEPTH_LIMIT), ")".repeat(DEPTH_LIMIT));
    assert_eq!(read(&text), text);
}

#[test]
fn nesting_past_the_depth_limit_is_refused_with_a_quote_as_one_level() {
    let text = format!("{}'x{}", "(".repeat(DEPTH_LIMIT), ")".repeat(DEPTH_LIMIT));
    assert_eq!(read(&text), format!("1:{}: lists nested more than 1_000 deep", DEPTH_LIMIT + 1));
}

#[test]
fn a_long_list_drops_without_exhausting_the_stack() {
    drop(interpreter().read(&format!("({})", "0 ".repeat(LONG_LIST))).unwrap());
}
