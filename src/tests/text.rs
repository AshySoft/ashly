use std::rc::Rc;

use super::{interpreter, load, loaded_in_turn};
use crate::HostValue;
use crate::value::Value;
use crate::walk::lone;

fn each(cases: &[(&str, &str)]) {
    for (form, shown) in cases {
        assert_eq!(load(form), *shown, "{form}");
    }
}

#[test]
fn nth_of_a_string_gives_the_character_at_a_position() {
    each(&[
        (
            "(list (nth \"elf\" 0) (nth \"elf\" 2) (nth \"naïve\" 2) (= (nth \"e\\u0301\" 1) \"\\u0301\"))",
            "(\"e\" \"f\" \"ï\" true)",
        ),
        ("(nth \"elf\" 3)", "1:1: no such element: 3"),
        ("(nth \"elf\" -1)", "1:1: no such element: -1"),
        ("(nth \"\" 0)", "1:1: no such element: 0"),
        ("(nth \"elf\" (pow 2 70))", "1:1: no such element: 1_180_591_620_717_411_303_424"),
        ("(nth \"elf\" 1.0)", "1:1: not of type :int: 1.0"),
    ]);
}

#[test]
fn a_string_read_by_position_keeps_its_places_as_append_adds_to_it() {
    each(&[
        (
            "(let ((s (pad \"\" :start 100 :with \"a\"))) (length s) (set s (append s \"é\" (pad \"\" :start 100 :with \"b\")))
               (list (length s) (nth s 99) (nth s 100) (nth s 101) (nth s 200) (slice s :from 63 :to 66) (slice s :from 99 :to 102)))",
            "(201 \"a\" \"é\" \"b\" \"b\" \"aaa\" \"aéb\")",
        ),
        (
            "(let ((s (pad \"\" :start 130 :with \"é\")) (old s)) (length s) (set s (append s \"xyz\"))
               (list (length old) (length s) (nth s 131) (nth old 129) (take old -1) (drop s 128) (take s 65)))",
            &format!("(130 133 \"y\" \"é\" \"é\" \"ééxyz\" \"{}\")", "é".repeat(65)),
        ),
        (
            "(let ((s (pad \"\" :start 128 :with \"ü\")))
               (list (length s) (nth s 127) (slice s :from 127 :to 200) (slice s :from 128 :to 200)))",
            "(128 \"ü\" \"ü\" \"\")",
        ),
        ("(let ((s (pad \"\" :start 128 :with \"ü\"))) (nth s 128))", "1:42: no such element: 128"),
    ]);
}

#[test]
fn reading_a_string_by_position_costs_the_same_wherever_it_reads() {
    let spent = |text: &str, near: bool, turns: u64| {
        let (nth, from, take) = if near { (3, 2, 3) } else { (99_990, 99_990, -3) };
        let reads = format!("(nth s {nth}) (slice s :from {from} :to {}) (take s {take}) (length s)", from + 3);
        let mut interpreter = interpreter();
        interpreter.set_steps(Some(u64::MAX));
        interpreter.load(&format!("(let ((s {text})) (for (i {turns}) {reads}))")).unwrap();
        u64::MAX - interpreter.steps_left().unwrap()
    };
    let reads = |text: &str, near: bool| spent(text, near, 400) - spent(text, near, 200);
    let ascii = "(pad \"\" :start 100_000 :with \"a\")";
    assert_eq!(reads(ascii, true), reads(ascii, false));
    let other = "(pad \"x\" :start 100_000 :with \"é\")";
    let (near, far) = (reads(other, true), reads(other, false));
    assert!(near.max(far) < 200 * 1000, "{near} {far}");
}

#[test]
fn nth_gives_the_one_string_kept_for_a_character_below_128() {
    let mut interpreter = interpreter();
    let read = interpreter.load("(nth \"naïve elf\" 1)").map(HostValue::into_value).unwrap();
    let (Value::String(_, read), Value::String(_, kept)) = (read, lone('a')) else { panic!("strings") };
    assert!(Rc::ptr_eq(&read, &kept));
}

#[test]
fn random_nth_draws_a_character_of_a_string() {
    let drawn = loaded_in_turn(&["(require (ashly random))", "(has? \"elf\" (random:nth (random:rng) \"elf\"))"]);
    assert_eq!(drawn, "true");
    let empty = loaded_in_turn(&["(require (ashly random))", "(random:nth (random:rng) \"\")"]);
    assert!(empty.ends_with("nth of \"\""), "{empty}");
}

#[test]
fn has_of_a_string_tells_whether_a_character_is_in_it() {
    each(&[
        (
            "(list (has? \"elf\" \"l\") (has? \"elf\" \"L\") (has? \"\" \"a\") (has? \"e\\u0301\" \"\\u0301\"))",
            "(true false false true)",
        ),
        ("(has? \"elf\" \"el\")", "1:1: not a string of one character: \"el\""),
        ("(has? \"elf\" \"\")", "1:1: not a string of one character: \"\""),
        ("(has? \"1\" 1)", "1:1: not of type :string: 1"),
    ]);
}

#[test]
fn distinct_of_a_string_keeps_the_first_of_each_character() {
    each(&[
        (
            "(list (distinct \"hello\") (distinct \"\") (distinct \"aAa\") (distinct \"éeé\"))",
            "(\"helo\" \"\" \"aA\" \"ée\")",
        ),
        ("(distinct (stream \"abca\"))", "#[stream in distinct]"),
        ("(collect (distinct (stream \"abca\")))", "(\"a\" \"b\" \"c\")"),
    ]);
}

#[test]
fn append_adds_values_text_to_a_strings_end() {
    each(&[
        ("(append \"hp \" 12)", "\"hp 12\""),
        ("(list (append \"\") (append \"a\" \"\") (append \"a\" \"bc\" \"d\"))", "(\"\" \"a\" \"abcd\")"),
        (
            "(append \"\" 'elf :k 1.5 true () '(1 \"s\") [1 2] {a \"b\"})",
            "\"elfk1.5true()(1 \\\"s\\\")[1 2]{a \\\"b\\\"}\"",
        ),
        ("(append \"x\" '(1 \"s\")... [2 3]... #{a}... {k 4}...)", "\"x1s23ak4\""),
        ("(append \"x\" \"yz\"...)", "1:1: not of type :sequence, :table or :set: \"yz\""),
        ("(fn f (s more...) (append s more...)) (list (f \"a\" 1 2) (f \"a\"))", "(\"a12\" \"a\")"),
        ("(list (call 'append \"a\" 'b) (reduce 'append '(1 2 3) \"\"))", "(\"ab\" \"123\")"),
    ]);
}

#[test]
fn append_leaves_a_string_something_else_holds_unchanged() {
    each(&[
        ("(let ((a \"x\") (b (append a \"y\"))) (list a b))", "(\"x\" \"xy\")"),
        ("(let ((a \"x\") (l (list a))) (set a (append a \"y\")) (list a l))", "(\"xy\" (\"x\"))"),
        ("(let ((a \"x\") (f (fn () a))) (set a (append a \"y\")) (list a (call f)))", "(\"xy\" \"xy\")"),
        (
            "(let ((a \"x\")) (list (append a a) a (append a a...)))",
            "1:37: not of type :sequence, :table or :set: \"x\"",
        ),
        ("(let ((a \"x\")) (list (append a a) a))", "(\"xx\" \"x\")"),
        (
            "(let ((s \"x\") (grow (fn () (set s (append s \"y\"))))) (call grow) (let ((t s)) (call grow) (list t s)))",
            "(\"xy\" \"xyy\")",
        ),
    ]);
}

#[test]
fn appending_to_a_string_nothing_else_holds_takes_time_with_what_is_added() {
    assert_eq!(load("(let ((s \"\")) (for (i 100_000) (set s (append s \"abcdefghij\"))) (length s))"), "1_000_000");
}

#[test]
fn first_rest_and_put_nth_refuse_a_string() {
    each(&[
        ("(first \"ab\")", "1:1: not of type :list: \"ab\""),
        ("(rest \"ab\")", "1:1: not of type :list: \"ab\""),
        ("(put-nth \"ab\" 0 \"c\")", "1:1: not of type :sequence: \"ab\""),
        ("(put-nth {a 1} 0 'x)", "1:1: not of type :sequence: {a 1}"),
        ("(list \"ab\"...)", "1:1: not of type :sequence, :table or :set: \"ab\""),
        ("(list (type? \"ab\" :sequence) (type? \"ab\" :collection))", "(false true)"),
    ]);
}

#[test]
fn graphemes_gives_the_clusters_a_reader_sees_as_one_character() {
    each(&[
        ("(graphemes \"noe\\u0308l\")", "(\"n\" \"o\" \"e\u{308}\" \"l\")"),
        ("(list (length \"noe\\u0308l\") (length (graphemes \"noe\\u0308l\")))", "(5 4)"),
        ("(length (graphemes (string (character 0x1F468) (character 0x200D) (character 0x1F469) \"!\")))", "2"),
        ("(length (graphemes (string (character 13) (character 10))))", "1"),
        ("(let ((s \"noe\\u0308l, \\u00e9t\\u00e9!\")) (= (join (graphemes s)) s))", "true"),
        ("(graphemes \"\")", "()"),
    ]);
}

#[test]
fn words_gives_the_words_alone() {
    each(&[
        ("(words \"Mr. Fox can't jump 3.14 m.\")", "(\"Mr\" \"Fox\" \"can't\" \"jump\" \"3.14\" \"m\")"),
        ("(words \"elf-king, über_all\")", "(\"elf\" \"king\" \"über_all\")"),
        ("(list (words \"\") (words \" ... !\"))", "(() ())"),
    ]);
}

#[test]
fn sentences_gives_every_sentence_with_the_white_space_after_it() {
    each(&[
        ("(sentences \"Mr. Fox left.\")", "(\"Mr. \" \"Fox left.\")"),
        ("(sentences \"Hi there.  Who? me!\")", "(\"Hi there.  \" \"Who? \" \"me!\")"),
        ("(let ((s \"One.\\nTwo three. \")) (= (join (sentences s)) s))", "true"),
        ("(sentences \"\")", "()"),
    ]);
}

#[test]
fn segments_take_a_string() {
    for name in ["graphemes", "words", "sentences"] {
        assert_eq!(load(&format!("({name} 'a)")), "1:1: not of type :string: a");
        assert_eq!(load(&format!("({name} \"a\" \"b\")")), format!("1:1: wrong number of arguments: {name}"));
    }
}

#[test]
fn normalize_gives_a_unicode_normal_form() {
    each(&[
        ("(list (= (normalize \"e\\u0301\") \"\\u00e9\") (length (normalize \"\\u00e9\")))", "(true 1)"),
        ("(= (normalize \"\\u00e9\" :form :nfd) \"e\\u0301\")", "true"),
        ("(list (normalize \"\\uFB01\" :form :nfkc) (length (normalize \"\\uFB01\" :form :nfkd)))", "(\"fi\" 2)"),
        ("(list (normalize \"\\uFB01\") (normalize \"\\uFB01\" :form :nfd))", "(\"\u{FB01}\" \"\u{FB01}\")"),
        ("(normalize \"\")", "\"\""),
        ("(normalize \"x\" :form :nfx)", "1:1: not a normal form: :nfx"),
        ("(normalize \"x\" :form \"nfc\")", "1:1: not a normal form: \"nfc\""),
        ("(normalize 'x)", "1:1: not of type :string: x"),
        ("(normalize \"x\" :by :nfc)", "1:1: unknown keyword: :by"),
    ]);
}

#[test]
fn fold_case_folds_text_for_comparing_without_case() {
    each(&[
        (
            "(list (fold-case \"Straße\") (fold-case \"ΣΑΣ\") (fold-case \"İ\") (fold-case \"\"))",
            "(\"strasse\" \"σασ\" \"i̇\" \"\")",
        ),
        ("(= (fold-case \"STRASSE\") (fold-case \"straße\"))", "true"),
        ("(sort '(\"b\" \"A\" \"a\" \"B\") :by 'fold-case)", "(\"A\" \"a\" \"b\" \"B\")"),
        ("(fold-case 1)", "1:1: not of type :string: 1"),
    ]);
}

#[test]
fn encode_and_decode_turn_text_into_utf8_bytes_and_back() {
    each(&[
        ("(list (encode \"é\") (encode \"\") (vector-type (encode \"a\")))", "([195 169] [] :uint8)"),
        ("(decode (vector :uint8 104 195 169))", "\"hé\""),
        ("(let ((s (join (range 1 3000)))) (= (decode (encode s)) s))", "true"),
        ("(length (decode (vector :uint8 239 187 191 97)))", "2"),
        ("(decode (vector :uint8 104 255))", "1:1: not valid UTF-8: [104 255]"),
        ("(decode (vector :uint8 0xED 0xA0 0x80))", "1:1: not valid UTF-8: [237 160 128]"),
        ("(decode [104 105])", "1:1: not of type (vector :uint8): [104 105]"),
        ("(decode (vector :uint16 104))", "1:1: not of type (vector :uint8): [104]"),
        ("(decode \"hi\")", "1:1: not of type (vector :uint8): \"hi\""),
        ("(encode 'hi)", "1:1: not of type :string: hi"),
    ]);
}
