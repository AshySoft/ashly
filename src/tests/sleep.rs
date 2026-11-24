use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::thread;
use std::time::{Duration, Instant};

use super::{interpreter, load, shown};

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
        ("(sleep 'a)", "not a number: a"),
        ("(sleep)", "wrong number of arguments: sleep"),
        ("(sleep 1 2)", "wrong number of arguments: sleep"),
    ] {
        assert_eq!(load(&format!("(list\n  {call})")), format!("2:3: {error}"));
    }
}
