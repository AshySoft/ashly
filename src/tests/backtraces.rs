use super::{interpreter, traced};

fn backtrace(text: &str) -> String {
    traced(interpreter().load(text))
}

#[test]
fn each_frame_names_its_function_and_where_it_stood_innermost_first() {
    let text = "(fn inner (x) (first x))\n(fn outer (x) (list (inner x)))\n(list (outer 1))";
    let expected = "1:15: not of type :list: 1\n  in inner at 1:15\n  in outer at 2:21\n  in top level at 3:7";
    assert_eq!(backtrace(text), expected);
}

#[test]
fn a_function_made_by_fn_is_named_by_the_function_it_was_made_in() {
    let text = "(fn g (x)\n  (list (call (fn (y) (first y)) x)))\n(g 1)";
    assert_eq!(
        backtrace(text),
        "2:23: not of type :list: 1\n  in fn in g at 2:23\n  in g at 2:9\n  in top level at 3:1"
    );
    let text = "(list (call (fn (y) (first y)) 2))";
    assert_eq!(backtrace(text), "1:21: not of type :list: 2\n  in fn at 1:21\n  in top level at 1:7");
}

#[test]
fn a_local_function_is_named_by_its_own_name() {
    let text = "(fn g (xs)\n  (flet ((helper (x) (first x)))\n    (list (helper xs))))\n(g 1)";
    let expected = "2:22: not of type :list: 1\n  in helper at 2:22\n  in g at 3:11\n  in top level at 4:1";
    assert_eq!(backtrace(text), expected);
}

#[test]
fn a_frame_reached_by_tail_calls_names_the_last() {
    let text = "(fn inner (x) (first x))\n(fn mid (x) (list (inner x)))\n(fn outer (x) (mid x))\n(list (outer 1))";
    let expected = "1:15: not of type :list: 1\n  in inner at 1:15\n  in mid at 2:19, reached by tail calls, the last at 3:15\n  in top level at 4:7";
    assert_eq!(backtrace(text), expected);
}

#[test]
fn frames_alike_in_a_row_merge_with_their_count() {
    let text = "(fn down (n) (if (= n 0) (first n) (list (down (- n 1)))))\n(list (down 50))";
    let expected = "1:26: not of type :list: 0\n  in down at 1:26\n  in down at 1:42, 50 times\n  in top level at 2:7";
    assert_eq!(backtrace(text), expected);
}

#[test]
fn past_twenty_frames_the_rest_are_counted() {
    let text = "(fn a (n) (list (b n))) (fn b (n) (list (a n))) (a 1)";
    let shown = backtrace(text);
    let lines: Vec<&str> = shown.lines().collect();
    assert_eq!(lines.len(), 22);
    assert_eq!(lines[0], "1:41: recursion deeper than 100");
    assert_eq!(lines[1], "  in b at 1:41");
    assert_eq!(lines[2], "  in a at 1:17");
    assert_eq!(lines[21], "  ... and 81 more");
}

#[test]
fn an_error_at_top_level_shows_no_frame() {
    assert_eq!(backtrace("(list\n  (first 1))"), "2:3: not of type :list: 1");
}

#[test]
fn an_error_binding_a_calls_arguments_has_no_frame_for_the_function_called() {
    let text = "(fn f (:a false) a)\n(fn g ()\n  (list (f :b 1)))\n(g)";
    assert_eq!(backtrace(text), "3:9: unknown keyword: :b\n  in g at 3:9\n  in top level at 4:1");
    let text = "(fn f (a) a)\n(fn g ()\n  (list (f)))\n(g)";
    assert_eq!(backtrace(text), "3:9: wrong number of arguments: f\n  in g at 3:9\n  in top level at 4:1");
}

#[test]
fn a_core_frame_hidden_stands_at_the_tail_call_into_it() {
    let text = "(fn g (xs) (map 'first xs))\n(fn h () (list (g '(1))))\n(h)";
    let expected = "1:12: not of type :list: 1\n  in map at 1:12\n  in h at 2:16\n  in top level at 3:1";
    assert_eq!(backtrace(text), expected);
}

#[test]
fn core_frames_show_when_the_host_asks_naming_their_module() {
    let mut interpreter = interpreter();
    interpreter.show_core_frames();
    let shown = traced(interpreter.load("(fn f (x) (first x))\n(list (map 'f '(1)))"));
    let lines: Vec<&str> = shown.lines().collect();
    assert_eq!(&lines[..2], ["1:11: not of type :list: 1", "  in f at 1:11"]);
    assert!(lines[2].starts_with("  in map at ashly:"), "{shown}");
    assert_eq!(lines[3], "  in top level at 2:7");
}

#[test]
fn a_stream_asked_runs_in_a_frame_of_its_own() {
    let text = "(fn g (s) (list (next s)))\n(g (stream (fn (end) (first 1))))";
    let expected = "2:22: not of type :list: 1\n  in fn at 2:22\n  in g at 1:17\n  in top level at 2:1";
    assert_eq!(backtrace(text), expected);
}
