use super::load;

#[test]
fn keyword_gives_the_keyword_of_a_symbols_name() {
    assert_eq!(load("(map 'keyword '(x Elf + 1+ a/b :x :42))"), "(:x :elf :+ :1+ :a/b :x :42)");
    assert_eq!(load("(require (ashly random)) (list (keyword 'random:rng) (keyword (first (list 'x))))"), "(:rng :x)");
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
        "elf", "Elf", "+", "a.b", "a..b", "./x", "a/b", "#user/x", "1+", "&a", "|a|", "x-1", "élan", "42", "-7", "1.5",
        "0xff", "true", "FALSE", "#", "#x",
    ] {
        assert_eq!(
            load(&format!("(list (= (keyword \"{name}\") :{name}) (keyword? (keyword \"{name}\")))")),
            "(true true)"
        );
    }
}

#[test]
fn a_string_no_keyword_can_be_written_with_is_an_error() {
    for text in [
        "", " ", "a b", " a", "a ", "a\nb", "(a)", "a)", "{a}", "'a", "`a", ",a", "a;b", "...", "a...", "42...", ":",
        ":a", "::a", ":A", ":a b", "a:b", "a:",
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
        assert_eq!(
            load(&format!("(keyword {value})")),
            format!("1:1: not of type :symbol, :keyword or :string: {value}")
        );
    }
    assert_eq!(load("(keyword)"), "1:1: wrong number of arguments: keyword");
    assert_eq!(load("(keyword 'a 'b)"), "1:1: wrong number of arguments: keyword");
}

#[test]
fn symbol_gives_the_symbol_of_a_keywords_name() {
    assert_eq!(load("(map 'symbol '(:x :Elf :+ :1+ :a/b x map))"), "(x elf + 1+ a/b x map)");
    assert_eq!(load("(let ((g (gensym))) (list (= (symbol g) g) (= (symbol (string g)) g)))"), "(false false)");
}

#[test]
fn symbol_of_another_modules_symbol_gives_the_symbol_of_its_name_here() {
    let text =
        "(require (ashly random)) (list (symbol 'random:rng) (= (symbol 'random:rng) 'random:rng) (symbol 'map))";
    assert_eq!(load(text), "(rng false map)");
}

#[test]
fn symbol_gives_the_symbol_of_a_string_in_lower_case() {
    assert_eq!(load("(map 'symbol '(\"x\" \"Elf-King\" \"A/b\" \"ÉLAN\" \"TRUE?\"))"), "(x elf-king a/b élan true?)");
}

#[test]
fn a_symbol_made_of_a_string_is_the_one_the_reader_makes_of_it() {
    for name in [
        "elf", "Elf", "+", "-", "a.b", "a..b", "a/b", "map", "/", "//", "/=", "1+", "1/2", ".5", "&a", "|a|", "a#",
        "x-1", "élan", "...", "nil", "quote", "-x0",
    ] {
        assert_eq!(
            load(&format!("(list (= (symbol \"{name}\") '{name}) (= (symbol (string '{name})) '{name}))")),
            "(true true)",
            "{name}"
        );
    }
}

#[test]
fn a_string_that_reads_as_no_symbol_of_its_name_is_an_error() {
    for text in [
        "",
        " ",
        "a b",
        " a",
        "a ",
        "a\nb",
        "(a)",
        "a)",
        "{a}",
        "'a",
        "`a",
        ",a",
        "a;b",
        "a...",
        "42...",
        ":",
        ":a",
        "::a",
        "a:b",
        "a::b",
        "42",
        "-7",
        "+7",
        "1.5",
        "0xff",
        "0xzz",
        "-0b1",
        "99999999999999999999",
        "true",
        "FALSE",
        ".",
        "#",
        "#a",
        "#x",
        "a:b",
        "os:time",
    ] {
        let shown = text.replace('\n', "\\n");
        assert_eq!(load(&format!("(list\n  (symbol \"{text}\"))")), format!("2:3: not a name: \"{shown}\""));
    }
    assert_eq!(load("(symbol \"a\\\"b\")"), "1:1: not a name: \"a\\\"b\"");
}

#[test]
fn a_keyword_whose_name_reads_as_no_symbol_is_an_error() {
    for keyword in [":42", ":true", ":#x"] {
        assert_eq!(load(&format!("(symbol {keyword})")), format!("1:1: not a name: {keyword}"));
    }
}

#[test]
fn symbol_takes_a_symbol_or_a_string() {
    for value in ["5", "()", "true", "false", "{a 1}"] {
        assert_eq!(
            load(&format!("(symbol {value})")),
            format!("1:1: not of type :symbol, :keyword or :string: {value}")
        );
    }
    assert_eq!(load("(symbol)"), "1:1: wrong number of arguments: symbol");
    assert_eq!(load("(symbol 'a 'b)"), "1:1: wrong number of arguments: symbol");
}

#[test]
fn a_macro_defines_operators_by_names_it_makes() {
    let maker = "(macro maker (name) `(fn ,(symbol (join (list 'make- name))) (x) (list ',name x))) (maker elf)";
    assert_eq!(load(&format!("{maker} (list (make-elf 3) (call (symbol \"make-elf\") 4))")), "((elf 3) (elf 4))");
}
