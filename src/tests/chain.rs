use super::{LONG, digits, load};

const COUNTER: &str = "(fn counter (last) (let ((n 0)) (stream (fn (end) (if (< n last) (set n (+ n 1)) end)))))";

fn each(cases: &[(&str, &str)]) {
    for (form, shown) in cases {
        assert_eq!(load(&format!("{COUNTER}\n{form}")), *shown, "{form}");
    }
}

#[test]
fn chain_gives_the_items_in_series() {
    each(&[
        ("(list (chain '((1 2) () (3))) (chain ()) (chain '(())))", "((1 2 3) () ())"),
        ("(chain '((1 (2)) [2 3] {a 1} \"b\"))", "(1 (2) 2 3 (a 1) \"b\")"),
        ("(chain '(\"ab\" \"c\"))", "(\"a\" \"b\" \"c\")"),
        ("(list (chain 0) (chain {a 1 b 2}))", "(() (a 1 b 2))"),
        ("(chain (map 'collect '(2 3)))", "(0 1 0 1 2)"),
        (&format!("(length (chain (collect (take (repeat '(1 2)) {LONG}))))"), &digits(2 * LONG)),
    ]);
}

#[test]
fn chain_of_a_stream_is_a_stream() {
    each(&[
        ("(stream? (chain (counter 3)))", "true"),
        ("(collect (chain (map 'collect (counter 4))))", "(0 0 1 0 1 2 0 1 2 3)"),
        ("(collect (chain (map (fn (n) (counter n)) (counter 3))))", "(1 1 2 1 2 3)"),
        ("(collect (chain (stream '(() () (1) () (2 3) ()))))", "(1 2 3)"),
        ("(list (collect (chain (counter 0))) (collect (chain (stream '(())))))", "(() ())"),
        ("(find (fn (x) (= x 9)) (chain (map 'list (counter 1000000000))))", "9"),
    ]);
}

#[test]
fn chain_of_a_list_holding_a_stream_is_a_stream() {
    each(&[
        ("(let ((g (chain (list '(a) (counter 2) [0])))) (list (stream? g) (collect g)))", "(true (a 1 2 0))"),
        ("(find 'even? (chain (list (counter 1) (counter 1000000000))))", "2"),
    ]);
}

#[test]
fn an_ended_chain_stays_ended() {
    each(&[("(let ((g (chain (map 'list (counter 2))))) (list (collect g) (collect g) (call g 'x)))", "((1 2) () x)")]);
}

#[test]
fn chain_takes_a_series_that_holds_series() {
    each(&[
        ("(list\n  (chain '((1) a)))", "3:3: not of type :collection or :stream: a"),
        ("(chain '((1) 2))", "2:1: not of type :collection or :stream: 2"),
        ("(chain (range 1 4))", "2:1: not of type :collection or :stream: 1"),
        ("(chain 3)", "2:1: not of type :collection or :stream: 0"),
        ("(chain [5])", "2:1: not of type :collection or :stream: 5"),
        ("(chain (list (pow 2 64)))", "2:1: not of type :collection or :stream: 18_446_744_073_709_551_616"),
        ("(collect (chain (counter 3)))", "2:1: not of type :collection or :stream: 1"),
        ("(collect (chain (list (counter 1) 7)))", "2:1: not of type :collection or :stream: 7"),
        ("(chain 'ab)", "2:1: not of type :series: ab"),
        ("(collect (chain (stream '((1) a))))", "2:1: not of type :collection or :stream: a"),
    ]);
}

#[test]
fn steps_over_streams_compose() {
    each(&[
        ("(collect (chain (map 'reverse (partition (counter 10) 4))))", "(4 3 2 1 8 7 6 5 10 9)"),
        ("(chain (map 'reverse (partition '(1 2 3 4 5 6) 4)))", "(4 3 2 1 6 5)"),
    ]);
}
