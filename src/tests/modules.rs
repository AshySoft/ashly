use super::load;

#[test]
fn a_full_name_means_the_definition_of_its_plain_name() {
    assert_eq!(load("(fn f () 'f) (var v 1) (macro m () ''m) (list (/user/f) /user/v (/user/m))"), "(f 1 m)");
    assert_eq!(load("(fn /user/f () 'f) (var /user/v 1) (macro /user/m () ''m) (list (f) v (m))"), "(f 1 m)");
    assert_eq!(load("(var v 1) (set /user/v 2) v"), "2");
}

#[test]
fn a_file_defines_names_only_in_its_own_module() {
    for definition in ["(fn /other/f () 1)", "(macro /other/f () 1)", "(var /other/f 1)"] {
        assert_eq!(load(definition), "1:1: another module's name: /other/f");
    }
    assert_eq!(load("(fn core/map () 1)"), "1:1: another module's name: /core/map");
}

#[test]
fn a_file_defines_its_own_operator_of_a_core_name_by_its_full_name() {
    let text = "(fn /user/max (x y) 'mine) (list (/user/max 1 1) (max 1 1) (call '/user/max 1 1) (call 'max 1 1))";
    assert_eq!(load(text), "(mine 1 mine 1)");
    assert_eq!(load("(fn /user/map (x) (list 'mine x)) (list (/user/map 1) (map 'list '(1)))"), "((mine 1) ((1)))");
    assert_eq!(
        load("(macro /user/and (a) `(list ,a)) (list (/user/and 1) (and 1 2) (expand '(/user/and 1)))"),
        "((1) 2 (list 1))"
    );
    assert_eq!(
        load(
            "(fn /user/zip (a) (list a 'mine)) (let ((seen ())) (for (x (/user/zip 1)) (set seen (cons x seen))) seen)"
        ),
        "(mine 1)"
    );
}

#[test]
fn a_file_defines_its_own_operator_of_a_forms_name_by_its_full_name() {
    let text = "(fn /user/if (a b) (list a b)) (macro /user/quote (a) `(list ,a)) (list (/user/if 1 2) (if true 1 2) (/user/quote 3) 'a)";
    assert_eq!(load(text), "((1 2) 1 (3) a)");
    assert_eq!(load("(fn /user/fn (a) a) (list (/user/fn 1) (call (fn (a) a) 2))"), "(1 2)");
}

#[test]
fn an_operator_of_a_core_name_leaves_the_plain_one_to_core() {
    let text = "(macro same? (a b) `(max ,a ,b)) (fn /user/max (x y) 'mine) (fn f () (max 1 1)) (list (same? 1 1) (f))";
    assert_eq!(load(text), "(1 1)");
}

#[test]
fn an_error_names_a_files_own_operator_of_a_core_name_in_full() {
    assert_eq!(load("(fn /user/max (x) x) (/user/max)"), "1:22: wrong number of arguments: /user/max");
    assert_eq!(load("(/user/map 1)"), "1:1: undefined function: /user/map");
    assert_eq!(load("(call '/user/if)"), "1:1: undefined function: /user/if");
    assert_eq!(load("(map 'not)"), "1:1: wrong number of arguments: map");
    assert_eq!(load("/user/max"), "1:1: undefined variable: max");
}

#[test]
fn a_variable_may_have_a_core_operators_name() {
    assert_eq!(load("(var list 1) (list list /user/list)"), "(1 1)");
}

#[test]
fn a_slash_that_parts_no_module_from_a_name_belongs_to_a_plain_name() {
    assert_eq!(load("(fn a/2 () 'half) (list (a/2) (/user/a/2))"), "(half half)");
    assert_eq!(
        load("(let ((a/2 1) (a/1.5 2) (a/true 3) (a/:b 4) (a/#b 5)) (list a/2 a/1.5 a/true a/:b a/#b))"),
        "(1 2 3 4 5)"
    );
    assert_eq!(load("(fn /= (a b) (not (= a b))) (list (/= 1 2) (/user//= 1 1) (/ 6 2))"), "(true false 3)");
    assert_eq!(load("(fn /user//= (a) a) (/= 1)"), "1");
    assert_eq!(
        load("(fn a/ (/b 1/2 .../c) (list /b 1/2 .../c)) (list (a/ 1 2 3) (/user/a/ 1 2 3))"),
        "((1 2 3) (1 2 3))"
    );
    assert_eq!(load("(fn //x () 1) (fn /b () 2) (fn /c/ () 3) (list (/user///x) (/user//b) (/user//c/))"), "(1 2 3)");
}

#[test]
fn nothing_local_takes_a_full_name() {
    let refused = [
        ("(fn f (/a/b) 1)", "a parameter"),
        ("(fn (/a/b...) 1)", "a parameter"),
        ("(fn (:/a/b false) 1)", "a parameter"),
        ("(macro m (/a/b) 1)", "a parameter"),
        ("(macro m ((/a/b)) 1)", "a local variable"),
        ("(let ((/a/b 1)) 1)", "a local variable"),
        ("(let (((/a/b) 1)) 1)", "a local variable"),
        ("(for (/a/b 1) 1)", "a local variable"),
        ("(flet ((/a/b () 1)) 1)", "a local function"),
    ];
    for (text, local) in refused {
        assert!(load(text).ends_with(&format!(": {local} can't take a full name: /a/b")), "{text}");
    }
}

#[test]
fn nothing_local_hides_a_full_name() {
    assert_eq!(load("(fn f () 'global) (flet ((f () 'local)) (list (f) (/user/f)))"), "(local global)");
    assert_eq!(load("(var v 'global) (let ((v 'local)) (list v /user/v))"), "(local global)");
    assert_eq!(load("(macro m () ''global) (flet ((m () 'local)) (list (m) (/user/m)))"), "(local global)");
}

#[test]
fn a_functions_block_has_the_name_its_definition_is_written_with() {
    assert_eq!(load("(fn f () (return f 1) 2) (f)"), "1");
    assert_eq!(load("(fn #/f () (return #/f 1) 2) (f)"), "1");
    assert_eq!(load("(fn #/max (a) (return /user/max a) 2) (#/max 1)"), "1");
    assert_eq!(load("(macro #/m () (return #/m 1) 2) (m)"), "1");
    assert_eq!(load("(fn f () (return #/f 1) 2)"), "1:10: no enclosing block: /user/f");
    assert_eq!(load("(fn #/f () (return f 1) 2)"), "1:12: no enclosing block: f");
}

#[test]
fn a_macro_returns_from_the_function_it_defines_by_whichever_name_it_is_given() {
    let text = "(macro early (name) `(fn ,name (x) (return ,name (list x)) 2)) (early f) (early #/g) (early #/max)";
    assert_eq!(load(&format!("{text} (list (f 1) (g 1) (#/max 1))")), "((1) (1) (1))");
}

#[test]
fn core_operators_go_by_full_names_too() {
    assert_eq!(load("(list (core/+ 1 2) (core/count 'core/not '(false)) (core/and 1 2))"), "(3 1 2)");
    assert_eq!(
        load("(list (call 'core/first '(1)) (call 'core/map '(not (1))...) (expand '(core/and 1 2)))"),
        "(1 (false) (if 1 2 false))"
    );
    assert_eq!(load("(core/nothing)"), "1:1: undefined function: /core/nothing");
    assert_eq!(load("(call 'core/nothing)"), "1:1: undefined function: /core/nothing");
    assert_eq!(load("(core/if 1 2 3)"), "1:1: undefined function: /core/if");
}

#[test]
fn a_function_is_called_before_it_is_defined_by_either_name() {
    assert_eq!(load("(fn g () (list (f) (/user/f))) (fn f () 1) (g)"), "(1 1)");
}

#[test]
fn symbols_as_data_belong_to_no_module() {
    assert_eq!(
        load("(fn elf () 1) (list 'elf '/user/elf (= 'elf '/user/elf) {elf 1} `(elf ,(elf)))"),
        "(elf /user/elf false {elf 1} (elf 1))"
    );
}

#[test]
fn an_undefined_name_prints_plainly_in_its_own_module_and_in_full_elsewhere() {
    assert_eq!(load("(f)"), "1:1: undefined function: f");
    assert_eq!(load("(/user/f)"), "1:1: undefined function: f");
    assert_eq!(load("(/other/f)"), "1:1: undefined function: /other/f");
    assert_eq!(load("v"), "1:1: undefined variable: v");
    assert_eq!(load("/other/v"), "1:1: undefined variable: /other/v");
    assert_eq!(load("(set /other/v 1)"), "1:1: undefined variable: /other/v");
}

#[test]
fn a_name_in_code_after_a_short_name_no_module_is_loaded_as_is_refused() {
    let refused = [
        ("(list (other/f))", "1:7: no module is loaded as other: other/f"),
        ("(list other/v)", "1:1: no module is loaded as other: other/v"),
        ("(fn f () (other/f))", "1:10: no module is loaded as other: other/f"),
        ("(set other/v 1)", "1:1: no module is loaded as other: other/v"),
        ("(var km/h 1)", "1:1: no module is loaded as km: km/h"),
        ("(fn km/h () 1)", "1:1: no module is loaded as km: km/h"),
        ("(macro km/h () 1)", "1:1: no module is loaded as km: km/h"),
        ("(let ((km/h 1)) 1)", "1:7: no module is loaded as km: km/h"),
        ("(flet ((km/h () 1)) 1)", "1:8: no module is loaded as km: km/h"),
        ("(a/b/c)", "1:1: no module is loaded as a/b: a/b/c"),
        ("(call 'other/f)", "1:1: no module is loaded as other: other/f"),
    ];
    for (text, error) in refused {
        assert_eq!(load(text), error);
    }
    assert_eq!(load("(list 'km/h {n/a 1} (case 'n/a (n/a 2)) (expand '(m/x 1)))"), "(km/h {n/a 1} 2 (m/x 1))");
}

#[test]
fn a_function_called_through_the_prelude_prints_plainly_in_its_own_module() {
    assert_eq!(load("(fn f () 1) (map '/user/f '(1))"), "1:13: wrong number of arguments: f");
}

#[test]
fn a_global_named_by_a_generated_symbol_is_nobody_elses() {
    let text = "(macro counter (next)
          (let ((n (gensym)))
            `(begin (var ,n 0) (fn ,next () (set ,n (+ ,n 1))))))
        (counter next) (var g1 'mine) (next) (list (next) g1)";
    assert_eq!(load(text), "(2 mine)");
}

#[test]
fn a_function_named_by_a_generated_symbol_is_called_by_it() {
    assert_eq!(load("(macro m () (let ((f (gensym))) `(begin (fn ,f () 1) (list (,f) (call ',f))))) (m)"), "(1 1)");
    assert_eq!(load("(call (gensym))"), "1:1: undefined function: g1");
}

#[test]
fn expand_finds_a_macro_as_the_text_calling_it_would() {
    let text = "(macro m (x) `(list ,x))
        (list (expand '(m 1)) (expand '(/user/m 1)) (expand-all '(first (m (m 1)))) (map 'expand '((m 1))))";
    assert_eq!(load(text), "((list 1) (list 1) (first (list (list 1))) ((list 1)))");
}

#[test]
fn pi_is_the_nearest_float() {
    assert_eq!(
        load("(list pi core/pi /core/pi (* 2 pi))"),
        "(3.141592653589793 3.141592653589793 3.141592653589793 6.283185307179586)"
    );
    assert_eq!(load("(list 'pi '{pi 1} (keyword 'pi))"), "(pi {pi 1} :pi)");
    assert_eq!(load("(macro m () '(* 2 pi)) (fn f () pi) (list (m) (f))"), "(6.283185307179586 3.141592653589793)");
}

#[test]
fn a_local_named_pi_hides_the_constant_by_its_plain_name() {
    assert_eq!(load("(let ((pi 3)) (set pi (+ pi 1)) (list pi (> 4 core/pi)))"), "(4 true)");
    assert_eq!(load("(fn f (pi) pi) (fn g (:pi 1) pi) (list (f 2) (g) (g :pi 5))"), "(2 1 5)");
    assert_eq!(load("(let ((seen ())) (for (pi 3) (set seen (cons pi seen))) seen)"), "(2 1 0)");
    assert_eq!(load("(flet ((pi () 4)) (+ (pi) pi))"), "7.141592653589793");
}

#[test]
fn the_constant_is_never_set_or_defined_again() {
    for (form, error) in [
        ("(set pi 3)", "constant: pi"),
        ("(set core/pi 3)", "constant: /core/pi"),
        ("(var pi 3)", "reserved name: pi, write #/pi to define your own"),
        ("(var core/pi 3)", "another module's name: /core/pi"),
    ] {
        assert_eq!(load(form), format!("1:1: {error}"));
    }
    assert_eq!(load("(var x 1) (fn f () (set x 2 pi 3))"), "1:20: constant: pi");
}

#[test]
fn a_file_has_its_own_pi_by_its_full_name() {
    assert_eq!(load("(var #/pi 3) (set #/pi (+ #/pi 1)) (list #/pi /user/pi (< pi 4))"), "(4 4 true)");
    assert_eq!(load("(list #/pi)"), "1:1: undefined variable: /user/pi");
    assert_eq!(load("(var #/pi 3) (var #/pi 4)"), "1:14: defined twice: /user/pi");
    assert_eq!(load("(fn pi () 3) (* (pi) 2)"), "6");
}

#[test]
fn core_names_the_least_and_greatest_numbers_of_each_kind() {
    for (kind, least, greatest) in [
        ("int", "-9223372036854775808", "9223372036854775807"),
        ("int8", "-128", "127"),
        ("int16", "-32768", "32767"),
        ("int32", "-2147483648", "2147483647"),
        ("int64", "-9223372036854775808", "9223372036854775807"),
        ("uint8", "0", "255"),
        ("uint16", "0", "65535"),
        ("uint32", "0", "4294967295"),
    ] {
        assert_eq!(load(&format!("(list {kind}-min core/{kind}-max)")), format!("({least} {greatest})"));
        assert_eq!(load(&format!("(set {kind}-max 3)")), format!("1:1: constant: {kind}-max"));
    }
    assert_eq!(load("(list (= float-min (- float-max)) (> float-max int-max))"), "(true true)");
    assert_eq!(load("(* float-max 2)"), "1:1: float out of range: *");
    assert_eq!(load("(+ int-max 1)"), "1:1: integer out of range: +");
    assert_eq!(load("uint64-max"), "1:1: undefined variable: uint64-max");
}
