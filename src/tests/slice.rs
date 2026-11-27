use super::{LONG, digits, load};

fn each(cases: &[(&str, &str)]) {
    for (form, shown) in cases {
        assert_eq!(load(form), *shown, "{form}");
    }
}

#[test]
fn slice_gives_the_items_between_two_positions() {
    each(&[
        (
            "(list (slice '(a b c d) :from 1 :to 3) (slice '(a b c d) :from 2) (slice '(a b c d) :to 2) (slice '(a b)))",
            "((b c) (c d) (a b) (a b))",
        ),
        (
            "(list (slice \"élan\" :from 1 :to 3) (slice \"élan\" :to 1) (slice \"élan\" :from 2))",
            "(\"la\" \"é\" \"an\")",
        ),
        (
            "(list (slice {a 1 b 2 c 3} :from 1) (slice {a 1 b 2 c 3} :to 1) (slice {a 1} :to 0))",
            "({b 2 c 3} {a 1} {})",
        ),
        ("(list (slice 5 :from 1 :to 3) (slice 5 :from 3) (slice () :to 2))", "((1 2) (3 4) ())"),
        ("(let ((l '(1 2 3))) (list (slice l :to 1) (slice l :to false) l))", "((1) (1 2 3) (1 2 3))"),
        (&format!("(length (slice (range 1 {LONG}) :from 1 :to {LONG}))"), &digits(LONG - 1)),
    ]);
}

#[test]
fn a_position_past_the_end_is_the_end() {
    each(&[
        ("(list (slice '(a b) :to 5) (slice '(a b) :from 5) (slice '(a b) :from 1 :to 9))", "((a b) () (b))"),
        (
            "(list (slice \"ab\" :to 5) (slice \"ab\" :from 5) (slice {a 1} :from 5) (slice 2 :from 1 :to 9))",
            "(\"ab\" \"\" {} (1))",
        ),
        (
            "(list (slice '(a b c) :from 2 :to 1) (slice \"abc\" :from 2 :to 1) (slice '(a) :from 1 :to 1))",
            "(() \"\" ())",
        ),
    ]);
}

#[test]
fn slice_of_a_generator_is_a_generator() {
    each(&[
        (
            "(list (generator? (slice (generator (always 0)) :to 3)) (collect (slice (generator (always 0)) :to 3)))",
            "(true (0 0 0))",
        ),
        ("(collect (slice (generator '(a b c d e)) :from 1 :to 4))", "(b c d)"),
        ("(list (collect (slice (generator 4) :from 2)) (collect (slice (generator 4))))", "((2 3) (0 1 2 3))"),
        (
            "(list (collect (slice (generator 2) :to 9)) (collect (slice (generator 2) :from 9)) (collect (slice (generator 4) :from 3 :to 1)))",
            "((0 1) () ())",
        ),
        (
            "(let ((g (generator 9))) (list (collect (slice g :to 2)) (collect (slice g :from 1 :to 3)) (call g 0)))",
            "((0 1) (3 4) 5)",
        ),
        ("(let ((g (slice (generator 1) :from 3 :to 5))) (list (call g 'x) (call g 'x)))", "(x x)"),
    ]);
}

#[test]
fn slice_takes_a_series_and_positions() {
    for (call, error) in [
        ("(slice '(a) :from -1)", "count below 0: -1"),
        ("(slice '(a) :to -1)", "count below 0: -1"),
        ("(slice (generator (always 0)) :from -1)", "count below 0: -1"),
        ("(slice '(a) :to 1.5)", "not an integer: 1.5"),
        ("(slice (generator (always 0)) :to true)", "not an integer: true"),
        ("(slice 'a)", "not a list, a vector, a table, a string, an integer or a generator: a"),
        ("(slice '(a) 1)", "not a keyword: 1"),
        ("(slice)", "wrong number of arguments: slice"),
    ] {
        assert_eq!(load(&format!("(list\n  {call})")), format!("2:3: {error}"));
    }
}

#[test]
fn cycle_goes_around_a_list_or_a_string() {
    each(&[
        ("(list (cycle '(a b c d) :from 1) (cycle '(a b c d) :from -1) (cycle '(a b)))", "((b c d a) (d a b c) (a b))"),
        (
            "(list (cycle '(a b c) :to 7) (cycle '(a b c d) :from 3 :to 6) (cycle '(a b c d) :from -1 :to 2))",
            "((a b c a b c a) (d a b) (d a b))",
        ),
        ("(list (cycle '(a b c) :from -7 :to -4) (cycle '(a b c) :from 10 :to 12))", "((c a b) (b c))"),
        ("(list (cycle \"elf\" :from 1) (cycle \"élan\" :from -2 :to 5))", "(\"lfe\" \"anélané\")"),
        ("(list (cycle '(a b) :from 2 :to 2) (cycle '(a b) :from 2 :to 1) (cycle \"ab\" :to 0))", "(() () \"\")"),
        ("(list (cycle () :to 9223372036854775807) (cycle \"\" :from 3) (cycle ()))", "(() \"\" ())"),
        ("(cycle '(a b) :from 9223372036854775807)", "(b a)"),
        (&format!("(length (cycle '(a b c) :to {LONG}))"), &digits(LONG)),
    ]);
}

#[test]
fn cycle_takes_a_list_or_a_string_and_positions() {
    for (call, error) in [
        ("(cycle {a 1} :to 3)", "not a list, a vector or a string: {a 1}"),
        ("(cycle 5)", "not a list, a vector or a string: 5"),
        ("(cycle '(a) :from 1.5)", "not an integer: 1.5"),
        ("(cycle '(a) :to 'b)", "not an integer: b"),
        ("(cycle)", "wrong number of arguments: cycle"),
    ] {
        assert_eq!(load(&format!("(list\n  {call})")), format!("2:3: {error}"));
    }
}

#[test]
fn take_gives_the_first_items_or_the_last() {
    each(&[
        (
            "(list (take '(a b c) 2) (take '(a b c) -2) (take '(a b c) 0) (take '(a b c) 9) (take '(a b c) -9))",
            "((a b) (b c) () (a b c) (a b c))",
        ),
        (
            "(list (take \"élan\" 2) (take \"élan\" -2) (take \"élan\" 9) (take \"\" 2))",
            "(\"él\" \"an\" \"élan\" \"\")",
        ),
        (
            "(list (take {a 1 b 2 c 3} 2) (take {a 1 b 2 c 3} -1) (take {a 1} 0) (take {a 1} 9))",
            "({a 1 b 2} {c 3} {} {a 1})",
        ),
        ("(list (take 5 2) (take 5 -2) (take -3 -2) (take () 3) (take () -3))", "((0 1) (3 4) () () ())"),
        (
            "(let ((l '(1 2 3)) (n -9223372036854775808)) (list (take l n) (take l 9223372036854775807)))",
            "((1 2 3) (1 2 3))",
        ),
    ]);
}

#[test]
fn take_of_a_generator_is_a_generator() {
    each(&[
        (
            "(list (generator? (take (generator (always 0)) 2)) (collect (take (generator (always 0)) 2)) (collect (take (generator 3) 9)))",
            "(true (0 0) (0 1 2))",
        ),
        (
            "(list (generator? (take (generator 5) -2)) (collect (take (generator 5) -2)) (collect (take (generator 2) -9)))",
            "(true (3 4) (0 1))",
        ),
        ("(let ((g (generator 9)) (first (collect (take g 3)))) (list first (call g 'x)))", "((0 1 2) 3)"),
        ("(let ((g (take (generator 1) -1))) (list (call g 'x) (call g 'x) (call g 'x)))", "(0 x x)"),
    ]);
}

#[test]
fn drop_gives_the_items_after_the_first_or_before_the_last() {
    each(&[
        (
            "(list (drop '(a b c) 1) (drop '(a b c) -1) (drop '(a b c) 0) (drop '(a b c) 9) (drop '(a b c) -9))",
            "((b c) (a b) (a b c) () ())",
        ),
        ("(list (drop \"élan\" 1) (drop \"élan\" -1) (drop \"élan\" 9) (drop \"\" 2))", "(\"lan\" \"éla\" \"\" \"\")"),
        (
            "(list (drop {a 1 b 2 c 3} 2) (drop {a 1 b 2 c 3} -1) (drop {a 1} 0) (drop {a 1} 9))",
            "({c 3} {a 1 b 2} {a 1} {})",
        ),
        ("(list (drop 5 2) (drop 5 -2) (drop () 3) (drop () -3))", "((2 3 4) (0 1 2) () ())"),
        ("(let ((l '(1 2 3)) (n -9223372036854775808)) (list (drop l n) (drop l 9223372036854775807)))", "(() ())"),
    ]);
}

#[test]
fn drop_of_a_generator_is_a_generator() {
    each(&[
        (
            "(list (generator? (drop (generator 5) 2)) (collect (drop (generator 5) 2)) (collect (drop (generator 2) 9)))",
            "(true (2 3 4) ())",
        ),
        (
            "(list (collect (drop (generator 5) -2)) (collect (drop (generator 5) -1)) (collect (drop (generator 2) -2)))",
            "((0 1 2) (0 1 2 3) ())",
        ),
        (
            "(list (collect (drop (generator 2) -9)) (collect (drop (generator 2) 0)) (collect (take (drop (generator (always 0)) -3) 2)))",
            "(() (0 1) (0 0))",
        ),
        ("(let ((g (drop (generator 2) -1))) (list (call g 'x) (call g 'x) (call g 'x)))", "(0 x x)"),
        ("(collect (drop (generator 2) -9223372036854775808))", "()"),
    ]);
}

#[test]
fn drop_of_a_generator_asks_its_source_again_after_it_ended() {
    assert_eq!(
        load(
            "(let ((asked 0) (g (drop (generator (fn (end) (set asked (+ asked 1)) (if (= asked 1) end asked))) 1))) (list (call g 'x) (call g 'x) asked))"
        ),
        "(x 3 3)"
    );
}

#[test]
fn take_and_drop_split_a_series_between_them() {
    for series in ["'(a b c)", "()", "\"abc\"", "{a 1 b 2}", "4"] {
        for count in ["0", "1", "2", "3", "9"] {
            let pieces = format!("(append (collect (take {series} {count})) (collect (drop {series} {count}))...)");
            assert_eq!(load(&format!("(= {pieces} (collect {series}))")), "true", "{pieces}");
            let pieces = format!("(append (collect (drop {series} -{count})) (collect (take {series} -{count}))...)");
            assert_eq!(load(&format!("(= {pieces} (collect {series}))")), "true", "{pieces}");
        }
    }
}

#[test]
fn take_and_drop_take_a_series_and_a_count() {
    for (call, error) in [
        ("(drop '(a) 1.5)", "not an integer: 1.5"),
        ("(drop (generator (always 0)) 'a)", "not an integer: a"),
        ("(drop 'a 1)", "not a list, a vector, a table, a string, an integer or a generator: a"),
        ("(drop 'a -1)", "not a list, a vector, a table, a string, an integer or a generator: a"),
        ("(take '(a) 1.5)", "not an integer: 1.5"),
        ("(take (generator (always 0)) 'a)", "not an integer: a"),
        ("(take 'a 1)", "not a list, a vector, a table, a string, an integer or a generator: a"),
        ("(take 'a -1)", "not a list, a vector, a table, a string, an integer or a generator: a"),
        ("(take '(a))", "wrong number of arguments: take"),
    ] {
        assert_eq!(load(&format!("(list\n  {call})")), format!("2:3: {error}"));
    }
}

#[test]
fn take_and_drop_while_split_before_the_first_not_accepted() {
    each(&[
        ("(list (take-while 'even? '(2 4 5 6)) (drop-while 'even? '(2 4 5 6)))", "((2 4) (5 6))"),
        (
            "(list (take-while 'even? '(2 4)) (drop-while 'even? '(2 4)) (take-while 'even? '(1 2)) (drop-while 'even? '(1 2)))",
            "((2 4) () () (1 2))",
        ),
        (
            "(list (take-while (fn ((_ v)) (< v 2)) {a 1 b 2 c 0}) (drop-while (fn ((_ v)) (< v 2)) {a 1 b 2 c 0}))",
            "({a 1} {b 2 c 0})",
        ),
        (
            "(let ((e? (fn (c) (not (= c \" \"))))) (list (take-while e? \"elf king\") (drop-while e? \"elf king\")))",
            "(\"elf\" \" king\")",
        ),
        ("(list (take-while 'zero? 3) (drop-while 'zero? 3) (take-while 'zero? ()))", "((0) (1 2) ())"),
    ]);
}

#[test]
fn take_and_drop_until_split_after_the_first_accepted() {
    each(&[
        ("(list (take-until 'odd? '(2 4 5 6)) (drop-until 'odd? '(2 4 5 6)))", "((2 4 5) (6))"),
        (
            "(list (take-until 'odd? '(2 4)) (drop-until 'odd? '(2 4)) (take-until 'odd? '(1 2)) (drop-until 'odd? '(1 2)))",
            "((2 4) () (1) (2))",
        ),
        (
            "(list (take-until (fn ((_ v)) (> v 1)) {a 1 b 2 c 0}) (drop-until (fn ((_ v)) (> v 1)) {a 1 b 2 c 0}))",
            "({a 1 b 2} {c 0})",
        ),
        (
            "(let ((s? (fn (c) (= c \" \")))) (list (take-until s? \"elf king\") (drop-until s? \"elf king\")))",
            "(\"elf \" \"king\")",
        ),
    ]);
}

#[test]
fn while_and_until_of_a_generator_are_generators() {
    each(&[
        (
            "(map 'generator? (list (take-while 'even? (generator (always 0))) (drop-while 'even? (generator (always 1))) (take-until 'odd? (generator (always 0))) (drop-until 'odd? (generator (always 1)))))",
            "(true true true true)",
        ),
        (
            "(let ((g '(0 2 3 4))) (list (collect (take-while 'even? (generator g))) (collect (drop-while 'even? (generator g)))))",
            "((0 2) (3 4))",
        ),
        (
            "(let ((g '(0 2 3 4))) (list (collect (take-until 'odd? (generator g))) (collect (drop-until 'odd? (generator g)))))",
            "((0 2 3) (4))",
        ),
        (
            "(let ((g '(0 2))) (list (collect (take-while 'even? (generator g))) (collect (drop-while 'even? (generator g))) (collect (take-until 'odd? (generator g))) (collect (drop-until 'odd? (generator g)))))",
            "((0 2) () (0 2) ())",
        ),
        ("(collect (take-until (fn (n) (= n 3)) (generator 1000000000)))", "(0 1 2 3)"),
        (
            "(let ((g (generator 9)) (w (take-while (fn (n) (< n 2)) g))) (list (collect w) (call w 'x) (call g 'x)))",
            "((0 1) x 3)",
        ),
        (
            "(let ((g (drop-while 'even? (generator '(0 1 2))))) (list (call g 'x) (call g 'x) (call g 'x) (call g 'x)))",
            "(1 2 x x)",
        ),
    ]);
}

#[test]
fn while_and_until_of_anything_else_is_an_error() {
    for name in ["take-while", "drop-while", "take-until", "drop-until"] {
        let error = "not a list, a vector, a table, a string, an integer or a generator: a";
        assert_eq!(load(&format!("(list\n  ({name} 'even? 'a))")), format!("2:3: {error}"));
        assert_eq!(load(&format!("({name} 'even?)")), format!("1:1: wrong number of arguments: {name}"));
    }
}

#[test]
fn cut_gives_a_series_in_two_parts() {
    each(&[
        ("(list (cut '(a b c)) (cut '(a b)) (cut '(a)) (cut ()))", "(((a b) (c)) ((a) (b)) ((a) ()) (() ()))"),
        (
            "(list (cut \"élan\") (cut \"elfking\" :at 3) (cut \"\"))",
            "((\"él\" \"an\") (\"elf\" \"king\") (\"\" \"\"))",
        ),
        (
            "(list (cut {a 1 b 2 c 3}) (cut {a 1 b 2} :at 1) (cut 5) (cut {}))",
            "(({a 1 b 2} {c 3}) ({a 1} {b 2}) ((0 1 2) (3 4)) ({} {}))",
        ),
        (
            "(list (cut '(a b c) :at 0) (cut '(a b c) :at 9) (cut '(a b c) :at -1) (cut '(a b c) :at -9))",
            "((() (a b c)) ((a b c) ()) ((a b) (c)) (() (a b c)))",
        ),
    ]);
}

#[test]
fn cut_of_a_generator_is_two_generators() {
    each(&[
        (
            "(list (map 'generator? (cut (generator 5) :at 2)) (map 'collect (cut (generator 5) :at 2)) (map 'collect (cut (generator 5))))",
            "((true true) ((0 1) (2 3 4)) ((0 1 2) (3 4)))",
        ),
        ("(let (((a b) (cut (generator 5) :at 2))) (list (collect b) (collect a) (collect b)))", "((2 3 4) (0 1) ())"),
        (
            "(let (((a b) (cut (generator 1000000000) :at 2))) (list (call a 'x) (call b 'x) (call a 'x) (call a 'x) (call b 'x)))",
            "(0 2 1 x 3)",
        ),
        (
            "(let (((a b) (cut (generator 1) :at 2))) (list (call b 'x) (call a 'x) (call a 'x) (call b 'x)))",
            "(x 0 x x)",
        ),
        (
            "(list (map 'collect (cut (generator 3) :at 0)) (map 'collect (cut (generator 3) :at -1)) (map 'collect (cut (generator 0))))",
            "((() (0 1 2)) ((0 1) (2)) (() ()))",
        ),
        (
            "(let ((n 0) ((a b) (cut (map (fn (x) (set n (+ n 1)) x) (generator 5)) :at 2))) (list n (call a 'x) n))",
            "(0 0 1)",
        ),
    ]);
}

#[test]
fn cut_takes_a_series_and_a_position() {
    for (call, error) in [
        ("(cut '(a) :at 1.5)", "not an integer: 1.5"),
        ("(cut (generator (always 0)) :at 'a)", "not an integer: a"),
        ("(cut 'a)", "not a list, a vector, a table, a string, an integer or a generator: a"),
        ("(cut '(a) 1)", "not a keyword: 1"),
        ("(cut)", "wrong number of arguments: cut"),
    ] {
        assert_eq!(load(&format!("(list\n  {call})")), format!("2:3: {error}"));
    }
}

#[test]
fn mismatch_gives_the_first_position_where_items_differ() {
    each(&[
        ("(list (mismatch '(a b c) '(a x c)) (mismatch '(a) '(b)) (mismatch '(1 2) '(1.0 2.5)))", "(1 0 1)"),
        (
            "(list (mismatch '(a b) '(a b)) (mismatch () ()) (mismatch \"\" ()) (mismatch 0 -1))",
            "(false false false false)",
        ),
        ("(list (mismatch \"elf\" \"elfking\") (mismatch '(1 2 3) '(1 2)) (mismatch () '(1)))", "(3 2 0)"),
        ("(list (mismatch \"élan\" \"élfe\") (mismatch \"a\" \"A\") (mismatch '(\"a\" \"b\") \"ab\"))", "(2 0 false)"),
        ("(list (mismatch 3 '(0 1 2)) (mismatch 3 5) (mismatch '((1 {a 1 b 2}) 3) '((1 {b 2 a 1}) 4)))", "(false 3 1)"),
        (&format!("(mismatch {LONG} (append (range 0 {LONG}) 0))"), &digits(LONG)),
    ]);
}

#[test]
fn mismatch_reads_a_generator_until_it_differs() {
    each(&[
        (
            "(list (mismatch (generator 9) '(0 1 5)) (mismatch \"ab\" (generator \"ab\")) (mismatch (generator 2) (generator 3)))",
            "(2 false 2)",
        ),
        (
            "(list (mismatch (generator 0) ()) (mismatch (generator (always 1)) '(1 1)) (mismatch '(a a b) (generator (always 'a))))",
            "(false 2 2)",
        ),
        ("(let ((g (generator '(a b c d)))) (list (mismatch g '(a x)) (collect g)))", "(1 (c d))"),
        ("(mismatch (generator (fn (end) end)) (generator (fn (end) end)))", "false"),
    ]);
}

#[test]
fn mismatch_takes_two_series_in_order() {
    for (call, error) in [
        ("(mismatch {a 1} {a 1})", "not a list, a vector, a string, an integer or a generator: {a 1}"),
        ("(mismatch '(1) {a 1})", "not a list, a vector, a string, an integer or a generator: {a 1}"),
        ("(mismatch (generator 1) {a 1})", "not a list, a vector, a string, an integer or a generator: {a 1}"),
        ("(mismatch 'a (generator 1))", "not a list, a vector, a string, an integer or a generator: a"),
        ("(mismatch 1.5 '(1))", "not a list, a vector, a string, an integer or a generator: 1.5"),
        ("(mismatch '(1))", "wrong number of arguments: mismatch"),
        ("(mismatch '(1) '(1) '(1))", "wrong number of arguments: mismatch"),
    ] {
        assert_eq!(load(&format!("(list\n  {call})")), format!("2:3: {error}"), "{call}");
    }
}

#[test]
fn search_gives_the_first_position_of_a_part() {
    each(&[
        ("(list (search \"elf-king\" \"king\") (search \"elf\" \"orc\") (search \"élf élf\" \"lf\"))", "(4 false 1)"),
        ("(list (search '(1 2 3 4) '(3 4)) (search '(1 (3 4)) '(3 4)) (search '(1 (3 4)) '((3 4))))", "(2 false 1)"),
        ("(list (search '(1 1 2) '(1 2)) (search \"aabaabaac\" \"aabaac\") (search '(1 2) '(1 2 3)))", "(1 3 false)"),
        ("(list (search \"elf\" \"\") (search () ()) (search () '(1)) (search '(1 2) '(1 2)))", "(0 0 false 0)"),
        ("(list (search \"abc\" '(\"b\" \"c\")) (search 5 '(2 3)) (search '(x 0 1 y) 2))", "(1 2 1)"),
        (
            "(list (search '(1 2.5) '(2)) (search '({a 1 b 2} 3) '({b 2 a 1})) (search 9223372036854775807 '(3 4.0)))",
            "(false 0 3)",
        ),
        (&format!("(search (range 0 {LONG}) '({LONG}))"), &digits(LONG)),
    ]);
}

#[test]
fn search_reads_a_generator_until_the_parts_end() {
    each(&[
        ("(list (search (generator 1000000000) '(3 4)) (search (generator \"elf-king\") \"king\"))", "(3 4)"),
        ("(list (search (generator '(1 1 2)) '(1 2)) (search (generator \"aabaabaac\") \"aabaac\"))", "(1 3)"),
        (
            "(list (search (generator 3) '(3)) (search (generator ()) '(1)) (search (generator (always 1)) ()))",
            "(false false 0)",
        ),
        ("(let ((g (generator '(a b c d e)))) (list (search g '(b c)) (collect g)))", "(1 (d e))"),
        ("(list (search '(1 2 3) (generator '(2 3))) (search (generator 5) (generator '(3 4))))", "(1 3)"),
    ]);
}

#[test]
fn search_takes_two_series_in_order() {
    for (call, error) in [
        ("(search {a 1} '(1))", "not a list, a vector, a string, an integer or a generator: {a 1}"),
        ("(search '(1) {a 1})", "not a list, a vector, a string, an integer or a generator: {a 1}"),
        ("(search (generator 1) {a 1})", "not a list, a vector, a string, an integer or a generator: {a 1}"),
        ("(search (generator 1) 'a)", "not a list, a vector, a string, an integer or a generator: a"),
        ("(search \"elf\" 'elf)", "not a list, a vector, a string, an integer or a generator: elf"),
        ("(search '(1))", "wrong number of arguments: search"),
        ("(search '(1) '(1) 2)", "wrong number of arguments: search"),
    ] {
        assert_eq!(load(&format!("(list\n  {call})")), format!("2:3: {error}"), "{call}");
    }
}

#[test]
fn replace_puts_items_in_every_place_of_a_part() {
    each(&[
        (
            "(list (replace \"elf-king-dom\" \"-\" \" \") (replace \"élf élf\" \"élf\" \"orc\") (replace \"elf\" \"z\" \"-\"))",
            "(\"elf king dom\" \"orc orc\" \"elf\")",
        ),
        (
            "(list (replace '(a b a) '(a) '(x y)) (replace '(1 2 3 4) '(2 3) ()) (replace '((1) 1) '((1)) '(2)))",
            "((x y b x y) (1 4) (2 1))",
        ),
        (
            "(list (replace \"aaaaa\" \"aa\" \"b\") (replace '(a a a) '(a a) '(b)) (replace \"aa\" \"a\" \"aa\"))",
            "(\"bba\" (b a) \"aaaa\")",
        ),
        (
            "(list (replace () '(a) '(b)) (replace \"\" \"a\" \"b\") (replace '(a) '(a b) '(c)) (replace '(a b) '(a b) ()))",
            "(() \"\" (a) ())",
        ),
        (
            "(list (replace 5 '(2 3) '(x)) (replace '(0 1 x) 2 \"ab\") (replace '(1.0 2) '(1) '(a)))",
            "((0 1 x 4) (\"a\" \"b\" x) (a 2))",
        ),
        ("(list (replace \"a-b\" '(\"-\") '(1 :k)) (replace \"elf\" \"l\" (generator '(x y))))", "(\"a1kb\" \"exyf\")"),
        ("(let ((l '(a b))) (list (replace l '(b) '(c)) l))", "((a c) (a b))"),
        (&format!("(length (replace (range 1 {LONG}) '(5 6) '(x)))"), &digits(LONG - 1)),
    ]);
}

#[test]
fn replace_of_a_generator_is_a_generator() {
    each(&[
        (
            "(let ((g (replace (generator 1000000000) '(1 2) '(a b c)))) (list (generator? g) (collect (take g 7))))",
            "(true (0 a b c 3 4 5))",
        ),
        (
            "(list (collect (replace (generator '(1 1 2)) '(1 2) '(x))) (collect (replace (generator \"aaaaa\") \"aa\" \"b\")))",
            "((1 x) (\"b\" \"b\" \"a\"))",
        ),
        (
            "(list (collect (replace (generator '(1 2 1 2)) '(1 2) ())) (collect (replace (generator ()) '(1) '(2))))",
            "(() ())",
        ),
        (
            "(let ((n 0) (g (replace (map (fn (x) (set n (+ n 1)) x) (generator 9)) '(7 8) '(x)))) (list n (call g 'e) n))",
            "(0 0 2)",
        ),
        (
            "(let ((g (replace (generator '(a b)) '(b c) '(x)))) (list (call g 'e) (call g 'e) (call g 'e) (call g 'f)))",
            "(a b e f)",
        ),
    ]);
}

#[test]
fn replace_takes_three_series_in_order_and_something_to_replace() {
    for series in ["'(1)", "(generator 1)"] {
        for (call, error) in [
            ("(replace {} {a 1} '(1))", "not a list, a vector, a string, an integer or a generator: {a 1}"),
            ("(replace {} '(1) 'a)", "not a list, a vector, a string, an integer or a generator: a"),
            ("(replace {} () '(1))", "nothing to replace: ()"),
            ("(replace {} \"\" \"a\")", "nothing to replace: \"\""),
            ("(replace {} '(1))", "wrong number of arguments: replace"),
        ] {
            let call = call.replacen("{}", series, 1);
            assert_eq!(load(&format!("(list\n  {call})")), format!("2:3: {error}"), "{call}");
        }
    }
    each(&[("(replace {a 1} '(1) '(2))", "1:1: not a list, a vector, a string, an integer or a generator: {a 1}")]);
}

#[test]
fn starts_with_and_ends_with_tell_a_part_at_either_end() {
    for (series, part, starts, ends) in [
        ("\"elf-king\"", "\"elf\"", true, false),
        ("\"elf-king\"", "\"king\"", false, true),
        ("\"élf\"", "\"élf\"", true, true),
        ("\"elf\"", "\"elf-king\"", false, false),
        ("\"elf\"", "\"\"", true, true),
        ("\"\"", "\"\"", true, true),
        ("\"\"", "\"a\"", false, false),
        ("'(1 2 3)", "'(1 2)", true, false),
        ("'(1 2 3)", "'(2 3.0)", false, true),
        ("'((1 2) 3)", "'(1 2)", false, false),
        ("()", "()", true, true),
        ("5", "2", true, false),
        ("\"abc\"", "'(\"b\" \"c\")", false, true),
        ("(generator '(1 2 3))", "'(1 2)", true, false),
        ("(generator '(1 2 3))", "'(3)", false, true),
        ("(generator ())", "'(3)", false, false),
        ("'(1 2 3)", "(generator '(2 3))", false, true),
        ("(generator 3)", "(generator 3)", true, true),
    ] {
        let form = format!("(list (starts-with? {series} {part}) (ends-with? {series} {part}))");
        assert_eq!(load(&form), format!("({starts} {ends})"), "{form}");
    }
    each(&[("(let ((g (generator '(a b c d)))) (list (starts-with? g '(a b)) (collect g)))", "(true (c d))")]);
}

#[test]
fn starts_with_and_ends_with_take_two_series_in_order() {
    for name in ["starts-with?", "ends-with?"] {
        for (arguments, error) in [
            ("{a 1} '((a 1))", "not a list, a vector, a string, an integer or a generator: {a 1}"),
            ("'((a 1)) {a 1}", "not a list, a vector, a string, an integer or a generator: {a 1}"),
            ("\"elf\" 'e", "not a list, a vector, a string, an integer or a generator: e"),
        ] {
            assert_eq!(load(&format!("(list\n  ({name} {arguments}))")), format!("2:3: {error}"));
        }
        assert_eq!(load(&format!("({name} \"elf\")")), format!("1:1: wrong number of arguments: {name}"));
    }
}
