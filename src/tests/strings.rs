use super::{LONG, load};

#[test]
fn string_gives_a_symbols_name() {
    assert_eq!(
        load("(list (string 'elf) (string 'Elf) (string :elf) (string '#/x) (string '+))"),
        "(\"elf\" \"elf\" \"elf\" \"/user/x\" \"+\")"
    );
    assert_eq!(load("(map (fn (k) (equal k (keyword (string k)))) '(:elf :42 :true :a/b))"), "(true true true true)");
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
    assert_eq!(load("(fn f () 1) (string (fn () 1))"), "\"#<function>\"");
    assert_eq!(load(&format!("(length (string (repeat '(1) :n {LONG})))")), (2 * LONG + 1).to_string());
}

#[test]
fn string_takes_one_value() {
    assert_eq!(load("(string)"), "1:1: wrong number of arguments: string");
    assert_eq!(load("(string 'a 'b)"), "1:1: wrong number of arguments: string");
}

#[test]
fn join_gives_one_string_of_the_things() {
    assert_eq!(
        load("(list (join '(a \"b\" 3 :c)) (join '((1 \"x\") ())) (join ()) (join '(1)))"),
        r#"("ab3c" "(1 \"x\")()" "" "1")"#
    );
    assert_eq!(load("(let ((hp 5)) (join (list \"HP: \" hp \"/\" 10)))"), "\"HP: 5/10\"");
}

#[test]
fn join_puts_a_separator_between_the_things() {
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
fn join_goes_over_what_for_goes_over() {
    assert_eq!(
        load("(list (join 3 :separator \", \") (join {a 1 b 2} :separator \" \") (join 0))"),
        "(\"0, 1, 2\" \"(a 1) (b 2)\" \"\")"
    );
}

#[test]
fn join_takes_things_and_a_separator() {
    for (call, error) in [
        ("(join \"abc\")", "not a list, a table, an integer or a generator: \"abc\""),
        ("(join 'a)", "not a list, a table, an integer or a generator: a"),
        ("(join '(1) :separator 5)", "not a string: 5"),
        ("(join '(1) :separator '-)", "not a string: -"),
        ("(join '(1) \"-\")", "not a keyword: \"-\""),
        ("(join '(1) :by \"-\")", "unknown keyword: :by"),
        ("(join)", "wrong number of arguments: join"),
    ] {
        assert_eq!(load(&format!("(list\n  {call})")), format!("2:3: {error}"));
    }
}
