use super::{in_files, interpreter, load, loaded_in_turn, module, shown};

#[test]
fn a_full_name_means_the_definition_of_its_plain_name() {
    assert_eq!(load("(fn f () 'f) (const v 1) (macro m () ''m) (list (#user/f) #user/v (#user/m))"), "(f 1 m)");
    assert_eq!(load("(fn #user/f () 'f) (const #user/v 1) (macro #user/m () ''m) (list (f) v (m))"), "(f 1 m)");
    assert_eq!(load("(const v 1) (set #user/v 2) v"), "1:13: constant: v");
}

#[test]
fn a_file_defines_names_only_in_its_own_module() {
    for definition in ["(fn #other/f () 1)", "(macro #other/f () 1)", "(const #other/f 1)"] {
        assert_eq!(load(definition), "1:1: another module's name: #other/f");
    }
    assert_eq!(load("(fn #/map () 1)"), "1:1: another module's name: #/map");
}

#[test]
fn a_files_own_operator_comes_before_cores() {
    for define in ["(fn max (x y) 'mine)", "(fn #max (x y) 'mine)", "(fn #user/max (x y) 'mine)"] {
        let text = "(list (max 1 1) (#max 1 1) (#user/max 1 1) (#/max 1 1) (call '#max 1 1))";
        assert_eq!(load(&format!("{define} {text}")), "(mine mine mine 1 mine)");
    }
    assert_eq!(load("(fn map (x) (list 'mine x)) (list (map 1) (#/map 'list '(1)))"), "((mine 1) ((1)))");
    assert_eq!(load("(macro and (a) `(list ,a)) (list (and 1) (#/and 1 2) (expand '(and 1)))"), "((1) 2 (list 1))");
    assert_eq!(
        load("(fn or (a) (list a)) (macro first (a) `(list 'first ,a)) (list (or 1) (first 2))"),
        "((1) (first 2))"
    );
    assert_eq!(
        load("(fn zip (a) (list a 'mine)) (let ((seen ())) (for (x (zip 1)) (set seen (cons x seen))) seen)"),
        "(mine 1)"
    );
    assert_eq!(load("(fn + (a b) (list a b)) (list (+ 1 2) (#/+ 1 2))"), "((1 2) 3)");
}

#[test]
fn a_files_own_operator_may_call_itself_and_cores() {
    assert_eq!(load("(fn length (l) (if (empty? l) 0 (#/+ 1 (length (rest l))))) (length '(a b c))"), "3");
    assert_eq!(load("(fn max (a b) (list (#/max a b))) (max 1 2)"), "(2)");
}

#[test]
fn a_quoted_plain_name_is_cores() {
    let text = "(fn first (x) 'mine) (list (call 'first '(1)) (map '#/first '((1))) (map '#first '((1))))";
    assert_eq!(load(text), "(1 (1) (mine))");
}

#[test]
fn a_local_function_comes_before_cores() {
    assert_eq!(
        load("(flet ((first (x) 'local)) (list (first '(1)) (#/first '(1)) (call 'first '(1))))"),
        "(local 1 1)"
    );
    assert_eq!(
        load("(fn first (x) 'mine) (flet ((first (x) 'local)) (list (first '(1)) (#first '(1))))"),
        "(local mine)"
    );
    assert_eq!(load("(flet ((+ (a b) 'local)) (let ((n 1)) (inc n) (list n (+ 1 2))))"), "(2 local)");
}

#[test]
fn cores_macros_and_functions_are_untouched_by_a_files_own() {
    assert_eq!(load("(fn + (a b) 'mine) (let ((n 1)) (inc n) n)"), "2");
    assert_eq!(load("(fn not (a) 'mine) (let ((n 0)) (until (= n 2) (set n (#/+ n 1))) n)"), "2");
    assert_eq!(load("(fn reverse (a) 'mine) (map 'list '(1 2))"), "((1) (2))");
    assert_eq!(load("(fn list (a) 'mine) (macro m (x) (once-only (x) `(cons ,x ()))) (m 1)"), "(1)");
}

#[test]
fn a_macro_means_its_files_own_operator() {
    let text = "(macro same? (a b) `(max ,a ,b)) (fn max (x y) 'mine) (fn f () (max 1 1)) (list (same? 1 1) (f))";
    assert_eq!(load(text), "(mine mine)");
    let core = "(macro same? (a b) `(#/max ,a ,b)) (fn max (x y) 'mine) (same? 1 1)";
    assert_eq!(load(core), "1");
}

#[test]
fn an_operator_used_as_cores_is_not_defined_further_down() {
    let error = |name: &str| format!("2:1: already used as core's: {name}, write #/{name} there");
    assert_eq!(load("(list (max 1 2))\n(fn max (a b) a)"), error("max"));
    assert_eq!(load("(fn f () (max 1 2))\n(fn #max (a b) a)"), error("max"));
    assert_eq!(load("(fn f () (and 1 2))\n(macro and (a) a)"), error("and"));
    assert_eq!(load("(let ((n 1)) (inc n))\n(fn inc (a) a)"), error("inc"));
    assert_eq!(load("(macro m () `(max 1 2)) (m)\n(fn max (a b) a)"), error("max"));
    assert_eq!(load("(list (#/max 1 2))\n(fn max (a b) a) (max 5 1)"), "5");
    assert_eq!(load("(list 'max (call 'max 1 2) {max 1} '(max 1 2))\n(fn max (a b) a) (max 5 1)"), "5");
    assert_eq!(load("(let ((n 1)) (inc n))\n(fn + (a b) a) (+ 5 1)"), "5");
    assert_eq!(load("(expand '(and 1 2))\n(fn and (a b) a) (and 5 1)"), "5");
}

#[test]
fn an_entry_may_define_what_an_earlier_one_used_as_cores() {
    assert_eq!(loaded_in_turn(&["(fn f () (max 1 2))", "(fn max (a b) 'mine)", "(list (f) (max 1 2))"]), "(2 mine)");
    assert_eq!(loaded_in_turn(&["(fn max (a b) 'mine)", "(fn f () (max 1 2))", "(f)"]), "mine");
    let mut interpreter = interpreter();
    assert!(interpreter.load("(fn max (a)").is_err());
    assert!(interpreter.load("(fn max (a) (return nowhere a))").is_err());
    assert_eq!(shown(interpreter.load("(max 1 2)")), "2");
}

#[test]
fn a_file_loaded_again_has_its_own_names_afresh() {
    let mut interpreter = interpreter();
    module(&mut interpreter, "main", "(fn max (a b) 'mine) (max 1 2)").unwrap();
    assert_eq!(shown(module(&mut interpreter, "main", "(max 1 2)")), "2");
    assert_eq!(
        in_files(&shown(module(&mut interpreter, "main", "(max 1 2) (fn max (a b) 'mine)"))),
        "main.ash:1:11: already used as core's: max, write #/max there"
    );
}

#[test]
fn a_files_own_operator_is_its_own_alone() {
    let mut interpreter = interpreter();
    module(&mut interpreter, "lib", "(fn max (a b) 'lib) (macro m () `(max 1 2)) (export max m)").unwrap();
    assert_eq!(
        shown(module(&mut interpreter, "main", "(require lib) (list (max 1 2) (#lib/max 1 2) (#lib/m))")),
        "(2 lib lib)"
    );
    module(&mut interpreter, "plain", "(macro m () `(max 1 2)) (export m)").unwrap();
    let text = "(require plain) (fn max (a b) 'main) (list (max 1 2) (#plain/m))";
    assert_eq!(shown(module(&mut interpreter, "main", text)), "(main 2)");
}

#[test]
fn a_file_defines_its_own_operator_of_a_forms_name_by_its_full_name() {
    let text = "(fn #user/if (a b) (list a b)) (macro #user/quote (a) `(list ,a)) (list (if 1 2) (#/if true 1 2) (quote 3) 'a)";
    assert_eq!(load(text), "((1 2) 1 (3) a)");
    assert_eq!(load("(#/fn #user/fn (a) a) (list (fn 1) (call (#/fn (a) a) 2))"), "(1 2)");
}

#[test]
fn an_error_names_a_files_own_operator_of_a_core_name_in_full() {
    assert_eq!(load("(fn #user/max (x) x) (#user/max)"), "1:22: wrong number of arguments: #user/max");
    assert_eq!(load("(#user/map 1)"), "1:1: undefined function: #user/map");
    assert_eq!(load("(call '#user/if)"), "1:1: undefined function: #user/if");
    assert_eq!(load("(map 'not)"), "1:1: wrong number of arguments: map");
    assert_eq!(load("#user/max"), "1:1: undefined variable: max");
}

#[test]
fn a_constant_may_have_a_core_operators_name() {
    assert_eq!(load("(const list 1) (list list #user/list)"), "(1 1)");
}

#[test]
fn a_slash_that_parts_no_module_from_a_name_belongs_to_a_plain_name() {
    assert_eq!(load("(fn a/2 () 'half) (list (a/2) (#user/a/2))"), "(half half)");
    assert_eq!(load("(let ((a/2 1) (a/1.5 2) (a/true 3) (a/#b 4)) (list a/2 a/1.5 a/true a/#b))"), "(1 2 3 4)");
    assert_eq!(load("(fn /= (a b) (not (= a b))) (list (/= 1 2) (#user//= 1 1) (/ 6 2))"), "(true false 3)");
    assert_eq!(load("(fn #user//= (a) a) (/= 1)"), "1");
    assert_eq!(
        load("(fn a/ (/b 1/2 .../c) (list /b 1/2 .../c)) (list (a/ 1 2 3) (#user/a/ 1 2 3))"),
        "((1 2 3) (1 2 3))"
    );
    assert_eq!(load("(fn //x () 1) (fn /b () 2) (fn /c/ () 3) (list (#user///x) (#user//b) (#user//c/))"), "(1 2 3)");
}

#[test]
fn nothing_local_takes_a_full_name() {
    let refused = [
        ("(fn f (#a/b) 1)", "a parameter"),
        ("(fn (#a/b...) 1)", "a parameter"),
        ("(macro m (#a/b) 1)", "a parameter"),
        ("(macro m ((#a/b)) 1)", "a local variable"),
        ("(let ((#a/b 1)) 1)", "a local variable"),
        ("(let (((#a/b) 1)) 1)", "a local variable"),
        ("(for (#a/b 1) 1)", "a local variable"),
        ("(flet ((#a/b () 1)) 1)", "a local function"),
        ("(let ((#b 1)) 1)", "a local variable"),
        ("(let ((#/b 1)) 1)", "a local variable"),
    ];
    for (text, local) in refused {
        let name = if text.contains("a/b") {
            "#a/b"
        } else if text.contains("/b") {
            "#/b"
        } else {
            "#user/b"
        };
        assert!(load(text).ends_with(&format!(": {local} can't take a full name: {name}")), "{text}");
    }
    assert_eq!(load("(fn (:#a/b false) 1)"), "1:5: not a name: :#a/b");
}

#[test]
fn nothing_local_hides_a_full_name() {
    assert_eq!(load("(fn f () 'global) (flet ((f () 'local)) (list (f) (#user/f)))"), "(local global)");
    assert_eq!(load("(const v 'global) (let ((v 'local)) (list v #user/v))"), "(local global)");
    assert_eq!(load("(macro m () ''global) (flet ((m () 'local)) (list (m) (#user/m)))"), "(local global)");
}

#[test]
fn a_functions_block_has_the_name_its_definition_is_written_with() {
    assert_eq!(load("(fn f () (return f 1) 2) (f)"), "1");
    assert_eq!(load("(fn #f () (return #f 1) 2) (f)"), "1");
    assert_eq!(load("(fn #max (a) (return #user/max a) 2) (#max 1)"), "1");
    assert_eq!(load("(macro #m () (return #m 1) 2) (m)"), "1");
    assert_eq!(load("(fn f () (return #f 1) 2)"), "1:10: no enclosing block: #user/f");
    assert_eq!(load("(fn #f () (return f 1) 2)"), "1:11: no enclosing block: f");
}

#[test]
fn a_macro_returns_from_the_function_it_defines_by_whichever_name_it_is_given() {
    let text = "(macro early (name) `(fn ,name (x) (return ,name (list x)) 2)) (early f) (early #g) (early #max)";
    assert_eq!(load(&format!("{text} (list (f 1) (g 1) (#max 1))")), "((1) (1) (1))");
}

#[test]
fn core_operators_go_by_full_names_too() {
    assert_eq!(load("(list (#/+ 1 2) (#/count '#/not '(false)) (#/and 1 2))"), "(3 1 2)");
    assert_eq!(
        load("(list (call '#/first '(1)) (call '#/map '(not (1))...) (expand '(#/and 1 2)))"),
        "(1 (false) (if 1 2 false))"
    );
    assert_eq!(load("(#/nothing)"), "1:1: undefined function: #/nothing");
    assert_eq!(load("(call '#/nothing)"), "1:1: undefined function: #/nothing");
    assert_eq!(load("(#/if 1 2 3)"), "2");
}

#[test]
fn a_function_is_called_before_it_is_defined_by_either_name() {
    assert_eq!(load("(fn g () (list (f) (#user/f))) (fn f () 1) (g)"), "(1 1)");
}

#[test]
fn symbols_as_data_belong_to_no_module() {
    assert_eq!(
        load("(fn elf () 1) (list 'elf '#user/elf (= 'elf '#user/elf) {elf 1} `(elf ,(elf)))"),
        "(elf #user/elf false {elf 1} (elf 1))"
    );
}

#[test]
fn an_undefined_name_prints_plainly_in_its_own_module_and_in_full_elsewhere() {
    assert_eq!(load("(f)"), "1:1: undefined function: f");
    assert_eq!(load("(#user/f)"), "1:1: undefined function: f");
    assert_eq!(load("v"), "1:1: undefined variable: v");
    let mut interpreter = interpreter();
    module(&mut interpreter, "other/lib", "(fn g () 1)").expect("the module loads");
    for (text, printed) in [
        ("(#lib/f)", "undefined function: #{other/lib}/f"),
        ("#lib/v", "undefined variable: #{other/lib}/v"),
        ("(set #lib/v 1)", "undefined variable: #{other/lib}/v"),
    ] {
        let shown = shown(module(&mut interpreter, "main", &format!("(require other/lib)\n{text}")));
        assert_eq!(in_files(&shown), format!("main.ash:2:1: {printed}"));
    }
}

#[test]
fn a_name_of_a_module_not_loaded_is_refused_in_code() {
    let refused = [
        ("(list (#other/f))", "1:7: no module other: #other/f"),
        ("(list #other/v)", "1:1: no module other: #other/v"),
        ("(fn f () (#other/f))", "1:10: no module other: #other/f"),
        ("(set #other/v 1)", "1:1: no module other: #other/v"),
        ("(call '#other/f)", "1:1: undefined function: #other/f"),
    ];
    for (text, error) in refused {
        assert_eq!(load(text), error);
    }
    assert_eq!(load("(list '#n/a {#n/a 1} (expand '(#m/x 1)))"), "(#n/a {#n/a 1} (#m/x 1))");
}

#[test]
fn no_global_has_a_plain_name_that_would_be_another_modules() {
    let refused = [
        ("(list (other/f))", "1:7: another module's name needs its #: #other/f"),
        ("(list other/v)", "1:1: another module's name needs its #: #other/v"),
        ("(set other/v 1)", "1:1: another module's name needs its #: #other/v"),
        ("(const km/h 1)", "1:1: another module's name needs its #: #km/h"),
        ("(fn km/h () 1)", "1:1: another module's name needs its #: #km/h"),
        ("(macro km/h () 1)", "1:1: another module's name needs its #: #km/h"),
        ("(a/b/c)", "1:1: another module's name needs its #: #a/b/c"),
        ("(call 'other/f)", "1:1: another module's name needs its #: #other/f"),
    ];
    for (text, error) in refused {
        assert_eq!(load(text), error);
    }
    assert_eq!(load("(let ((km/h 1)) (set km/h (+ km/h 1)) km/h)"), "2");
    assert_eq!(load("(flet ((km/h (n/a) n/a)) (km/h 3))"), "3");
    assert_eq!(load("(list 'km/h {n/a 1} (case 'n/a (n/a 2)) (expand '(m/x 1)))"), "(km/h {n/a 1} 2 (m/x 1))");
}

#[test]
fn a_function_called_through_core_prints_plainly_in_its_own_module() {
    assert_eq!(load("(fn f () 1) (map '#user/f '(1))"), "1:13: wrong number of arguments: f");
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
fn expand_finds_a_macro_as_the_text_calling_it_would() {
    let text = "(macro m (x) `(list ,x))
        (list (expand '(m 1)) (expand '(#user/m 1)) (expand-all '(first (m (m 1)))) (map 'expand '((m 1))))";
    assert_eq!(load(text), "((list 1) (list 1) (first (list (list 1))) ((list 1)))");
}

#[test]
fn a_constant_is_core_by_its_plain_name_and_with_its_hash() {
    assert_eq!(load("(= float64-max #/float64-max (- float64-min))"), "true");
    assert_eq!(
        load("(list 'float64-max '{float64-max 1} (keyword 'float64-max))"),
        "(float64-max {float64-max 1} :float64-max)"
    );
    assert_eq!(load("(macro m () '(- float64-max)) (fn f () float64-max) (= (m) (- (f)) float64-min)"), "true");
}

#[test]
fn a_local_named_as_a_constant_hides_it_by_its_plain_name() {
    let held = "(= #/float64-max (- float64-min))";
    assert_eq!(
        load(&format!("(let ((float64-max 3)) (set float64-max (+ float64-max 1)) (list float64-max {held}))")),
        "(4 true)"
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
    for (form, error) in [
        ("(set float64-max 3)", "constant: float64-max"),
        ("(set #/float64-max 3)", "constant: #/float64-max"),
        ("(const float64-max 3)", "reserved name: float64-max, write #float64-max to define your own"),
        ("(const #/float64-max 3)", "another module's name: #/float64-max"),
    ] {
        assert_eq!(load(form), format!("1:1: {error}"));
    }
    assert_eq!(load("(fn f (x) (set x 2 float64-max 3))"), "1:11: constant: float64-max");
}

#[test]
fn a_file_has_its_own_constant_named_as_a_core_one_by_its_full_name() {
    let own = "(const #float64-max 4)";
    assert_eq!(
        load(&format!("{own} (list #float64-max #user/float64-max (= float64-max (- float64-min)))")),
        "(4 4 true)"
    );
    assert_eq!(load(&format!("{own} (set #float64-max 5)")), "1:24: constant: #user/float64-max");
    assert_eq!(load("(list #float64-max)"), "1:1: undefined variable: #user/float64-max");
    assert_eq!(load("(const #float64-max 3) (const #float64-max 4)"), "1:24: defined twice: #user/float64-max");
    assert_eq!(load("(fn float64-max () 3) (* (float64-max) 2)"), "6");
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
        assert_eq!(load(&format!("(list {kind}-min #/{kind}-max)")), format!("({least} {greatest})"));
        assert_eq!(load(&format!("(set {kind}-max 3)")), format!("1:1: constant: {kind}-max"));
    }
    assert_eq!(load("(list (= float64-min (- float64-max)) (> float64-max uint64-max))"), "(true true)");
    assert_eq!(load("(* float64-max 2)"), "1:1: float out of range: *");
    assert_eq!(load("int-max"), "1:1: undefined variable: int-max");
}
