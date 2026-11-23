use super::{LONG, interpreter, load, shown};

#[test]
fn count_gives_how_many_elements_a_function_returns_anything_but_false_for() {
    assert_eq!(load("(count (fn (x) (< x 3)) '(1 5 2 7))"), "2");
    assert_eq!(load("(count (fn (x) x) '(1 () false a))"), "3");
    assert_eq!(load("(count (fn (x) x) ())"), "0");
}

#[test]
fn count_calls_its_function_once_on_each_element_in_order() {
    assert_eq!(load("(var seen ()) (count (fn (x) (set seen (cons x seen))) '(1 2 3)) seen"), "(3 2 1)");
}

#[test]
fn count_takes_a_symbol_naming_a_global_or_built_in_function() {
    assert_eq!(load("(fn elf? (x) (equal x 'elf)) (count 'elf? '(elf dwarf elf))"), "2");
    assert_eq!(load("(count 'not '(false 1 false))"), "2");
}

#[test]
fn a_symbol_names_no_local_function_of_the_prelude_or_the_caller() {
    assert_eq!(load("(fn walk (x) (equal x 1)) (count 'walk '(1 2 1))"), "2");
    assert_eq!(load("(flet ((one? (x) (equal x 1))) (count 'one? '(1)))"), "1:32: undefined function: one?");
    assert_eq!(load("(flet ((one? (x) (equal x 1))) (count (fn (x) (one? x)) '(1 2 1)))"), "2");
}

#[test]
fn count_walks_a_long_list_without_costing_depth() {
    let text = format!(
        "(fn build (n x) (if (= n 0) x (build (- n 1) (cons n x)))) (count (fn (x) (> x 10)) (build {LONG} ()))"
    );
    assert_eq!(load(&text), (LONG - 10).to_string());
}

#[test]
fn counts_function_may_count_and_return_from_outside() {
    assert_eq!(load("(count (fn (l) (= (count 'not l) 1)) '((false) (false false) (1 false)))"), "2");
    assert_eq!(
        load(
            "(fn f (l) (list (block found (count (fn (x) (if (= x 2) (return-from found x) false)) l)))) (f '(1 2 3))"
        ),
        "(2)"
    );
}

#[test]
fn count_of_anything_but_a_proper_list_is_an_error() {
    assert_eq!(load("(list\n  (count 'not 5))"), "2:3: not a list: 5");
    assert_eq!(load("(count 'not '(1 . 2))"), "1:1: not a list: 2");
}

#[test]
fn an_error_in_counts_function_stands_where_it_is_and_lists_no_crossing() {
    assert_eq!(load("(count (fn (x)\n  (car x)) '(1))"), "2:3: not a list: 1");
    let mut interpreter = interpreter();
    interpreter.load_named("lib.ash", "(fn f (x) (car x))").unwrap();
    let loaded = interpreter.load_named("main.ash", "1\n(count 'f '(1))");
    assert_eq!(shown(loaded), "lib.ash:1:11: not a list: 1\n  called from main.ash:2:1");
}

#[test]
fn a_function_count_cannot_call_is_an_error_at_the_count() {
    assert_eq!(load("(list\n  (count 'nothing '(1)))"), "2:3: undefined function: nothing");
    assert_eq!(load("(list\n  (count 5 '(1)))"), "2:3: not a function: 5");
    assert_eq!(load("(list\n  (count (fn () 1) '(1)))"), "2:3: wrong number of arguments: fn");
    assert_eq!(load("(list\n  (count (fn (&key k) k) '(1)))"), "2:3: not a keyword: 1");
}

#[test]
fn count_takes_a_function_and_a_list() {
    assert_eq!(load("(count 'not)"), "1:1: wrong number of arguments: count");
    assert_eq!(load("(count 'not () ())"), "1:1: wrong number of arguments: count");
}

#[test]
fn length_gives_how_many_elements_a_list_has() {
    assert_eq!(load("(list (length ()) (length '(a)) (length '(a (b c) d)))"), "(0 1 3)");
}

#[test]
fn length_gives_how_many_keys_a_table_has() {
    assert_eq!(
        load(
            "(list (length {}) (length {:a 1 :b 2}) (length (with {:a 1} :a 2 :b 3)) (length (without {:a 1 :b 2} :a :c)))"
        ),
        "(0 2 2 1)"
    );
}

#[test]
fn length_of_anything_but_a_proper_list_or_a_table_is_an_error() {
    assert_eq!(load("(length 5)"), "1:1: not a list or a table: 5");
    assert_eq!(load("(length \"abc\")"), "1:1: not a list or a table: \"abc\"");
    assert_eq!(load("(length '(1 . 2))"), "1:1: not a list or a table: (1 . 2)");
    assert_eq!(load("(length () ())"), "1:1: wrong number of arguments: length");
}
