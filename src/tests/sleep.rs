use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::thread;
use std::time::{Duration, Instant};

use super::{interpreter, load, shown};
use crate::Value;
use crate::analyzer::Analyzer;
use crate::error::Position;
use crate::modules::USER;

#[test]
fn sleep_waits_and_gives_the_empty_list() {
    let start = Instant::now();
    assert_eq!(load("(list (sleep 0.015) (sleep 0) (sleep 0.0))"), "(() () ())");
    assert!(start.elapsed() >= Duration::from_millis(15));
}

#[test]
fn a_stop_ends_a_sleep() {
    for seconds in ["1000", "1000000000000000000000000000000.0"] {
        let mut interpreter = interpreter();
        let flag = interpreter.stop_flag();
        interpreter.print(move |_| {
            let flag = Arc::clone(&flag);
            thread::spawn(move || {
                thread::sleep(Duration::from_millis(5));
                flag.store(true, Ordering::Relaxed);
            });
        });
        let stopped = interpreter.load(&format!("(list (print 1) (sleep {seconds}))"));
        assert!(shown(stopped).ends_with(": stopped"));
    }
}

#[test]
fn sleep_takes_seconds_not_below_zero() {
    for (call, error) in [
        ("(sleep -1)", "below 0: -1"),
        ("(sleep -0.5)", "below 0: -0.5"),
        ("(sleep 'a)", "not of type :number: a"),
        ("(sleep)", "wrong number of arguments: sleep"),
        ("(sleep 1 2)", "wrong number of arguments: sleep"),
    ] {
        assert_eq!(load(&format!("(list\n  {call})")), format!("2:3: {error}"));
    }
}

#[test]
fn time_gives_a_table_of_the_seconds_its_form_took_and_the_value_it_gave() {
    assert_eq!(load("(keys (time (+ 1 2)))"), "(:seconds :value)");
    let start = Instant::now();
    let timed = load("(let ((timed (time (sleep 0.015)))) (list (get timed :value) (get timed :seconds)))");
    let elapsed = start.elapsed().as_secs_f64();
    let seconds: f64 = timed.strip_prefix("(() ").and_then(|rest| rest.strip_suffix(')')).unwrap().parse().unwrap();
    assert!((0.015..=elapsed).contains(&seconds), "{timed} {elapsed}");
}

#[test]
fn time_runs_its_form_once_and_lets_its_error_pass() {
    assert_eq!(load("(let ((n 0)) (list (get (time (inc n)) :value) n))"), "(1 1)");
    assert_eq!(load("(list\n  (time (error \"boom\")))"), "2:9: boom");
    assert_eq!(load("(time)"), "1:1: malformed time");
    assert_eq!(load("(time 1 2)"), "1:1: malformed time");
}

#[test]
fn times_clock_is_reached_by_its_expansion_alone() {
    assert_eq!(load("(fn inner (x...) 'mine) (get (time 5) :value)"), "5");
    assert_eq!(load("(inner 'clock)"), "1:1: undefined function: inner");
    assert_eq!(load("(macro m () '(inner clock)) (m)"), "1:29: undefined variable: clock");
}

#[test]
fn core_inner_reaches_nothing_outside_core_and_the_standard_modules() {
    let leak = "(macro leak (args...) (cons (first (first (rest (first (first (rest (expand '(time 1)))))))) args))";
    assert_eq!(load(&format!("{leak} (leak :home)")), "1:101: wrong number of arguments: clock");
    let mut interpreter = interpreter();
    let source = interpreter.source(USER, None);
    let inner = Value::Symbol(interpreter.symbols.core("inner"));
    let max = Value::Symbol(interpreter.symbols.core("float64-max"));
    let form = Value::listed([inner, max]);
    let analyzed = Analyzer::new(&mut interpreter, source, 0).top_level(&form, Position::start(source));
    assert_eq!(analyzed.err().map(|error| error.message()).as_deref(), Some("undefined function: inner"));
}
