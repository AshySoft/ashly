use super::{LONG, load};

const COUNTER: &str = "(fn counter (last) (let ((n 0)) (fn (end) (if (< n last) (set n (+ n 1)) end))))";

#[test]
fn partition_gives_lists_of_so_many_things() {
    assert_eq!(
        load("(list (partition 2 '(1 2 3 4)) (partition 4 '(1 2 3 4 5 6)) (partition 9 '(1 2)))"),
        "(((1 2) (3 4)) ((1 2 3 4) (5 6)) ((1 2)))"
    );
    assert_eq!(
        load("(list (partition 1 '(1 (2))) (partition 2 ()) (partition 2 5))"),
        "(((1) ((2))) () ((0 1) (2 3) (4)))"
    );
    assert_eq!(load("(partition 2 {a 1 b 2 c 3})"), "({a 1 b 2} {c 3})");
    assert_eq!(
        load("(list (partition 2 \"élans\") (partition 2 \"\") (partition 2 \"abc\" :even true))"),
        "((\"él\" \"an\" \"s\") () (\"ab\"))"
    );
    assert_eq!(load(&format!("(length (partition 3 {LONG}))")), LONG.div_ceil(3).to_string());
}

#[test]
fn an_even_partition_leaves_out_what_is_left() {
    assert_eq!(
        load("(list (partition 4 6 :even true) (partition 3 6 :even true) (partition 9 2 :even true))"),
        "(((0 1 2 3)) ((0 1 2) (3 4 5)) ())"
    );
    assert_eq!(load("(list (partition 4 5 :even false) (partition 4 5 :even ()))"), "(((0 1 2 3) (4)) ((0 1 2 3)))");
}

#[test]
fn partition_of_a_generator_is_a_generator() {
    assert_eq!(load(&format!("{COUNTER} (fn? (partition 2 (counter 3)))")), "true");
    assert_eq!(load(&format!("{COUNTER} (collect (partition 4 (counter 10)))")), "((1 2 3 4) (5 6 7 8) (9 10))");
    assert_eq!(load(&format!("{COUNTER} (collect (partition 4 (counter 10) :even true))")), "((1 2 3 4) (5 6 7 8))");
    assert_eq!(
        load(&format!("{COUNTER} (list (collect (partition 5 (counter 10))) (collect (partition 2 (counter 0))))")),
        "(((1 2 3 4 5) (6 7 8 9 10)) ())"
    );
    assert_eq!(
        load(&format!("{COUNTER} (find (fn (g) (has? g 9)) (partition 4 (counter 1000000000)))")),
        "(9 10 11 12)"
    );
}

#[test]
fn partition_takes_a_count_and_things() {
    for (call, error) in [
        ("(partition 0 '(1))", "count below 1: 0"),
        ("(partition -1 (fn (end) end))", "count below 1: -1"),
        ("(partition 1.5 '(1))", "not an integer: 1.5"),
        ("(partition 'a (fn (end) end))", "not an integer: a"),
        ("(partition 2 'a)", "not a list, a table, a string, an integer or a generator: a"),
        ("(partition 2 '(1) true)", "not a keyword: true"),
        ("(partition 2)", "wrong number of arguments: partition"),
    ] {
        assert_eq!(load(&format!("(list\n  {call})")), format!("2:3: {error}"));
    }
}
