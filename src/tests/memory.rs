use std::rc::Rc;

use super::interpreter;
use crate::{Function, Interpreter, Value};

fn held(interpreter: &mut Interpreter) -> Rc<Function> {
    let Ok(Value::Function(held)) = interpreter.load("(var held (lambda () 1)) held") else { panic!("a function") };
    held
}

#[test]
fn a_closure_set_into_a_binding_it_captures_is_freed_when_its_call_returns() {
    let mut interpreter = interpreter();
    let held = held(&mut interpreter);
    interpreter.load("(let ((kept held) (f 1)) (set f (lambda () f)) 1)").unwrap();
    assert_eq!(Rc::strong_count(&held), 2);
}

#[test]
fn a_cycle_through_two_closures_is_freed_when_its_call_returns() {
    let mut interpreter = interpreter();
    let held = held(&mut interpreter);
    interpreter.load("(let ((kept held) (a 1)) (let ((b (lambda () a))) (set a (lambda () b))) 1)").unwrap();
    assert_eq!(Rc::strong_count(&held), 2);
}

#[test]
fn a_cycle_the_host_holds_survives_each_call_until_the_host_lets_it_go() {
    let mut interpreter = interpreter();
    let Ok(Value::Function(cycle)) = interpreter.load("(let ((f 1)) (set f (lambda () f)))") else {
        panic!("a function")
    };
    interpreter.load("1").unwrap();
    assert_eq!(Rc::strong_count(&cycle), 2);
    let freed = Rc::downgrade(&cycle);
    drop(cycle);
    interpreter.read("1").unwrap();
    assert!(freed.upgrade().is_none());
}

#[test]
fn dropping_the_interpreter_frees_the_cycles_its_globals_held() {
    let mut interpreter = interpreter();
    let held = held(&mut interpreter);
    interpreter.load("(var cycle (let ((kept held) (f 1)) (set f (lambda () f))))").unwrap();
    drop(interpreter);
    assert_eq!(Rc::strong_count(&held), 1);
}

#[test]
fn a_cycle_through_a_comma_is_freed_when_its_call_returns() {
    let mut interpreter = interpreter();
    let held = held(&mut interpreter);
    interpreter.load("(let ((kept held) (b 1)) (set b `(x `(y ,,(lambda () b)))) 1)").unwrap();
    assert_eq!(Rc::strong_count(&held), 2);
}
