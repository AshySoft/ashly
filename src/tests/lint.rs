use super::{FILES, interpreter, module};

fn warned(text: &str) -> Vec<String> {
    let mut interpreter = interpreter();
    interpreter.warn();
    if let Err(error) = module(&mut interpreter, "linted", text) {
        return vec![error.to_string()];
    }
    interpreter.warnings().iter().map(|warning| warning.to_string().replace(&format!("{FILES}/"), "")).collect()
}

#[test]
fn a_local_nothing_reads_or_calls_is_unused_and_setting_it_is_no_use() {
    assert_eq!(
        warned("(fn f (a b) a) (fn g (xs rest...) 1)"),
        ["linted.ash:1:7: unused local: b", "linted.ash:1:22: unused local: xs", "linted.ash:1:22: unused local: rest"]
    );
    assert_eq!(warned("(let ((n 0) (m 1)) (set n 1) m)"), ["linted.ash:1:7: unused local: n"]);
    assert_eq!(warned("(for ((k v) {a 1}) (print k))"), ["linted.ash:1:7: unused local: v"]);
    assert_eq!(warned("(flet ((g (x) x) (h (x) x)) (g 1))"), ["linted.ash:1:18: unused local: h"]);
    assert!(warned("(fn f (_ :by 1) (fn (x) x)) (flet ((g (x) x)) #'g)").is_empty());
}

#[test]
fn only_what_the_text_binds_is_watched_and_a_macros_own_locals_never_are() {
    let text = "(macro twice (form) `(let ((value ,form)) (list value value)))";
    assert!(warned(&format!("{text} (twice 1)")).is_empty());
    let unused = "(macro ignoring (form) `(let ((ignored 1)) ,form))";
    assert!(warned(&format!("{unused} (ignoring 2)")).is_empty());
    assert_eq!(warned(&format!("{unused} (ignoring (let ((x 1)) 2))")), ["linted.ash:1:68: unused local: x"]);
}

#[test]
fn a_require_no_name_of_the_file_reads_through_is_unused() {
    let text = "(require (ashly os))\n(require (ashly random) :as dice)\n(require (ashly bits))\n(os:time)\n#'bits:and";
    assert_eq!(warned(text), ["linted.ash:2:1: unused require: dice"]);
    let mut interpreter = interpreter();
    interpreter.warn();
    interpreter.load("(require (ashly os))").expect("the text loads");
    assert!(interpreter.warnings().is_empty());
}

#[test]
fn a_local_function_or_local_named_as_cores_hides_its_name_unless_shadowed() {
    assert_eq!(warned("(flet ((map (f xs) (call f xs))) (map 'print 1))"), ["linted.ash:1:8: hides core's name: map"]);
    assert_eq!(warned("(let ((int8-max 3)) int8-max)"), ["linted.ash:1:7: hides core's name: int8-max"]);
    assert!(warned("(let ((list 3)) list)").is_empty());
    assert!(warned("(shadow (map) :as base) (flet ((map (x) x)) (map 1))").is_empty());
}

#[test]
fn a_form_after_one_that_always_leaves_is_unreachable_and_only_the_first_is_reported() {
    let text = "(fn f (x)\n  (block out\n    (return out x)\n    (print 1)\n    (print 2))\n  (if x (error \"a\") (error \"b\"))\n  3)";
    assert_eq!(warned(text), ["linted.ash:1:1: unreachable form: 3", "linted.ash:4:5: unreachable form: (print 1)"]);
    assert!(warned("(fn f (x) (if x (return f 1) 2) 3)").is_empty());
    assert_eq!(warned("(fn f () (let () (error \"a\")) 1)"), ["linted.ash:1:1: unreachable form: 1"]);
}

#[test]
fn a_call_its_function_refuses_for_its_count_is_a_wrong_count() {
    let text =
        "(fn add (a b) (+ a b)) (fn keyed (a :by 1) (+ a by)) (fn f () (add 1) (keyed 1 :by 2) (keyed) (first 1 2))";
    assert_eq!(
        warned(text),
        [
            "linted.ash:1:63: wrong number of arguments: add",
            "linted.ash:1:87: wrong number of arguments: keyed",
            "linted.ash:1:95: wrong number of arguments: first"
        ]
    );
    assert!(warned("(fn f () (pad 1 :width 3) (first '(1)...) (later 1))\n(fn later (x) x)").is_empty());
    assert_eq!(warned("(fn f () (flet ((g (x) x)) (g 1 2)))"), ["linted.ash:1:28: wrong number of arguments: g"]);
    let typed = "(fn f () (flet ((g ((x y : :int) (:by : :int) 1) (+ x y by))) (g 1 2 :by 3) (g 1)))";
    assert_eq!(warned(typed), ["linted.ash:1:77: wrong number of arguments: g"]);
    assert!(
        warned("(fn f () (list (range 5 1 :by -2) (gensym :prefix 'x) (split \"a-b\" :separator \"-\")))").is_empty()
    );
    assert_eq!(warned("(fn f () (range 1))"), ["linted.ash:1:10: wrong number of arguments: range"]);
}

#[test]
fn no_warning_is_kept_until_a_host_turns_them_on() {
    let mut interpreter = interpreter();
    module(&mut interpreter, "quiet", "(fn f (a b) a)").expect("the file loads");
    assert!(interpreter.warnings().is_empty());
}

#[test]
fn a_lint_load_runs_only_the_forms_that_define() {
    let mut interpreter = interpreter();
    interpreter.lint_loads();
    let text = "(fn f () 1)\n(error \"never\")\n(const c (f))\n(let ((n (f))) (fn g () n))\n(record point x)\n(g)\n\
                (export seen)\n(fn seen () (list c (g) (get (point :x 2) :x)))";
    let loaded = module(&mut interpreter, "defining", text).expect("the file loads");
    assert_eq!(loaded.to_string(), "seen");
    let defining = interpreter.module_of(format!("{FILES}/defining.ash"));
    let value = interpreter.call(Some(&defining), "seen", &[]).expect("the definitions ran");
    assert_eq!(value.to_string(), "(1 1 2)");
}

#[test]
fn inline_on_a_global_function_reading_a_lets_locals_is_warned_once_at_its_declare_form() {
    let text = "(let ((n 1))\n  (fn reads () (declare :inline true) (list n n))\n  (fn sets () (declare :inline true) (set n 2))\n  \
        (fn plain () (declare :inline false) n)\n  (fn own () (declare :inline true) (let ((m 1)) (call (fn () m)))))";
    assert_eq!(
        warned(text),
        [
            "linted.ash:2:16: inline function reads a let's locals: reads",
            "linted.ash:3:15: inline function reads a let's locals: sets"
        ]
    );
    assert!(
        warned(
            "(let ((n 1)) (flet ((g () (declare :inline true) n)) (list (g) (call (fn () (declare :inline true) n)))))"
        )
        .is_empty()
    );
}

#[test]
fn a_direct_call_written_above_its_inline_functions_definition_is_warned_at_the_call() {
    let text = "(fn early () (list (later 1) (later [2]...)))\n(fn later (x) (declare :inline true) x)\n(fn after () (later 3))";
    assert_eq!(
        warned(text),
        [
            "linted.ash:1:20: called before its inline definition: later",
            "linted.ash:1:30: called before its inline definition: later"
        ]
    );
    assert!(warned("(fn early () (later 1))\n(fn later (x) x)").is_empty());
    assert!(warned("(macro m () '(later 1))\n(fn early () (m))\n(fn later (x) (declare :inline true) x)").is_empty());
}
