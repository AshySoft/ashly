use super::{LONG, load};

const COUNTER: &str = "(fn counter (last) (let ((n 0)) (fn (end) (if (< n last) (set n (+ n 1)) end))))";

fn each(cases: &[(&str, &str)]) {
    for (form, shown) in cases {
        assert_eq!(load(&format!("{COUNTER}\n{form}")), *shown, "{form}");
    }
}

#[test]
fn chain_gives_the_things_in_things() {
    each(&[
        ("(list (chain '((1 2) () (3))) (chain ()) (chain '(())))", "((1 2 3) () ())"),
        ("(chain '((1 (2)) 2 {a 1}))", "(1 (2) 0 1 (a 1))"),
        ("(chain '(\"ab\" \"c\"))", "(\"a\" \"b\" \"c\")"),
        ("(list (chain 4) (chain {a 1 b 2}))", "((0 0 1 0 1 2) (a 1 b 2))"),
        (&format!("(length (chain (repeat '((1 2)) :n {LONG})))"), &(2 * LONG).to_string()),
    ]);
}

#[test]
fn chain_of_a_generator_is_a_generator() {
    each(&[
        ("(fn? (chain (counter 3)))", "true"),
        ("(collect (chain (counter 4)))", "(0 0 1 0 1 2 0 1 2 3)"),
        ("(collect (chain (map (fn (n) (counter n)) (counter 3))))", "(1 1 2 1 2 3)"),
        ("(collect (chain (generator '(() () (1) () (2 3) ()))))", "(1 2 3)"),
        ("(list (collect (chain (counter 0))) (collect (chain (generator '(())))))", "(() ())"),
        ("(find (fn (x) (= x 9)) (chain (counter 1000000000)))", "9"),
    ]);
}

#[test]
fn chain_of_a_list_holding_a_generator_is_a_generator() {
    each(&[
        ("(let ((g (chain (list '(a) (counter 2) 1)))) (list (fn? g) (collect g)))", "(true (a 1 2 0))"),
        ("(find 'even? (chain (list (counter 1) (counter 1000000000))))", "2"),
    ]);
}

#[test]
fn an_ended_chain_stays_ended() {
    each(&[("(let ((g (chain (counter 2)))) (list (collect g) (collect g) (call g 'x)))", "((0 0 1) () x)")]);
}

#[test]
fn chain_takes_things_that_hold_things() {
    each(&[
        ("(list\n  (chain '((1) a)))", "3:3: not a list, a vector, a table, a string, an integer or a generator: a"),
        ("(chain 'ab)", "2:1: not a list, a vector, a table, a string, an integer or a generator: ab"),
        (
            "(collect (chain (generator '((1) a))))",
            "2:1: not a list, a vector, a table, a string, an integer or a generator: a",
        ),
    ]);
}

#[test]
fn steps_over_generators_compose() {
    each(&[
        ("(collect (chain (map 'reverse (partition (counter 10) 4))))", "(4 3 2 1 8 7 6 5 10 9)"),
        ("(chain (map 'reverse (partition '(1 2 3 4 5 6) 4)))", "(4 3 2 1 6 5)"),
    ]);
}
