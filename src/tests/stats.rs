use super::loaded_in_turn;

fn stats(text: &str) -> String {
    loaded_in_turn(&["(require (ashly stats))", text])
}

fn each(cases: &[(&str, &str)]) {
    for (text, expected) in cases {
        assert_eq!(stats(text), *expected, "{text}");
    }
}

#[test]
fn mean_is_a_float_summed_with_little_rounding_error() {
    each(&[
        (
            "(list (stats:mean [1 2 3 4]) (stats:mean '(1.5 2.5)) (stats:mean 10) (stats:mean (list 1 0.5)))",
            "(2.5 2.0 4.5 0.75)",
        ),
        ("(stats:mean (collect (take (repeat 0.1) 100000) :as (vector :float64)))", "0.1"),
        ("(stats:mean (list (pow 10 30) (- (pow 10 30)) 3))", "1.0"),
        ("(stats:mean (vector :float32 0.5f 0.25f))", "0.375"),
        ("(stats:mean (take (repeat 2) 3))", "2.0"),
    ]);
}

#[test]
fn median_and_percentile_go_by_rank_between_the_sorted_numbers() {
    each(&[
        (
            "(list (stats:median [1 2 3]) (stats:median '(3 1 2)) (stats:median [1 2 3 4]) (stats:median [5]))",
            "(2 2 2.5 5)",
        ),
        (
            "(list (stats:percentile [1 2 3 4 5] 95) (stats:percentile [10 20 30] 0) (stats:percentile [30 10 20] 100))",
            "(4.8 10 30)",
        ),
        (
            "(list (stats:percentile [10 20 30] 50.0) (stats:percentile [10 20 30] 25) (stats:percentile [1.5 2.5] 50))",
            "(20 15.0 2.0)",
        ),
        ("(stats:median (list 1 2.5 -3))", "1"),
    ]);
}

#[test]
fn variance_and_deviation_are_of_a_sample_unless_sample_is_false() {
    each(&[
        (
            "(list (stats:variance [2 4 4 4 5 5 7 9]) (stats:variance [2 4 4 4 5 5 7 9] :sample false))",
            "(4.571428571428571 4.0)",
        ),
        ("(list (stats:deviation [2 4 4 4 5 5 7 9] :sample false) (stats:variance [5] :sample false))", "(2.0 0.0)"),
        ("(stats:variance (list 1000000000.1 1000000000.2 1000000000.3))", "0.00999999284744509"),
    ]);
}

#[test]
fn stats_refuse_an_empty_series_and_what_is_no_number() {
    each(&[
        ("(stats:mean ())", "1:1: mean of ()"),
        ("(stats:median [])", "1:1: median of []"),
        ("(stats:percentile 0 50)", "1:1: percentile of 0"),
        ("(try (stats:variance ()) (fn (e kind) kind))", ":missing"),
        ("(stats:deviation (list 1 \"a\"))", "1:1: not of type :number: \"a\""),
        ("(stats:mean {:a 1})", "1:1: not of type :number: (:a 1)"),
        ("(stats:percentile [1 2] 101)", "1:1: not from 0 to 100: 101"),
        ("(stats:percentile [1 2] -0.5)", "1:1: not from 0 to 100: -0.5"),
        ("(stats:percentile [1 2] 'a)", "1:1: not of type :number: a"),
        ("(stats:variance [5])", "1:1: a sample of one number: [5]"),
        ("(try (stats:deviation '(5)) (fn (e kind) kind))", ":value"),
    ]);
}
