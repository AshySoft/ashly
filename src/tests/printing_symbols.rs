use super::{in_files, interpreter, load, module, shown};

#[test]
fn an_error_names_a_symbol_by_the_name_its_module_has_where_the_error_is_raised() {
    assert_eq!(load("(require (ashly random) :as r) (r:int8)"), "1:32: wrong number of arguments: r:int8");
    assert_eq!(load("(require (ashly random) :as r) (map 'r:range '(1))"), "1:32: wrong number of arguments: r:range");
}

#[test]
fn a_symbol_whose_module_has_no_name_there_prints_with_its_modules_name() {
    let mut interpreter = interpreter();
    module(
        &mut interpreter,
        "lib",
        "(require (ashly os)) (require inner/up) (fn names () (list 'os:time 'up:up)) (export names)",
    )
    .unwrap();
    let shown = in_files(&shown(module(&mut interpreter, "main", "(require lib) (lib:names)")));
    assert_eq!(shown, "(ashly/os:time inner/up:up)");
}

#[test]
fn a_module_given_two_names_prints_with_the_name_given_last() {
    assert_eq!(load("(require (ashly random)) (require (ashly random) :as rng) 'random:rng"), "rng:rng");
}

#[test]
fn symbols_sort_by_name_then_by_their_modules_name() {
    let mut interpreter = interpreter();
    module(&mut interpreter, "lib", "(shadow (int8) :as base) (fn own () 'int8) (export own)").unwrap();
    let text = "(require lib) (shadow (int8) :as base) (sort (list 'int8 (lib:own) 'base:int8))";
    assert_eq!(in_files(&shown(module(&mut interpreter, "main", text))), "(base:int8 lib:int8 int8)");
    assert_eq!(load("(let ((g (gensym))) (sort (list 'g1 g)))"), "(#:g1 g1)");
}

#[test]
fn symbol_reads_a_name_in_the_module_its_call_was_compiled_in() {
    let mut interpreter = interpreter();
    module(&mut interpreter, "lib", "(macro made () `(list ',(symbol \"size\") (symbol \"size\"))) (export made)")
        .unwrap();
    let text = "(require lib) (map (fn (made) (= made 'size)) (lib:made))";
    assert_eq!(in_files(&shown(module(&mut interpreter, "main", text))), "(false true)");
}
