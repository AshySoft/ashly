use super::{LONG, interpreter, load, shown};

#[test]
fn while_runs_its_forms_until_its_test_gives_false() {
    assert_eq!(
        load("(var seen ()) (var n 3) (while (> n 0) (set seen (cons n seen)) (set n (- n 1))) seen"),
        "(1 2 3)"
    );
    assert_eq!(load("(var n 0) (while (begin (set n (+ n 1)) (< n 5)) ()) n"), "5");
}

#[test]
fn while_returns_the_empty_list_however_often_it_runs() {
    assert_eq!(load("(list (while false 1) (let ((n 2)) (while (> n 0) (set n (- n 1)))))"), "(() ())");
}

#[test]
fn only_false_ends_a_while() {
    assert_eq!(load("(block b (let ((n 0)) (while () (set n (+ n 1)) (if (= n 3) (return b n) ()))))"), "3");
    assert_eq!(load("(block b (let ((n 0)) (while n (set n (+ n 1)) (if (= n 3) (return b n) ()))))"), "3");
}

#[test]
fn a_constant_test_loops_until_the_loop_is_left() {
    for test in ["true", "()", "0", "1.5", "\"\"", ":go", "'go", "'(a)", "{}", "{a 1}", "(fn () 1)"] {
        let text =
            format!("(let ((n 0)) (list (block b (while {test} (set n (+ n 1)) (if (= n 3) (return b n) ()))) n))");
        assert_eq!(load(&text), "(3 3)", "{test}");
    }
    assert_eq!(load("(var n 0) (list (while false (set n 1)) n)"), "(() 0)");
}

#[test]
fn an_event_loop_is_an_endless_while_a_block_is_returned_from() {
    let text = "(fn run (events)
          (let ((handled ()))
            (block done
              (while true
                (if (empty? events) (return done (list 'quiet handled))
                    (equal (car events) 'quit) (return done (list 'quit handled))
                    (set handled (cons (car events) handled)))
                (set events (cdr events))))))
        (list (run '(a b)) (run '(a quit b)) (run ()))";
    assert_eq!(load(text), "((quiet (b a)) (quit (a)) (quiet ()))");
}

#[test]
fn while_sets_its_functions_own_variables() {
    let text =
        "(fn digits (n) (let ((made ())) (while (> n 0) (set made (cons (mod n 2) made) n (/ n 2))) made)) (digits 10)";
    assert_eq!(load(text), "(1 0 1 0)");
}

#[test]
fn a_binding_made_in_a_while_is_fresh_each_turn() {
    let text = "(let ((n 0) (made ()))
        (while (< n 3) (let ((here n)) (set made (cons (fn () here) made))) (set n (+ n 1)))
        (map (fn (f) (call f)) made))";
    assert_eq!(load(text), "(2 1 0)");
}

#[test]
fn a_while_may_stand_among_values_and_be_left_with_one() {
    assert_eq!(load("(list 1 (block b (while true (return b 2))) 3)"), "(1 2 3)");
    assert_eq!(load("(list 1 (let ((n 2)) (while (> n 0) (list n (set n (- n 1))))) 3)"), "(1 () 3)");
    assert_eq!(load("(fn f (n) (while true (if (= n 0) (return f 'done) ()) (set n (- n 1)))) (f 9)"), "done");
    assert_eq!(load("(list (block b (while (return b 1) 2)))"), "(1)");
    let text =
        "(list 1 (block b (let ((n 0)) (while true (call (fn () (if (= n 3) (return b n) (set n (+ n 1)))))))) 5)";
    assert_eq!(load(text), "(1 3 5)");
}

#[test]
fn whiles_and_fors_nest() {
    let text = "(let ((n 0) (seen ()))
        (while (< n 2) (for (x 2) (set seen (cons (list n x) seen))) (set n (+ n 1)))
        (for (x 2) (let ((m 0)) (while (< m 2) (set seen (cons (+ x m) seen) m (+ m 1)))))
        seen)";
    assert_eq!(load(text), "(2 1 1 0 (1 1) (1 0) (0 1) (0 0))");
}

#[test]
fn a_while_runs_long_without_costing_depth() {
    assert_eq!(load(&format!("(let ((n {LONG})) (while (> n 0) (set n (- n 1))) n)")), "0");
}

#[test]
fn a_call_in_a_while_is_not_in_tail_position() {
    assert_eq!(load("(fn f (n) (while (> n 0) (f (- n 1)) (return f n)) 'out) (f 3)"), "3");
}

#[test]
fn macros_expand_in_a_whiles_test_and_forms() {
    assert_eq!(load("(let ((n 0)) (while (and (< n 9) (or false (< n 4))) (and true (set n (+ n 1)))) n)"), "4");
    assert_eq!(
        load("(expand-all '(while (and a b) (or c d e)))"),
        "(while (if a b false) (let ((g1 c)) (if g1 g1 (let ((g2 d)) (if g2 g2 e)))))"
    );
}

#[test]
fn a_malformed_while_is_refused() {
    for text in ["(while)", "(while true)", "(while . true)", "(while true . 1)"] {
        assert_eq!(load(text), "1:1: malformed while");
    }
}

#[test]
fn an_error_in_a_while_stands_where_it_is() {
    assert_eq!(load("(list\n  (while (car 1)\n    2))"), "2:10: not a list: 1");
    assert_eq!(load("(list\n  (while true\n    (car 1)))"), "3:5: not a list: 1");
    assert_eq!(load("(list\n  (while x 1))"), "2:3: undefined variable: x");
}

#[test]
fn while_is_a_reserved_name() {
    assert_eq!(load("(fn while (x) x)"), "1:1: reserved name: while, write #/while to define your own");
}

#[test]
fn a_definition_does_not_stand_in_a_while() {
    assert_eq!(load("(while false (fn f () 1))"), "1:14: misplaced fn");
    assert_eq!(load("(while false (var v 1))"), "1:14: misplaced var");
}

#[test]
fn an_endless_while_heeds_the_stop_flag() {
    let mut interpreter = interpreter();
    let flag = interpreter.stop_flag();
    let stopped = std::thread::scope(|scope| {
        scope.spawn(move || flag.store(true, std::sync::atomic::Ordering::Relaxed));
        interpreter.load("(while true 1)")
    });
    assert!(shown(stopped).ends_with(": stopped"));
}

#[test]
fn until_runs_its_forms_until_its_test_gives_anything_but_false() {
    assert_eq!(load("(var n 0) (list (until (= n 3) (set n (+ n 1))) n)"), "(() 3)");
    assert_eq!(load("(var n 0) (until n (set n 9)) n"), "0");
    assert_eq!(load("(var n 0) (until () (set n 9)) n"), "0");
    assert_eq!(load("(var s ()) (var n 0) (until (= n 3) (set s (cons n s)) (set n (+ n 1))) s"), "(2 1 0)");
    assert_eq!(load("(list (block b (until false (return b 1))))"), "(1)");
}

#[test]
fn an_until_whose_test_is_constantly_false_loops_until_it_is_left() {
    assert_eq!(load("(let ((n 0)) (block b (until false (set n (+ n 1)) (if (= n 3) (return b n) ()))))"), "3");
}

#[test]
fn until_is_a_prelude_macro_taking_a_test_and_a_form_or_more() {
    assert_eq!(load("(expand '(until a b c))"), "(while (not a) b c)");
    for text in ["(until)", "(until true)"] {
        assert_eq!(load(text), "1:1: wrong number of arguments: until");
    }
    assert_eq!(load("(list\n  (until (car 1)\n    2))"), "2:10: not a list: 1");
    assert_eq!(load("(list\n  (until x 1))"), "2:3: undefined variable: x");
    assert_eq!(load("(fn until (x) x)"), "1:1: reserved name: until, write #/until to define your own");
}
