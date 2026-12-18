use std::cell::RefCell;
use std::collections::VecDeque;
use std::fmt::Write as _;
use std::rc::Rc;
use std::sync::atomic::Ordering;

use super::{interpreter, shown};
use crate::layout::Counted;
use crate::{Interpreter, Restart};

type Step = Box<dyn FnOnce(&mut Interpreter, usize) -> Restart>;

struct Session {
    interpreter: Interpreter,
    log: Rc<RefCell<String>>,
}

fn debugged(steps: Vec<Step>) -> Session {
    let mut interpreter = interpreter();
    let log = Rc::new(RefCell::new(String::new()));
    let steps = RefCell::new(VecDeque::from(steps));
    let logged = Rc::clone(&log);
    interpreter.debug(move |interpreter, level| {
        logged.borrow_mut().push_str(&stopped(interpreter, level));
        let step = steps.borrow_mut().pop_front();
        step.map_or(Restart::Abort, |step| step(interpreter, level))
    });
    let printed = Rc::clone(&log);
    interpreter.print(move |text| printed.borrow_mut().push_str(text));
    Session { interpreter, log }
}

fn stopped(interpreter: &Interpreter, level: usize) -> String {
    let mut shown =
        format!("{level}: {}", interpreter.debug_error(level).map(crate::Error::message).unwrap_or_default());
    let restarts = interpreter.debug_restarts(level).unwrap_or_default();
    let _ = write!(shown, " [{}]", restarts.iter().map(|(name, _)| *name).collect::<Vec<_>>().join(" "));
    for frame in interpreter.debug_frames(level).into_iter().flatten() {
        let _ = write!(shown, " | {}{}", frame.call, if frame.retries { "" } else { " -" });
    }
    shown + "\n"
}

fn variables(interpreter: &Interpreter, level: usize, frame: usize) -> String {
    let variables = interpreter.debug_variables(level, frame).unwrap_or_default();
    let shown = variables.iter().map(|variable| match &variable.value {
        Some(value) => format!("{}={value}", variable.name),
        None => format!("{} {}", variable.name, variable.text),
    });
    shown.collect::<Vec<_>>().join(" ")
}

fn ran(interpreter: &mut Interpreter, level: usize, frame: usize, text: &str) -> String {
    shown(interpreter.run_in_frame(level, frame, text))
}

fn step(step: impl FnOnce(&mut Interpreter, usize) -> Restart + 'static) -> Step {
    Box::new(step)
}

fn abort() -> Step {
    step(|_, _| Restart::Abort)
}

impl Session {
    fn load(&mut self, text: &str) -> String {
        let loaded = shown(self.interpreter.load(text));
        format!("{}=> {loaded}", self.log.take())
    }
}

const FIRST: &str = "(fn f (x) (first x))\n(fn g (y) (+ 1 (f y)))\n";

#[test]
fn an_error_no_try_catches_stops_with_each_frame_called_with_its_arguments() {
    let mut session = debugged(vec![abort()]);
    assert_eq!(
        session.load(&format!("{FIRST}(g 5)")),
        "1: not of type :list: 5 [abort] | (f 5) | (g 5) | top level\n=> 1:11: not of type :list: 5"
    );
}

#[test]
fn a_stopped_error_names_its_place_in_its_file_as_the_error_it_ends_as_does() {
    let mut interpreter = interpreter();
    let shown = Rc::new(RefCell::new(String::new()));
    let logged = Rc::clone(&shown);
    interpreter.debug(move |interpreter, level| {
        let error = interpreter.debug_error(level).map(ToString::to_string).unwrap_or_default();
        *logged.borrow_mut() = error.lines().next().unwrap_or_default().to_owned();
        Restart::Abort
    });
    let ended = interpreter.load_file("src/tests/files/stopped.ash", &format!("{FIRST}(g 5)"));
    let ended = ended.map_err(|error| error.to_string().lines().next().unwrap_or_default().to_owned());
    assert_eq!(*shown.borrow(), "src/tests/files/stopped.ash:1:11: not of type :list: 5");
    assert_eq!(ended.err().as_deref(), Some(shown.borrow().as_str()));
}

#[test]
fn an_error_a_try_catches_never_stops() {
    let mut session = debugged(Vec::new());
    assert_eq!(session.load(&format!("{FIRST}(try (g 5) (fn (e k) k))")), "=> :type");
}

#[test]
fn without_a_debugger_or_with_it_off_an_error_goes_on_at_once() {
    assert_eq!(shown(interpreter().load(&format!("{FIRST}(g 5)"))), "1:11: not of type :list: 5");
    let mut session = debugged(Vec::new());
    session.interpreter.set_debugging(false);
    assert_eq!(session.load(&format!("{FIRST}(g 5)")), "=> 1:11: not of type :list: 5");
}

#[test]
fn returning_from_a_frame_gives_its_call_that_value() {
    let returned = step(|interpreter, level| {
        let value = interpreter.run_in_frame(level, 0, "(* 2 5)").unwrap();
        Restart::Return(0, value)
    });
    let mut session = debugged(vec![returned]);
    assert_eq!(
        session.load(&format!("{FIRST}(g 5)")),
        "1: not of type :list: 5 [abort] | (f 5) | (g 5) | top level\n=> 11"
    );
}

#[test]
fn retrying_a_frame_calls_its_function_as_now_defined_with_the_same_arguments() {
    let retried = step(|interpreter, _| {
        interpreter.load("(fn f (x) (* x 3))").unwrap();
        Restart::RetryFrame(0)
    });
    let mut session = debugged(vec![retried]);
    assert!(session.load(&format!("{FIRST}(g 5)")).ends_with("=> 16"));
    let outer = step(|interpreter, _| {
        interpreter.load("(fn f (x) (- x))").unwrap();
        Restart::RetryFrame(1)
    });
    let mut session = debugged(vec![outer]);
    assert!(session.load(&format!("{FIRST}(g 5)")).ends_with("=> -4"));
}

#[test]
fn an_undefined_function_is_called_in_place_or_again_once_defined() {
    let text = "(fn g (y) (+ 1 (nope y 2)))\n(g 5)";
    let used =
        step(|interpreter, level| Restart::Use(interpreter.run_in_frame(level, 0, "(fn (a b) (* a b))").unwrap()));
    let mut session = debugged(vec![used]);
    assert_eq!(session.load(text), "1: undefined function: nope [abort use retry] | (g 5) | top level\n=> 11");
    let defined = step(|interpreter, _| {
        interpreter.load("(fn nope (a b) (- a b))").unwrap();
        Restart::Retry
    });
    let mut session = debugged(vec![defined]);
    assert!(session.load(text).ends_with("=> 4"));
}

#[test]
fn a_frame_shows_what_it_closes_over_then_its_variables_gone_once_handed_on() {
    let seen = Rc::new(RefCell::new(String::new()));
    let noted = Rc::clone(&seen);
    let looked = step(move |interpreter, level| {
        *noted.borrow_mut() = format!("{} / {}", variables(interpreter, level, 0), variables(interpreter, level, 1));
        Restart::Abort
    });
    let mut session = debugged(vec![looked]);
    let text = "(fn h (w) (let ((v (list w)) (n 3)) (flet ((k (u) (+ u w (first v)))) (+ (k (list n)) n))))\n(h 7)";
    session.load(text);
    assert_eq!(seen.take(), "w=7 v=(7) u gone / w=7 v=(7) n=3");
}

#[test]
fn a_result_of_the_wrong_type_stops_in_its_frame_and_a_value_returned_from_it_goes_unchecked() {
    let seen = Rc::new(RefCell::new(String::new()));
    let noted = Rc::clone(&seen);
    let returned = step(move |interpreter, level| {
        *noted.borrow_mut() = variables(interpreter, level, 0);
        Restart::Return(0, interpreter.run_in_frame(level, 0, "'a").unwrap())
    });
    let mut session = debugged(vec![returned]);
    let text = "(fn f (x) (declare (y :int) :result :int) (let ((y (+ x 1))) (if (> y 0) (list y) x)))\n(list (f 1))";
    assert_eq!(session.load(text), "1: not of type :int: (2), in result of f [abort] | (f 1) | top level\n=> (a)");
    assert_eq!(seen.take(), "x=1 y gone");
}

#[test]
fn retrying_a_frame_reached_by_a_tail_call_checks_the_result_types_it_took() {
    let retried = step(|interpreter, _| {
        interpreter.load("(fn g (x) 'a)").unwrap();
        Restart::RetryFrame(0)
    });
    let mut session = debugged(vec![retried, abort()]);
    let text = "(fn g (x) (first x))\n(fn f (x) (declare :result :int) (g x))\n(list (f 5))";
    let stops = "1: not of type :list: 5 [abort] | (g 5) | top level\n\
        1: not of type :int: a, in result of f [abort] | (g 5) | top level\n";
    assert_eq!(session.load(text), format!("{stops}=> 2:34: not of type :int: a, in result of f"));
}

#[test]
fn a_returned_result_is_checked_once_the_deferred_forms_it_leaves_have_run() {
    let mut session = debugged(vec![abort()]);
    let text =
        "(fn f () (declare :result :int) (try (begin (defer (print 'deferred)) (return f 'a)) (fn (e k) 1)) 2)\n(f)";
    let stopped = "deferred\n1: not of type :int: a, in result of f [abort] | (f) | top level\n";
    assert_eq!(session.load(text), format!("{stopped}=> 1:71: not of type :int: a, in result of f"));
}

#[test]
fn a_form_run_in_a_frame_sees_its_variables_as_constants() {
    let seen = Rc::new(RefCell::new(Vec::new()));
    let noted = Rc::clone(&seen);
    let looked = step(move |interpreter, level| {
        for text in ["(+ n 1)", "(set n 1)", "v", "(let ((n 10)) n)"] {
            noted.borrow_mut().push(ran(interpreter, level, 0, text));
        }
        Restart::Abort
    });
    let mut session = debugged(vec![looked]);
    session.load("(fn f (v) (let ((n 3)) (first v) n))\n(f 4)");
    assert_eq!(*seen.borrow(), ["4", "1:1: constant: n", "1:1: value gone: v", "10"]);
}

#[test]
fn an_error_in_a_form_run_while_stopped_stops_a_level_deeper() {
    let nested = step(|interpreter, level| {
        assert!(interpreter.run_in_frame(level, 0, "(first 1)").is_err());
        Restart::Abort
    });
    let mut session = debugged(vec![nested, abort()]);
    assert_eq!(
        session.load(&format!("{FIRST}(g 5)")),
        "1: not of type :list: 5 [abort] | (f 5) | (g 5) | top level\n\
         2: not of type :list: 1 [abort] | top level\n=> 1:11: not of type :list: 5"
    );
}

#[test]
fn a_stop_continues_from_where_it_was_noticed() {
    let stop = step(|interpreter, _| {
        interpreter.load("(fn nope () (let ((n 0)) (for (i 5000) (set n (+ n i))) n))").unwrap();
        interpreter.stop_flag().store(true, Ordering::Relaxed);
        Restart::Retry
    });
    let mut session = debugged(vec![stop, step(|_, _| Restart::Continue)]);
    assert_eq!(
        session.load("(fn g () (+ 1 (nope)))\n(g)"),
        "1: undefined function: nope [abort use retry] | (g) | top level\n\
         1: stopped [abort continue] | (nope) | (g) | top level\n=> 12_497_501"
    );
}

#[test]
fn leaving_frames_runs_their_deferred_forms_and_a_frames_retry_runs_its_form_again() {
    let returned = step(|_, _| Restart::Return(0, crate::HostValue::from(9)));
    let mut session = debugged(vec![returned]);
    assert_eq!(
        session.load("(fn f (x) (defer (print \"left\")) (first x))\n(list (f 1))"),
        "1: not of type :list: 1 [abort] | (f 1) | top level\nleft\n=> (9)"
    );
    let again = step(|interpreter, _| {
        interpreter.load("(fn f () (print \"fixed\") 1)").unwrap();
        Restart::RetryFrame(1)
    });
    let mut session = debugged(vec![again]);
    let text = "(fn f () (print \"ran\") (first 1))\n(list (f))";
    assert_eq!(session.load(text), "ran\n1: not of type :list: 1 [abort] | (f) | top level\nfixed\n=> (1)");
}

#[test]
fn a_stop_noticed_at_a_call_continues_with_that_call() {
    let stop = step(|interpreter, _| {
        interpreter.load("(fn down (n) (if (= n 0) 'done (down (- n 1))))\n(fn nope () (down 5000))").unwrap();
        interpreter.stop_flag().store(true, Ordering::Relaxed);
        Restart::Retry
    });
    let mut session = debugged(vec![stop, step(|_, _| Restart::Continue)]);
    let loaded = session.load("(fn g () (list (nope)))\n(g)");
    assert!(loaded.starts_with(
        "1: undefined function: nope [abort use retry] | (g) | top level\n1: stopped [abort continue] | (down "
    ));
    assert!(loaded.ends_with("=> (done)"));
}

#[test]
fn an_abort_lets_the_error_go_on_through_its_deferred_forms_and_past_a_try_none_stopped() {
    let mut session = debugged(vec![abort()]);
    assert_eq!(
        session.load("(fn f (x) (defer (print \"left\")) (first x))\n(f 1)"),
        "1: not of type :list: 1 [abort] | (f 1) | top level\nleft\n=> 1:34: not of type :list: 1"
    );
}

#[test]
fn a_frame_inside_core_is_left_out_and_returning_past_it_goes_on_in_core() {
    let mut session = debugged(vec![step(|_, _| Restart::Return(0, crate::HostValue::from(0)))]);
    assert_eq!(
        session.load("(fn f (x) (first x))\n(map 'f '((1) 2 (3)))"),
        "1: not of type :list: 2 [abort] | (f 2) | top level\n=> (1 0 3)"
    );
}

#[test]
fn retrying_a_frame_chooses_among_its_methods_again() {
    let retried = step(|interpreter, _| {
        interpreter.load("(method area ([s :string]) (length s))").unwrap();
        Restart::RetryFrame(1)
    });
    let mut session = debugged(vec![retried]);
    let text = "(method area ([n :int]) (* n n))\n(fn total (x) (+ 1 (area x)))\n(total \"abc\")";
    assert_eq!(session.load(text), "1: no method: area of :string [abort] | (total \"abc\") | top level\n=> 4");
}

#[test]
fn returning_past_a_try_drops_it_and_a_retry_passes_the_keywords_given() {
    let used = step(|interpreter, level| {
        let one = interpreter.run_in_frame(level, 0, "(fn () 1)").unwrap();
        interpreter.stop_flag().store(true, Ordering::Relaxed);
        Restart::Use(one)
    });
    let returned = step(|_, _| Restart::Return(1, crate::HostValue::from(5)));
    let mut session = debugged(vec![used, returned]);
    let text = "(fn spin () (let ((n 0)) (for (i 5000) (set n (+ n i))) n))\n\
                (fn outer () (try (spin) (fn (e k) 'caught)))\n(list (nope) (outer))";
    assert_eq!(
        session.load(text),
        "1: undefined function: nope [abort use retry] | top level\n\
         1: stopped [abort continue] | (spin) | (outer) | top level\n=> (1 5)"
    );
    let mut session = debugged(vec![step(|interpreter, _| {
        interpreter.load("(fn area (w :height 2) (* w height))").unwrap();
        Restart::RetryFrame(0)
    })]);
    let text = "(fn area (w :height 2) (first w))\n(list (area 3 :height 4))";
    assert_eq!(session.load(text), "1: not of type :list: 3 [abort] | (area 3 :height 4) | top level\n=> (12)");
}

#[test]
fn a_frame_reused_by_tail_calls_shows_and_retries_its_last_call() {
    let retried = step(|interpreter, _| {
        interpreter.load("(fn last (n) (* n 100))").unwrap();
        Restart::RetryFrame(0)
    });
    let mut session = debugged(vec![retried]);
    let text = "(fn last (n) (first n))\n(fn down (n) (if (= n 0) (last 7) (down (- n 1))))\n(list (down 3))";
    assert_eq!(session.load(text), "1: not of type :list: 7 [abort] | (last 7) | top level\n=> (700)");
}

#[test]
fn an_argument_the_debugger_keeps_is_changed_in_place_and_its_frame_shows_the_version_it_was_given() {
    let mut session = debugged(vec![abort()]);
    let address =
        |interpreter: &mut Interpreter, text: &str| match interpreter.load(text).map(crate::HostValue::into_value) {
            Ok(crate::Value::Vector(_, vector)) => Counted::as_ptr(&vector).addr(),
            _ => panic!("a vector"),
        };
    let held = address(&mut session.interpreter, "(const held (collect 30 :as [])) held");
    let changed = address(&mut session.interpreter, "(fn change (v) (put v 0 :x)) (change held)");
    assert_eq!(held, changed);
    assert_eq!(
        session.load("(fn grow (s) (let ((longer (append s \"cd\"))) (first longer))) (grow \"ab\")"),
        "1: not of type :list: \"abcd\" [abort] | (grow \"ab\") | top level\n=> 1:46: not of type :list: \"abcd\""
    );
}
