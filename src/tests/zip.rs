use super::{LONG, digits, load};

fn both(sequences: &str) -> (String, String) {
    let over = "(let ((seen ()) (list ())) (for (row {}) (set seen (cons row seen))) (for (row seen) (set list (cons row list))) list)";
    let zipped = format!("(zip {sequences})");
    (load(&zipped), load(&over.replace("{}", &zipped)))
}

#[test]
fn zip_gives_rows_of_one_item_from_each_ending_with_the_shortest() {
    for (sequences, rows) in [
        ("'(1 2 3) '(a b)", "((1 a) (2 b))"),
        ("'(a b) '(1 2 3) '(x y z)", "((a 1 x) (b 2 y))"),
        ("'(a b)", "((a) (b))"),
        ("() '(1 2)", "()"),
        ("'(a b c) (range 0 1)", "((a 0) (b 1))"),
        ("'(a b) 2", "((a 2) (b 2))"),
        ("\"xy\" '(1 2) :k {x 1}", "((\"x\" 1 :k (x 1)))"),
        ("\"foo\" \"bar\"", "((\"f\" \"bar\") (\"o\" \"bar\") (\"o\" \"bar\"))"),
        ("2 'x 3", "((0 x 3) (1 x 3))"),
        ("'(1) true ()", "()"),
        ("{:a 1 :b 2} (range 0 5)", "(((:a 1) 0) ((:b 2) 1))"),
        ("'(a b c) (range 5 1 :by -2)", "((a 5) (b 3) (c 1))"),
        ("(zip '(1 2) '(3 4)) '(a b)", "(((1 3) a) ((2 4) b))"),
        ("(range 1 0) -1", "()"),
    ] {
        assert_eq!(both(sequences), (rows.to_owned(), rows.to_owned()), "{sequences}");
    }
}

#[test]
fn for_takes_a_zips_rows_apart() {
    assert_eq!(load("(let ((sum 0)) (for ((x y) (zip '(1 2 3) '(10 20))) (set sum (+ sum (* x y)))) sum)"), "50");
    assert_eq!(
        load(
            "(let ((seen ())) (for ((x (y z...)) (zip (range 0 1) '((a b) (c d)))) (set seen (cons (list x y z) seen))) seen)"
        ),
        "((1 c (d)) (0 a (b)))"
    );
    assert_eq!(
        load(
            "(let ((seen ())) (for ((x rest...) (zip (range 0 1) '(a b) '(c d))) (set seen (cons (list x rest) seen))) seen)"
        ),
        "((1 (b d)) (0 (a c)))"
    );
    assert_eq!(load("(let ((seen ())) (for ((_ x _) (zip 9 '(a b) 9)) (set seen (cons x seen))) seen)"), "(b a)");
}

#[test]
fn a_pattern_of_another_length_does_not_match_a_zips_rows() {
    assert_eq!(load("(for\n  ((x y z) (zip '(1) '(2)))\n  x)"), "2:3: does not match its pattern: (1 2)");
    assert_eq!(load("(for ((x) (zip '(1) '(2))) x)"), "1:6: does not match its pattern: (1 2)");
}

#[test]
fn each_turn_over_a_zip_binds_afresh() {
    let text = "(let ((made ())) (for ((x y) (zip (range 0 1) '(a b))) (set made (cons (fn () (set x (+ x 10)) (list x y)) made)))
        (list (call (first made)) (call (first made)) (call (first (rest made)))))";
    assert_eq!(load(text), "((11 b) (21 b) (10 a))");
    assert_eq!(
        load("(let ((sum 0)) (for ((x y) (zip (range 0 2) (range 0 2))) (set x (+ x 1)) (set sum (+ sum x y))) sum)"),
        "9"
    );
}

#[test]
fn a_for_over_a_zip_may_nest_be_left_and_stand_among_other_forms() {
    let text = "(list 1 (block b (for ((x y) (zip (range 0 4) (range 0 4))) (for ((v w) (zip (range 0 4) '(a b))) (if (= (+ x v) 3) (return b (list x y v w)) ())))) 2)";
    assert_eq!(load(text), "(1 (2 2 1 b) 2)");
    assert_eq!(load("(let ((a 1)) (list (for ((x y) (zip (range 0 1) 2)) (list x y a)) a))"), "(() 1)");
}

#[test]
fn a_for_over_a_zip_makes_no_list() {
    let text = "(block b (for ((x y) (zip (range 1 9223372036854775807) (range 0 9223372036854775806))) (if (= y 3) (return b x) ())))";
    assert_eq!(load(text), "4");
    let row = "(block b (for (row (zip (range 1 9223372036854775807) (range 0 9223372036854775806))) (if (= (first row) 4) (return b row) ())))";
    assert_eq!(load(row), "(4 3)");
}

#[test]
fn zip_goes_over_long_lists_without_costing_depth() {
    assert_eq!(load(&format!("(length (zip (range 1 {LONG}) {LONG}))")), digits(LONG));
    assert_eq!(
        load(&format!("(let ((n 0)) (for ((x y) (zip (range 0 {LONG}) (range 1 {LONG}))) (set n (+ n (- y x)))) n)")),
        digits(LONG)
    );
}

#[test]
fn the_list_functions_go_over_a_zip() {
    assert_eq!(load("(map (fn (row) (+ row...)) (zip '(1 2 3) '(10 20 30)))"), "(11 22 33)");
    assert_eq!(load("(count (fn (row) (let (((x y) row)) (= x y))) (zip '(1 2 3) '(1 5 3)))"), "2");
}

#[test]
fn what_is_no_list_table_or_generator_repeats_beside_the_first() {
    for value in ["4", "1.5", "\"ab\"", "'a", ":k", "true", "false"] {
        let shown = value.trim_start_matches('\'');
        let rows = format!("((x {shown}) (y {shown}))");
        assert_eq!(both(&format!("'(x y) {value}")), (rows.clone(), rows));
    }
}

#[test]
fn the_first_of_a_zip_is_gone_over_or_an_error_at_the_zip() {
    for (call, error) in [
        ("(zip)", "wrong number of arguments: zip"),
        ("(zip 'a '(1 2))", "not a list, a vector, a table, a string, an integer or a generator: a"),
        ("(zip 1.5 '(1 2))", "not a list, a vector, a table, a string, an integer or a generator: 1.5"),
    ] {
        assert_eq!(load(&format!("(list\n  {call})")), format!("2:3: {error}"));
        assert_eq!(load(&format!("(for (row\n  {call}) row)")), format!("2:3: {error}"));
    }
    assert_eq!(
        load("(zip 'a (generator 2))"),
        "1:1: not a list, a vector, a table, a string, an integer or a generator: a"
    );
}

#[test]
fn interleave_gives_the_next_item_from_each_in_turn() {
    for (call, shown) in [
        ("(interleave '(1 2 3) '(4 5 6))", "(1 4 2 5 3 6)"),
        ("(interleave '(1 2 3) 4)", "(1 4 2 4 3 4)"),
        ("(interleave '(\"elf\" \"orc\") \", \")", "(\"elf\" \", \" \"orc\" \", \")"),
        ("(interleave '(a b) '(c d e) '(f g))", "(a c f b d g)"),
        ("(interleave \"foo\" \"bar\")", "\"fbarobarobar\""),
        ("(interleave \"foo\" '(1 2 3) '-)", "\"f1-o2-o3-\""),
        ("(list (interleave \"\" \"bar\") (interleave \"ab\"))", "(\"\" \"ab\")"),
        ("(interleave '((1) (2)) 'x)", "((1) x (2) x)"),
        ("(interleave {a 1 b 2} {c 3 d 4})", "{a 1 c 3 b 2 d 4}"),
        ("(interleave {a 1} 0)", "1:1: not a pair: 0"),
        ("(interleave 3 'x)", "(0 x 1 x 2 x)"),
        ("(list (interleave '(1 2)) (interleave () 1))", "((1 2) ())"),
        ("(interleave '(1 2) (generator 1000000000))", "(1 0 2 1)"),
        (
            "(let ((g (interleave (generator 1000000000) 'x))) (list (generator? g) (collect (take g 4))))",
            "(true (0 x 1 x))",
        ),
        ("(interleave \"ab\" (generator '(1 2 3)))", "\"a1b2\""),
        ("(interleave 'ab 1)", "1:1: not a list, a vector, a table, a string, an integer or a generator: ab"),
        ("(interleave)", "1:1: wrong number of arguments: interleave"),
    ] {
        assert_eq!(load(call), shown, "{call}");
    }
}
