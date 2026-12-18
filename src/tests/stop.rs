use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::Duration;

use super::{interpreter, shown};
use crate::HostValue;
use crate::append::append;
use crate::error::Fault;
use crate::layout::Counted;
use crate::stamps::Stamped;
use crate::stepping::{self, Watching};
use crate::text::Text;
use crate::value::{Float, Value};

const ROWS: &str = "(let ((row (range 1 100_000))
      (other (range 1 100_000))
      (rows (collect (map (fn (_) row) (range 1 1_000))))
      (others (collect (map (fn (_) other) (range 1 1_000)))))
  (host:ready)
  ";

fn stopped_while(call: &str) -> (String, bool) {
    let mut interpreter = interpreter();
    let flag = interpreter.stop_flag();
    let (ready, waiting) = mpsc::channel();
    interpreter
        .give("host", "ready", 0..=0, move |_| {
            ready.send(()).expect("the stopping thread waits");
            Ok(HostValue::from(true))
        })
        .unwrap();
    let stopper = Arc::clone(&flag);
    let shown = thread::scope(|scope| {
        scope.spawn(move || {
            waiting.recv_timeout(Duration::from_secs(30)).expect("the script gets ready");
            thread::sleep(Duration::from_millis(20));
            stopper.store(true, Ordering::Relaxed);
        });
        shown(interpreter.load(&format!("(require (pkg host))\n{ROWS}{call})")))
    });
    (shown, flag.load(Ordering::Relaxed))
}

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
fn a_stop_ends_a_comparison_of_long_lists_at_its_call() {
    assert_eq!(stopped_while("(= rows others)"), ("7:3: stopped".to_owned(), false));
}

#[test]
fn a_stop_ends_a_sort_of_long_lists_at_its_call() {
    assert_eq!(stopped_while("(sort rows)"), ("7:3: stopped".to_owned(), false));
}

#[test]
fn a_stop_ends_distinct_over_long_lists_at_its_call() {
    assert_eq!(stopped_while("(distinct rows)"), ("7:3: stopped".to_owned(), false));
}

#[test]
fn a_stop_ends_the_text_of_long_lists_at_its_call() {
    assert_eq!(stopped_while("(string rows)"), ("7:3: stopped".to_owned(), false));
}

#[test]
fn a_list_stepped_through_yields_the_stop_after_1024_items_and_leaves_it_set() {
    let flag = Arc::new(AtomicBool::new(true));
    let _watching = Watching::new(&flag);
    let list = Value::listed((0..2_000).map(Value::Integer));
    let seen = stepping::items(&list).position(|item| item.is_err());
    assert_eq!((seen, flag.load(Ordering::Relaxed)), (Some(1_024), true));
}

#[test]
fn text_appended_in_place_and_stopped_partway_is_left_as_it_was() {
    let flag = Arc::new(AtomicBool::new(true));
    let _watching = Watching::new(&flag);
    let mut text = Value::String(0, Stamped::new(Text::new("held".to_owned())));
    let added = vec![Value::Float(Float::new(0.5)); 2_000];
    let appended = append(&mut text, &added, 0);
    let Value::String(stamp, held) = &text else { unreachable!("appending to text leaves text") };
    assert!(matches!(appended, Err(Fault::Stopped)));
    assert_eq!(&*held.text(*stamp), "held");
    assert!(Counted::count(held) == 1);
}
