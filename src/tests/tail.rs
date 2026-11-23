use super::{DEPTH_LIMIT, load};

const TURNS: usize = DEPTH_LIMIT * 3;

fn looped(definitions: &str) -> String {
    load(&format!("{definitions} (count {TURNS})"))
}

#[test]
fn a_call_ending_a_function_costs_no_depth() {
    assert_eq!(looped("(fn count (n) (if (= n 0) 'done (count (- n 1))))"), "done");
}

#[test]
fn functions_ending_in_calls_to_each_other_cost_no_depth() {
    let odd = "(fn odd (n) (if (= n 0) 'odd (count (- n 1))))";
    assert_eq!(looped(&format!("{odd} (fn count (n) (if (= n 0) 'even (odd (- n 1))))")), "even");
}

#[test]
fn a_call_ending_a_let_progn_flet_or_block_costs_no_depth() {
    assert_eq!(looped("(fn count (n) (let ((m (- n 1))) (if (= m 0) 'done (count m))))"), "done");
    assert_eq!(looped("(fn count (n) (progn 1 (if (= n 0) 'done (count (- n 1)))))"), "done");
    assert_eq!(looped("(fn count (n) (flet ((less () (- n 1))) (if (= n 0) 'done (count (less)))))"), "done");
    assert_eq!(looped("(fn count (n) (block b (if (= n 0) (return-from b 'done) (count (- n 1)))))"), "done");
}

#[test]
fn a_call_returned_from_a_functions_block_costs_no_depth() {
    assert_eq!(looped("(fn count (n) (progn (if (= n 0) 1 (return-from count (count (- n 1)))) 'done))"), "done");
    assert_eq!(looped("(fn count (n) (if (= n 0) 'done (list 1 (return-from count (count (- n 1))))))"), "done");
}

#[test]
fn local_functions_ending_in_calls_to_each_other_cost_no_depth() {
    let text = "(fn count (n) (flet ((a (n) (if (= n 0) 'done (b n))) (b (n) (a (- n 1)))) (a n)))";
    assert_eq!(looped(text), "done");
}

#[test]
fn call_and_apply_ending_a_function_cost_no_depth() {
    assert_eq!(looped("(fn count (n) (if (= n 0) 'done (call 'count (- n 1))))"), "done");
    assert_eq!(looped("(fn count (n) (if (= n 0) 'done (apply 'count (list (- n 1)))))"), "done");
    assert_eq!(looped("(fn count (n) (call (lambda (m) (if (= m 0) 'done (count (- m 1)))) n))"), "done");
}

#[test]
fn a_tail_call_with_rest_and_key_parameters_costs_no_depth() {
    let text = "(fn count (n &rest r &key (m (- n 1))) (if (= n 0) (list m r) (count m :m (- m 1))))";
    assert_eq!(looped(text), "(-1 (:m -1))");
}

#[test]
fn a_call_is_not_a_tail_call_while_its_block_can_still_be_returned_to() {
    let text = "(fn f (g) (call g 1)) (fn early () (f (lambda (x) (return-from early (+ x 1))))) (list (early))";
    assert_eq!(load(text), "(2)");
    let local = "(fn f () (flet ((out () (return-from f 'out))) (progn (out) 'in))) (f)";
    assert_eq!(load(local), "out");
}

#[test]
fn a_tail_call_takes_arguments_reading_the_variables_it_replaces() {
    assert_eq!(load("(fn f (a b n) (if (= n 0) (list a b) (f b a (- n 1)))) (f 1 2 5)"), "(2 1)");
    assert_eq!(load("(fn f (a) (g (+ a 1) a (list a))) (fn g (x &rest r) (list x r)) (f 1)"), "(2 (1 (1)))");
}

#[test]
fn each_turn_of_a_tail_call_loop_makes_its_own_bindings() {
    let text = "(fn f (n made) (if (= n 0) made (f (- n 1) (cons (lambda () n) made))))
        (let ((made (f 3 ()))) (list (call (car made)) (call (car (cdr made)))))";
    assert_eq!(load(text), "(1 2)");
}
