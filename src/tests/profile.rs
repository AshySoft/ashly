use std::time::Duration;

use super::interpreter;
use crate::{Interpreter, Origin};

const NAP: Duration = Duration::from_millis(40);

fn profiled(interpreter: &mut Interpreter, text: &str, run: &str) {
    interpreter.load(text).expect("the definitions load");
    interpreter.set_profiling(true);
    let _ = interpreter.load(run);
    interpreter.set_profiling(false);
}

fn made(interpreter: &Interpreter) -> Vec<String> {
    let report = interpreter.profile_report();
    let mut made: Vec<String> = report
        .functions
        .iter()
        .flat_map(|function| {
            function.made.iter().map(|(kind, count)| format!("{} {} {kind} {count}", function.name, function.placed))
        })
        .collect();
    made.sort();
    made
}

fn evidence(interpreter: &Interpreter) -> String {
    let report = interpreter.profile_report();
    let functions: Vec<String> = report
        .functions
        .iter()
        .map(|function| {
            format!("{} {}: own {:?}, total {:?}", function.name, function.placed, function.own, function.total)
        })
        .collect();
    format!("{:?} profiled\n{}\nflame graph:\n{}", report.time, functions.join("\n"), interpreter.profile_flame())
}

fn timed(interpreter: &Interpreter, name: &str) -> (Duration, Duration) {
    let report = interpreter.profile_report();
    let function = report.functions.iter().find(|function| function.name == name);
    let function = function.unwrap_or_else(|| panic!("{name} was not sampled\n{}", evidence(interpreter)));
    (function.own, function.total)
}

fn napping(interpreter: &Interpreter) -> String {
    let flame = interpreter.profile_flame();
    let line = flame.lines().find(|line| line.contains(";sleep ") || line.starts_with("sleep "));
    let line = line.unwrap_or_else(|| panic!("no nap was sampled\n{}", evidence(interpreter)));
    let (stack, micros) = line.rsplit_once(' ').expect("a line ends in its time");
    assert!(micros.parse::<u64>().unwrap() >= 30_000, "{line}\n{}", evidence(interpreter));
    let (outer, core) = stack.rsplit_once("sleep ashly:").expect("the nap is in core's sleep");
    assert!(core.split(':').all(|number| number.parse::<u32>().is_ok()), "{line}");
    format!("{outer}sleep")
}

#[test]
fn each_value_made_counts_by_kind_to_the_function_or_builtin_making_it() {
    let mut interpreter = interpreter();
    let text = "(record point x y)
(fn inner (n) (cons n (cons n ())))
(fn making (n)
  (let ((t {:a n}) (p (point :x n :y 2)) (f (fn () n)) (b (* n 100000000000000000000)))
    (inner n)
    (list t p f b (string \"a longer string \" n) (set-of n))))";
    profiled(&mut interpreter, text, "(making 3)");
    assert_eq!(
        made(&interpreter),
        [
            "inner 2:1 list 2",
            "list written in Rust list 6",
            "making 3:1 bigint 1",
            "making 3:1 fn 1",
            "making 3:1 record 1",
            "making 3:1 table 1",
            "set-of written in Rust set 1",
            "string written in Rust string 1",
        ]
    );
}

#[test]
fn a_string_of_at_most_14_bytes_counts_as_no_value_made_as_an_integer_does() {
    let mut interpreter = interpreter();
    let text = "(fn texts (n)
  (list (string \"elf \" n) (append \"elf\" n) (string \"thirteen byte\" n) (string \"thirteen byte\" n n)))";
    profiled(&mut interpreter, text, "(texts 3)");
    assert_eq!(made(&interpreter), ["list written in Rust list 4", "string written in Rust string 1"]);
}

#[test]
fn a_copy_of_a_version_others_hold_counts_as_made_and_a_change_in_place_as_nothing() {
    let mut interpreter = interpreter();
    let text = "(fn copies (t s) (list (put t :a 2) (put t :a 3) (without s 1) (without s 2)))";
    profiled(&mut interpreter, text, "(copies {:a 1} #{1 2 3})");
    let made = made(&interpreter);
    assert_eq!(made, ["copies 1:1 table 1", "list written in Rust list 4", "without written in Rust set 1"]);
}

#[test]
fn values_made_while_reading_compiling_or_not_profiling_count_as_none() {
    let mut interpreter = interpreter();
    profiled(&mut interpreter, "(fn quiet () '(1 2 3))", "(fn later () (list 1)) (quiet)");
    assert_eq!(made(&interpreter), ["top level 1:1 fn 1"]);
    interpreter.load("(later)").unwrap();
    assert_eq!(made(&interpreter), ["top level 1:1 fn 1"]);
}

#[test]
fn values_made_before_leaving_by_an_error_a_return_or_a_tail_call_count_where_they_were_made() {
    let mut interpreter = interpreter();
    let text = "(fn boom (x) (cons x ()) (first x))
(fn leave (k) (cons 1 ()) (call k) 1)
(fn passes (n) (cons n ()) (takes n))
(fn takes (n) (cons n (cons n ())))";
    profiled(&mut interpreter, text, "(block out (leave (fn () (return out 7)))) (passes 1)");
    let counted = made(&interpreter);
    assert_eq!(counted, ["leave 2:1 list 1", "passes 3:1 list 1", "takes 4:1 list 2", "top level 1:1 fn 1"]);
    let mut interpreter = self::interpreter();
    profiled(&mut interpreter, text, "(boom 1)");
    assert_eq!(made(&interpreter), ["boom 1:1 list 1"]);
}

#[test]
fn a_wait_in_a_builtin_counts_to_it_and_to_each_function_holding_it() {
    let mut interpreter = interpreter();
    profiled(&mut interpreter, "(fn nap () (sleep 0.04) 1)\n(fn outer () (nap) 2)", "(outer)");
    assert_eq!(napping(&interpreter), "top level 1:1;outer 2:1;nap 1:1;sleep");
    let shown = evidence(&interpreter);
    let (own, total) = timed(&interpreter, "sleep");
    assert!(own >= NAP && total == own, "{shown}");
    assert!(timed(&interpreter, "nap").0 < own / 2, "{shown}");
    for name in ["nap", "outer", "top level"] {
        assert!(timed(&interpreter, name).1 >= NAP, "{name}\n{shown}");
    }
    let report = interpreter.profile_report();
    assert!(report.time >= NAP && !report.stopped, "{shown}");
    assert_eq!(report.functions[0].name, "sleep", "{shown}");
    assert!(matches!(report.functions[0].place, Origin::Core { .. }));
}

#[test]
fn a_tail_call_takes_its_callers_place_and_a_host_call_starts_at_the_function_called() {
    let mut interpreter = interpreter();
    let text = "(fn nap () (sleep 0.04) 1)\n(fn passes () (nap))";
    profiled(&mut interpreter, text, "(list (passes))");
    assert_eq!(napping(&interpreter), "top level 1:1;nap 1:1;sleep");
    interpreter.clear_profile();
    interpreter.set_profiling(true);
    interpreter.call(None, "passes", &[]).unwrap();
    interpreter.set_profiling(false);
    assert_eq!(napping(&interpreter), "nap 1:1;sleep");
}

#[test]
fn a_sample_keeps_the_innermost_thousand_frames_of_a_deeper_stack() {
    let mut interpreter = Interpreter::new(5_000);
    let text = "(fn deep (n) (if (= n 0) (sleep 0.04) (list (deep (- n 1)))))";
    profiled(&mut interpreter, text, "(deep 1500)");
    let stack = napping(&interpreter);
    let frames: Vec<&str> = stack.split(';').collect();
    assert_eq!(
        (frames.len(), frames[0], frames[1], frames[999], frames[1000]),
        (1001, "...", "deep 1:1", "deep 1:1", "sleep")
    );
    assert!(interpreter.profile_report().functions.iter().all(|function| function.name != "..."));
}

#[test]
fn turning_profiling_off_keeps_the_profile_until_it_is_cleared() {
    let mut interpreter = interpreter();
    assert!(!interpreter.profiling());
    profiled(&mut interpreter, "(fn nap () (sleep 0.04) (list 1))", "(nap)");
    let time = interpreter.profile_report().time;
    interpreter.load("(nap)").unwrap();
    assert_eq!(interpreter.profile_report().time, time);
    assert_eq!(made(&interpreter), ["list written in Rust list 1"]);
    interpreter.clear_profile();
    let report = interpreter.profile_report();
    assert!(report.time.is_zero() && report.functions.is_empty());
    assert_eq!(interpreter.profile_flame(), "");
    interpreter.set_profiling(true);
    assert!(interpreter.profiling());
    interpreter.load("(nap)").unwrap();
    assert_eq!(made(&interpreter), ["list written in Rust list 1"]);
}

#[cfg(target_os = "linux")]
#[test]
fn a_thread_named_ashly_profiler_runs_once_profiling_is_on() {
    let mut interpreter = interpreter();
    interpreter.set_profiling(true);
    let tasks = std::fs::read_dir("/proc/self/task").unwrap();
    let names: Vec<String> =
        tasks.map(|task| std::fs::read_to_string(task.unwrap().path().join("comm")).unwrap_or_default()).collect();
    assert!(names.iter().any(|name| name == "ashly profiler\n"), "{names:?}");
}

#[test]
fn the_flame_graph_writes_each_stack_from_the_outermost_frame_with_its_microseconds_sorted() {
    let mut interpreter = interpreter();
    profiled(&mut interpreter, "(fn nap () (sleep 0.04) 1)", "(nap) (nap)");
    let flame = interpreter.profile_flame();
    let lines: Vec<&str> = flame.lines().collect();
    let mut sorted = lines.clone();
    sorted.sort_unstable();
    assert_eq!(lines, sorted);
    assert!(flame.ends_with('\n'));
    assert!(lines.iter().all(|line| line.starts_with("top level 1:")));
}

#[test]
fn a_semicolon_or_line_break_in_a_frames_name_or_path_is_written_as_a_space() {
    let mut interpreter = interpreter();
    let path = "d;x y/p;fake frame 1:1\u{2028}z\n.ash";
    interpreter.load_file(path, "(fn nap () (sleep 0.04) 1)").expect("the file loads");
    interpreter.set_profiling(true);
    interpreter.load_file(path, "(fn nap () (sleep 0.04) 1) (nap)").expect("the file runs");
    interpreter.set_profiling(false);
    let flame = interpreter.profile_flame();
    let line = flame.lines().find(|line| line.contains("nap d x y") && line.contains(";sleep "));
    let line = line.unwrap_or_else(|| panic!("the nap was not sampled\n{}", evidence(&interpreter)));
    assert!(line.starts_with("top level d x y/p fake frame 1:1 z .ash:1:"), "{line}");
    assert_eq!(line.matches(';').count(), 2, "{line}");
}
