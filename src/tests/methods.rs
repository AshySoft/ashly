use super::{in_files, interpreter, load, loaded_in_turn, module, shown};
use crate::Interpreter;

const TYPES: &str = "(record orc (hp :default 1)) (record goblin) (record plant)
(type-group creature orc goblin) (type-group green goblin plant) (type-group living creature plant)
(const o (orc)) (const g (goblin)) (const p (plant))\n";

fn each(cases: &[(&str, &str)]) {
    for (form, shown) in cases {
        assert_eq!(load(&format!("{TYPES}{form}")), *shown, "{form}");
    }
}

fn load_module(interpreter: &mut Interpreter, name: &str, text: &str) -> String {
    in_files(&shown(module(interpreter, name, text)))
}

fn hits(interpreter: &mut Interpreter, call: &str) -> String {
    load_module(interpreter, "main", &format!("(require their) (require mine)\n{call}"))
}

fn theirs_and_mine() -> Interpreter {
    let mut interpreter = interpreter();
    load_module(
        &mut interpreter,
        "their",
        "(record wall) (fn wall-made () (wall)) (method hit (a b) 'any) (export wall wall-made hit)",
    );
    load_module(
        &mut interpreter,
        "mine",
        "(require their) (record orc) (fn made () (orc)) (method their:hit ([a orc] b) 'mine) (export orc made)",
    );
    interpreter
}

const HITS: &str = "(list (their:hit 1 2) (their:hit (mine:made) 2))";

#[test]
fn the_closest_method_is_found_from_left_to_right() {
    let hit = "(method hit ([a orc] [b creature]) 'oc) (method hit ([a creature] [b orc]) 'co)
(method hit (a [b orc]) 'ao) (method hit ([a b living]) 'll) (method hit ([a goblin] b) 'ga) (method hit (a b) 'any)";
    for (call, method) in [
        ("(hit o o)", "oc"),
        ("(hit o g)", "oc"),
        ("(hit g o)", "ga"),
        ("(hit p o)", "ll"),
        ("(hit o p)", "ll"),
        ("(hit 5 o)", "ao"),
        ("(hit g 5)", "ga"),
        ("(hit 5 g)", "any"),
        ("(hit o 5)", "any"),
    ] {
        each(&[(&format!("{hit} {call}"), method)]);
    }
}

#[test]
fn a_value_is_closer_than_a_type_and_a_type_than_a_group() {
    let f = "(method f ([x (is 'png)]) 'png) (method f ([x (is :2d)]) '2d) (method f ([x (is 1)]) 'one)
(method f ([x (is ())]) 'empty) (method f ([x (is \"a\")]) 'text) (method f ([x :int]) 'int)
(method f ([x :number]) 'number) (method f ([x :symbol]) 'symbol) (method f ([x :sequence]) 'sequence)
(method f ([x :collection]) 'collection) (method f (x) 'any)";
    each(&[(
        &format!("{f} (map 'f (list 'png :2d 1 1.0 () \"a\" 2 2.5 'jpg '(1) [1] {{}} :3d))"),
        "(png 2d one one empty text int number symbol sequence sequence collection any)",
    )]);
    each(&[
        ("(method f ([a (is 0)] [b (is 0)]) 1) (method f ([a (is 0)] b) 2) (list (f 0 0) (f 0 1))", "(1 2)"),
        ("(method f ([a (is 0)] b) 1) (method f (a [b (is 0)]) 2) (list (f 0 0) (f 1 0))", "(1 2)"),
        ("(method f ([a (is true)]) 1) (method f (a) 2) (list (f true) (f false))", "(1 2)"),
    ]);
}

#[test]
fn a_method_tells_a_stream_from_a_function() {
    let f = "(method f ([x :fn]) 'fn) (method f ([x :stream]) 'stream) (method f (x) 'any)";
    each(&[(
        &format!("{f} (map 'f (list (fn (x) x) (stream 1) 1 (stream 2) (fn (y) y)))"),
        "(fn stream any stream fn)",
    )]);
}

#[test]
fn a_method_takes_what_a_function_takes() {
    each(&[
        (
            "(method f ([a b orc] [c (is 0)] (d e) :k 9) (list d e k)) (list (f o o 0 '(1 2)) (f o o 0 '(1 2) :k 3))",
            "((1 2 9) (1 2 3))",
        ),
        ("(method f () 5) (f)", "5"),
        ("(method f (_ [_ :int]) 1) (f 1 2)", "1"),
        ("(method f ([(a b) orc]) 1) (f o)", "4:28: does not match its pattern: #[orc :hp 1]"),
        ("(method f ([[w h] :vector]) (* w h)) (list (f [3 4]) (f (vector :uint8 5 6)))", "(12 30)"),
        ("(method f ([{:hp hp} orc]) hp) (f (orc :hp 7))", "7"),
        ("(method f ({:hp hp}) hp) (list (f o) (f {:hp 2}))", "(1 2)"),
        ("(method f ([[w h] :vector]) 1) (f '(3 4))", "4:32: no method: f of :list"),
        ("(method f ([[w h] :vector]) 1) (f [3])", "4:32: does not match its pattern: [3]"),
        ("(method f (x) (return f 5)) (f 1)", "5"),
        ("(let ((n 0)) (method add ([x :int]) (set n (+ n x)))) (add 4) (add 5)", "9"),
        ("(method down ([n (is 0)]) 'end) (method down ([n :int]) (down (- n 1))) (down 5000)", "end"),
        ("(method f (x) x) (const l '(3)) (list (call 'f 1) (map 'f '(1 2)) (f l...))", "(1 (1 2) 3)"),
        ("(list (method f (x) 1))", "4:7: misplaced method"),
        (
            "(macro m (name type) `(method ,name ([x ,type]) ',type)) (m f orc) (m f goblin) (list (f o) (f g))",
            "(orc goblin)",
        ),
        (
            "(expand-all '(method f ([a orc] [c (is :b)] :d (inc e)) (inc a)))",
            "(method f ([a orc] [c (is :b)] :d (set e (+ e 1))) (set a (+ a 1)))",
        ),
    ]);
}

#[test]
fn keywords_are_each_methods_own() {
    let hit = "(method hit (a [b creature] :speed 1) (list 'creature speed))
(method hit (a [b plant] :thorns 2 :rooted true) (list 'plant thorns rooted)) (method hit (a b) 'any)";
    for (call, result) in [
        ("(hit o g)", "(creature 1)"),
        ("(hit o g :speed 5)", "(creature 5)"),
        ("(hit o p :rooted false)", "(plant 2 false)"),
        ("(hit o 5)", "any"),
        ("(hit o g :thorns 5)", "6:1: unknown keyword: :thorns"),
        ("(hit o 5 :speed 1)", "6:1: wrong number of arguments: hit"),
        ("(hit o g p)", "6:1: not a keyword: #[plant]"),
    ] {
        each(&[(&format!("{hit}\n{call}"), result)]);
    }
}

#[test]
fn a_call_no_one_method_is_closest_for_is_an_error() {
    let groups = "(method f ([a creature]) 'creature) (method f ([a green]) 'green)";
    for (call, result) in [
        ("(list (f o) (f p))", "(creature green)"),
        ("(f g)", "5:1: f of goblin: neither creature nor green is closer"),
        ("(method f ([a goblin]) 'goblin) (f g)", "goblin"),
        ("(f 'a)", "5:1: no method: f of :symbol"),
        ("(f)", "5:1: wrong number of arguments: f"),
    ] {
        each(&[(&format!("{groups}\n{call}"), result)]);
    }
    each(&[
        ("(method f ([a :int] b c) 1) (f o g 1.5)", "4:29: no method: f of orc, goblin and :float64"),
        ("(method f (a b) 1) (f 1)", "4:20: wrong number of arguments: f"),
        ("(method f ([a creature] [b :int]) 1) (method f ([a green] b) 2) (list (f o 1) (f p 1))", "(1 2)"),
        (
            "(method f ([a (is 0)] [b creature]) 1) (method f (a [b creature]) 2) (method f (a [b green]) 3) (list (f 0 g) (f 0 p))",
            "(1 3)",
        ),
        (
            "(method f ([a (is 0)] [b creature]) 1) (method f (a [b creature]) 2) (method f (a [b green]) 3) (f 1 g)",
            "4:97: f of :uint8 and goblin: neither creature nor green is closer",
        ),
    ]);
}

#[test]
fn a_malformed_method_is_refused() {
    each(&[
        ("(method f)", "4:1: malformed method"),
        ("(method f (x))", "4:1: malformed method"),
        ("(method f x 1)", "4:1: malformed parameter list"),
        ("(method 5 (x) 1)", "4:1: not a name: 5"),
        ("(method f (a others...) 1)", "4:11: a rest parameter in a method"),
        ("(method f ([others... orc]) 1)", "4:11: a rest parameter in a method"),
        ("(method f ([x png]) 1)", "4:12: not a type: png"),
        ("(method f ([x 5]) 1)", "4:12: not a type: 5"),
        ("(method f ([orc]) 1)", "4:12: malformed method"),
        ("(method f ([:int64]) 1)", "4:12: no method or group goes by an integer's size: :int64, write :int"),
        ("(method f ([x orc] x) 1)", "4:11: named twice: x"),
        ("(method f (x [:k 1 :int]) 1)", "4:14: malformed method"),
        ("(method f (:k 1 [x :int]) 1)", "4:11: malformed parameter list"),
        ("(method f ([x (is png)]) 1)", "4:12: malformed method"),
        ("(method f ([x (is '(1))]) 1)", "4:12: malformed method"),
        ("(method f ([x (is 1 2)]) 1)", "4:12: malformed method"),
        ("(method map (x) 2)", "4:1: core's name: map"),
        ("(method their:hit (x) 2)", "4:9: no module their: their:hit"),
        ("(method #a/b/hit (x) 2)", "4:9: unreadable token: #a/b/hit"),
    ]);
}

#[test]
fn a_name_has_methods_or_is_a_function_in_one_load() {
    each(&[
        ("(fn f (x) 1) (method f (x) 2)", "4:14: defined twice: f"),
        ("(method f (x) 2) (fn f (x) 1)", "4:18: defined twice: f"),
        ("(method f (x) 2) (macro f (x) 1)", "4:18: defined twice: f"),
        ("(method f (x) 1) (method f (y :k 1) 2)", "4:18: defined twice: f"),
        ("(method f ([x :int]) 1) (method f ([y :int]) 2)", "4:25: defined twice: f"),
        ("(method f ([x (is 1)]) 1) (method f ([x (is 1.0)]) 2)", "4:27: defined twice: f"),
        ("(method f (x) 1) (method f (x y) 2)", "4:18: methods of f take 1 argument"),
        ("(method f (x y) 1) (method f () 2)", "4:20: methods of f take 2 arguments"),
        ("(method + (a b) 1)", "4:1: core's name: +"),
    ]);
    let added = "(shadow (+) :as base) (record orc hp) (method + (a b) (base:+ a b))
        (method + ([a b orc]) (orc :hp (base:+ (get a :hp) (get b :hp)))) (list (+ 1 2) (+ (orc :hp 1) (orc :hp 1)))";
    assert_eq!(load(added), "(3 #[orc :hp 2])");
}

#[test]
fn a_method_defined_again_at_the_prompt_takes_the_place_of_the_old() {
    let turn = |texts: &[&str]| loaded_in_turn(&[&[TYPES, "(method f ([a orc]) 1) (method f (a) 2)"], texts].concat());
    assert_eq!(turn(&["(list (f o) (f g))"]), "(1 2)");
    assert_eq!(turn(&["(method f ([b orc]) 3)", "(list (f o) (f g))"]), "(3 2)");
    assert_eq!(turn(&["(f g)", "(method f ([b creature]) 4)", "(list (f o) (f g))"]), "(1 4)");
    assert_eq!(turn(&["(f p)", "(type-group orcs orc plant) (method f ([b orcs]) 5)", "(list (f o) (f p))"]), "(1 5)");
    assert_eq!(turn(&["(method f (a b) 6)"]), "1:1: methods of f take 1 argument");
    assert_eq!(turn(&["(fn f (a b c) 7)", "(f 1 2 3)"]), "7");
    assert_eq!(turn(&["(fn f (a b c) 7)", "(method f (a b) 8)", "(f o g)"]), "8");
}

#[test]
fn a_call_in_a_function_runs_the_method_closest_at_each_call() {
    let turn = |texts: &[&str]| {
        let before =
            "(method f ([a creature]) 1) (method f (a) 2) (fn f-o () (f o)) (fn f-p () (f p)) (list (f-o) (f-p))";
        loaded_in_turn(&[&[TYPES, before], texts].concat())
    };
    assert_eq!(turn(&["(method f ([a orc]) 3)", "(list (f-o) (f-p))"]), "(3 2)");
    assert_eq!(turn(&["(type-group creature plant)", "(list (f-o) (f-p))"]), "(2 1)");
}

#[test]
fn a_changed_group_changes_what_fits() {
    let turn = |texts: &[&str]| {
        let before = "(method f ([a creature]) 'creature) (method f (a) 'any) (list (f o) (f p))";
        loaded_in_turn(&[&[TYPES, before], texts].concat())
    };
    assert_eq!(turn(&["(type-group creature plant)", "(list (f o) (f p))"]), "(any creature)");
    assert_eq!(turn(&["(record creature)", "(list (f o) (f p) (f (creature)))"]), "(any any creature)");
}

#[test]
fn another_modules_function_is_given_methods() {
    let mut interpreter = theirs_and_mine();
    assert_eq!(hits(&mut interpreter, HITS), "(their:any mine:mine)");
    let twice = load_module(&mut interpreter, "other", "(require their)\n(method their:hit (x y) 'other)");
    assert_eq!(twice, "other.ash:2:1: defined twice: their:hit");
    let count = load_module(&mut interpreter, "other", "(require their)\n(method their:hit (x) 'other)");
    assert_eq!(count, "other.ash:2:1: methods of their:hit take 2 arguments");
    let none = load_module(&mut interpreter, "other", "(require their)\n(method their:wall-made (x) 'other)");
    assert_eq!(none, "other.ash:2:1: no methods: their:wall-made");
    let typed = "(require their) (require mine) (method their:hit ([a mine:orc] [b :int]) 'other)";
    assert_eq!(load_module(&mut interpreter, "other", typed), "their:hit");
    assert_eq!(hits(&mut interpreter, HITS), "(their:any other:other)");
}

#[test]
fn a_file_loaded_again_has_the_methods_it_defines_then() {
    let mut interpreter = theirs_and_mine();
    load_module(
        &mut interpreter,
        "mine",
        "(require their) (record orc) (fn made () (orc)) (method their:hit ([a orc] b) 'again) (export orc made)",
    );
    assert_eq!(hits(&mut interpreter, HITS), "(their:any mine:again)");
    load_module(&mut interpreter, "their", "(method hit ([a :int] b) 'int) (method hit (a b) 'other) (export hit)");
    assert_eq!(hits(&mut interpreter, HITS), "(int mine:again)");
    load_module(&mut interpreter, "their", "(method hit (a b) 'last) (export hit)");
    assert_eq!(hits(&mut interpreter, HITS), "(their:last mine:again)");
    load_module(&mut interpreter, "mine", "(record orc) (fn made () (orc)) (export orc made)");
    assert_eq!(hits(&mut interpreter, HITS), "(their:last their:last)");
    load_module(&mut interpreter, "their", "(fn other () 1)");
    assert_eq!(hits(&mut interpreter, HITS), "main.ash:2:8: private: their:hit");
}

#[test]
fn a_function_keeps_the_methods_other_files_gave_it() {
    let mut interpreter = theirs_and_mine();
    load_module(&mut interpreter, "their", "(fn other () 1) (export hit)");
    assert_eq!(hits(&mut interpreter, "(their:hit (mine:made) 2)"), "mine:mine");
    let count = load_module(&mut interpreter, "their", "(method hit (a) 'one)");
    assert_eq!(count, "their.ash:1:1: methods of hit take 2 arguments");
    load_module(&mut interpreter, "mine", "(fn made () 1) (export made)");
    load_module(&mut interpreter, "their", "(method hit (a) 'one) (export hit)");
    assert_eq!(hits(&mut interpreter, "(their:hit 2)"), "their:one");
    load_module(&mut interpreter, "their", "(method hit (a b c) 'three) (export hit)");
    assert_eq!(hits(&mut interpreter, "(their:hit 1 2 3)"), "their:three");
}

#[test]
fn a_file_that_stops_on_an_error_keeps_its_methods() {
    let mut interpreter = theirs_and_mine();
    hits(&mut interpreter, &format!("(export hit-both) (fn hit-both () {HITS})"));
    let failed = load_module(&mut interpreter, "mine", "(record orc) (first ())");
    assert_eq!(failed, "mine.ash:1:14: first of ()");
    assert_eq!(load_module(&mut interpreter, "other", "(require main) (main:hit-both)"), "(their:any mine:mine)");
    load_module(&mut interpreter, "mine", "(record orc) (fn made () (orc)) (export orc made)");
    assert_eq!(hits(&mut interpreter, HITS), "(their:any their:any)");
}
