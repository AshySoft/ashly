use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::atomic::Ordering;

use super::{LONG, digits, interpreter, load, shown};

#[test]
fn string_gives_a_symbols_name() {
    assert_eq!(
        load(
            "(require (ashly random)) (list (string 'elf) (string 'Elf) (string :elf) (string 'random:rng) (string '+))"
        ),
        "(\"elf\" \"elf\" \"elf\" \"rng\" \"+\")"
    );
    assert_eq!(load("(map (fn (k) (= k (keyword (string k)))) '(:elf :42 :true :a/b))"), "(true true true true)");
}

#[test]
fn string_gives_a_string_as_it_is() {
    assert_eq!(load("(list (string \"a b\") (string \"\"))"), "(\"a b\" \"\")");
}

#[test]
fn string_gives_any_other_value_as_it_prints() {
    assert_eq!(load("(map 'string '(42 -1.5 true false ()))"), "(\"42\" \"-1.5\" \"true\" \"false\" \"()\")");
    assert_eq!(
        load("(list (string '(1 \"a\" :b)) (string {a \"b\"}) (string ''x))"),
        r#"("(1 \"a\" :b)" "{a \"b\"}" "'x")"#
    );
    assert_eq!(load("(fn f () 1) (string (fn () 1))"), "\"#[function]\"");
    assert_eq!(load(&format!("(length (string (collect (take (repeat 1) {LONG}))))")), digits(2 * LONG + 1));
}

#[test]
fn string_gives_one_string_of_any_number_of_values() {
    assert_eq!(
        load("(list (string) (string \"HP: \" 5 \"/\" 10) (string 'make- :elf 1.5 '(\"a\") \"\"))"),
        "(\"\" \"HP: 5/10\" \"make-elf1.5(\\\"a\\\")\")"
    );
    assert_eq!(load("(list (string '(a b)...) (map 'string '(1 a)))"), "(\"ab\" (\"1\" \"a\"))");
}

#[test]
fn join_gives_one_string_of_the_items() {
    assert_eq!(
        load("(list (join '(a \"b\" 3 :c)) (join '((1 \"x\") ())) (join ()) (join '(1)))"),
        r#"("ab3c" "(1 \"x\")()" "" "1")"#
    );
    assert_eq!(load("(let ((hp 5)) (join (list \"HP: \" hp \"/\" 10)))"), "\"HP: 5/10\"");
}

#[test]
fn join_puts_a_separator_between_the_items() {
    assert_eq!(
        load("(list (join '(1 2 3) :separator \"-\") (join '(1) :separator \"-\") (join () :separator \"-\"))"),
        "(\"1-2-3\" \"1\" \"\")"
    );
    assert_eq!(
        load("(list (join '(\"\" \"\" \"\") :separator \", \") (join '(a b) :separator \"\"))"),
        "(\", , \" \"ab\")"
    );
    assert_eq!(
        load(&format!("(length (join {LONG} :separator \"\"))")),
        load(&format!("(length (join (range 0 (- {LONG} 1))))"))
    );
}

#[test]
fn join_goes_over_any_series() {
    assert_eq!(
        load("(list (join 3 :separator \", \") (join {a 1 b 2} :separator \" \") (join 0))"),
        "(\"0, 1, 2\" \"(a 1) (b 2)\" \"\")"
    );
}

#[test]
fn join_takes_a_series_and_a_separator() {
    for (call, error) in [
        ("(join 'a)", "not of type :series: a"),
        ("(join '(1) :separator 5)", "not of type :string: 5"),
        ("(join '(1) :separator '-)", "not of type :string: -"),
        ("(join '(1) \"-\")", "not a keyword: \"-\""),
        ("(join '(1) :by \"-\")", "unknown keyword: :by"),
        ("(join)", "wrong number of arguments: join"),
    ] {
        assert_eq!(load(&format!("(list\n  {call})")), format!("2:3: {error}"));
    }
}

#[test]
fn upcase_and_downcase_change_every_letter() {
    assert_eq!(
        load("(map 'up-case '(\"Élan vital 3\" \"straße\" \"\" \"ÿ\"))"),
        "(\"ÉLAN VITAL 3\" \"STRASSE\" \"\" \"Ÿ\")"
    );
    assert_eq!(load("(map 'down-case '(\"ÉLAN Vital 3\" \"ΟΔΟΣ\" \"\"))"), "(\"élan vital 3\" \"οδο\u{3c2}\" \"\")");
}

#[test]
fn titlecase_capitalizes_each_word() {
    for (text, titled) in [
        ("the elf-king's hall", "The Elf-King's Hall"),
        ("the elf’s  hall", "The Elf’s  Hall"),
        ("'tis \u{201c}said\u{201d} (so)", "'Tis \u{201c}Said\u{201d} (So)"),
        ("elves' own 'hall' o'brien", "Elves' Own 'Hall' O'brien"),
        ("3rd report of McCoy at NASA", "3rd Report Of McCoy At NASA"),
        ("élan e\u{301}lan \u{fb01}re ßa", "Élan E\u{301}lan Fire Ssa"),
        ("x_y a.b\tc—d…e", "X_Y A.B\tC—D…E"),
        ("", ""),
        ("--", "--"),
    ] {
        assert_eq!(load(&format!("(title-case \"{text}\")")), format!("\"{titled}\""));
    }
    assert_eq!(load("(title-case (down-case \"ELF KING\"))"), "\"Elf King\"");
}

#[test]
fn what_changes_case_takes_one_string() {
    for name in ["up-case", "down-case", "title-case"] {
        assert_eq!(load(&format!("(list\n  ({name} 'elf))")), "2:3: not of type :string: elf");
        assert_eq!(load(&format!("({name} '(\"a\"))")), "1:1: not of type :string: (\"a\")");
        assert_eq!(load(&format!("({name})")), format!("1:1: wrong number of arguments: {name}"));
        assert_eq!(load(&format!("({name} \"a\" \"b\")")), format!("1:1: wrong number of arguments: {name}"));
    }
}

fn printed(text: &str) -> (String, String) {
    let mut interpreter = interpreter();
    let pieces = Rc::new(RefCell::new(Vec::new()));
    let into = Rc::clone(&pieces);
    interpreter.print(move |piece| into.borrow_mut().push(piece.to_owned()));
    let value = shown(interpreter.load(text));
    (pieces.take().join("|"), value)
}

fn pair(printed: &str, value: &str) -> (String, String) {
    (printed.to_owned(), value.to_owned())
}

#[test]
fn print_writes_a_value_as_string_gives_it_and_gives_it_back() {
    assert_eq!(printed("(print \"a \\\"b\\\"\\nc\")"), pair("a \"b\"\nc\n", "\"a \\\"b\\\"\nc\""));
    assert_eq!(printed("(print '(1 \"a\" :b))"), pair("(1 \"a\" :b)\n", "(1 \"a\" :b)"));
    assert_eq!(printed("(list (print 'elf) (print :elf))"), pair("elf\n|elf\n", "(elf :elf)"));
    assert_eq!(printed("(+ 1 (print (* 2 3)))"), pair("6\n", "7"));
    assert_eq!(printed("(map 'print (list 1.0 false ()))"), pair("1.0\n|false\n|()\n", "(1.0 false ())"));
}

#[test]
fn print_ends_with_what_it_is_given() {
    assert_eq!(printed("(for (n 3) (print n :end \" \"))"), pair("0 |1 |2 ", "()"));
    assert_eq!(printed("(print \"\" :end \"\")"), pair("", "\"\""));
}

#[test]
fn what_is_printed_before_an_error_is_written() {
    assert_eq!(printed("(list (print 1) (first ()))"), pair("1\n", "1:17: first of ()"));
}

#[test]
fn print_takes_one_value_and_an_end_that_is_a_string() {
    assert_eq!(printed("(list\n  (print 1 :end 2))"), pair("", "2:3: not of type :string: 2"));
    assert_eq!(load("(print 1 :end 'a)"), "1:1: not of type :string: a");
    assert_eq!(load("(print)"), "1:1: wrong number of arguments: print");
    assert_eq!(load("(print 1 2)"), "1:1: not a keyword: 2");
}

fn on_screen(texts: &[&str]) -> String {
    let mut interpreter = interpreter();
    let pieces = Rc::new(RefCell::new(String::new()));
    let into = Rc::clone(&pieces);
    interpreter.print_on_screen(move |piece| into.borrow_mut().push_str(piece));
    for text in texts {
        drop(interpreter.load(text));
    }
    pieces.take()
}

#[test]
fn print_on_a_screen_lays_a_value_out_as_a_result_is_shown() {
    let text = on_screen(&["(print (list (range 0 40) 1000 \"a\" :b))"]);
    assert!(text.starts_with("((0 1 2"), "{text}");
    assert!(text.contains("\n  36 37 38 39 40)\n 1000 \"a\" :b)\n"), "{text}");
    assert_eq!(on_screen(&["(print \"a \\\"b\\\"\") (print :k) (print 1000)"]), "a \"b\"\nk\n1000\n");
}

#[test]
fn what_one_load_prints_on_a_screen_stops_at_ten_thousand_characters() {
    let text = on_screen(&["(print (range 0 3000)) (print 'after)"]);
    assert!(text.ends_with("...)\n"), "{}", &text[text.len() - 80..]);
    assert!(!text.contains("after"));
    let strings = on_screen(&[&format!("(print \"{}\") (print \"{}\")", "x".repeat(6_000), "y".repeat(6_000))]);
    assert!(strings.ends_with("y...\n"));
    assert!(strings.chars().count() <= 10_001);
    let again = on_screen(&["(print (range 0 3000))", "(print 'next)"]);
    assert!(again.ends_with("...)\nnext\n"), "{}", &again[again.len() - 80..]);
}

#[test]
fn print_hands_its_text_over_in_pieces_as_it_writes_it() {
    let (pieces, _) = printed("(print (range 0 20000) :end \"\")");
    assert!(pieces.contains('|'));
    assert_eq!(pieces.replace('|', ""), load("(string (range 0 20000))").trim_matches('"'));
}

#[test]
fn a_stop_ends_a_print_that_would_never_finish() {
    let mut interpreter = interpreter();
    let flag = interpreter.stop_flag();
    let count = Rc::new(Cell::new(0));
    let counting = Rc::clone(&count);
    interpreter.print(move |_| {
        counting.set(counting.get() + 1);
        flag.store(true, Ordering::Relaxed);
    });
    let stopped = interpreter.load("(let ((a 0)) (for (_ 80) (set a (list a a))) (print a))");
    assert!(shown(stopped).ends_with(": stopped"));
    assert_eq!(count.get(), 1);
    assert!(!interpreter.stop_flag().load(Ordering::Relaxed));
}

#[test]
fn what_is_printed_goes_nowhere_without_a_host_to_take_it() {
    assert_eq!(load("(list (print 1) (print \"a\" :end \"\"))"), "(1 \"a\")");
}

#[test]
fn trim_leaves_out_the_white_space_around_a_string() {
    assert_eq!(
        load("(list (trim \" \\n elf  king\t \") (trim \"elf\") (trim \"  \") (trim \"\"))"),
        "(\"elf  king\" \"elf\" \"\" \"\")"
    );
    assert_eq!(load("(trim \"\u{a0}\u{3000}é\u{2003}\")"), "\"é\"");
    assert_eq!(load("(list (trim \" a \" :end false) (trim \" a \" :start false))"), "(\"a \" \" a\")");
    assert_eq!(load("(trim \" a \" :start false :end false)"), "\" a \"");
}

#[test]
fn trim_leaves_out_what_a_function_tells() {
    assert_eq!(
        load("(list (trim \"--elf-king-\" :of (is \"-\")) (trim \"---\" :of (is \"-\")))"),
        "(\"elf-king\" \"\")"
    );
    assert_eq!(load("(list (trim \" 12é7 \" :of 'number) (trim \"12é7\" :of 'number))"), "(\" 12é7 \" \"é\")");
    assert_eq!(load("(trim \"--a--\" :of (is \"-\") :start false)"), "\"--a\"");
    assert_eq!(load("(trim \"--a--\" :of (is \"-\") :end false)"), "\"a--\"");
    assert_eq!(load("(trim \"-a-\" :of (is \"-\") :start false :end false)"), "\"-a-\"");
    assert_eq!(load("(let ((n 0)) (trim \"xxabxx\" :of (fn (c) (set n (+ n 1)) (= c \"x\"))) n)"), "6");
}

#[test]
fn trim_takes_one_string() {
    for options in ["", " :of 'number", " :start false", " :of 'number :end false"] {
        assert_eq!(load(&format!("(list\n  (trim 'elf{options}))")), "2:3: not of type :string: elf");
        assert_eq!(load(&format!("(trim '(1 2){options})")), "1:1: not of type :string: (1 2)");
    }
    assert_eq!(load("(trim \"a\" :of 5)"), "1:1: not of type :fn, :stream or :symbol: 5");
    assert_eq!(load("(trim)"), "1:1: wrong number of arguments: trim");
    assert_eq!(load("(trim \"a\" \"b\")"), "1:1: not a keyword: \"b\"");
}

#[test]
fn lowercase_and_uppercase_tell_a_strings_case() {
    for (text, lower, upper) in [
        ("e", true, false),
        ("E", false, true),
        ("elf-king 3", true, false),
        ("ÉLAN 3!", false, true),
        ("élan", true, false),
        ("Elf", false, false),
        ("42", false, false),
        ("", false, false),
        ("王", false, false),
    ] {
        let form = format!("(list (lowercase? \"{text}\") (uppercase? \"{text}\"))");
        assert_eq!(load(&form), format!("({lower} {upper})"), "{text}");
    }
    assert_eq!(load("(filter 'uppercase? \"Elf King\")"), "\"EK\"");
}

#[test]
fn lowercase_and_uppercase_take_one_string() {
    for name in ["lowercase?", "uppercase?"] {
        assert_eq!(load(&format!("(list\n  ({name} 'elf))")), "2:3: not of type :string: elf");
        assert_eq!(load(&format!("({name})")), format!("1:1: wrong number of arguments: {name}"));
        assert_eq!(load(&format!("({name} \"a\" \"b\")")), format!("1:1: wrong number of arguments: {name}"));
    }
}

#[test]
fn split_gives_the_strings_between_separators() {
    assert_eq!(load("(split \"the elf king\")"), "(\"the\" \"elf\" \"king\")");
    assert_eq!(
        load("(list (split \"a,b,,c\" :separator \",\") (split \",a,\" :separator \",\"))"),
        "((\"a\" \"b\" \"\" \"c\") (\"\" \"a\" \"\"))"
    );
    assert_eq!(
        load("(list (split \"one\\ntwo\" :separator \"\\n\") (split \"é: ü\" :separator \": \"))"),
        "((\"one\" \"two\") (\"é\" \"ü\"))"
    );
    assert_eq!(
        load("(list (split \"\") (split \" \") (split \"elf\") (split \"aaa\" :separator \"aa\"))"),
        "((\"\") (\"\" \"\") (\"elf\") (\"\" \"a\"))"
    );
    assert_eq!(load("(remove 'empty? (split \" the  elf \"))"), "(\"the\" \"elf\")");
}

#[test]
fn join_gives_back_what_was_split() {
    for text in ["", " ", "a b", "  a  b ", "elf"] {
        assert_eq!(load(&format!("(= \"{text}\" (join (split \"{text}\") :separator \" \"))")), "true", "{text}");
    }
}

#[test]
fn split_takes_a_string_and_a_separator_that_is_not_empty() {
    for (call, error) in [
        ("(split '(1 2))", "not of type :string: (1 2)"),
        ("(split 'elf)", "not of type :string: elf"),
        ("(split \"elf\" :separator \"\")", "nothing to split at: \"\""),
        ("(split \"elf\" :separator 'l)", "not of type :string: l"),
        ("(split \"elf\" :at \"l\")", "unknown keyword: :at"),
        ("(split \"elf\" \"l\")", "not a keyword: \"l\""),
        ("(split)", "wrong number of arguments: split"),
    ] {
        assert_eq!(load(&format!("(list\n  {call})")), format!("2:3: {error}"), "{call}");
    }
}

#[test]
fn decimals_writes_a_number_rounded_to_a_count_of_them() {
    for (call, text) in [
        ("3.14159 2", "3.14"),
        ("3.14159 0", "3"),
        ("2 2", "2.00"),
        ("2 0", "2"),
        ("-7 1", "-7.0"),
        ("9223372036854775807 3", "9223372036854775807.000"),
        ("0.125 2", "0.12"),
        ("0.375 2", "0.38"),
        ("2.5 0", "2"),
        ("1.005 2", "1.00"),
        ("99.995 1", "100.0"),
        ("-1.25 1", "-1.2"),
        ("-0.001 2", "0.00"),
        ("-0.006 2", "-0.01"),
        ("-0.4 0", "0"),
        ("0 3", "0.000"),
        ("0.1 20", "0.10000000000000000555"),
        ("100000000000000000000.0 1", "100000000000000000000.0"),
    ] {
        assert_eq!(load(&format!("(decimals {call})")), format!("\"{text}\""), "{call}");
    }
    assert_eq!(load("(list (length (decimals 0.1 70000)) (length (decimals 1 70000)))"), "(70_002 70_002)");
}

#[test]
fn decimals_takes_a_number_and_a_count() {
    for (call, error) in [
        ("(decimals 'a 2)", "not of type :number: a"),
        ("(decimals \"1\" 2)", "not of type :number: \"1\""),
        ("(decimals 1 -1)", "count below 0: -1"),
        ("(decimals 1 1.5)", "not of type :int: 1.5"),
        ("(decimals 1)", "wrong number of arguments: decimals"),
    ] {
        assert_eq!(load(&format!("(list\n  {call})")), format!("2:3: {error}"), "{call}");
    }
}

#[test]
fn pad_fills_a_value_up_to_a_width_at_either_side() {
    for (call, text) in [
        ("7 :start 3", "  7"),
        ("\"elf\" :end 6", "elf   "),
        ("7 :start 3 :end 5", "  7  "),
        ("7 :end 5 :start 3", "  7  "),
        ("7 :start 5 :end 3", "    7"),
        ("7 :start 2 :with \"0\"", "07"),
        ("\"elf-king\" :end 6", "elf-king"),
        ("\"elf\"", "elf"),
        ("\"élf\" :start 4 :with \"é\"", "éélf"),
        ("'elf :end 5 :with \".\"", "elf.."),
        ("'(1 \\\"a\\\")", "(1 \\\"a\\\")"),
        ("\"\" :start 2", "  "),
        ("1 :start 0 :end 0", "1"),
    ] {
        let call = call.replace("\\\"", "\"");
        assert_eq!(load(&format!("(pad {call})")), format!("\"{text}\""), "{call}");
    }
}

#[test]
fn pad_takes_a_value_widths_and_a_character() {
    for (call, error) in [
        ("(pad 1 :start -1)", "count below 0: -1"),
        ("(pad 1 :end 1.5)", "not of type :int: 1.5"),
        ("(pad 1 :with \"\")", "not a string of one character: \"\""),
        ("(pad 1 :with \"ab\")", "not a string of one character: \"ab\""),
        ("(pad 1 :with 0)", "not of type :string: 0"),
        ("(pad 1 :left 3)", "unknown keyword: :left"),
        ("(pad 1 3)", "not a keyword: 3"),
        ("(pad)", "wrong number of arguments: pad"),
    ] {
        assert_eq!(load(&format!("(list\n  {call})")), format!("2:3: {error}"), "{call}");
    }
}

#[test]
fn a_strings_characters_are_told_by_kind() {
    for (text, told) in [
        ("elf", "(true false true false true)"),
        ("élan", "(true false true false false)"),
        ("王", "(true false true false false)"),
        ("42", "(false true true false true)"),
        ("elf42", "(false false true false true)"),
        ("\u{662}", "(false false true false false)"),
        (" \\n\t", "(false false false true true)"),
        ("\u{3000}", "(false false false true false)"),
        ("elf-king", "(false false false false true)"),
        ("e f", "(false false false false true)"),
        ("", "(false false false false true)"),
    ] {
        let tests = "'(alpha? digit? alphanumeric? whitespace? ascii?)";
        assert_eq!(load(&format!("(map (fn (test) (call test \"{text}\")) {tests})")), told, "{text}");
    }
    assert_eq!(load("(list (filter 'alpha? \"a-b 1\") (number (take-while 'digit? \"42 elves\")))"), "(\"ab\" 42)");
}

#[test]
fn what_tells_characters_takes_one_string() {
    for name in ["alpha?", "digit?", "alphanumeric?", "whitespace?", "ascii?"] {
        assert_eq!(load(&format!("(list\n  ({name} 'elf))")), "2:3: not of type :string: elf");
        assert_eq!(load(&format!("({name} 4)")), "1:1: not of type :string: 4");
        assert_eq!(load(&format!("({name})")), format!("1:1: wrong number of arguments: {name}"));
        assert_eq!(load(&format!("({name} \"a\" \"b\")")), format!("1:1: wrong number of arguments: {name}"));
    }
}

#[test]
fn text_too_long_to_hold_is_an_error() {
    for form in [
        "(decimals 1 int64-max)",
        "(decimals 1.5 int64-max)",
        "(pad 1 :start int64-max)",
        "(pad 1 :end int64-max)",
        "(pad 1 :end int64-max :with \"\u{e9}\")",
    ] {
        assert_eq!(load(form), "1:1: string too long", "{form}");
    }
}

#[test]
fn character_and_code_turn_a_code_point_into_its_character_and_back() {
    assert_eq!(load("(list (character 233) (character 65) (code \"é\") (code \"\\n\"))"), r#"("é" "A" 233 10)"#);
    let points = "'(0 65 233 0xd7ff 0xe000 0xffff 0x10000 0x10ffff)";
    assert_eq!(load(&format!("(every? (fn (c) (= c (code (character c)))) {points})")), "true");
    assert_eq!(load("(map 'code (map 'character '(0x1f409 0x301)))"), "(128_009 769)");
}

#[test]
fn character_takes_a_code_point_and_code_a_string_of_one_character() {
    for (call, error) in [
        ("(character -1)", "not a code point: -1"),
        ("(character 0x110000)", "not a code point: 1_114_112"),
        ("(character 0xd800)", "not a code point: 55_296"),
        ("(character 0xdfff)", "not a code point: 57_343"),
        ("(character (pow 2 70))", "not a code point: 1_180_591_620_717_411_303_424"),
        ("(character 65.0)", "not of type :int: 65.0"),
        ("(character \"A\")", "not of type :int: \"A\""),
        ("(code \"\")", "not a string of one character: \"\""),
        ("(code \"ab\")", "not a string of one character: \"ab\""),
        ("(code \"e\u{301}\")", "not a string of one character: \"e\u{301}\""),
        ("(code 'a)", "not of type :string: a"),
        ("(code 97)", "not of type :string: 97"),
    ] {
        assert_eq!(load(call), format!("1:1: {error}"), "{call}");
    }
    assert_eq!(load("(list (try (character -1) (fn (e k) k)) (try (code \"ab\") (fn (e k) k)))"), "(:value :value)");
}
