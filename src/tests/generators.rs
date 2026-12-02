use std::rc::Rc;

use super::{DEPTH_LIMIT, LONG, digits, interpreter, load};
use crate::Value;

const COUNTER: &str = "(fn counter (last) (let ((n 0)) (generator (fn (end) (if (< n last) (set n (+ n 1)) end)))))";

fn counted(form: &str) -> String {
    load(&format!("{COUNTER}\n{form}"))
}

fn each(cases: &[(&str, &str)]) {
    for (form, shown) in cases {
        assert_eq!(counted(form), *shown, "{form}");
    }
}

#[test]
fn for_goes_over_what_a_generator_gives() {
    each(&[
        ("(let ((l ())) (for (x (counter 3)) (set l (cons x l))) l)", "(3 2 1)"),
        ("(let ((l ())) (for (x (counter 0)) (set l (cons x l))) l)", "()"),
        ("(for (x (counter 3)) x)", "()"),
        ("(let ((l ())) (for ((a b) (map (fn (n) (list n (* n n))) (counter 3))) (set l (cons b l))) l)", "(9 4 1)"),
        ("(let ((fs ())) (for (x (counter 3)) (set fs (cons (fn () x) fs))) (map 'call fs))", "(3 2 1)"),
    ]);
}

#[test]
fn a_generator_is_asked_only_for_what_is_used() {
    each(&[
        ("(block out (for (x (counter 100)) (if (> x 5) (return out x) ())))", "6"),
        ("(let ((g (counter 9))) (list (find 'even? g) (find 'even? g) (collect g)))", "(2 4 (5 6 7 8 9))"),
        ("(let ((n 0) (g (map (fn (x) (set n (+ n x)) x) (counter 3)))) (list n (collect g) n))", "(0 (1 2 3) 6)"),
        ("(let ((g (counter 3))) (list (collect g) (collect g)))", "((1 2 3) ())"),
    ]);
}

#[test]
fn nothing_a_generator_gives_is_taken_for_its_end() {
    each(&[
        ("(let ((n 0)) (collect (generator (fn (end) (if (< n 2) (begin (set n (+ n 1)) 'end) end)))))", "(end end)"),
        (
            "(let ((n 0) (kept ())) (let ((g (generator (fn (end) (set n (+ n 1)) (if (= n 1) (set kept end) (= n 2) kept end))))) (list (collect g) (length (collect g)))))",
            "(() 1)",
        ),
        (
            "(let ((n 0)) (collect (generator (fn (end) (set n (+ n 1)) (if (= n 1) () (= n 2) false end)))))",
            "(() false)",
        ),
    ]);
}

#[test]
fn what_goes_over_a_series_goes_over_a_generator() {
    each(&[
        ("(list (count 'even? (counter 5)) (any? 'even? (counter 3)) (every? 'even? (counter 3)))", "(2 true false)"),
        ("(list (find 'even? (counter 3)) (find 'even? (counter 1)))", "(2 false)"),
        ("(join (counter 3) :separator \"-\")", "\"1-2-3\""),
    ]);
}

#[test]
fn map_filter_and_remove_of_a_generator_are_generators() {
    each(&[
        (
            "(list (generator? (map 'abs (counter 3))) (generator? (filter 'even? (counter 3))) (generator? (remove 'even? (counter 3))))",
            "(true true true)",
        ),
        ("(collect (map (fn (x) (* x x)) (counter 3)))", "(1 4 9)"),
        ("(list (collect (filter 'even? (counter 5))) (collect (remove 'even? (counter 5))))", "((2 4) (1 3 5))"),
        ("(collect (map 'abs (filter 'odd? (map (fn (x) (- x 3)) (counter 5)))))", "(1 1)"),
        ("(collect (filter 'even? (counter 1)))", "()"),
        ("(find 'zero? (map (fn (x) (- x 4)) (counter 1000000000)))", "0"),
    ]);
}

#[test]
fn zip_is_a_generator_when_its_first_is_one() {
    each(&[
        (
            "(map 'generator? (list (zip (counter 3) '(a)) (zip '(a b) (counter 3)) (zip \"ab\" (counter 3)) (zip {a 1} (counter 3))))",
            "(true false false false)",
        ),
        ("(zip '(a b) (counter 1000000000))", "((a 1) (b 2))"),
        (
            "(list (zip '(a b) (generator (always 0))) (zip \"ab\" (counter 9)) (zip 2 (counter 9)))",
            "(((a 0) (b 0)) ((\"a\" 1) (\"b\" 2)) ((0 1) (1 2)))",
        ),
        ("(collect (zip (counter 2) {a 1 b 2 c 3} 9 \"ab\"))", "((1 (a 1) 9 \"ab\") (2 (b 2) 9 \"ab\"))"),
        (
            "(list (collect (zip (counter 2))) (collect (zip (counter 0) '(a))) (zip () (counter 1)))",
            "(((1) (2)) () ())",
        ),
    ]);
}

#[test]
fn for_goes_over_a_zip_of_generators() {
    each(&[
        (
            "(let ((l ())) (for ((a b) (zip '(a b) (counter 1000000000))) (set l (cons (list a b) l))) l)",
            "((b 2) (a 1))",
        ),
        (
            "(let ((l ())) (for (row (zip (counter 2) (counter 9) '(x y z))) (set l (cons row l))) l)",
            "((2 2 y) (1 1 x))",
        ),
        (
            "(let ((l ())) (for ((a b c) (zip (counter 5) (range 1 2) (counter 9))) (set l (cons (+ a b c) l))) l)",
            "(6 3)",
        ),
        ("(let ((l ())) (for ((a (b c)) (zip (counter 5) {x 1})) (set l (cons (list a b c) l))) l)", "((1 x 1))"),
        ("(let ((l ())) (for ((a b) (zip (counter 0) (counter 3))) (set l (cons a l))) l)", "()"),
        ("(list 1 (for ((a b) (zip (counter 3) (counter 1))) a) 2)", "(1 () 2)"),
        ("(let ((l ())) (for ((a b) (zip (counter 2) 'x)) (set l (cons (list a b) l))) l)", "((2 x) (1 x))"),
    ]);
}

#[test]
fn generator_makes_one_of_any_series() {
    each(&[
        ("(list (collect (generator '(1 2))) (collect (generator ())))", "((1 2) ())"),
        ("(list (collect (generator 3)) (collect (generator 0)) (collect (generator -1)))", "((0 1 2) () ())"),
        ("(collect (generator {a 1 b 2}))", "((a 1) (b 2))"),
        ("(collect (generator (counter 2)))", "(1 2)"),
        ("(let ((g (generator '(a b)))) (list (call g 0) (call g 0) (call g 0) (call g 0)))", "(a b 0 0)"),
        ("(list\n  (generator 'a))", "3:3: not of type :series: a"),
        ("(generator 1.5)", "2:1: not of type :series: 1.5"),
    ]);
}

#[test]
fn collect_gives_a_list_of_a_series_items() {
    each(&[
        ("(list (collect '(1 2)) (collect 3) (collect {a 1}) (collect (counter 2)))", "((1 2) (0 1 2) ((a 1)) (1 2))"),
        ("(list\n  (collect 'a))", "3:3: not of type :series: a"),
    ]);
}

#[test]
fn collect_makes_a_vector_or_a_table_as_its_as_says() {
    each(&[
        (
            "(list (collect (counter 3) :as ()) (collect (counter 3) :as [:uint8]) (collect 3 :as [:float64]))",
            "((1 2 3) [:uint8 1 2 3] [0.0 1.0 2.0])",
        ),
        ("(collect (zip '(a b a) (counter 3)) :as {})", "{a 3 b 2}"),
        (
            "(let ((v [:uint8 1 2]) (t {a 1})) (list (collect v :as [:uint8]) (collect v :as [:int64]) (collect t :as {})))",
            "([:uint8 1 2] [1 2] {a 1})",
        ),
        ("(record px (r :uint8)) (collect (list (px :r 1) (px :r 2)) :as ['#px])", "[#user/px #[:r 1] #[:r 2]]"),
        ("(length (collect (take (generator (always 0)) 20000) :as [:uint8]))", "20_000"),
    ]);
}

#[test]
fn collect_refuses_an_as_that_is_not_empty_or_of_another_kind() {
    each(&[
        ("(collect '(1 2) :as [1 2])", "2:1: not empty: [1 2]"),
        ("(collect '(1 2) :as '(0))", "2:1: not empty: (0)"),
        ("(collect '(1 2) :as {a 1})", "2:1: not empty: {a 1}"),
        ("(collect '(1 2) :as \"\")", "2:1: not of type :sequence or :table: \"\""),
        ("(collect '(1 300) :as [:uint8])", "2:1: out of range for uint8: 300"),
        ("(collect '((a 1) b) :as {})", "2:1: does not match its pattern: b"),
    ]);
}

#[test]
fn a_generator_of_a_series_steps_through_it_and_every_reader_shares_its_place() {
    each(&[
        (
            "(list (collect (generator \"h\u{e9}llo\")) (collect (generator {a 1 b 2})) (collect (generator 3)) (collect (generator ())))",
            "((\"h\" \"\u{e9}\" \"l\" \"l\" \"o\") ((a 1) (b 2)) (0 1 2) ())",
        ),
        (
            "(let ((g (generator [:uint8 1 2 3 4 5]))) (list (next g) (call g 'end) (collect (take g 1)) (let ((seen ())) (for (x g) (set seen (cons x seen))) seen) (call g 'end)))",
            "(1 2 (3) (5 4) end)",
        ),
        ("(let ((g (generator '(1 2 3)))) (list (collect (zip '(a b) g)) (next g)))", "(((a 1) (b 2)) 3)"),
        ("(let ((g (generator (pow 2 70)))) (list (next g) (next g)))", "(0 1)"),
        ("(let ((g (generator '(1)))) (list g (next g)))", "(#[generator in #/generator] 1)"),
        ("(call (generator '(1 2)))", "2:1: wrong number of arguments: fn"),
        ("(let ((g (generator '(1 2)))) (call g 1 2))", "2:31: wrong number of arguments: fn"),
        ("(length (collect (generator (collect 30000))))", "30_000"),
    ]);
}

#[test]
fn a_cycle_through_a_generator_of_a_series_is_freed_when_its_call_returns() {
    let mut interpreter = interpreter();
    let Ok(Value::Function(held)) = interpreter.load("(const held (fn () 1)) held") else { panic!("a function") };
    interpreter.load("(let ((kept held) (a 1)) (set a (generator (list (fn () a) kept))) 1)").unwrap();
    assert_eq!(Rc::strong_count(&held), 2);
}

#[test]
fn generators_wrap_one_another() {
    let partitioned = "(fn partitioned (n next)
        (generator (fn (end)
          (let ((part ()) (left n) (x ()))
            (while (> left 0)
              (set x (call next end))
              (if (= x end) (set left 0) (set part (cons x part) left (- left 1))))
            (if (empty? part) end part)))))";
    assert_eq!(
        counted(&format!("{partitioned} (collect (partitioned 4 (counter 10)))")),
        "((4 3 2 1) (8 7 6 5) (10 9))"
    );
}

#[test]
fn a_generators_errors_stand_where_they_are() {
    each(&[
        ("(for (x (generator (fn (end)\n  (first ())))) x)", "3:3: first of ()"),
        ("(for (x (fn () 1)) x)", "2:6: not of type :series: #[function]"),
        ("(generator (fn () 1))", "2:1: not a function of one argument: #[function]"),
        ("(collect (take (cycle (fn (e) 1)) 3))", "2:16: not of type :series: #[function]"),
        ("(zip (fn (e) 1) (counter 2))", "2:1: not of type :series: #[function]"),
        ("(for ((a b) (zip 3 (generator (fn (end) (first ()))))) a)", "2:41: first of ()"),
        ("(collect (map (fn (x) (first x)) (counter 1)))", "2:23: not of type :list: 1"),
    ]);
}

#[test]
fn a_long_generator_is_gone_over_in_one_place() {
    let turns = digits(LONG);
    each(&[
        (&format!("(count 'even? (counter {LONG}))"), &digits(LONG / 2)),
        (&format!("(length (collect (map 'abs (counter {LONG}))))"), &turns),
        (&format!("(let ((n 0)) (for ((a b) (zip (counter {LONG}) (counter {LONG}))) (set n (+ n 1))) n)"), &turns),
    ]);
}

#[test]
fn a_generator_calls_as_deep_as_the_limit_allows() {
    let down = "(fn down (n) (if (= n 1) 1 (+ 1 (down (- n 1)))))";
    let first =
        |deep| counted(&format!("{down} (block b (for (x (generator (fn (end) (down {deep})))) (return b x)))"));
    assert_eq!(first(DEPTH_LIMIT), DEPTH_LIMIT.to_string());
    assert!(first(DEPTH_LIMIT + 1).ends_with(&format!(": recursion deeper than {DEPTH_LIMIT}")));
}

#[test]
fn a_loop_may_be_left_from_inside_its_generator() {
    each(&[
        ("(block out (for (x (generator (fn (end) (return out 'left)))) x))", "left"),
        ("(list 1 (block out (for ((a b) (zip 5 (generator (fn (end) (return out 'left))))) a)) 2)", "(1 left 2)"),
        (
            "(fn f () (for (x (counter 3)) (for (y (counter 2)) (if (= x y) (return f (list x y)) ())))) (list (f) (f))",
            "((1 1) (1 1))",
        ),
    ]);
}

#[test]
fn separate_of_a_generator_is_two_generators() {
    each(&[
        ("(map 'generator? (separate 'even? (counter 3)))", "(true true)"),
        (
            "(let (((evens odds) (separate 'even? (counter 6)))) (list (collect evens) (collect odds)))",
            "((2 4 6) (1 3 5))",
        ),
        (
            "(let (((evens odds) (separate 'even? (counter 6)))) (list (collect odds) (collect evens) (collect odds)))",
            "((1 3 5) (2 4 6) ())",
        ),
        (
            "(let (((evens odds) (separate 'even? (counter 1000000000)))) (list (call evens 0) (call odds 0) (call odds 0) (call evens 0)))",
            "(2 1 3 4)",
        ),
        (
            "(let (((evens odds) (separate 'even? (counter 3)))) (list (call evens ()) (call evens ()) (call odds ()) (call odds ()) (call odds ())))",
            "(2 () 1 3 ())",
        ),
        (
            "(let ((n 0) (both (separate (fn (x) (set n (+ n 1)) true) (counter 5)))) (list n (call (first both) 0) n (map 'length (map 'collect both)) n))",
            "(0 1 1 (4 0) 5)",
        ),
    ]);
}

#[test]
fn collect_takes_no_count_and_gathers_from_an_endless_generator_through_take() {
    each(&[
        ("(collect (take (generator (always 7)) 3))", "(7 7 7)"),
        (
            "(let ((asked 0)) (list (collect (take (generator (fn (end) (set asked (+ asked 1)) asked)) 3)) asked))",
            "((1 2 3) 3)",
        ),
        ("(collect '(a b) :n 1)", "2:1: unknown keyword: :n"),
    ]);
}

#[test]
fn next_gives_a_generators_next_item_until_it_has_none() {
    each(&[
        ("(let ((g (counter 2))) (list (next g) (next g)))", "(1 2)"),
        ("(let ((g (counter 1))) (next g) (next g))", "2:33: no next item: #[generator in #user/counter]"),
        ("(next (generator (fn (end) 'end)))", "end"),
        ("(let ((g (generator '(a)))) (list (next g) (next g)))", "2:44: no next item: #[generator in #/generator]"),
        ("(let ((g (counter 2))) (list (map 'next (list g g)) (call 'next (counter 1))))", "((1 2) 1)"),
    ]);
}

#[test]
fn every_next_passes_one_end_value_so_one_kept_from_an_earlier_next_ends_the_generator() {
    each(&[(
        "(let ((kept false) (g (generator (fn (end) (if kept kept (begin (set kept end) 1)))))) (list (next g) (next g)))",
        "2:103: no next item: #[generator]",
    )]);
}

#[test]
fn a_files_own_next_is_called_in_place_of_cores() {
    each(&[("(fn next (x) (list x)) (list (next 1) (#/next (counter 1)))", "((1) 1)")]);
}

#[test]
fn next_takes_a_generator_alone() {
    each(&[
        ("(next '(1 2))", "2:1: not of type :generator: (1 2)"),
        ("(next (fn (end) 1))", "2:1: not of type :generator: #[function]"),
    ]);
}

#[test]
fn next_leaves_the_count_gensym_names_by_alone() {
    each(&[("(let ((a (gensym)) (x (next (counter 1)))) (list a (gensym)))", "(#:g1 #:g2)")]);
}

#[test]
fn cycle_gives_an_endless_generator_of_a_series_items() {
    each(&[
        ("(list (generator? (cycle '(a))) (collect (take (cycle '(a b c)) 7)))", "(true (a b c a b c a))"),
        ("(collect (take (drop (cycle '(a b c d)) 1) 4))", "(b c d a)"),
        (
            "(list (join (take (cycle \"élan\") 6)) (vector :uint8 (take (cycle [:uint8 1 2]) 3)))",
            "(\"élanél\" [:uint8 1 2 1])",
        ),
        (
            "(list (collect (take (cycle {a 1 b 2}) 3)) (collect (take (cycle 3) 7)))",
            "(((a 1) (b 2) (a 1)) (0 1 2 0 1 2 0))",
        ),
        (&format!("(length (collect (take (cycle '(a b c)) {LONG})))"), &digits(LONG)),
    ]);
}

#[test]
fn cycle_asks_a_generator_until_it_ends_and_goes_around_what_it_gave() {
    let asked = "(let ((asked 0))
  (let ((g (cycle (generator (fn (end) (set asked (+ asked 1)) (if (> asked 2) end asked))))))
    (list (collect (take g 5)) asked)))";
    assert_eq!(load(asked), "((1 2 1 2 1) 3)");
}

#[test]
fn cycle_of_an_empty_series_has_ended() {
    assert_eq!(
        load("(map 'collect (list (cycle ()) (cycle \"\") (cycle 0) (cycle [:uint8]) (cycle (generator 0))))"),
        "(() () () () ())"
    );
}

#[test]
fn cycle_takes_one_series() {
    for (call, error) in [
        ("(cycle 'a)", "not of type :series: a"),
        ("(cycle 1.5)", "not of type :series: 1.5"),
        ("(cycle)", "wrong number of arguments: cycle"),
        ("(cycle '(a) :to 3)", "wrong number of arguments: cycle"),
    ] {
        assert_eq!(load(&format!("(list\n  {call})")), format!("2:3: {error}"), "{call}");
    }
}
