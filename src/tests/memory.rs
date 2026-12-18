use std::cell::RefCell;
use std::thread;

use super::interpreter;
use crate::layout::Counted;
use crate::{Function, HostValue, Interpreter, Value};

thread_local! {
    static HOST: RefCell<Option<Interpreter>> = const { RefCell::new(None) };
}

fn held(interpreter: &mut Interpreter) -> Counted<Function> {
    let Ok(Value::Function(held)) = interpreter.load("(const held (fn () 1)) held").map(HostValue::into_value) else {
        panic!("a function")
    };
    held
}

#[test]
fn an_interpreter_a_thread_local_holds_drops_as_its_thread_ends_whichever_thread_local_ends_first() {
    thread::spawn(|| {
        HOST.with(|_| ());
        let mut interpreter = interpreter();
        interpreter.load("(let ((f 1)) (set f (fn () (list f))) 1)").unwrap();
        HOST.with(|host| host.replace(Some(interpreter)));
    })
    .join()
    .expect("the thread ends");
}

#[test]
fn a_closure_set_into_a_binding_it_captures_is_freed_when_its_call_returns() {
    let mut interpreter = interpreter();
    let held = held(&mut interpreter);
    interpreter.load("(let ((f 1)) (set f (fn () (list f held))) 1)").unwrap();
    assert_eq!(Counted::count(&held), 2);
}

#[test]
fn a_cycle_through_two_closures_is_freed_when_its_call_returns() {
    let mut interpreter = interpreter();
    let held = held(&mut interpreter);
    interpreter.load("(let ((a 1)) (let ((b (fn () (list a held)))) (set a (fn () b))) 1)").unwrap();
    assert_eq!(Counted::count(&held), 2);
}

#[test]
fn a_cycle_the_host_holds_survives_each_call_until_the_host_lets_it_go() {
    let mut interpreter = interpreter();
    let held = held(&mut interpreter);
    let cycle = interpreter.load("(let ((f 1)) (set f (fn () (list f held))))").map(HostValue::into_value);
    let Ok(Value::Function(cycle)) = cycle else { panic!("a function") };
    interpreter.load("1").unwrap();
    assert_eq!((Counted::count(&cycle), Counted::count(&held)), (2, 3));
    drop(cycle);
    interpreter.read("1").unwrap();
    assert_eq!(Counted::count(&held), 2);
}

#[test]
fn a_cycle_waits_for_values_made_in_proportion_to_what_the_script_keeps() {
    let cycle = "(let ((f 1)) (set f (fn () (list f held))) 1)";
    for state in [
        "(collect (range 1 1000))",
        "(collect (map (fn (i) (list i i)) (range 1 1000)) :as {})",
        "(collect (range 1 1000) :as [])",
    ] {
        let mut interpreter = interpreter();
        let held = held(&mut interpreter);
        interpreter.load(&format!("(let ((state ())) (fn keep (x) (set state x) 1)) (keep {state})")).unwrap();
        for waiting in 1..=3 {
            interpreter.load(cycle).unwrap();
            assert_eq!(Counted::count(&held), 2 + waiting, "{state}");
        }
        interpreter.load("(for (i 20_000) (list i))").unwrap();
        assert_eq!(Counted::count(&held), 2, "{state}");
        interpreter.load("(keep ())").unwrap();
        interpreter.load("(for (i 20_000) (list i))").unwrap();
        interpreter.load(cycle).unwrap();
        assert_eq!(Counted::count(&held), 2, "{state}");
    }
}

#[test]
fn dropping_the_interpreter_frees_the_cycles_its_globals_held() {
    let mut interpreter = interpreter();
    let held = held(&mut interpreter);
    interpreter.load("(const ring (let ((f 1)) (set f (fn () (list f held)))))").unwrap();
    drop(interpreter);
    assert_eq!(Counted::count(&held), 1);
}

#[test]
fn dropping_the_interpreter_frees_a_cycle_through_a_constant_put_in_place() {
    let mut interpreter = interpreter();
    let held = held(&mut interpreter);
    interpreter.load("(const keep (let ((kept (list held))) (fn (f) (set kept (cons f kept)) 1)))").unwrap();
    interpreter.load("(call keep (fn () (call keep 1)))").unwrap();
    drop(interpreter);
    assert_eq!(Counted::count(&held), 1);
}

#[test]
fn a_cycle_through_a_comma_is_freed_when_its_call_returns() {
    let mut interpreter = interpreter();
    let held = held(&mut interpreter);
    interpreter.load("(let ((b 1)) (set b `(x `(y ,,(fn () (list b held))))) 1)").unwrap();
    assert_eq!(Counted::count(&held), 2);
}

#[test]
fn a_cycle_through_a_vector_of_any_values_is_freed_when_its_call_returns() {
    for cycle in [
        "(list (fn () (list b kept)))",
        "(vector :any (fn () (list b kept)))",
        "(put (collect 100 :as []) 5 (fn () (list b kept)))",
    ] {
        let mut interpreter = interpreter();
        let held = held(&mut interpreter);
        interpreter.load(&format!("(let ((kept held) (b 1)) (set b {cycle}) (set b `[[,b] ,(fn () b)]) 1)")).unwrap();
        assert_eq!(Counted::count(&held), 2, "{cycle}");
    }
}

#[test]
fn what_the_calls_an_error_leaves_held_is_freed_when_a_try_catches_it() {
    let mut interpreter = interpreter();
    let held = held(&mut interpreter);
    let deep = "(fn deep (n x) (if (= n 0) (first 1) (list x (deep (- n 1) x))))";
    interpreter.load(&format!("{deep} (for (i 50) (try (deep 20 held) (fn (e k) i)))")).unwrap();
    assert_eq!(Counted::count(&held), 2);
}

const RECURSIVE: &str = "(let ((kept held)) (method m ([n :int]) (if (= n 0) kept (m (- n 1))))) (m 3)";

#[test]
fn a_recursive_method_that_has_run_is_freed_when_a_later_load_replaces_it() {
    let mut interpreter = interpreter();
    let held = held(&mut interpreter);
    interpreter.load(RECURSIVE).unwrap();
    interpreter.load("(method m ([n :int]) n)").unwrap();
    assert_eq!(Counted::count(&held), 2);
}

#[test]
fn dropping_the_interpreter_frees_a_recursive_method_that_has_run() {
    let mut interpreter = interpreter();
    let held = held(&mut interpreter);
    interpreter.load(RECURSIVE).unwrap();
    drop(interpreter);
    assert_eq!(Counted::count(&held), 1);
}

#[test]
fn dropping_the_interpreter_frees_a_chain_of_constants_each_a_function_reading_the_last() {
    let chain = (1..60_000).map(|i| format!("(const f{i} (fn () f{}))", i - 1)).collect::<Vec<_>>().join(" ");
    let mut interpreter = interpreter();
    assert_eq!(
        interpreter.load(&format!("(const f0 (fn () 1)) {chain} (call (call (call f2)))")).unwrap().to_string(),
        "1"
    );
    drop(interpreter);
}

#[test]
fn values_nested_past_the_stacks_reach_are_freed_however_each_holds_the_last() {
    let wraps = [
        "(cons x ())",
        "(cons 1 x)",
        "(cons x x)",
        "(cons (list x) x)",
        "(cons {:a x} x)",
        "(list (hold x) x)",
        "(hold x)",
        "{:a x :b x}",
        "(vector :any x x)",
        "(kept :x x)",
        "(stream (list x))",
        "(stream [x])",
        "(stream {:a x})",
        "(let ((s (stream (list x x)))) (next s) s)",
        "(map 'identity (stream (list x)))",
        "``#{,,x}",
        "``#{,@,x}",
        "(list ``#{,,x} x)",
        "(kept :x ``#{1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 ,,x})",
    ];
    for wrap in wraps {
        let text = format!(
            "(fn hold (x) (fn () x)) (record kept x)
             (let ((x ()) (also ())) (for (i 100_000) (set x {wrap}) (if (= i 50_000) (set also x) ())) 1)"
        );
        assert_eq!(interpreter().load(&text).unwrap().to_string(), "1", "{wrap}");
    }
}
