use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::Ordering;
use std::thread;
use std::time::{Duration, Instant};

use super::{interpreter, shown};
use crate::{ErrorKind, Interpreter};

fn stepped(steps: u64) -> Interpreter {
    let mut interpreter = interpreter();
    interpreter.set_steps(Some(steps));
    interpreter
}

fn deep(steps: u64) -> Interpreter {
    let mut interpreter = Interpreter::new(100_000);
    interpreter.set_steps(Some(steps));
    interpreter
}

fn timed(milliseconds: u64) -> Interpreter {
    let mut interpreter = interpreter();
    interpreter.set_deadline(Some(Instant::now() + Duration::from_millis(milliseconds)));
    interpreter
}

fn spent(text: &str) -> u64 {
    let mut interpreter = stepped(u64::MAX);
    shown(interpreter.load(text));
    u64::MAX - interpreter.steps_left().expect("steps were set")
}

const SHARED: &str = "(let ((x '(1)) (y '(1))) (for (i 40) (set x (list x x) y (list y y))) (= x y))";

#[test]
fn an_interpreter_has_no_budget_until_its_host_sets_one() {
    let mut interpreter = interpreter();
    assert_eq!(interpreter.steps_left(), None);
    assert_eq!(shown(interpreter.load("(for (i 100_000) i) 1")), "1");
    assert_eq!(interpreter.steps_left(), None);
}

#[test]
fn a_load_that_runs_out_of_steps_ends_with_an_error_of_kind_budget() {
    let mut interpreter = stepped(500);
    let error = interpreter.load("(for (i 1_000_000) i)").unwrap_err();
    assert_eq!(error.kind(), ErrorKind::Budget);
    assert_eq!(error.message(), "out of steps");
    assert_eq!(interpreter.steps_left(), Some(0));
}

#[test]
fn every_load_and_call_spends_from_the_same_steps_and_a_host_reads_what_is_left() {
    let mut interpreter = stepped(1_000_000);
    shown(interpreter.load("(fn count-to (n) (for (i n) i) n) (export count-to)"));
    let before = interpreter.steps_left().unwrap();
    let ten = interpreter.call(Some("user"), "count-to", &[10.into()]).unwrap();
    let after_ten = interpreter.steps_left().unwrap();
    interpreter.call(Some("user"), "count-to", &[1000.into()]).unwrap();
    let after_thousand = interpreter.steps_left().unwrap();
    assert_eq!(ten.to_string(), "10");
    assert!(before - after_ten < 20, "{}", before - after_ten);
    assert!((before - after_ten) + 990 <= after_ten - after_thousand, "{}", after_ten - after_thousand);
}

#[test]
fn a_script_spends_the_same_steps_in_every_run() {
    let text = "(flet ((f (n) (if (< n 2) n (+ (f (- n 1)) (f (- n 2)))))) (f 15))";
    assert_eq!(spent(text), spent(text));
    assert_eq!(spent("(sort (list 3 1 2))"), spent("(sort (list 3 1 2))"));
}

#[test]
fn a_loop_spends_a_step_each_turn() {
    let base = spent("(for (i 0) i)");
    assert_eq!(spent("(for (i 1000) i)") - base, 1000);
    assert_eq!(
        spent("(let ((i 0)) (while (< i 1000) (set i (+ i 1))))")
            - spent("(let ((i 0)) (while (< i 0) (set i (+ i 1))))"),
        1000
    );
}

#[test]
fn a_call_spends_a_step_and_its_return_none() {
    let calls = |count| spent(&format!("(fn f (x) x) (for (i {count}) (f i))"));
    let turns = |count| spent(&format!("(fn f (x) x) (for (i {count}) i)"));
    assert_eq!((calls(2000) - calls(1000)) - (turns(2000) - turns(1000)), 1000);
}

#[test]
fn steps_left_at_zero_end_every_later_load_at_its_first_step_until_the_host_sets_more() {
    let mut interpreter = stepped(10);
    assert!(interpreter.load("(for (i 1000) i)").is_err());
    assert_eq!(shown(interpreter.load("1")), "1:1: out of steps");
    interpreter.set_steps(Some(1000));
    assert_eq!(shown(interpreter.load("1")), "1");
    interpreter.set_steps(None);
    assert_eq!(shown(interpreter.load("(for (i 10_000) i) 2")), "2");
    assert_eq!(interpreter.steps_left(), None);
}

#[test]
fn a_load_running_at_its_deadline_ends_with_out_of_time() {
    let mut interpreter = timed(50);
    let start = Instant::now();
    let error = interpreter.load("(fn spin () (spin)) (spin)").unwrap_err();
    assert_eq!(error.kind(), ErrorKind::Budget);
    assert_eq!(error.message(), "out of time");
    assert!(start.elapsed() < Duration::from_secs(5));
    assert_eq!(shown(interpreter.load("1")), "1:1: out of time");
    interpreter.set_deadline(None);
    assert_eq!(shown(interpreter.load("1")), "1");
}

#[test]
fn one_call_over_values_sharing_their_parts_ends_within_its_budget() {
    let error = stepped(100_000).load(SHARED).unwrap_err();
    assert_eq!(error.message(), "out of steps");
    let error = timed(50).load(SHARED).unwrap_err();
    assert_eq!(error.message(), "out of time");
}

#[test]
fn a_stop_reaches_inside_a_builtin_going_over_shared_parts() {
    let mut interpreter = interpreter();
    let flag = interpreter.stop_flag();
    let stopped = thread::scope(|scope| {
        scope.spawn(move || {
            thread::sleep(Duration::from_millis(50));
            flag.store(true, Ordering::Relaxed);
        });
        interpreter.load(SHARED)
    });
    assert_eq!(stopped.unwrap_err().message(), "stopped");
}

#[test]
fn builtins_spend_for_the_items_they_go_over_and_make() {
    let small = spent("(length (collect 10))");
    let large = spent("(length (collect 10_000))");
    assert!(large - small >= 9_990, "{}", large - small);
    let short = spent("(length (up-case \"ab\"))");
    let long = spent(&format!("(length (up-case \"{}\"))", "a".repeat(10_002)));
    assert!(long - short >= 10_000, "{}", long - short);
    assert!(spent("(length (pad \"\" :start 1_000_000))") > 1_000_000);
    assert!(stepped(1000).load("(length (pad \"\" :start 1_000_000_000))").is_err());
    assert!(stepped(1000).load("(length (fill :uint8 1_000_000_000))").is_err());
}

#[test]
fn a_comparison_is_a_step_of_its_own() {
    let made = "(let ((v (collect (map (fn (i) (mod (* i 7919) 10007)) (range 0 10_000)))))";
    let steps = spent(&format!("{made} (sort v) 1)")) - spent(&format!("{made} 1)"));
    assert!((150_000..180_000).contains(&steps), "{steps}");
}

#[test]
fn equality_of_tables_or_sets_of_unlike_sizes_or_of_one_with_itself_goes_over_no_entry() {
    let made = "(let ((t (collect (map (fn (i) (list i i)) (range 0 10_000)) :as {})) \
                (u (collect (map (fn (i) (list i i)) (range 0 10_001)) :as {})) \
                (s (collect 10_000 :as #{})) (r (collect 10_001 :as #{})))";
    let spends = |test: &str| spent(&format!("{made} {test} 1)")) - spent(&format!("{made} 1)"));
    for test in ["(= t t)", "(= t u)", "(= s s)", "(= s r)", "(= u t)", "(= r s)"] {
        assert!(spends(test) < 20, "{test} spent {}", spends(test));
    }
    assert!(spends("(= t (without u 10_000))") >= 10_000);
    assert!(spends("(= s (without r 10_000))") >= 10_000);
}

#[test]
fn intersection_and_difference_go_over_the_other_sets_when_they_hold_fewer_members() {
    let made = "(let ((s (collect 10_000 :as #{})) (few #{9000 5 1}) (more #{5 9000 1 2}))";
    let spends = |test: &str| spent(&format!("{made} {test} s)")) - spent(&format!("{made} s)"));
    for test in ["(intersection s few)", "(intersection s more few)", "(difference s few more)"] {
        assert!(spends(test) < 100, "{test} spent {}", spends(test));
    }
}

#[test]
fn an_error_naming_a_value_goes_over_only_what_its_text_shows() {
    let made = [
        "(let ((big (collect (range 1 100_000))) (x 1)) (for (i 200) (set x (cons x big)))",
        "(let ((big (collect (map (fn (i) (list i i)) (range 1 100_000)) :as {})) (x 1)) (for (i 200) (set x (put big :k x)))",
        "(let ((big (collect (range 1 100_000) :as #{})) (x 1)) (for (i 200) (set x (list x big)))",
        "(let ((x (pad \"\" :start 10_000_000 :with \"a\")))",
    ];
    for made in made {
        let named = spent(&format!("{made} (try (+ 1 x) (fn (e k) (length (get e :message)))))"));
        let built = spent(&format!("{made} 1)"));
        assert!(named - built < 100_000, "{made} spent {}", named - built);
    }
}

#[test]
fn raising_an_error_spends_a_step_for_each_waiting_call_and_runs_out_where_it_stands() {
    let down =
        |raised: &str| format!("(fn down (n) (if (= n 0) (try {raised} (fn (e k) 1)) (+ 0 (down (- n 1))))) (down 90)");
    let walked = spent(&down("(first ())")) - spent(&down("1"));
    assert!((90..100).contains(&walked), "{walked}");
    let error = stepped(spent(&down("1")) + 10).load(&down("(first ())")).unwrap_err();
    assert_eq!((error.message(), error.position.column), ("out of steps".to_owned(), 31));
    let deferred = "(fn a (n) (defer (b (+ n 1))) (first 1)) (fn b (n) (defer (a (+ n 1))) (first 1)) (a 0)";
    assert_eq!(deep(20_000).load(deferred).unwrap_err().message(), "out of steps");
}

#[test]
fn an_error_a_spent_budget_or_a_stop_will_drop_walks_no_waiting_call() {
    let started = Instant::now();
    let error = deep(50_000).load("(fn down () (defer (list 1)) (down) 1) (down)").unwrap_err();
    assert_eq!(error.message(), "out of steps");
    assert!(started.elapsed() < Duration::from_secs(3), "{:?}", started.elapsed());
}

#[test]
fn a_form_a_macro_builds_from_shared_parts_loads_or_ends_with_its_budget() {
    let built = |start: &str, form: &str| {
        format!("(macro m () (let ((x '{start})) (for (i 60) (set x (list x x))) {form})) (length (m))")
    };
    assert_eq!(shown(interpreter().load(&built("(1)", "(list 'quote x)"))), "2");
    for form in [built("(1)", "(list 'backquote x)"), built("(_)", "(list 'let (list (list x ''(1 1))) ''(1 1))")] {
        assert_eq!(stepped(100_000).load(&form).unwrap_err().message(), "out of steps", "{form}");
    }
}

#[test]
fn expanding_a_macro_spends_a_step_for_each_part_of_its_arguments_it_walks() {
    let numbers = (0..20_000).map(|i| i.to_string()).collect::<Vec<_>>().join(" ");
    let nested = format!("(macro m (x) x) (length {}(quote ({numbers})){})", "(m ".repeat(90), ")".repeat(90));
    assert_eq!(stepped(200_000).load(&nested).unwrap_err().message(), "out of steps");
    assert!(spent(&nested) > 1_800_000);
}

#[test]
fn a_regex_search_ends_at_the_deadline_or_its_steps_however_long_it_would_run() {
    let searches = [
        r#"(regex:find "ab" "(?~a){999999999}")"#,
        r#"(regex:find-all (pad "" :start 100_000 :with "A") ".*[^A-Z]|[A-Z]")"#,
        r#"(regex:find (pad "" :start 100_000 :with "a") "(?=[a-z]*[0-9])x")"#,
    ];
    for search in searches {
        let (mut interpreter, start) = (timed(100), Instant::now());
        let error = interpreter.load(&format!("(require (ashly regex)) {search}")).unwrap_err();
        assert_eq!(error.message(), "out of time", "{search}");
        assert!(start.elapsed() < Duration::from_secs(2), "{search} took {:?}", start.elapsed());
    }
    let repeated = stepped(100_000).load(&format!("(require (ashly regex)) {}", searches[0])).unwrap_err();
    assert_eq!(repeated.message(), "out of steps");
}

#[test]
fn a_change_in_place_that_runs_out_of_steps_leaves_its_variable_as_it_was() {
    let mut interpreter = interpreter();
    let held =
        "(let ((big (collect (range 1 1000))) (t {:a 1}) (u (collect (map (fn (i) (list i i)) (range 1 1000)) :as {})))
                  (fn peek () (list (first big) (length t)))
                  (fn turn () (set big (reverse big)))
                  (fn widen () (set t (with t u))))";
    interpreter.load(held).unwrap();
    for change in ["(turn)", "(widen)"] {
        interpreter.set_steps(Some(100));
        assert_eq!(interpreter.load(change).unwrap_err().message(), "out of steps", "{change}");
        interpreter.set_steps(None);
        assert_eq!(shown(interpreter.load("(peek)")), "(1 1)", "{change}");
    }
    assert!(spent("(let ((big (collect (range 1 10_000)))) (set big (reverse big)) 1)") > 20_000);
}

#[test]
fn equality_of_packed_vectors_spends_a_step_for_each_element_it_compares() {
    let made = "(let ((a (fill :uint8 100_000)) (b (fill :uint8 100_000 :with 0)) (c (fill :float64 1000)) (d (fill :uint8 99_999)))";
    let spends = |test: &str| spent(&format!("{made} {test} 1)")) - spent(&format!("{made} 1)"));
    assert!((100_000..101_000).contains(&spends("(= a b)")), "{}", spends("(= a b)"));
    assert!((1000..1100).contains(&spends("(= c c)")), "{}", spends("(= c c)"));
    assert!(spends("(= a d)") < 10, "{}", spends("(= a d)"));
}

#[test]
fn a_huge_json_indent_spends_its_spaces_before_it_writes_them() {
    let huge = "(require (ashly json)) (json:string [[1]] :indent 100_000_000_000)";
    assert_eq!(stepped(1000).load(huge).unwrap_err().message(), "out of steps");
    assert_eq!(
        shown(interpreter().load("(require (ashly json)) (json:string [[1]] :indent int64-max)")),
        "1:24: string too long"
    );
}

#[test]
fn gcd_of_large_integers_spends_as_it_goes_and_ends_with_its_budget() {
    const LARGE: &str = "(gcd (pow 7 100_000) (pow 5 120_000))";
    assert_eq!(stepped(1_000_000).load(LARGE).unwrap_err().message(), "out of steps");
    let (mut interpreter, start) = (timed(50), Instant::now());
    assert_eq!(interpreter.load(LARGE).unwrap_err().message(), "out of time");
    assert!(start.elapsed() < Duration::from_secs(5), "{:?}", start.elapsed());
}

#[test]
fn a_sort_ends_with_its_budget_wherever_it_runs_out() {
    let text = "(sort (map (fn (i) (mod (* i 7919) 10007)) (range 0 2000))) 1";
    let all = spent(text);
    for steps in (1..all).step_by(499) {
        assert_eq!(stepped(steps).load(text).unwrap_err().message(), "out of steps", "{steps}");
    }
    assert_eq!(shown(stepped(all).load(text)), "1");
}

#[test]
fn the_analyzer_spends_a_step_for_each_form_it_analyzes() {
    let text = "(macro many (n) (cons 'list (collect (range 0 n)))) (length (many 1000))";
    let few = "(macro many (n) (cons 'list (collect (range 0 n)))) (length (many 0))";
    assert!(spent(text) - spent(few) >= 1000);
}

#[test]
fn try_never_catches_a_budget_running_out() {
    let mut interpreter = stepped(10_000);
    let text = "(let ((n 0)) (while true (try (for (i 1_000_000) i) (fn (e kind) (set n (+ n 1))))))";
    assert_eq!(interpreter.load(text).unwrap_err().kind(), ErrorKind::Budget);
}

#[test]
fn a_script_cannot_raise_a_budget_error_itself() {
    assert_eq!(shown(interpreter().load("(error \"x\" :kind :budget)")), "1:1: not a kind a script raises: :budget");
}

#[test]
fn deferred_forms_run_with_the_budget_still_spent() {
    let mut interpreter = interpreter();
    let printed = Rc::new(RefCell::new(String::new()));
    let into = Rc::clone(&printed);
    interpreter.print(move |piece| into.borrow_mut().push_str(piece));
    let marks = Rc::new(RefCell::new(0));
    let marked = Rc::clone(&marks);
    let mark = move |_: &crate::Arguments<'_>| {
        *marked.borrow_mut() += 1;
        Ok(crate::HostValue::from(true))
    };
    interpreter.give("host", "mark", 0..=0, mark).expect("the function is given");
    shown(interpreter.load("(require (pkg host)) (fn cleanup () (host:mark))"));
    interpreter.set_steps(Some(10_000));
    let text = "(let () (defer (host:mark)) (defer (cleanup)) (defer (print 'unprinted)) (for (i 1_000_000) i))";
    let error = interpreter.load(&format!("(require (pkg host)) {text}")).unwrap_err();
    assert_eq!(error.message(), "out of steps");
    assert_eq!(error.position.column, 100);
    assert_eq!(printed.borrow().as_str(), "");
    assert_eq!(*marks.borrow(), 1);
}

#[test]
fn sleep_wakes_at_the_deadline() {
    let mut interpreter = timed(50);
    let start = Instant::now();
    assert_eq!(interpreter.load("(sleep 10)").unwrap_err().message(), "out of time");
    let slept = start.elapsed();
    assert!(slept >= Duration::from_millis(45) && slept < Duration::from_secs(2), "{slept:?}");
}

#[test]
fn a_call_with_its_budget_spent_ends_at_once() {
    let mut interpreter = stepped(1_000_000);
    shown(interpreter.load("(fn one () 1) (export one)"));
    interpreter.set_steps(Some(0));
    let error = interpreter.call(Some("user"), "one", &[]).unwrap_err();
    assert_eq!(error.message(), "out of steps");
}
