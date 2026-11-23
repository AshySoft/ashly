use std::sync::atomic::Ordering;
use std::thread;

use super::{interpreter, shown};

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
