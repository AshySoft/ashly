use super::{LONG, load};

fn both(sequences: &str) -> (String, String) {
    let over = "(let ((seen ()) (list ())) (for (row {}) (set seen (cons row seen))) (for (row seen) (set list (cons row list))) list)";
    let zipped = format!("(zip {sequences})");
    (load(&zipped), load(&over.replace("{}", &zipped)))
}

#[test]
fn zip_gives_rows_of_one_thing_from_each_ending_with_the_shortest() {
    for (sequences, rows) in [
        ("'(1 2 3) '(a b)", "((1 a) (2 b))"),
        ("'(a b) '(1 2 3) '(x y z)", "((a 1 x) (b 2 y))"),
        ("'(a b)", "((a) (b))"),
        ("() '(1 2)", "()"),
        ("'(a b c) 2", "((a 0) (b 1))"),
        ("{:a 1 :b 2} 5", "(((:a 1) 0) ((:b 2) 1))"),
        ("'(a b c) (range 5 1 :by -2)", "((a 5) (b 3) (c 1))"),
        ("(zip '(1 2) '(3 4)) '(a b)", "(((1 3) a) ((2 4) b))"),
        ("3 -1", "()"),
    ] {
        assert_eq!(both(sequences), (rows.to_owned(), rows.to_owned()), "{sequences}");
    }
}

#[test]
fn for_takes_a_zips_rows_apart() {
    assert_eq!(load("(let ((sum 0)) (for ((x y) (zip '(1 2 3) '(10 20))) (set sum (+ sum (* x y)))) sum)"), "50");
    assert_eq!(
        load("(var seen ()) (for ((x (y . z)) (zip 2 '((a . b) (c . d)))) (set seen (cons (list x y z) seen))) seen"),
        "((1 c d) (0 a b))"
    );
    assert_eq!(
        load("(var seen ()) (for ((x . rest) (zip 2 '(a b) '(c d))) (set seen (cons (list x rest) seen))) seen"),
        "((1 (b d)) (0 (a c)))"
    );
    assert_eq!(load("(var seen ()) (for ((_ x _) (zip 9 '(a b) 9)) (set seen (cons x seen))) seen"), "(b a)");
}

#[test]
fn a_pattern_of_another_length_does_not_match_a_zips_rows() {
    assert_eq!(load("(for\n  ((x y z) (zip '(1) '(2)))\n  x)"), "2:3: does not match its pattern: (1 2)");
    assert_eq!(load("(for ((x) (zip '(1) '(2))) x)"), "1:6: does not match its pattern: (1 2)");
}

#[test]
fn each_turn_over_a_zip_binds_afresh() {
    let text = "(var made ()) (for ((x y) (zip 2 '(a b))) (set made (cons (fn () (set x (+ x 10)) (list x y)) made)))
        (list (call (car made)) (call (car made)) (call (car (cdr made))))";
    assert_eq!(load(text), "((11 b) (21 b) (10 a))");
    assert_eq!(load("(let ((sum 0)) (for ((x y) (zip 3 3)) (set x (+ x 1)) (set sum (+ sum x y))) sum)"), "9");
}

#[test]
fn a_for_over_a_zip_may_nest_be_left_and_stand_among_other_forms() {
    let text = "(list 1 (block b (for ((x y) (zip 5 5)) (for ((v w) (zip 5 '(a b))) (if (= (+ x v) 3) (return-from b (list x y v w)) ())))) 2)";
    assert_eq!(load(text), "(1 (2 2 1 b) 2)");
    assert_eq!(load("(let ((a 1)) (list (for ((x y) (zip 2 2)) (list x y a)) a))"), "(() 1)");
}

#[test]
fn a_for_over_a_zip_makes_no_list() {
    let text = "(block b (for ((x y) (zip (range 1 9223372036854775807) 9223372036854775807)) (if (= y 3) (return-from b x) ())))";
    assert_eq!(load(text), "4");
    let row = "(block b (for (row (zip (range 1 9223372036854775807) 9223372036854775807)) (if (= (car row) 4) (return-from b row) ())))";
    assert_eq!(load(row), "(4 3)");
}

#[test]
fn a_local_function_named_zip_hides_it_from_for() {
    assert_eq!(
        load("(flet ((zip (a b) (list b a))) (let ((seen ())) (for (x (zip 1 2)) (set seen (cons x seen))) seen))"),
        "(1 2)"
    );
}

#[test]
fn zip_goes_over_long_lists_without_costing_depth() {
    assert_eq!(load(&format!("(length (zip {LONG} {LONG}))")), LONG.to_string());
    assert_eq!(
        load(&format!("(let ((n 0)) (for ((x y) (zip {LONG} (range 1 {LONG}))) (set n (+ n (- y x)))) n)")),
        LONG.to_string()
    );
}

#[test]
fn the_list_functions_go_over_a_zip() {
    assert_eq!(load("(map (fn (row) (apply '+ row)) (zip '(1 2 3) '(10 20 30)))"), "(11 22 33)");
    assert_eq!(load("(count (fn (row) (let (((x y) row)) (= x y))) (zip '(1 2 3) '(1 5 3)))"), "2");
}

#[test]
fn zip_of_anything_for_goes_not_over_is_an_error_at_the_zip() {
    for call in ["(zip)", "(zip '(1) 1.5)", "(zip 'a 2)", "(zip '(1 . 2) 5)"] {
        let error = match call {
            "(zip)" => "wrong number of arguments: zip",
            "(zip '(1) 1.5)" => "not a list, a table or an integer: 1.5",
            "(zip 'a 2)" => "not a list, a table or an integer: a",
            _ => "not a list: 2",
        };
        assert_eq!(load(&format!("(list\n  {call})")), format!("2:3: {error}"));
        let in_for = load(&format!("(for (row\n  {call}) row)"));
        assert!(in_for.ends_with(&format!(": {error}")), "{in_for}");
    }
    assert_eq!(load("(zip '(1) '(1 . 2))"), "((1 1))");
}
