use super::{DEPTH_LIMIT, LONG, in_files, interpreter, load, module, shown, traced};
use crate::{Error, HostValue, Value, reader};

#[test]
fn a_script_with_no_forms_is_refused() {
    assert_eq!(load(" ; nothing\n"), "1:1: no forms");
}

#[test]
fn a_load_stopped_by_an_error_keeps_what_the_forms_before_it_defined() {
    let mut interpreter = interpreter();
    assert_eq!(shown(interpreter.load("(const a 1) (const b c) (const d 2)")), "1:13: undefined variable: c");
    assert_eq!(shown(interpreter.load("a")), "1");
    assert_eq!(shown(interpreter.load("d")), "1:1: undefined variable: d");
}

#[test]
fn a_reader_error_stops_the_load_after_the_forms_before_it_ran() {
    let mut interpreter = interpreter();
    assert_eq!(shown(interpreter.load("(const a 1)\n(const b")), "2:1: unclosed list");
    assert_eq!(shown(interpreter.load("a")), "1");
}

#[test]
fn the_forms_of_a_top_level_begin_load_one_at_a_time() {
    let mut interpreter = interpreter();
    assert_eq!(shown(interpreter.load("(begin (const a 1) (if a))")), "1:20: malformed if");
    assert_eq!(shown(interpreter.load("a")), "1");
}

#[test]
fn a_begin_needs_a_form() {
    assert_eq!(load("(begin)"), "1:1: malformed begin");
    assert_eq!(load("(if true (begin) 1)"), "1:10: malformed begin");
}

#[test]
fn an_error_in_a_bare_name_names_the_innermost_list_around_it() {
    assert_eq!(load("(fn f ()\n  (if true\n    x 1))\n(f)"), "2:3: undefined variable: x");
}

#[test]
fn an_error_in_a_bare_name_at_top_level_names_the_name() {
    assert_eq!(load("1\n  x"), "2:3: undefined variable: x");
}

#[test]
fn recursion_past_the_depth_limit_is_an_error() {
    assert_eq!(load("(fn f () (list (f))) (f)"), format!("1:16: recursion deeper than {DEPTH_LIMIT}"));
}

#[test]
fn a_load_after_a_depth_error_has_the_whole_depth_limit() {
    let mut interpreter = interpreter();
    assert!(interpreter.load("(fn down (n) (if (= n 1) 0 (+ 1 (down (- n 1))))) (down -1)").is_err());
    let deepest = format!("(down {DEPTH_LIMIT})");
    assert_eq!(shown(interpreter.load(&deepest)), (DEPTH_LIMIT - 1).to_string());
}

#[test]
fn forms_nest_as_deep_as_the_reader_reads() {
    let levels = reader::DEPTH_LIMIT;
    assert_eq!(load(&format!("{}1{}", "(if true ".repeat(levels), " 2)".repeat(levels))), "1");
}

#[test]
fn forms_a_macro_builds_nested_past_the_readers_limit_are_refused() {
    let text = "(macro wrap (n) (if (= n 0) 1 `(list (wrap ,(- n 1)))))\n(wrap 600)";
    assert_eq!(load(text), "2:1: lists nested more than 1_000 deep");
}

#[test]
fn a_long_chain_of_bindings_drops_without_exhausting_the_stack() {
    assert_eq!(load(&format!("(let ({}) a)", "(a 1) ".repeat(LONG))), "1");
}

#[test]
fn a_long_chain_of_closures_lists_and_bindings_drops_without_exhausting_the_stack() {
    let steps = "(set a (step a)) ".repeat(LONG);
    let text = format!("(fn wrap (r...) r) (fn step (x) (let ((y (wrap x))) (fn () y))) (let ((a 1)) {steps}1)");
    assert_eq!(load(&text), "1");
}

fn loading(sources: &[(&str, &str)]) -> Result<HostValue, Error> {
    let mut interpreter = interpreter();
    sources.iter().try_fold(HostValue::neutral(Value::Empty), |_, (name, text)| module(&mut interpreter, name, text))
}

fn loaded(sources: &[(&str, &str)]) -> String {
    in_files(&shown(loading(sources)))
}

fn backtrace(sources: &[(&str, &str)]) -> String {
    in_files(&traced(loading(sources)))
}

#[test]
fn an_error_in_a_named_source_names_it() {
    assert_eq!(loaded(&[("a", "(first ())")]), "a.ash:1:1: first of ()");
}

#[test]
fn an_error_lists_every_frame_it_was_raised_in() {
    let library =
        "(fn helper (x) (first x))\n(fn count-to (n) (if (= n 0) (helper ()) (count-to (- n 1))))\n(export count-to)";
    let expected = "lib.ash:1:16: first of ()\n  in helper at lib.ash:1:16, reached by tail calls, the last at lib.ash:2:30\n  in top level at main.ash:2:1";
    assert_eq!(backtrace(&[("lib", library), ("main", "(require lib)\n(lib:count-to 3)")]), expected);
}

#[test]
fn past_twenty_frames_an_error_counts_the_rest() {
    let a = "(fn down-a (n back) (if (= n 0) (first ()) (list (call back (- n 1))))) (export down-a)";
    let printed = backtrace(&[
        ("t/a", a),
        ("t/b", "(require a) (fn down-b (n) (list (a:down-a n 'down-b))) (export down-b)"),
        ("c", "(require t/b) (b:down-b 14)"),
    ]);
    assert_eq!(printed.lines().count(), 22);
    assert_eq!(printed.lines().nth(1), Some("  in down-a at t/a.ash:1:33"));
    assert_eq!(printed.lines().nth(2), Some("  in down-b at t/b.ash:1:34"));
    assert_eq!(printed.lines().last(), Some("  ... and 11 more"));
}

#[test]
fn a_frame_reached_by_a_tail_call_names_where_the_last_was() {
    let library = "(fn start (x) (first x)) (export start)";
    let sources = [
        ("lib", library),
        ("use", "(require lib)\n(fn use (x)\n  (lib:start x))\n(export use)"),
        ("main", "(require use) (list (use:use ()))"),
    ];
    let expected = "lib.ash:1:15: first of ()\n  in start at lib.ash:1:15, reached by tail calls, the last at use.ash:3:3\n  in top level at main.ash:1:21";
    assert_eq!(backtrace(&sources), expected);
}

#[test]
fn a_wrong_number_of_arguments_names_the_call() {
    assert_eq!(load("(fn f (a) a)\n(list\n  (f))"), "3:3: wrong number of arguments: f");
    assert_eq!(load("(fn f (a) a) (fn g ()\n  (f))\n(g)"), "2:3: wrong number of arguments: f");
    assert_eq!(load("(fn f (:a false) a) (fn g ()\n  (f :b 1))\n(g)"), "2:3: unknown keyword: :b");
}
