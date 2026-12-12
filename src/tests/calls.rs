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
fn an_argument_is_read_before_a_later_argument_sets_its_variable() {
    assert_eq!(load("(let ((a 1)) (+ a (begin (set a 5) a)))"), "6");
    assert_eq!(load("(let ((a 1)) (list (< a (begin (set a 0) 2)) a))"), "(true 0)");
}

#[test]
fn a_rest_parameter_takes_the_arguments_left_over() {
    assert_eq!(load("(fn f (a r...) r) (f 1 2 3)"), "(2 3)");
    assert_eq!(load("(fn f (a r...) r) (f 1)"), "()");
}

#[test]
fn a_rest_parameter_without_keyword_parameters_takes_keywords_as_values() {
    assert_eq!(load("(fn f (r...) r) (f :z 1)"), "(:z 1)");
}

#[test]
fn a_keyword_parameter_binds_the_value_passed_after_its_keyword() {
    assert_eq!(load("(fn f (:a false :b false) b) (f :b 2 :a 1)"), "2");
}

#[test]
fn a_keyword_parameter_left_out_takes_its_default() {
    assert_eq!(load("(fn f (:a false) a) (f)"), "false");
}

#[test]
fn a_default_sees_every_parameter_to_its_left() {
    assert_eq!(load("(fn f (a :b a :c b) c) (f 'x)"), "x");
}

#[test]
fn a_default_is_evaluated_at_each_call_that_leaves_its_key_out() {
    assert_eq!(load("(let ((n 'x)) (fn f (:k n) k) (f) (set n 'y) (f))"), "y");
}

#[test]
fn a_keyword_given_twice_is_an_error() {
    assert_eq!(load("(fn f (:a false) a) (f :a 1 :a 2)"), "1:21: given twice: :a");
    assert_eq!(load("(fn f (b :a 0 :c 0) a)\n(f 1 :a 1 :c 2 :a 1)"), "2:1: given twice: :a");
    assert_eq!(load("(let (((:a 0) '(:a 1 :a 2))) a)"), "1:7: given twice: :a");
}

#[test]
fn a_rest_parameter_stands_beside_no_keyword() {
    let refused = [
        ("(fn f (a... :b 1) a)", "1:7: a rest and keywords in one parameter list"),
        ("(fn (a b... :c 1) a)", "1:5: a rest and keywords in one parameter list"),
        ("(macro m (a... :b 1) a)", "1:10: a rest and keywords in one parameter list"),
        ("(flet ((f (a... :b 1) a)) 1)", "1:11: a rest and keywords in one parameter list"),
        ("(let (((a b... :c 1) '(1))) a)", "1:8: a rest and keywords in one pattern"),
        ("(fn f (:b 1 a...) a)", "1:7: malformed parameter list"),
    ];
    for (text, error) in refused {
        assert_eq!(load(text), error);
    }
}

#[test]
fn a_rest_parameter_takes_any_value_spread_into_its_call() {
    let text = "(fn f (series...) series) (fn g (n) (list n ':separator n)) (list (f (g 1)...) (f '(:separator)...) (f :a 'b :c))";
    assert_eq!(load(text), "((1 :separator 1) (:separator) (:a b :c))");
    let text =
        "(fn build (parts :separator \" \") (list parts separator)) (build '(:a :separator :c) :separator \"-\")";
    assert_eq!(load(text), "((:a :separator :c) \"-\")");
}

#[test]
fn required_parameters_take_keywords_by_position() {
    let f = "(fn f (a :b :dwarf) (list a b))";
    assert_eq!(
        load(&format!("{f} (list (f :elf) (f :elf :b :orc) (f :b :b :orc))")),
        "((:elf :dwarf) (:elf :orc) (:b :orc))"
    );
    assert_eq!(load(&format!("{f}\n(f :elf :orc)")), "2:1: no value for keyword: :orc");
    assert_eq!(load(&format!("{f}\n(f :elf :c 1)")), "2:1: unknown keyword: :c");
}

#[test]
fn keyword_arguments_come_in_pairs_of_a_known_keyword_and_a_value() {
    for (arguments, error) in
        [(":b 1", "unknown keyword: :b"), (":a", "no value for keyword: :a"), ("1 2", "not a keyword: 1")]
    {
        assert_eq!(load(&format!("(fn f (:a false) a) (f {arguments})")), format!("1:21: {error}"));
    }
}

#[test]
fn a_parameter_named_twice_is_refused() {
    assert_eq!(load("(fn f (a a...) 1)"), "1:7: named twice: a");
    assert_eq!(load("(fn f (a :a 1) 1)"), "1:7: named twice: a");
}

#[test]
fn a_parameter_starting_with_an_ampersand_is_refused() {
    assert_eq!(load("(fn f (a &optional b) b)"), "1:7: not a name: &optional");
    assert_eq!(load("(fn (&body b) b)"), "1:5: not a name: &body");
    assert_eq!(load("(fn f (a &key b) b)"), "1:7: not a name: &key");
    assert_eq!(load("(fn f (:&key 1) 1)"), "1:7: not a name: &key");
}

#[test]
fn a_parameter_list_holds_required_then_rest_then_keyword_parameters() {
    let refused = [
        ("(...)", "1:7: not a name: ..."),
        ("(... a)", "1:7: not a name: ..."),
        ("((a b)...)", "1:7: malformed parameter list"),
        ("(a... ...)", "1:7: malformed parameter list"),
        ("(a... b...)", "1:7: malformed parameter list"),
        ("(&rest a)", "1:7: not a name: &rest"),
        ("(a... b)", "1:7: malformed parameter list"),
        ("/a", "1:1: malformed parameter list"),
        ("(a . b)", "1:10: unreadable token: ."),
        ("(())", "1:7: not a name: ()"),
        ("(:a)", "1:7: malformed parameter list"),
        ("(:a 1 2)", "1:7: malformed parameter list"),
        ("(:a 1 b)", "1:7: malformed parameter list"),
        ("(:a 1 b...)", "1:7: malformed parameter list"),
        ("(:a 1...)", "1:7: malformed parameter list"),
        ("(:1 2)", "1:7: not a name: :1"),
        ("(:a 1 :a 2)", "1:7: named twice: a"),
    ];
    for (parameters, error) in refused {
        assert_eq!(load(&format!("(fn f {parameters} 1)")), error);
    }
}

#[test]
fn a_form_wider_than_the_registers_runs_whatever_its_last_argument_holds() {
    let zeros = |count: usize| vec!["0"; count].join(" ");
    let called = format!("(let ((x 1)) (= (length (list {} (+ x x x))) 65_534))", zeros(65_533));
    assert_eq!(load(&called), "true");
    let looped = "(let ((s 0)) (for (i 5) (set s (+ s i 100))) s)";
    let listed =
        format!("(let ((r (list {} {looped}))) (list (first r) (nth r 65_535) (= (length r) 65_536)))", zeros(65_535));
    assert_eq!(load(&listed), "(0 510 true)");
}

#[test]
fn a_let_of_many_names_each_read_in_calls_of_them_all_compiles_in_time_near_its_size() {
    let many = "(macro many (n lists)
  (let ((names (map (fn (i) (symbol (string \"v\" i))) (range 1 n))))
    `(let (,@(map (fn (name) (list name 1)) names))
       (+ ,@(map (fn (i) `(length (list ,@names))) (range 1 lists))))))
(many 60000 10)";
    assert_eq!(load(many), "600_000");
}
