use super::load;

#[test]
fn required_parameters_bind_the_arguments_in_order() {
    assert_eq!(load("(fn f (a b) b) (f 1 2)"), "2");
}

#[test]
fn a_call_passes_exactly_the_required_arguments() {
    assert_eq!(load("(fn f (a) a) (f)"), "1:14: wrong number of arguments: f");
    assert_eq!(load("(fn f (a) a) (f 1 2)"), "1:14: wrong number of arguments: f");
}

#[test]
fn the_arguments_are_evaluated_before_the_function_is_looked_up() {
    assert_eq!(load("(nope (oops))"), "1:7: undefined function: oops");
}

#[test]
fn a_rest_parameter_takes_the_arguments_left_over() {
    assert_eq!(load("(fn f (a &rest r) r) (f 1 2 3)"), "(2 3)");
    assert_eq!(load("(fn f (a &rest r) r) (f 1)"), "()");
}

#[test]
fn a_rest_parameter_without_key_parameters_takes_keywords_as_values() {
    assert_eq!(load("(fn f (&rest r) r) (f :z 1)"), "(:z 1)");
}

#[test]
fn a_key_parameter_binds_the_value_passed_after_its_keyword() {
    assert_eq!(load("(fn f (&key a b) b) (f :b 2 :a 1)"), "2");
}

#[test]
fn a_key_parameter_left_out_without_a_default_is_false() {
    assert_eq!(load("(fn f (&key a) a) (f)"), "false");
}

#[test]
fn a_default_sees_every_parameter_to_its_left() {
    assert_eq!(load("(fn f (a &key (b a) (c b)) c) (f 'x)"), "x");
}

#[test]
fn a_default_is_evaluated_at_each_call_that_leaves_its_key_out() {
    assert_eq!(load("(var n 'x) (fn f (&key (k n)) k) (f) (set n 'y) (f)"), "y");
}

#[test]
fn a_keyword_passed_twice_takes_its_leftmost_value() {
    assert_eq!(load("(fn f (&key a) a) (f :a 1 :a 2)"), "1");
}

#[test]
fn a_rest_parameter_beside_key_parameters_receives_the_keyword_arguments_too() {
    assert_eq!(load("(fn f (&rest r &key a) r) (f :a 1)"), "(:a 1)");
}

#[test]
fn keyword_arguments_come_in_pairs_of_a_known_keyword_and_a_value() {
    for (arguments, error) in
        [(":b 1", "unknown keyword: :b"), (":a", "no value for keyword: :a"), ("1 2", "not a keyword: 1")]
    {
        assert_eq!(load(&format!("(fn f (&key a) a) (f {arguments})")), format!("1:19: {error}"));
    }
}

#[test]
fn an_empty_key_section_takes_no_keywords() {
    assert_eq!(load("(fn f (&key) 1) (f)"), "1");
    assert_eq!(load("(fn f (&key) 1) (f :a 1)"), "1:17: unknown keyword: :a");
}

#[test]
fn a_parameter_named_twice_is_refused() {
    assert_eq!(load("(fn f (a &rest a) 1)"), "1:7: named twice: a");
    assert_eq!(load("(fn f (a &key (a 1)) 1)"), "1:15: named twice: a");
}

#[test]
fn a_parameter_starting_with_an_ampersand_other_than_rest_and_key_is_refused() {
    assert_eq!(load("(fn f (a &optional b) b)"), "1:7: not a name: &optional");
    assert_eq!(load("(lambda (&body b) b)"), "1:9: not a name: &body");
}

#[test]
fn a_keyword_is_refused_as_a_parameter() {
    assert_eq!(load("(fn f (:a) 1)"), "1:7: not a name: :a");
}

#[test]
fn a_parameter_list_holds_required_then_rest_then_key_parameters() {
    let refused = [
        ("(&rest)", "1:7: malformed parameter list"),
        ("(&rest a b)", "1:7: malformed parameter list"),
        ("(&key a &rest b)", "1:7: not a name: &rest"),
        ("(&rest a . b)", "1:7: malformed parameter list"),
        ("(&key a . b)", "1:7: malformed parameter list"),
        ("a", "1:1: malformed parameter list"),
        ("(a . 1)", "1:7: not a name: 1"),
        ("(a . a)", "1:7: named twice: a"),
        ("((a b))", "1:7: not a name: (a b)"),
        ("(&key (a))", "1:13: malformed parameter list"),
        ("(&key (a 1 2))", "1:13: malformed parameter list"),
    ];
    for (parameters, error) in refused {
        assert_eq!(load(&format!("(fn f {parameters} 1)")), error);
    }
}

#[test]
fn the_wrong_number_of_arguments_error_cuts_a_scripts_function_name_after_40_characters() {
    let name = "a".repeat(200);
    let text = format!("(fn {name} (x) x) ({name} 1 2)");
    assert_eq!(load(&text), format!("1:213: wrong number of arguments: {}...", &name[..40]));
}

#[test]
fn a_dotted_parameter_lists_tail_takes_the_arguments_left_over() {
    assert_eq!(load("(fn f (a . r) (list a r)) (list (f 1) (f 1 2 3))"), "((1 ()) (1 (2 3)))");
    assert_eq!(load("(call (lambda (a b . r) r) 1 2 3)"), "(3)");
    assert_eq!(load("(flet ((f (a . r) r)) (f 1 2))"), "(2)");
    assert_eq!(load("(macro m (a . body) `(list ,@body ,a)) (m 1 2 3)"), "(2 3 1)");
    assert_eq!(load("(fn f (a . r) r) (f)"), "1:18: wrong number of arguments: f");
}
