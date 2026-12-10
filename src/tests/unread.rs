use std::cell::RefCell;
use std::rc::Rc;

use super::{interpreter, load, shown};
use crate::modules::{CORE, core_text};

const USED: &str = "(list (or false (map 'abs '(-1 2))) (reduce '+ '(1 2) 0) (typecase 1 (:int 'whole)))";

#[test]
fn every_form_of_cores_text_starts_a_line_and_is_read_at_its_first_use_or_all_at_once() {
    let text = core_text(CORE).unwrap();
    let starts = text.lines().filter(|line| !line.is_empty() && !line.starts_with([' ', ')']));
    let forms = starts.clone().filter(|line| line.starts_with("(fn ") || line.starts_with("(macro ")).count();
    assert_eq!(starts.filter(|line| line.starts_with("(export ")).count() + forms, text.matches("\n\n").count() + 1);
    let mut interpreter = interpreter();
    assert_eq!(interpreter.unread.len(), forms);
    shown(interpreter.load("(map 'abs '(1))"));
    assert!(interpreter.unread.len() < forms);
    interpreter.ready_all();
    assert!(interpreter.unread.is_empty());
    assert_eq!(shown(interpreter.load(USED)), "((1 2) 3 whole)");
}

#[test]
fn a_first_use_of_cores_functions_and_macros_spends_the_steps_of_a_second() {
    let mut interpreter = interpreter();
    let mut spent = || {
        interpreter.set_steps(Some(1_000_000));
        assert_eq!(shown(interpreter.load(USED)), "((1 2) 3 whole)");
        interpreter.steps_left()
    };
    assert_eq!(spent(), spent());
}

#[test]
fn a_first_use_lists_none_of_cores_code_and_profiles_none_of_the_values_its_compiling_makes() {
    let mut interpreter = interpreter();
    let listed = Rc::new(RefCell::new(String::new()));
    let into = Rc::clone(&listed);
    interpreter.disassemble(move |listing| into.borrow_mut().push_str(listing));
    let mut profiled = || {
        interpreter.clear_profile();
        interpreter.set_profiling(true);
        shown(interpreter.load(USED));
        interpreter.set_profiling(false);
        let functions = interpreter.profile_report().functions;
        let mut made: Vec<_> = functions.into_iter().map(|function| (function.placed, function.made)).collect();
        made.retain(|(_, made)| !made.is_empty());
        made.sort();
        made
    };
    assert_eq!(profiled(), profiled());
    assert!(!listed.borrow().contains("ashly:"), "{}", listed.borrow());
}

#[test]
fn a_first_use_keeps_the_values_and_the_error_of_the_calls_waiting_for_it() {
    assert_eq!(load("(fn f (a b) (list a (map (fn (n) (+ n a)) (list b a)) (or false b) a)) (f 1 2)"), "(1 (3 2) 2 1)");
    assert_eq!(
        load(
            "(fn f () (defer (filter 'odd? (map 'abs '(1 2)))) (error \"x\" :data {:n '(1 2)}))
             (try (f) (fn (e k) (get e :data)))"
        ),
        "{:n (1 2)}"
    );
}
