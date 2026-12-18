use super::{in_files, interpreter, load, module, packages, shown};
use crate::layout::Counted;
use crate::{HostValue, Value};

#[test]
fn const_defines_a_constant_of_the_files_module_and_gives_its_symbol() {
    assert_eq!(load("(const speed 3)"), "speed");
    assert_eq!(load("(const speed 3) (list speed speed speed)"), "(3 3 3)");
}

#[test]
fn a_shadowing_module_defines_a_constant_of_a_forms_name() {
    let text =
        "(shadow (if fn) :as base) (const if 1) (const fn 2) (list if fn (base:if true 3 4) (call (base:fn () 5)))";
    assert_eq!(load(text), "(1 2 3 5)");
    assert_eq!(load("(const if 1) if"), "1:1: core's name: if");
}

#[test]
fn set_inc_and_dec_of_a_constant_are_refused_at_load() {
    assert_eq!(load("(const speed 3) (fn f () (set speed 4))"), "1:26: constant: speed");
    assert_eq!(load("(const speed 3) (fn f () (inc speed))"), "1:26: constant: speed");
    assert_eq!(load("(const speed 3) (fn f () (dec speed :by 2))"), "1:26: constant: speed");
}

#[test]
fn version_holds_what_the_runner_shows_after_its_name_and_set_refuses_it() {
    let shown_version = option_env!("ASHLY_VERSION").unwrap_or(env!("CARGO_PKG_VERSION"));
    assert_eq!(load("version"), format!("\"{shown_version}\""));
    assert_eq!(load("(fn f () (set version 1))"), "1:10: constant: version");
}

#[test]
fn the_emacs_package_carries_the_crates_version() {
    let package = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/editors/emacs/ashly.el")).unwrap();
    assert!(package.lines().any(|line| line == concat!(";; Version: ", env!("CARGO_PKG_VERSION"))));
}

#[test]
fn set_names_another_modules_constant_in_full() {
    let mut interpreter = interpreter();
    module(&mut interpreter, "main", "(require user1/foo)").unwrap();
    let refused = shown(module(&mut interpreter, "main", "(require user1/foo :as foo) (set foo:hits 1)"));
    assert_eq!(in_files(&refused), "main.ash:1:29: constant: foo:hits");
}

#[test]
fn set_of_a_name_no_binding_or_constant_has_is_refused_at_load() {
    assert_eq!(load("(fn f () (set nowhere 1))"), "1:10: undefined variable: nowhere");
}

#[test]
fn a_read_above_a_constants_definition_is_refused_at_load() {
    assert_eq!(load("(fn f () speed) (const speed 3)"), "1:1: undefined variable: speed");
    assert_eq!(load("(const speed speed)"), "1:1: undefined variable: speed");
}

#[test]
fn loading_a_file_again_refuses_what_a_fresh_load_refuses() {
    let mut interpreter = interpreter();
    module(&mut interpreter, "main", "(const speed 3)").unwrap();
    let refused = shown(module(&mut interpreter, "main", "(fn f () speed) (const speed 4)"));
    assert_eq!(in_files(&refused), "main.ash:1:1: undefined variable: speed");
    assert_eq!(shown(module(&mut interpreter, "main", "(const speed 4) (fn f () speed) (f)")), "4");
}

#[test]
fn an_entry_or_a_form_loaded_at_a_place_reads_what_an_earlier_load_defined() {
    let mut interpreter = packages();
    interpreter.load_entry("(const a 1)").unwrap();
    assert_eq!(shown(interpreter.load_entry("(fn f () a) (f)")), "1");
    interpreter.load_entry("(require (pkg user1/foo) :as foo)").unwrap();
    assert_eq!(shown(interpreter.load_at("pkg/user1/foo", 5, 1, "(export more) (fn more () (+ hits 1))")), "more");
    assert_eq!(shown(interpreter.load_entry("(foo:more)")), "1");
}

#[test]
fn code_compiled_before_a_constant_is_defined_again_keeps_the_old_value() {
    let mut interpreter = interpreter();
    module(&mut interpreter, "lib", "(const v 1) (export v)").unwrap();
    module(&mut interpreter, "main", "(require lib) (fn f () lib:v) (export f)").unwrap();
    module(&mut interpreter, "lib", "(const v 2) (export v)").unwrap();
    assert_eq!(shown(module(&mut interpreter, "other", "(require main) (require lib) (list (main:f) lib:v)")), "(1 2)");
}

#[test]
fn a_collection_constant_is_put_in_place_shared_and_never_written_over() {
    let mut interpreter = interpreter();
    let address = |value: Result<HostValue, _>| match value.map(HostValue::into_value) {
        Ok(Value::Table(_, table)) => Counted::as_ptr(&table).addr(),
        _ => panic!("a table"),
    };
    let held = address(interpreter.load("(const t (table 'a 1)) (fn f () t) t"));
    assert_eq!(address(interpreter.load("(f)")), held);
    assert_eq!(shown(interpreter.load("(fn g () (put t 'a 2)) (list (g) t (f))")), "({a 2} {a 1} {a 1})");
}

#[test]
fn state_that_changes_lives_in_bindings_functions_close_over() {
    assert_eq!(load("(let ((n 0)) (fn next-id () (set n (+ n 1)))) (next-id) (list (next-id) (next-id))"), "(2 3)");
}
