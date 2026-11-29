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
        ("(map 'generator? (flatten (list (list (generator '(1))) 2)))", "(true false)"),
        ("(list\n  (flatten 'a))", "2:3: not a list, a vector, a table, a string, an integer or a generator: a"),
    ]);
}

#[test]
fn flatten_of_a_generator_is_a_generator() {
    each(&[
        (
            "(let ((g (flatten (generator '(1 (2 (3)) () (()) 4))))) (list (generator? g) (collect g) (call g 'x)))",
            "(true (1 2 3 4) x)",
        ),
        ("(list (collect (flatten (generator ()))) (collect (flatten (generator '(()))))) ", "(() ())"),
        ("(find 'zero? (flatten (generator (always '(1 (0))))))", "0"),
        ("(let ((g (flatten (generator '((1 2))))))  (list (call g ()) (call g ()) (call g ())))", "(1 2 ())"),
    ]);
}
