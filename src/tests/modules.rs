use super::{in_files, interpreter, load, loaded_in_turn, module, shown};
use crate::Interpreter;

fn with_lib(lib: &str) -> Interpreter {
    let mut interpreter = interpreter();
    module(&mut interpreter, "lib", lib).expect("the module loads");
    interpreter
}

fn in_main(interpreter: &mut Interpreter, text: &str) -> String {
    in_files(&shown(module(interpreter, "main", text)))
}

#[test]
fn a_definition_names_its_own_modules_symbol() {
    assert_eq!(load("(fn f () 'f) (const v 1) (macro m () ''m) (list (f) v (m))"), "(f 1 m)");
    assert_eq!(load("(const v 1) (set v 2) v"), "1:13: constant: v");
}

#[test]
fn a_definition_never_names_a_symbol_core_exports() {
    for (definition, name) in [
        ("(fn map () 1)", "map"),
        ("(fn even? () 1)", "even?"),
        ("(macro and (a) a)", "and"),
        ("(const float64-max 42.0)", "float64-max"),
        ("(const map 10)", "map"),
        ("(fn if (a b) a)", "if"),
        ("(record (int8 :maker point) x)", "int8"),
        ("(record (point :maker int) x)", "int"),
        ("(type-group number :int)", "number"),
        ("(method + ([a :string] b) a)", "+"),
        ("(export map)", "map"),
    ] {
        assert_eq!(load(definition), format!("1:1: core's name: {name}"), "{definition}");
    }
}

#[test]
fn a_definition_never_names_another_modules_symbol() {
    let mut interpreter = with_lib("(fn f () 1) (const v 1) (export f v)");
    for (definition, name) in [
        ("(fn lib:f () 1)", "lib:f"),
        ("(macro lib:f () 1)", "lib:f"),
        ("(const lib:v 1)", "lib:v"),
        ("(export lib:f)", "lib:f"),
    ] {
        let error = format!("main.ash:2:1: another module's name: {name}");
        assert_eq!(in_main(&mut interpreter, &format!("(require lib)\n{definition}")), error, "{definition}");
    }
}

#[test]
fn another_modules_exported_symbol_is_read_by_its_name_a_colon_and_the_symbols_name() {
    let mut interpreter = with_lib("(fn f (x) (list 'lib x)) (const v 7) (macro m () ''from-m) (export f v m)");
    assert_eq!(
        in_main(&mut interpreter, "(require lib) (list (lib:f 1) lib:v (lib:m) (call 'lib:f 2))"),
        "((lib:lib 1) 7 lib:from-m (lib:lib 2))"
    );
    assert_eq!(in_main(&mut interpreter, "(require lib :as l) (list (l:f 1) l:v)"), "((l:lib 1) 7)");
}

#[test]
fn a_name_of_a_module_the_unit_does_not_name_is_an_error_as_it_is_read() {
    for text in ["(list (other:f))", "(list 'other:f)", "(fn f () (other:f))", "(list (expand '(other:x 1)))"] {
        let error = load(text);
        assert!(error.ends_with("no module other: other:f") || error.ends_with("no module other: other:x"), "{text}");
    }
    let mut interpreter = interpreter();
    let error = interpreter.load("(list 'other:f)").unwrap_err();
    assert_eq!((error.kind().name(), error.place()), ("module", "1:8".to_owned()));
}

#[test]
fn a_symbol_another_module_does_not_export_is_private_as_it_is_read() {
    let mut interpreter = with_lib("(fn f () 1) (fn helper () 2) (export f)");
    assert_eq!(in_main(&mut interpreter, "(require lib)\n(list 1 'lib:helper)"), "main.ash:2:10: private: lib:helper");
    assert_eq!(in_main(&mut interpreter, "(require lib)\n(lib:nothing)"), "main.ash:2:2: private: lib:nothing");
    let error = interpreter.load_file("src/tests/files/main.ash", "(require lib) lib:helper").unwrap_err();
    assert_eq!(error.kind().name(), "undefined");
}

#[test]
fn a_plain_name_reads_as_cores_symbol_when_core_exports_it_else_as_the_modules() {
    let mut interpreter = with_lib("(fn names () (list '+ 'map 'x 'tmp)) (export names)");
    assert_eq!(
        in_main(&mut interpreter, "(require lib) (map (fn ((a b)) (= a b)) (zip (lib:names) '(+ map x tmp)))"),
        "(true true false false)"
    );
    assert_eq!(in_main(&mut interpreter, "(require lib) (case (first (lib:names)) (+ 'plus) (x 'ex))"), "plus");
}

#[test]
fn a_slash_means_nothing_in_a_name() {
    assert_eq!(load("(fn a/2 () 'half) (fn km/h () 3) (list (a/2) (km/h))"), "(half 3)");
    assert_eq!(load("(let ((a/2 1) (a/1.5 2) (a/true 3)) (list a/2 a/1.5 a/true))"), "(1 2 3)");
    assert_eq!(load("(fn /= (a b) (not (= a b))) (list (/= 1 2) (/ 6 2))"), "(true 3)");
    assert_eq!(load("(call 'other/f)"), "1:1: undefined function: other/f");
}

#[test]
fn a_local_binds_a_symbol_core_exports_within_its_scope_alone() {
    assert_eq!(load("(let ((int 42)) (list int (int 1.5)))"), "(42 1)");
    assert_eq!(load("(flet ((first (x) 'local)) (list (first '(1)) (call 'first '(1))))"), "(local 1)");
    assert_eq!(load("(fn f (list) (list list)) (f 1)"), "(1)");
}

#[test]
fn a_local_function_binds_its_symbol_for_an_expansion_in_its_scope_too() {
    assert_eq!(load("(flet ((+ (a b) 'local)) (let ((n 1)) (inc n) (list n (+ 1 2))))"), "(local local)");
    assert_eq!(load("(flet ((+ (a b) 'local)) (fn my-func () (+ 1 2))) (my-func)"), "local");
}

#[test]
fn a_local_may_bind_another_modules_exported_symbol() {
    let mut interpreter = with_lib("(const x 1) (fn f () x) (export x f)");
    assert_eq!(in_main(&mut interpreter, "(require lib) (list (let ((lib:x 5)) lib:x) lib:x (lib:f))"), "(5 1 1)");
}

#[test]
fn a_keyword_parameter_binds_the_symbol_of_its_name_in_the_compiling_module() {
    assert_eq!(load("(fn f (:size 1) size) (list (f) (f :size 2))"), "(1 2)");
    assert_eq!(load("(fn f (:map 1) map) (list (f) (f :map 2))"), "(1 2)");
}

#[test]
fn a_template_holds_the_symbols_its_macros_module_wrote() {
    let mut interpreter = with_lib(
        "(fn helper () 'helped) (macro swap (a b) `(let ((tmp ,a)) (set ,a ,b ,b tmp))) (macro help () `(helper)) (export swap help)",
    );
    assert_eq!(in_main(&mut interpreter, "(require lib) (let ((tmp 1) (y 2)) (lib:swap tmp y) (list tmp y))"), "(2 1)");
    assert_eq!(
        in_main(&mut interpreter, "(require lib) (list (lib:help) (expand '(lib:help)))"),
        "(lib:helped (lib:helper))"
    );
}

#[test]
fn a_global_named_by_a_generated_symbol_is_nobody_elses() {
    let text = "(macro holder (name)
          (let ((v (gensym)))
            `(begin (const ,v 'generated) (fn ,name () ,v))))
        (holder held) (const g1 'mine) (list (held) g1)";
    assert_eq!(load(text), "(generated mine)");
}

#[test]
fn a_function_named_by_a_generated_symbol_is_called_by_it() {
    assert_eq!(load("(macro m () (let ((f (gensym))) `(begin (fn ,f () 1) (list (,f) (call ',f))))) (m)"), "(1 1)");
    assert_eq!(load("(call (gensym))"), "1:1: undefined function: #:g1");
}

#[test]
fn expand_finds_a_macro_by_the_head_symbol_alone() {
    let text = "(macro m (x) `(list ,x))
        (list (expand '(m 1)) (expand-all '(first (m (m 1)))) (map 'expand '((m 1))))";
    assert_eq!(load(text), "((list 1) (first (list (list 1))) ((list 1)))");
    let mut interpreter = with_lib("(macro m (x) `(list ,x)) (fn expanded (form) (expand form)) (export m expanded)");
    assert_eq!(
        in_main(&mut interpreter, "(require lib) (list (lib:expanded '(lib:m 1)) (lib:expanded '(m 1)))"),
        "((list 1) (m 1))"
    );
}

#[test]
fn a_functions_block_has_the_name_its_definition_is_written_with() {
    assert_eq!(load("(fn f () (return f 1) 2) (f)"), "1");
    assert_eq!(load("(macro m () (return m 1) 2) (m)"), "1");
    assert_eq!(load("(fn f () (return g 1) 2)"), "1:10: no enclosing block: g");
}

#[test]
fn a_macro_returns_from_the_function_it_defines_by_whichever_name_it_is_given() {
    let text = "(macro early (name) `(fn ,name (x) (return ,name (list x)) 2)) (early f) (early g)";
    assert_eq!(load(&format!("{text} (list (f 1) (g 1))")), "((1) (1))");
}

#[test]
fn a_function_is_called_before_it_is_defined() {
    assert_eq!(load("(fn g () (list (f))) (fn f () 1) (g)"), "(1)");
}

#[test]
fn an_undefined_name_prints_as_the_module_raising_the_error_names_it() {
    assert_eq!(load("(f)"), "1:1: undefined function: f");
    assert_eq!(load("v"), "1:1: undefined variable: v");
    assert_eq!(load("(fn f () 1) (map 'f '(1))"), "1:13: wrong number of arguments: f");
    let mut interpreter = with_lib("(fn g (x) x) (export g)");
    assert_eq!(in_main(&mut interpreter, "(require lib)\n(lib:g)"), "main.ash:2:1: wrong number of arguments: lib:g");
}

#[test]
fn quoted_data_compares_equal_across_modules_only_for_cores_names_and_keywords() {
    let mut interpreter = with_lib("(fn data () '(map :k elf)) (export data)");
    assert_eq!(
        in_main(&mut interpreter, "(require lib) (map (fn ((a b)) (= a b)) (zip (lib:data) '(map :k elf)))"),
        "(true true false)"
    );
}

#[test]
fn a_constant_is_cores_by_its_plain_name() {
    assert_eq!(load("(= float64-max (- float64-min))"), "true");
    assert_eq!(
        load("(list 'float64-max '{float64-max 1} (keyword 'float64-max))"),
        "(float64-max {float64-max 1} :float64-max)"
    );
    assert_eq!(load("(macro m () '(- float64-max)) (fn f () float64-max) (= (m) (- (f)) float64-min)"), "true");
}

#[test]
fn a_local_named_as_a_constant_hides_it() {
    let held = "(= float64-max (- float64-min))";
    assert_eq!(
        load(&format!("(let ((float64-max 3)) (set float64-max (+ float64-max 1)) (list float64-max {held}))")),
        "(4 false)"
    );
    assert_eq!(
        load(
            "(fn f (float64-max) float64-max) (fn g (:float64-max 1) float64-max) (list (f 2) (g) (g :float64-max 5))"
        ),
        "(2 1 5)"
    );
    assert_eq!(load("(let ((seen ())) (for (float64-max 3) (set seen (cons float64-max seen))) seen)"), "(2 1 0)");
    assert_eq!(load(&format!("(flet ((float64-max () 4)) (list (float64-max) {held}))")), "(4 true)");
}

#[test]
fn a_constant_is_never_set_or_defined_again() {
    assert_eq!(load("(set float64-max 3)"), "1:1: constant: float64-max");
    assert_eq!(load("(const float64-max 3)"), "1:1: core's name: float64-max");
    assert_eq!(load("(fn f (x) (set x 2 float64-max 3))"), "1:11: constant: float64-max");
}

#[test]
fn core_names_the_least_and_greatest_numbers_of_each_kind() {
    for (kind, least, greatest) in [
        ("int8", "-128", "127"),
        ("int16", "-32_768", "32_767"),
        ("int32", "-2_147_483_648", "2_147_483_647"),
        ("int64", "-9_223_372_036_854_775_808", "9_223_372_036_854_775_807"),
        ("uint8", "0", "255"),
        ("uint16", "0", "65_535"),
        ("uint32", "0", "4_294_967_295"),
        ("uint64", "0", "18_446_744_073_709_551_615"),
    ] {
        assert_eq!(load(&format!("(list {kind}-min {kind}-max)")), format!("({least} {greatest})"));
        assert_eq!(load(&format!("(set {kind}-max 3)")), format!("1:1: constant: {kind}-max"));
    }
    assert_eq!(load("(list (= float64-min (- float64-max)) (> float64-max uint64-max))"), "(true true)");
    assert_eq!(load("(* float64-max 2)"), "1:1: float out of range: *");
    assert_eq!(load("int-max"), "1:1: undefined variable: int-max");
}

#[test]
fn an_entry_defines_names_afresh_without_reading_them_as_cores() {
    assert_eq!(loaded_in_turn(&["(fn f () (max 1 2))", "(fn mine (a b) 'mine)", "(list (f) (mine 1 2))"]), "(2 mine)");
}
