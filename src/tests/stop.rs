use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use super::{interpreter, shown};
use crate::Value;
use crate::budget::{Budget, Spending};
use crate::error::Fault;
use crate::walk::Walk;

#[test]
fn a_stop_requested_between_calls_stops_the_next_call_at_its_first_instruction() {
    let mut interpreter = interpreter();
    interpreter.stop_flag().store(true, Ordering::Relaxed);
    assert_eq!(shown(interpreter.load("1\n(list 1)")), "1:1: stopped");
}

#[test]
fn reporting_the_stop_clears_it() {
    let mut interpreter = interpreter();
    interpreter.stop_flag().store(true, Ordering::Relaxed);
    assert!(interpreter.load("1").is_err());
    assert_eq!(shown(interpreter.load("1")), "1");
}

#[test]
fn a_stop_from_another_thread_ends_an_endless_loop() {
    let mut interpreter = interpreter();
    let flag = interpreter.stop_flag();
    let stopped = thread::scope(|scope| {
        scope.spawn(move || flag.store(true, Ordering::Relaxed));
        interpreter.load("(fn spin () (spin)) (spin)")
    });
    assert!(shown(stopped).ends_with(": stopped"));
}

#[test]
fn a_builtin_going_over_a_series_stops_within_its_walk() {
    let stop = Arc::new(AtomicBool::new(true));
    let budget = Budget::new(Arc::clone(&stop));
    let _spending = Spending::new(&budget);
    let walked = Walk::of(Value::Integer(1 << 20)).and_then(Walk::rest);
    assert!(matches!(walked, Err(Fault::Stopped)));
    assert!(!stop.load(Ordering::Relaxed));
}

#[test]
fn a_stop_from_another_thread_ends_a_builtin_counting_an_integer() {
    let mut interpreter = interpreter();
    let flag = interpreter.stop_flag();
    let stopped = thread::scope(|scope| {
        scope.spawn(move || {
            thread::sleep(Duration::from_millis(50));
            flag.store(true, Ordering::Relaxed);
        });
        interpreter.load("(list\n  (take 1_000_000_000_000 -1))")
    });
    assert_eq!(shown(stopped), "2:3: stopped");
}
