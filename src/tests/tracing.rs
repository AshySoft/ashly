use std::cell::RefCell;
use std::fmt::Write as _;
use std::rc::Rc;

use super::{interpreter, shown};
use crate::{Interpreter, Origin, Restart, TraceEnd};

fn entries(interpreter: &mut Interpreter) -> String {
    let mut shown = String::new();
    for (at, entry) in interpreter.trace_entries(0, 100).into_iter().enumerate() {
        let parent = entry.parent.map_or_else(|| "-".to_owned(), |parent| parent.to_string());
        let end = match entry.end {
            TraceEnd::Running => "running".to_owned(),
            TraceEnd::Returned(text) => format!("=> {text}"),
            TraceEnd::Left => "left".to_owned(),
        };
        let _ = writeln!(shown, "{at} {parent} {} {end}", entry.call);
    }
    shown
}

fn traced(interpreter: &mut Interpreter, text: &str, names: &[&str]) {
    interpreter.load(text).expect("the definitions load");
    for name in names {
        assert_eq!(interpreter.trace("user", name, true).map_err(|error| error.message()), Ok(true));
    }
}

fn ran(text: &str, names: &[&str], run: &str) -> String {
    let mut interpreter = interpreter();
    traced(&mut interpreter, text, names);
    let value = shown(interpreter.load(run));
    format!("{}=> {value}", entries(&mut interpreter))
}

const FACT: &str = "(fn fact (n) (if (= n 0) 1 (* n (fact (- n 1)))))";

#[test]
fn each_call_of_a_traced_function_records_its_arguments_then_its_value_under_its_caller() {
    assert_eq!(ran(FACT, &["fact"], "(fact 2)"), "0 - (fact 2) => 2\n1 0 (fact 1) => 1\n2 1 (fact 0) => 1\n=> 2");
}

#[test]
fn a_call_by_call_or_by_a_function_given_another_is_recorded_as_a_call_by_name() {
    let text = "(fn sq (x) (* x x))\n(fn twice (f x) (call f (call f x)))";
    assert_eq!(
        ran(text, &["sq"], "(list (map #'sq '(1 2)) (twice #'sq 3) (call 'sq 4))"),
        "0 - (sq 1) => 1\n1 - (sq 2) => 4\n2 - (sq 3) => 9\n3 - (sq 9) => 81\n4 - (sq 4) => 16\n=> ((1 4) 81 16)"
    );
}

#[test]
fn tail_calls_keep_their_frame_so_its_entries_are_siblings_each_holding_its_value() {
    let text = "(fn down (n acc) (if (= n 0) (done acc) (down (- n 1) (+ acc n))))
(fn done (acc) (via acc))
(fn via (acc) (list (inner acc)))
(fn inner (acc) acc)";
    assert_eq!(
        ran(text, &["down", "inner"], "(list (down 2 0))"),
        "0 - (down 2 0) => (3)\n1 - (down 1 2) => (3)\n2 - (down 0 3) => (3)\n3 2 (inner 3) => 3\n=> ((3))"
    );
}

#[test]
fn a_call_an_error_or_a_return_leaves_before_it_returns_is_left() {
    let text = "(fn boom (x) (first x))\n(fn leave (k) (call k) 1)\n(fn after () 2)";
    let run = "(list (try (list (boom 1)) (fn (e k) k)) (block out (list (leave (fn () (return out 7))))) (after))";
    assert_eq!(
        ran(text, &["boom", "leave", "after"], run),
        "0 - (boom 1) left\n1 - (leave #[function]) left\n2 - (after) => 2\n=> (:type 7 2)"
    );
    let mut interpreter = interpreter();
    traced(&mut interpreter, text, &["boom"]);
    assert!(interpreter.load("(boom 1)").is_err());
    assert_eq!(entries(&mut interpreter), "0 - (boom 1) left\n");
}

#[test]
fn a_function_with_methods_records_each_call_by_its_name_at_the_method_chosen() {
    let mut interpreter = interpreter();
    traced(&mut interpreter, "(method area ([x :int]) (* x x))\n(method area ([x :string]) 0)", &["area"]);
    assert_eq!(shown(interpreter.load("(list (area 3) (area \"x\"))")), "(9 0)");
    assert_eq!(entries(&mut interpreter), "0 - (area 3) => 9\n1 - (area \"x\") => 0\n");
    let lines: Vec<u32> = interpreter
        .trace_entries(0, 2)
        .into_iter()
        .map(|entry| match entry.place {
            Origin::Prompt { line, .. } => line,
            _ => 0,
        })
        .collect();
    assert_eq!(lines, [1, 2]);
}

#[test]
fn a_traced_function_stays_traced_when_its_file_loads_again_until_it_is_untraced() {
    let mut interpreter = interpreter();
    interpreter.load_file("t.ash", "(fn f (x) x)").expect("t.ash loads");
    let module = interpreter.module_of("t.ash");
    assert_eq!(interpreter.trace(&module, "f", true).map_err(|error| error.message()), Ok(true));
    interpreter.load_file("t.ash", "(fn f (x) (+ x 1))\n(f 1)").expect("t.ash loads again");
    assert_eq!(interpreter.trace(&module, "f", true).map_err(|error| error.message()), Ok(false));
    assert_eq!(interpreter.traced(), [("f".to_owned(), module.clone())]);
    assert_eq!(interpreter.trace(&module, "f", false).map_err(|error| error.message()), Ok(true));
    interpreter.load_file("t.ash", "(fn f (x) x)\n(f 5)").expect("t.ash loads again");
    assert_eq!(entries(&mut interpreter), "0 - (f 1) => 2\n");
    interpreter.trace(&module, "f", true).expect("f is traceable");
    interpreter.untrace_all();
    assert!(interpreter.traced().is_empty());
}

#[test]
fn only_a_function_a_module_or_the_prompt_defines_is_traceable() {
    let mut interpreter = interpreter();
    interpreter.load("(macro m (x) x)\n(record point x)\n(const k 1)").expect("the definitions load");
    for name in ["map", "m", "point", "k", "nope", "1"] {
        let refused = interpreter.trace("user", name, true).map_err(|error| error.message());
        assert_eq!(refused, Err(format!("not traceable: {name}")));
    }
    assert_eq!(interpreter.trace("user", "nope", false).map_err(|error| error.message()), Ok(false));
}

#[test]
fn recording_stops_at_ten_thousand_entries_until_they_are_cleared() {
    let mut interpreter = interpreter();
    traced(&mut interpreter, "(fn f (x) x)", &["f"]);
    interpreter.load("(for (i 10_005) (f i))").expect("the loop runs");
    assert_eq!((interpreter.trace_count(), interpreter.trace_stopped()), (10_000, true));
    interpreter.clear_trace();
    assert_eq!((interpreter.trace_count(), interpreter.trace_stopped()), (0, false));
    interpreter.load("(f 7)").expect("f runs");
    assert_eq!(entries(&mut interpreter), "0 - (f 7) => 7\n");
}

#[test]
fn an_entry_gives_its_arguments_and_value_as_values() {
    let mut interpreter = interpreter();
    traced(&mut interpreter, "(fn pair (x y) (list y x))", &["pair"]);
    interpreter.load("(pair \"a\" '(1))").expect("pair runs");
    let arguments = interpreter.trace_arguments(0).expect("entry 0 is recorded");
    let shown: Vec<String> = arguments.iter().map(|(text, value)| format!("{text} {value}")).collect();
    assert_eq!(shown, ["\"a\" \"a\"", "(1) (1)"]);
    assert_eq!(interpreter.trace_value(0).map(|value| value.to_string()).as_deref(), Some("((1) \"a\")"));
    assert!(interpreter.trace_arguments(1).is_none());
}

#[test]
fn the_debuggers_return_gives_entries_its_value_and_its_retry_leaves_them() {
    let mut interpreter = interpreter();
    traced(&mut interpreter, "(fn f (x) (first x))\n(fn g (y) (+ 1 (f y)))", &["f", "g"]);
    let seen = Rc::new(RefCell::new(Vec::new()));
    let seeing = Rc::clone(&seen);
    interpreter.debug(move |interpreter, level| {
        seeing.borrow_mut().push(entries(interpreter));
        if seeing.borrow().len() == 1 {
            return Restart::RetryFrame(0);
        }
        Restart::Return(0, interpreter.run_in_frame(level, 0, "(f '(4))").expect("f runs in the frame"))
    });
    assert_eq!(shown(interpreter.load("(g 5)")), "5");
    assert_eq!(
        seen.borrow().as_slice(),
        ["0 - (g 5) running\n1 0 (f 5) running\n", "0 - (g 5) running\n1 0 (f 5) left\n2 0 (f 5) running\n"]
    );
    assert_eq!(entries(&mut interpreter), "0 - (g 5) => 5\n1 0 (f 5) left\n2 0 (f 5) => 4\n3 - (f (4)) => 4\n");
}
