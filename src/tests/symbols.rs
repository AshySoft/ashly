use super::load;

#[test]
fn keyword_gives_the_keyword_of_a_symbols_name() {
    assert_eq!(load("(map 'keyword '(x Elf + 1+ a/b :x :42))"), "(:x :elf :+ :1+ :a/b :x :42)");
    assert_eq!(load("(list (keyword '#/x) (keyword (first (list 'x))))"), "(:/user/x :x)");
}

#[test]
fn keyword_gives_the_keyword_of_a_string_in_lower_case() {
    assert_eq!(
        load("(map 'keyword '(\"x\" \"Elf-King\" \"A/b\" \"ÉLAN\" \"42\" \"TRUE\"))"),
        "(:x :elf-king :a/b :élan :42 :true)"
    );
}

#[test]
fn a_keyword_made_of_a_string_is_the_one_the_reader_makes_of_it() {
    for name in [
        "elf", "Elf", "+", "a.b", "a..b", "./x", "a/b", "/user/x", "1+", "&a", "|a|", "a:b", "x-1", "élan", "42", "-7",
        "1.5", "0xff", "true", "FALSE", ".", "#", "#/x",
    ] {
        assert_eq!(
            load(&format!("(list (equal (keyword \"{name}\") :{name}) (keyword? (keyword \"{name}\")))")),
            "(true true)"
        );
    }
}

#[test]
fn a_string_no_keyword_can_be_written_with_is_an_error() {
    for text in [
        "", " ", "a b", " a", "a ", "a\nb", "(a)", "a)", "{a}", "'a", "`a", ",a", "a;b", "...", "a...", "42...", ":",
        ":a", "::a", ":A", ":a b",
    ] {
        let shown = text.replace('\n', "\\n");
        assert_eq!(load(&format!("(list\n  (keyword \"{text}\"))")), format!("2:3: not a name: \"{shown}\""));
    }
    assert_eq!(load("(keyword \"a\\\"b\")"), "1:1: not a name: \"a\\\"b\"");
}

#[test]
fn three_dots_name_no_keyword() {
    assert_eq!(load("(keyword '...)"), "1:1: not a name: ...");
}

#[test]
fn keyword_takes_a_symbol_or_a_string() {
    for value in ["5", "()", "true", "false", "{a 1}"] {
        assert_eq!(load(&format!("(keyword {value})")), format!("1:1: not a symbol or a string: {value}"));
    }
    assert_eq!(load("(keyword)"), "1:1: wrong number of arguments: keyword");
    assert_eq!(load("(keyword 'a 'b)"), "1:1: wrong number of arguments: keyword");
}
