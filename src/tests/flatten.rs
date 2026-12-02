use super::{LONG, digits, load};

fn each(cases: &[(&str, &str)]) {
    for (form, shown) in cases {
        assert_eq!(load(form), *shown, "{form}");
    }
}

#[test]
fn flatten_opens_every_list_among_the_items() {
    each(&[
        (
            "(list (flatten '(1 (2 (3 ())) 4)) (flatten ()) (flatten '(() (()))) (flatten '(1 2)))",
            "((1 2 3 4) () () (1 2))",
        ),
        ("(flatten '((((1)) 2) (3 ((4) 5))))", "(1 2 3 4 5)"),
        (&format!("(length (flatten (collect (take (cycle '((1) 2)) {}))))", 2 * LONG), &digits(2 * LONG)),
        (&format!("(let ((l '(1))) (for (_ {LONG}) (set l (list l 2))) (length (flatten l)))"), &digits(LONG + 1)),
    ]);
}

#[test]
fn flatten_opens_only_lists() {
    each(&[
        ("(flatten '(\"ab\" ({a (1)}) false :k))", "(\"ab\" {a (1)} false :k)"),
        ("(list (flatten 3) (flatten {a '(1 2) b ()}) (flatten \"ab\"))", "((0 1 2) (a 1 2 b) (\"a\" \"b\"))"),
        ("(map 'stream? (flatten (list (list (stream '(1))) 2)))", "(true false)"),
        ("(list\n  (flatten 'a))", "2:3: not of type :series: a"),
    ]);
}

#[test]
fn flatten_of_a_stream_is_a_stream() {
    each(&[
        (
            "(let ((g (flatten (stream '(1 (2 (3)) () (()) 4))))) (list (stream? g) (collect g) (call g 'x)))",
            "(true (1 2 3 4) x)",
        ),
        ("(list (collect (flatten (stream ()))) (collect (flatten (stream '(()))))) ", "(() ())"),
        ("(find 'zero? (flatten (stream (always '(1 (0))))))", "0"),
        ("(let ((g (flatten (stream '((1 2))))))  (list (call g ()) (call g ()) (call g ())))", "(1 2 ())"),
    ]);
}
