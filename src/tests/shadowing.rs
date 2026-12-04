use super::{in_files, interpreter, load, loaded_in_turn, module, shown};

#[test]
fn shadow_makes_cores_names_the_modules_own_reaching_cores_by_the_as_name() {
    let text = "(shadow (int8 length) :as base) (fn int8 (x) 'mine) (fn length (x) 'own)
        (list (int8 1) (base:int8 300) (length 1) (base:length '(1 2)) (= 'length 'base:length))";
    assert_eq!(load(text), "(mine 44 own 2 false)");
    assert_eq!(load("(shadow (length) :as base) (list 'length 'base:length 'map)"), "(length base:length map)");
}

#[test]
fn a_shadowed_name_is_read_as_the_modules_own_in_code_data_and_templates() {
    let text = "(shadow (first) :as base) (macro m () `(first 1)) (fn first (x) (list 'own x)) (list (m) '(first))";
    assert_eq!(load(text), "((own 1) (first))");
}

#[test]
fn another_module_reaches_a_shadowing_modules_definition_by_its_name() {
    let mut interpreter = interpreter();
    module(&mut interpreter, "lib", "(shadow (max) :as base) (fn max (x) (base:max x 0)) (export max)").unwrap();
    let text = "(require lib) (list (lib:max -3) (max 1 5) (= 'lib:max 'max))";
    assert_eq!(in_files(&shown(module(&mut interpreter, "main", text))), "(0 5 false)");
}

#[test]
fn shadow_needs_as_and_names_only_what_core_exports() {
    for text in ["(shadow (int8))", "(shadow (int8) :is b)", "(shadow int8 :as b)", "(shadow () :as b)", "(shadow)"] {
        assert_eq!(load(text), "1:1: malformed shadow", "{text}");
    }
    assert_eq!(load("(shadow (int8 nope) :as base)"), "1:1: not core's: nope");
    assert_eq!(interpreter().load("(shadow (nope) :as base)").unwrap_err().kind().name(), "undefined");
}

#[test]
fn the_as_name_follows_the_rule_of_a_requires_and_is_given_once_in_a_unit() {
    assert_eq!(
        load("(shadow (int8) :as b/c)"),
        "1:1: module names begin with a letter and hold only a-z, 0-9 and -: b/c"
    );
    assert_eq!(load("(require (ashly os)) (shadow (int8) :as os)"), "1:22: os already names module ashly/os");
    assert_eq!(load("(shadow (int8) :as b) (require (ashly bits) :as b)"), "1:23: b already names module ashly");
    assert_eq!(
        interpreter().load("(shadow (int8) :as b) (require (ashly bits) :as b)").unwrap_err().kind().name(),
        "module"
    );
}

#[test]
fn shadow_stands_among_a_units_requires_once() {
    assert_eq!(load("(list 1) (shadow (int8) :as base)"), "1:10: shadow after another form");
    assert_eq!(load("(shadow (int8) :as a) (shadow (int16) :as b)"), "1:23: shadow twice in one unit");
    assert_eq!(load("(require (ashly bits)) (shadow (int8) :as base) (require (ashly math))"), "true");
    assert_eq!(load("(let () (shadow (int8) :as base))"), "1:9: misplaced shadow");
    assert_eq!(interpreter().load("(list 1) (shadow (int8) :as base)").unwrap_err().kind().name(), "module");
}

#[test]
fn shadowing_belongs_to_the_module_and_a_files_whole_text_starts_it_afresh() {
    assert_eq!(
        loaded_in_turn(&["(shadow (length) :as base) (fn length (x) 'own)", "(list (length 1) (base:length '(1)))"]),
        "(own 1)"
    );
    assert_eq!(loaded_in_turn(&["(shadow (length) :as base)", "(shadow (length) :as base)"]), "true");
    let mut interpreter = interpreter();
    module(&mut interpreter, "main", "(shadow (length) :as base) (fn length (x) 'own)").unwrap();
    assert_eq!(in_files(&shown(module(&mut interpreter, "main", "(length '(1 2))"))), "2");
}
