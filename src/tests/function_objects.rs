use super::{in_files, interpreter, load, loaded_in_turn, module, packages, shown};

fn kind(text: &str) -> String {
    interpreter().load(text).map_or_else(|error| error.kind().name().to_owned(), |value| format!("gave {value}"))
}

#[test]
fn fn_of_a_name_gives_the_function_the_name_names() {
    let text = "(fn twice (x) (* x 2)) (list (map (fn twice) '(1 2)) (fn twice) (type (fn twice)) (fn? (fn twice)))";
    assert_eq!(load(text), "((2 4) #[function twice] :fn true)");
    assert_eq!(
        load("(list (call (fn first) '(1 2)) (reduce (fn +) '(1 2 3) 0) (fn first))"),
        "(1 6 #[function first])"
    );
    assert_eq!(load("(list (call (fn call) (fn first) '(3)) (call (fn map) (fn first) '((4))))"), "(3 (4))");
}

#[test]
fn fn_of_a_name_is_one_object_however_often_it_is_written() {
    assert_eq!(
        load("(fn f () 1) (list (= (fn f) (fn f)) (= (fn first) (fn first)) (= (fn f) (fn first)))"),
        "(true true false)"
    );
}

#[test]
fn fn_of_a_name_stands_wherever_a_form_may_and_its_name_stands_unquoted() {
    assert_eq!(
        load("(fn f () (fn first)) (let ((g (fn first))) (list (f) g))"),
        "(#[function first] #[function first])"
    );
    assert_eq!(load("(fn 1)"), "1:1: not a name: 1");
    assert_eq!(load("(fn :f)"), "1:1: not a name: :f");
    assert_eq!(load("(fn 'first)"), "1:1: malformed fn");
}

#[test]
fn a_hash_and_a_quote_before_a_name_are_fn_of_it() {
    assert_eq!(load("(fn twice (x) (* x 2)) (list (map #'twice '(1 2)) (= #'twice (fn twice)))"), "((2 4) true)");
    assert_eq!(load("(flet ((fn (x) 'mine)) (list (fn 1) #'first))"), "(mine #[function first])");
}

#[test]
fn fn_of_a_local_functions_name_gives_the_local_function() {
    assert_eq!(load("(flet ((step (x) (+ x 1))) (list (map #'step '(1 2)) #'step))"), "((2 3) #[function step])");
    assert_eq!(load("(fn step (x) 'global) (flet ((step (x) 'local)) (call #'step 1))"), "local");
    let counted = "(let ((n 0)) (flet ((tick () (set n (+ n 1)))) (call #'tick) (call (fn tick)) n))";
    assert_eq!(load(counted), "2");
}

#[test]
fn a_symbol_where_a_function_is_taken_is_still_looked_up_as_it_is_called() {
    assert_eq!(loaded_in_turn(&["(fn f () 1)", "(fn g () (call 'f))", "(macro f () 2)", "(fn f () 3)", "(g)"]), "3");
}

#[test]
fn a_held_global_function_calls_its_newest_definition() {
    let mut interpreter = interpreter();
    let held = interpreter.load("(fn f () 1) #'f").unwrap();
    interpreter.load("(let ((g #'f)) (fn later () (call g)))").unwrap();
    interpreter.load("(fn f () 2)").unwrap();
    assert_eq!(shown(interpreter.call_value(&held, &[])), "2");
    assert_eq!(shown(interpreter.load("(later)")), "2");
    let again = interpreter.load("#'f").unwrap();
    assert_eq!(shown(interpreter.call(None, "=", &[held, again])), "true");
}

#[test]
fn a_method_defined_later_replaces_what_a_held_function_calls() {
    let mut interpreter = interpreter();
    let held = interpreter.load("(fn hit (x) :plain) #'hit").unwrap();
    interpreter.load("(method hit ([x :int]) :int) (method hit ([x :string]) :string)").unwrap();
    assert_eq!(shown(interpreter.load("(map #'hit '(1 \"a\"))")), "(:int :string)");
    assert_eq!(shown(interpreter.call_value(&held, &[1.into()])), ":int");
}

#[test]
fn a_stream_of_a_global_function_calls_its_newest_definition() {
    let mut interpreter = interpreter();
    let stream = interpreter.load("(fn step (end) 1) (stream #'step)").unwrap();
    interpreter.load("(fn step (end) 2)").unwrap();
    assert_eq!(shown(interpreter.call(None, "next", &[stream])), "2");
    assert_eq!(shown(interpreter.load("(collect (take (stream #'step) 2))")), "(2 2)");
    assert_eq!(load("(fn pair (a b) 1) (stream #'pair)"), "1:19: not a function of one argument: #[function pair]");
    assert_eq!(load("(stream #'cons)"), "1:1: not a function of one argument: #[function cons]");
}

#[test]
fn a_held_global_function_is_a_handler_as_its_definition_is() {
    assert_eq!(load("(fn h (e k) k) (try (error \"x\") #'h)"), ":error");
    assert_eq!(load("(fn h (e) e) (try (error \"x\") #'h)"), "1:14: not a function of two arguments: #[function h]");
}

#[test]
fn a_global_function_is_its_own_object_in_its_own_body() {
    assert_eq!(load("(fn walk (n) (if (= n 0) #'walk (walk (- n 1)))) (= (walk 3) #'walk)"), "true");
    assert_eq!(load("(method hit ([x :int]) #'hit) (= (hit 1) #'hit)"), "true");
    assert_eq!(load("(record point (x :default #'point)) (= (get (point) :x) #'point)"), "true");
}

#[test]
fn a_reference_to_a_function_not_yet_defined_is_refused_at_load() {
    assert_eq!(load("(fn f () #'g) (fn g () 1)"), "1:10: undefined function: g");
    assert_eq!(load("(list (fn nowhere))"), "1:7: undefined function: nowhere");
    assert_eq!(kind("(fn f () #'g) (fn g () 1)"), "undefined");
}

#[test]
fn a_reference_naming_a_macro_or_special_form_is_refused_at_load() {
    assert_eq!(load("(fn and)"), "1:1: undefined function: and");
    assert_eq!(load("#'if"), "1:1: undefined function: if");
    assert_eq!(load("(macro m (x) x) (fn m)"), "1:17: undefined function: m");
    assert_eq!(load("(macro m (x) (fn m))"), "1:14: undefined function: m");
    assert_eq!(loaded_in_turn(&["(fn m () 1)", "(macro m (x) (fn m))"]), "1:14: undefined function: m");
    assert_eq!(kind("(fn and)"), "undefined");
}

#[test]
fn loading_a_file_again_refuses_a_reference_above_its_definition() {
    let mut interpreter = interpreter();
    module(&mut interpreter, "main", "(fn g () 1) (fn f () (call #'g))").unwrap();
    let refused = shown(module(&mut interpreter, "main", "(fn f () (call #'g)) (fn g () 2)"));
    assert_eq!(in_files(&refused), "main.ash:1:16: undefined function: g");
    assert_eq!(shown(module(&mut interpreter, "main", "(fn g () 3) (fn f () (call #'g)) (f)")), "3");
}

#[test]
fn an_entry_or_a_form_loaded_at_a_place_reaches_what_an_earlier_load_defined() {
    let mut interpreter = packages();
    interpreter.load_entry("(fn f () 1)").unwrap();
    assert_eq!(shown(interpreter.load_entry("(call #'f)")), "1");
    interpreter.load_entry("(require (pkg user1/foo) :as foo)").unwrap();
    let text = "(export more) (fn more () (call #'both 1 1))";
    assert_eq!(shown(interpreter.load_at("pkg/user1/foo", 5, 1, text)), "more");
    assert_eq!(shown(interpreter.load_entry("(foo:more)")), "true");
}

#[test]
fn a_function_defined_again_as_a_macro_leaves_its_object_holding_nothing() {
    let mut interpreter = interpreter();
    let held = interpreter.load("(fn f () 1) #'f").unwrap();
    interpreter.load("(macro f () 2)").unwrap();
    assert_eq!(shown(interpreter.call_value(&held, &[])), "1:1: undefined function: user:f");
    assert_eq!(shown(interpreter.load("(fn f)")), "1:1: undefined function: f");
    interpreter.load("(fn f () 3)").unwrap();
    assert_eq!(shown(interpreter.call_value(&held, &[])), "3");
}

#[test]
fn a_function_a_reload_leaves_without_methods_holds_nothing() {
    let mut interpreter = interpreter();
    let held = module(&mut interpreter, "main", "(method hit ([x :int]) 'int) #'hit").unwrap();
    module(&mut interpreter, "main", "(fn other () 1)").unwrap();
    assert_eq!(in_files(&shown(interpreter.call_value(&held, &[1.into()]))), "1:1: undefined function: main:hit");
}

#[test]
fn a_macros_template_may_hold_a_function_reference() {
    let text = "(fn inc1 (x) (+ x 1)) (macro m (y) `(list (call #'inc1 ,y) (map (fn inc1) '(1)))) (m 2)";
    assert_eq!(load(text), "(3 (2))");
    assert_eq!(load("(fn twice (x) (* x 2)) (macro m (xs...) `(list ,@(map #'twice xs))) (m 1 2)"), "(2 4)");
}

#[test]
fn an_expansion_holding_a_function_object_is_refused() {
    assert_eq!(load("(fn f () 1) (macro m () (fn f)) (m)"), "1:33: function object in code");
    assert_eq!(load("(fn f () 1) (macro m () `(call ,#'f)) (m)"), "1:39: function object in code");
    assert_eq!(kind("(fn f () 1) (macro m () (fn f)) (m)"), "form");
}
