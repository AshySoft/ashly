use std::cell::RefCell;
use std::rc::Rc;

use super::{interpreter, shown};
use crate::{Interpreter, Recorded, Restart};

const MARK: char = '»';

fn marked(text: &str) -> (String, Vec<(usize, u32, u32)>) {
    let (mut plain, mut places, mut line, mut column) = (String::new(), Vec::new(), 1, 1);
    for next in text.chars() {
        if next == MARK {
            places.push((places.len(), line, column));
            continue;
        }
        plain.push(next);
        if next == '\n' {
            (line, column) = (line + 1, 1);
        } else {
            column += 1;
        }
    }
    (plain, places)
}

fn stuck(interpreter: &mut Interpreter, text: &str) -> Vec<usize> {
    let (plain, places) = marked(text);
    interpreter.place_stickers(places);
    interpreter.load(&plain).expect("the marked text loads");
    interpreter.armed_stickers()
}

fn recordings(interpreter: &mut Interpreter) -> String {
    let recordings = interpreter.recordings(0, 100).into_iter().map(|recording| match recording.recorded {
        Recorded::Value(text) => format!("{} {text}", recording.sticker),
        Recorded::Left => format!("{} left", recording.sticker),
    });
    recordings.collect::<Vec<_>>().join(" | ")
}

fn ran(text: &str, run: &str) -> String {
    let mut interpreter = interpreter();
    stuck(&mut interpreter, text);
    let value = shown(interpreter.load(run));
    format!("{} => {value}", recordings(&mut interpreter))
}

#[test]
fn each_run_of_a_marked_form_records_its_value_a_form_inside_another_first() {
    let mut interpreter = interpreter();
    assert_eq!(stuck(&mut interpreter, "(fn f (x) »(+ »(* x 2) 1))"), [0, 1]);
    assert_eq!(shown(interpreter.load("(list (f 1) (f 2))")), "(3 5)");
    assert_eq!(recordings(&mut interpreter), "1 2 | 0 3 | 1 4 | 0 5");
}

#[test]
fn a_marked_name_records_each_read_unless_a_macro_copies_it() {
    let mut interpreter = interpreter();
    let text = "(fn g (ok total) (if ok »total 0))\n(fn h (ok total) (and ok »total))\n(fn k (ok) (and ok »(list 1)))";
    assert_eq!(stuck(&mut interpreter, text), [0, 2]);
    assert_eq!(shown(interpreter.load("(list (g true 5) (h true 6) (k true))")), "(5 6 (1))");
    assert_eq!(recordings(&mut interpreter), "0 5 | 2 (1)");
}

#[test]
fn a_marked_string_of_at_most_14_bytes_records_each_read_unless_a_macro_copies_it_as_a_number_does() {
    let mut interpreter = interpreter();
    let text =
        "(fn g (ok) (if ok »\"elf\" 0))\n(fn h (ok) (and ok »\"elf\"))\n(fn k (ok) (and ok »\"elf of the wood\"))";
    assert_eq!(stuck(&mut interpreter, text), [0, 2]);
    assert_eq!(shown(interpreter.load("(list (g true) (h true) (k true))")), r#"("elf" "elf" "elf of the wood")"#);
    assert_eq!(recordings(&mut interpreter), r#"0 "elf" | 2 "elf of the wood""#);
}

#[test]
fn a_form_never_run_as_code_arms_no_sticker() {
    let mut interpreter = interpreter();
    let text = "(fn p (»(a b) c) (let ((»(d e) '»(1 2))) (list a d e c)))\n(fn q »(x) x)";
    assert_eq!(stuck(&mut interpreter, text), [] as [usize; 0]);
    assert_eq!(shown(interpreter.load("(p '(7 8) 9)")), "(7 1 2 9)");
    assert_eq!(recordings(&mut interpreter), "");
}

#[test]
fn a_marked_top_level_form_records_its_value_a_macro_call_included() {
    let text = "(macro twice (x) `(begin ,x ,x))\n(macro double (x) `(* 2 ,x))
»(fn f (n) (twice »(+ n 0)) n)\n»(double 1)\n»(twice 3)\n»(begin 4 5)";
    let mut interpreter = interpreter();
    assert_eq!(stuck(&mut interpreter, text), [0, 1, 2]);
    assert_eq!(shown(interpreter.load("(f 6)")), "6");
    assert_eq!(recordings(&mut interpreter), "0 f | 2 2 | 1 6 | 1 6");
}

#[test]
fn a_marked_form_in_tail_position_keeps_its_tail_call_and_holds_the_value_its_frame_returns() {
    let text = "(fn down (n) (if (= n 0) :done »(down (- n 1))))";
    assert_eq!(ran(text, "(down 3)"), "0 :done | 0 :done | 0 :done => :done");
    let mut interpreter = interpreter();
    stuck(&mut interpreter, text);
    assert_eq!(shown(interpreter.load("(list (down 1000))")), "(:done)");
    let recorded = interpreter.recordings(0, 1000).into_iter().map(|recording| recording.recorded);
    assert_eq!(recorded.filter(|recorded| matches!(recorded, Recorded::Value(text) if text == ":done")).count(), 1000);
}

#[test]
fn a_form_an_error_throw_or_return_leaves_records_left() {
    let text = "(fn boom (x) »(first x))
(fn caught () (try »(boom 1) (fn (e k) k)))
(fn jumped () (block out (list »(list (return out 7)))))
(fn thrown () (block out (list »(call (fn () (return out 8))))))
(fn tail () (block out »(list (return out 9))))";
    assert_eq!(
        ran(text, "(list (caught) (jumped) (thrown) (tail))"),
        "0 left | 1 left | 2 left | 3 left | 4 left => (:type 7 8 9)"
    );
    assert_eq!(ran(text, "(boom 1)"), "0 left => 1:14: not of type :list: 1");
}

#[test]
fn a_form_a_macro_expansion_holds_twice_records_each_run() {
    let text = "(macro twice (x) `(begin ,x ,x))\n(fn f (n) (twice »(+ n 1)))";
    assert_eq!(ran(text, "(f 1)"), "0 2 | 0 2 => 2");
}

#[test]
fn a_dropped_sticker_records_no_more_and_keeps_its_recordings_until_they_are_cleared() {
    let mut interpreter = interpreter();
    stuck(&mut interpreter, "(fn f (x) »(+ x 1))");
    interpreter.load("(f 1)").expect("f runs");
    interpreter.drop_stickers(&[0]);
    interpreter.load("(f 2)").expect("f runs");
    assert_eq!(recordings(&mut interpreter), "0 2");
    assert!(interpreter.sticker_counts().is_empty());
    interpreter.clear_recordings();
    assert_eq!((recordings(&mut interpreter), interpreter.recording_count()), (String::new(), 0));
}

#[test]
fn a_sticker_counts_its_recordings_and_gives_its_newest() {
    let mut interpreter = interpreter();
    stuck(&mut interpreter, "(fn f (x) »(+ x 1))\n(fn g (x) »(* x 2))");
    interpreter.load("(list (f 1) (f 2) (g 3))").expect("f and g run");
    let counts = interpreter.sticker_counts();
    let shown: Vec<_> = counts
        .iter()
        .map(|count| {
            let newest = count.newest.as_ref().map(|(at, recorded)| match recorded {
                Recorded::Value(text) => format!("{at} {text}"),
                Recorded::Left => format!("{at} left"),
            });
            format!("{} {} {}", count.sticker, count.count, newest.unwrap_or_default())
        })
        .collect();
    assert_eq!(shown, ["0 2 1 3", "1 1 2 6"]);
    assert_eq!(interpreter.recording_value(2).map(|value| value.to_string()), Some("6".to_owned()));
    assert!(interpreter.recording_value(3).is_none());
}

#[test]
fn recording_stops_at_ten_thousand_until_the_recordings_are_cleared() {
    let mut interpreter = interpreter();
    stuck(&mut interpreter, "(fn f (x) »(+ x 1))");
    interpreter.load("(for (i 10_005) (f i))").expect("f runs");
    assert_eq!((interpreter.recording_count(), interpreter.recording_stopped()), (10_000, true));
    interpreter.clear_recordings();
    interpreter.load("(f 1)").expect("f runs");
    assert_eq!((recordings(&mut interpreter), interpreter.recording_stopped()), ("0 2".to_owned(), false));
}

fn breaking(restart: fn() -> Restart) -> (String, String, String) {
    let mut interpreter = interpreter();
    let stops = Rc::new(RefCell::new(String::new()));
    let logged = Rc::clone(&stops);
    interpreter.debug(move |interpreter, level| {
        let error = interpreter.debug_error(level).map(ToString::to_string).unwrap_or_default();
        let error = error.lines().next().unwrap_or_default().to_owned();
        let restarts = interpreter.debug_restarts(level).unwrap_or_default();
        let names: Vec<_> = restarts.iter().map(|(name, _)| *name).collect();
        let sticker = interpreter.debug_sticker(level).map_or_else(String::new, |sticker| format!(" at {sticker}"));
        *logged.borrow_mut() = format!("{error} [{}]{sticker}", names.join(" "));
        restart()
    });
    stuck(&mut interpreter, "(fn f (x)\n  »(+ x 1))");
    interpreter.break_on_stickers(true);
    let value = shown(interpreter.load("(f 1)"));
    let stopped = stops.borrow().clone();
    (stopped, recordings(&mut interpreter), value)
}

#[test]
fn breaking_on_stickers_stops_before_the_form_runs_continuing_into_it() {
    let (stopped, recorded, value) = breaking(|| Restart::Continue);
    assert_eq!(stopped, "2:3: sticker reached: 0 [abort continue] at 0");
    assert_eq!((recorded.as_str(), value.as_str()), ("0 2", "2"));
}

#[test]
fn aborting_a_stop_at_a_sticker_leaves_its_form() {
    let (_, recorded, value) = breaking(|| Restart::Abort);
    assert_eq!((recorded.as_str(), value.as_str()), ("0 left", "2:3: sticker reached: 0"));
}

#[test]
fn breaking_stops_only_while_the_debugger_is_on() {
    let mut interpreter = interpreter();
    stuck(&mut interpreter, "(fn f (x) »(+ x 1))");
    interpreter.break_on_stickers(true);
    assert!(interpreter.breaks_on_stickers());
    assert_eq!(shown(interpreter.load("(f 1)")), "2");
}

#[test]
fn the_debuggers_return_from_a_frame_gives_its_marked_tail_form_the_value() {
    let mut interpreter = interpreter();
    interpreter.debug(|interpreter, level| match interpreter.run_in_frame(level, 0, "5") {
        Ok(value) => Restart::Return(0, value),
        Err(_) => Restart::Abort,
    });
    stuck(&mut interpreter, "(fn h (x) (first x))\n(fn g (x) »(h x))");
    assert_eq!(shown(interpreter.load("(list (g 1))")), "(5)");
    assert_eq!(recordings(&mut interpreter), "0 5");
}

#[test]
fn a_form_run_at_a_stop_midway_through_a_load_leaves_the_loads_later_stickers_armed() {
    let mut interpreter = interpreter();
    interpreter.debug(|interpreter, level| {
        assert_eq!(shown(interpreter.run_in_frame(level, 0, "(+ x 10)")), "11");
        Restart::Continue
    });
    interpreter.break_on_stickers(true);
    assert_eq!(stuck(&mut interpreter, "(fn f (x) »(+ x 1))\n(f 1)\n(fn g (y) »(* y 2))"), [0, 1]);
    interpreter.break_on_stickers(false);
    assert_eq!(shown(interpreter.load("(g 3)")), "6");
    assert_eq!(recordings(&mut interpreter), "0 2 | 1 6");
}

#[test]
fn retrying_the_top_level_leaves_its_marked_forms_before_running_it_again() {
    let mut interpreter = interpreter();
    let stops = Rc::new(RefCell::new(0));
    let counted = Rc::clone(&stops);
    interpreter.debug(move |_, _| {
        *counted.borrow_mut() += 1;
        if *counted.borrow() == 1 { Restart::RetryFrame(0) } else { Restart::Continue }
    });
    stuck(&mut interpreter, "(fn f (x) »(+ x 1))");
    interpreter.break_on_stickers(true);
    let (plain, places) = marked("(list »(f 1))");
    interpreter.place_stickers(places.into_iter().map(|(number, line, column)| (number + 1, line, column)));
    assert_eq!(shown(interpreter.load(&plain)), "(2)");
    assert_eq!((*stops.borrow(), recordings(&mut interpreter)), (3, "1 left | 0 2 | 1 2".to_owned()));
}

#[test]
fn a_marked_form_at_the_start_or_end_of_a_declaring_functions_body_keeps_its_declaration_and_check() {
    let mut interpreter = interpreter();
    let text = "(macro typing () '(declare :result :int))\n(fn f () »(typing) »(block b (return b 'a)))\n(f)";
    let (plain, places) = marked(text);
    interpreter.place_stickers(places);
    assert_eq!(shown(interpreter.load(&plain)), "2:28: not of type :int: a, in result of f");
}
