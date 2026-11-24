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
