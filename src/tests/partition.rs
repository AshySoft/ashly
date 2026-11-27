use super::{LONG, digits, load};

const COUNTER: &str = "(fn counter (last) (let ((n 0)) (generator (fn (end) (if (< n last) (set n (+ n 1)) end)))))";

#[test]
fn partition_gives_lists_of_so_many_items() {
    assert_eq!(
        load("(list (partition '(1 2 3 4) 2) (partition '(1 2 3 4 5 6) 4) (partition '(1 2) 9))"),
        "(((1 2) (3 4)) ((1 2 3 4) (5 6)) ((1 2)))"
    );
    assert_eq!(
        load("(list (partition '(1 (2)) 1) (partition () 2) (partition 5 2))"),
        "(((1) ((2))) () ((0 1) (2 3) (4)))"
    );
    assert_eq!(load("(partition {a 1 b 2 c 3} 2)"), "({a 1 b 2} {c 3})");
    assert_eq!(
        load("(list (partition \"élans\" 2) (partition \"\" 2) (partition \"abc\" 2 :even true))"),
        "((\"él\" \"an\" \"s\") () (\"ab\"))"
    );
    assert_eq!(load(&format!("(length (partition {LONG} 3))")), digits(LONG.div_ceil(3)));
}

#[test]
fn an_even_partition_leaves_out_what_is_left() {
    assert_eq!(
        load("(list (partition 6 4 :even true) (partition 6 3 :even true) (partition 2 9 :even true))"),
        "(((0 1 2 3)) ((0 1 2) (3 4 5)) ())"
    );
    assert_eq!(load("(list (partition 5 4 :even false) (partition 5 4 :even ()))"), "(((0 1 2 3) (4)) ((0 1 2 3)))");
}

#[test]
fn partition_of_a_generator_is_a_generator() {
    assert_eq!(load(&format!("{COUNTER} (generator? (partition (counter 3) 2))")), "true");
    assert_eq!(load(&format!("{COUNTER} (collect (partition (counter 10) 4))")), "((1 2 3 4) (5 6 7 8) (9 10))");
    assert_eq!(load(&format!("{COUNTER} (collect (partition (counter 10) 4 :even true))")), "((1 2 3 4) (5 6 7 8))");
    assert_eq!(
        load(&format!("{COUNTER} (list (collect (partition (counter 10) 5)) (collect (partition (counter 0) 2)))")),
        "(((1 2 3 4 5) (6 7 8 9 10)) ())"
    );
    assert_eq!(
        load(&format!("{COUNTER} (find (fn (g) (has? g 9)) (partition (counter 1000000000) 4))")),
        "(9 10 11 12)"
    );
}

#[test]
fn partition_takes_a_series_and_a_count() {
    for (call, error) in [
        ("(partition '(1) 0)", "count below 1: 0"),
        ("(partition (generator (fn (end) end)) -1)", "count below 1: -1"),
        ("(partition '(1) 1.5)", "not an integer: 1.5"),
        ("(partition (generator (fn (end) end)) 'a)", "not an integer: a"),
        ("(partition 'a 2)", "not a list, a vector, a table, a string, an integer or a generator: a"),
        ("(partition '(1) 2 true)", "not a keyword: true"),
        ("(partition 2)", "wrong number of arguments: partition"),
    ] {
        assert_eq!(load(&format!("(list\n  {call})")), format!("2:3: {error}"));
    }
}
