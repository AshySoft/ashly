use super::{in_files, interpreter, load, loaded_in_turn, module, shown};
use crate::Interpreter;

const TYPES: &str =
    "(record rgb (px (vector :uint8 r g b))) (record rgba (px (vector :uint8 r g b a))) (record gray (v :uint8))
(type-group pixel rgb rgba) (type-group shade pixel gray)
(const c (rgb :px [1 2 3])) (const g (gray :v 1))\n";

fn each(cases: &[(&str, &str)]) {
    for (form, shown) in cases {
        assert_eq!(load(&format!("{TYPES}{form}")), *shown, "{form}");
    }
}

fn load_module(interpreter: &mut Interpreter, name: &str, text: &str) -> String {
    in_files(&shown(module(interpreter, name, text)))
}

fn main(interpreter: &mut Interpreter, required: &[&str], form: &str) -> String {
    let required: Vec<String> = required.iter().map(|name| format!("(require {name})")).collect();
    load_module(interpreter, "main", &format!("{}\n{form}", required.join(" ")))
}

#[test]
fn a_group_holds_types_and_the_types_of_groups() {
    each(&[
        ("(type-group tint gray)", "tint"),
        ("(map (fn (name) (type? c name)) '(rgb pixel shade gray :number :int))", "(true true true false false false)"),
        ("(map (fn (name) (type? g name)) '(gray pixel shade))", "(true false true)"),
        ("(list (type c) (type? 'a 'pixel))", "(rgb false)"),
        (
            "(type-group mixed :int :list rgb) (map (fn (x) (type? x 'mixed)) (list 1 1.5 () c {}))",
            "(true false true true false)",
        ),
        ("(type-group n :number rgb) (map (fn (x) (type? x 'n)) (list 1 1.5 c 'a))", "(true true true false)"),
        ("(type-group none) (type? c 'none)", "false"),
        ("(fn pixel () 5) (list (pixel) (type? c 'pixel))", "(5 true)"),
        (
            "(macro grouped (name types...) `(type-group ,name ,@types)) (grouped t rgb gray) (list (type? c 't) (type? g 't))",
            "(true true)",
        ),
        ("(record int x)", "4:1: core's name: int"),
        (
            "(type-group v (vector :uint8) (vector rgb)) (map (fn (x) (type? x 'v)) (list (vector :uint8) [1] (vector 'rgb)))",
            "(true false true)",
        ),
        ("(type-group w :uint8)", "4:1: no method or group goes by an integer's size: :uint8, write :int"),
        ("(type-group w :bigint)", "4:1: no method or group goes by an integer's size: :bigint, write :int"),
    ]);
}

#[test]
fn cores_groups_hold_its_types() {
    let values = "(list 1 1.5 \"a\" 'a true () '(1) {} [1] (fn () 1) c)";
    for (group, shown) in [
        ("int", "(1)"),
        ("number", "(1 1.5)"),
        ("vector", "([1])"),
        ("sequence", "(() (1) [1])"),
        ("collection", "(\"a\" () (1) {} [1])"),
    ] {
        each(&[(&format!("(filter (fn (x) (type? x :{group})) {values})"), shown)]);
        let joined = format!("4:1: core's group, which no file joins: :{group}");
        each(&[(&format!("(type-group :{group} rgb)"), &joined)]);
    }
    each(&[
        (
            "(type-group many :collection rgb) (map (fn (x) (type? x 'many)) (list [1] {} c 1))",
            "(true true true false)",
        ),
        (
            "(type-group sequence rgb) (list (type? c 'sequence) (type? c :sequence) (type? [1] 'sequence))",
            "(true false false)",
        ),
    ]);
}

#[test]
fn a_malformed_group_is_refused() {
    each(&[
        ("(type-group)", "4:1: malformed type-group"),
        ("(type-group 5 rgb)", "4:1: not a name: 5"),
        ("(type-group b 5)", "4:1: not a type: 5"),
        ("(type-group b (rgb))", "4:1: not a type: (rgb)"),
        ("(type-group b nothing)", "4:1: not a type: nothing"),
        ("(type-group b b)", "4:1: not a type: b"),
        ("(let () (type-group d rgb))", "4:9: misplaced type-group"),
        ("(type-group pixel gray)", "4:1: defined twice: pixel"),
        ("(type-group rgb gray)", "4:1: defined twice: rgb"),
        ("(record pixel x)", "4:1: defined twice: pixel"),
        ("(type-group number rgb)", "4:1: core's name: number"),
        ("(type-group other:x rgb)", "4:13: no module other: other:x"),
        ("(type-group #a/b/x rgb)", "4:13: unreadable token: #a/b/x"),
        ("(vector 'pixel ())", "4:1: not a vector's type: pixel"),
        ("(type? c 'pixels)", "4:1: not a type: pixels"),
    ]);
}

#[test]
fn a_group_defined_again_at_the_prompt_takes_the_place_of_the_old() {
    let turn = |again: &str, form: &str| loaded_in_turn(&[TYPES, again, form]);
    assert_eq!(
        turn("(type-group pixel gray)", "(list (type? c 'pixel) (type? g 'pixel) (type? c 'shade))"),
        "(false true false)"
    );
    assert_eq!(
        turn("(record pixel x)", "(list (type? (pixel :x 1) 'pixel) (type? c 'pixel) (type? c 'shade))"),
        "(true false false)"
    );
    assert_eq!(
        turn("(type-group gray rgb)", "(list (type? c 'gray) (type? c 'shade) (type? g 'gray))"),
        "(true true true)"
    );
    let mut interpreter = interpreter();
    interpreter.load(TYPES).unwrap();
    assert_eq!(shown(interpreter.load("(type-group pixel shade)")), "1:1: circular type group: pixel");
    assert_eq!(shown(interpreter.load("(type-group pixel rgb pixel)")), "1:1: circular type group: pixel");
    assert_eq!(shown(interpreter.load("(list (type? c 'pixel) (type? c 'shade))")), "(true true)");
}

#[test]
fn another_modules_group_is_joined() {
    let mut interpreter = interpreter();
    load_module(
        &mut interpreter,
        "their",
        "(record rgb x) (type-group pixel rgb) (fn made () (rgb :x 1)) (export pixel made)",
    );
    load_module(
        &mut interpreter,
        "mine",
        "(require their) (record hsv x) (type-group their:pixel hsv) (fn made () (hsv :x 1)) (export made)",
    );
    load_module(
        &mut interpreter,
        "other",
        "(require their) (record hsl x) (type-group their:pixel hsl) (fn made () (hsl :x 1)) (export made)",
    );
    let held = "(map (fn (x) (type? x 'their:pixel)) (list (their:made) (mine:made) (other:made)))";
    assert_eq!(main(&mut interpreter, &["their", "mine", "other"], held), "(true true true)");
    load_module(
        &mut interpreter,
        "their",
        "(record rgb x) (record rgba x) (type-group pixel rgba) (fn made () (rgb :x 1)) (export pixel made)",
    );
    assert_eq!(main(&mut interpreter, &["their", "mine", "other"], held), "(false true true)");
    load_module(&mut interpreter, "mine", "(record hsv x) (fn made () (hsv :x 1)) (export made)");
    assert_eq!(main(&mut interpreter, &["their", "mine", "other"], held), "(false false true)");
    load_module(&mut interpreter, "their", "(fn made () 1) (export made pixel)");
    assert_eq!(main(&mut interpreter, &["their", "mine", "other"], held), "(false false true)");
    load_module(&mut interpreter, "other", "(fn made () 1) (export made)");
    assert_eq!(main(&mut interpreter, &["their", "mine", "other"], held), "main.ash:2:14: not a type: their:pixel");
}

#[test]
fn a_file_that_stops_on_an_error_keeps_what_it_put_in_groups() {
    let mut interpreter = interpreter();
    let text = "(record a x) (type-group g a) (type-group h a) (export a g h)";
    load_module(&mut interpreter, "m", text);
    let held = "(export held) (fn held () (let ((a (m:a :x 1))) (list (type? a 'm:g) (type? a 'm:h))))";
    main(&mut interpreter, &["m"], held);
    let failed = load_module(&mut interpreter, "m", "(record a x) (type-group g) (first ())");
    assert_eq!(failed, "m.ash:1:29: first of ()");
    assert_eq!(load_module(&mut interpreter, "other", "(require main) (main:held)"), "(false true)");
    load_module(&mut interpreter, "m", "(record a x) (type-group h a) (export a h)");
    assert_eq!(main(&mut interpreter, &["m"], "(type? (m:a :x 1) 'm:h)"), "true");
    assert_eq!(main(&mut interpreter, &["m"], "(type? (m:a :x 1) 'm:g)"), "main.ash:2:20: private: m:g");
}

#[test]
fn a_files_own_types_are_those_the_load_has_defined() {
    let mut interpreter = interpreter();
    load_module(&mut interpreter, "m", "(record old (x :uint8)) (type-group g old) (record holder (o old))");
    let grouped = load_module(&mut interpreter, "m", "(record new (x :uint8)) (type-group g old)");
    assert_eq!(grouped, "m.ash:1:25: not a type: old");
    let held = load_module(&mut interpreter, "m", "(record new (x :uint8)) (record holder (o old))");
    assert_eq!(held, "m.ash:1:40: not a type: old");
    let itself = load_module(&mut interpreter, "m", "(record old (o old))");
    assert_eq!(itself, "m.ash:1:13: not a type: old");
    let full = load_module(&mut interpreter, "m", "(type-group g old)");
    assert_eq!(full, "m.ash:1:1: not a type: old");
    let early = load_module(&mut interpreter, "m", "(type-group g new) (record new (x :uint8))");
    assert_eq!(early, "m.ash:1:1: not a type: new");
}

#[test]
fn a_type_defined_anew_is_in_its_group_as_before() {
    let mut interpreter = interpreter();
    load_module(&mut interpreter, "their", "(type-group pixel) (export pixel)");
    load_module(&mut interpreter, "mine", "(require their) (record p x) (type-group their:pixel p) (export p)");
    load_module(&mut interpreter, "old", "(require mine) (const old (mine:p :x 1)) (export old)");
    load_module(&mut interpreter, "mine", "(require their) (record p y) (type-group their:pixel p) (export p)");
    let held = "(list (type? old:old 'their:pixel) (type? (mine:p :y 1) 'their:pixel))";
    assert_eq!(main(&mut interpreter, &["their", "mine", "old"], held), "(true true)");
}

#[test]
fn group_types_gives_what_a_group_holds_directly_in_sorted_order() {
    each(&[
        (
            "(list (group-types :sequence) (group-types :collection))",
            "((:list :vector) (:sequence :set :string :table))",
        ),
        ("(list (group-types 'pixel) (group-types 'shade))", "((rgb rgba) (gray pixel))"),
    ]);
}

#[test]
fn group_types_of_vector_gives_the_number_vectors_and_the_records_of_numbers_loaded() {
    each(&[(
        "(record named (n :string)) (group-types :vector)",
        "((vector :any) (vector :float32) (vector :float64) (vector :int16) (vector :int32) (vector :int64) (vector :int8) \
         (vector :uint16) (vector :uint32) (vector :uint64) (vector :uint8) (vector gray) (vector rgb) (vector rgba))",
    )]);
}

#[test]
fn the_float_group_holds_both_kinds_of_float() {
    each(&[
        (
            "(list (type? 1.5 :float) (type? 1 :float) (float? 1.5) (group-types :float) (type-groups :float64) (type-groups :float))",
            "(true false true (:float32 :float64) (:float) (:number))",
        ),
        (
            "(method g ([x :float]) 'any) (method g ([x :float64]) 'wide) (method h ([x :float]) 'any) (list (g 1.5) (h 1.5))",
            "(wide any)",
        ),
    ]);
}

#[test]
fn type_groups_gives_the_groups_holding_a_type_directly_in_sorted_order() {
    each(&[
        (
            "(list (type-groups :list) (type-groups :uint8) (type-groups :sequence) (type-groups :symbol))",
            "((:sequence) (:int) (:collection) ())",
        ),
        (
            "(type-group bright gray) (list (type-groups 'gray) (type-groups 'rgb) (type-groups '(vector rgb)))",
            "((bright shade) (pixel) (:vector))",
        ),
    ]);
}

#[test]
fn group_types_and_type_groups_refuse_what_is_neither() {
    each(&[("(group-types :list)", "4:1: not a type group: :list"), ("(type-groups 'orc)", "4:1: not a type: orc")]);
}

#[test]
fn a_type_two_modules_put_in_a_group_is_held_once() {
    let mut interpreter = interpreter();
    load_module(&mut interpreter, "their", "(record rgb x) (type-group pixel rgb rgb) (export rgb pixel)");
    load_module(&mut interpreter, "mine", "(require their) (type-group their:pixel their:rgb)");
    assert_eq!(main(&mut interpreter, &["their"], "(group-types 'their:pixel)"), "(their:rgb)");
}

#[test]
fn a_type_two_modules_put_in_a_group_stays_until_both_take_it_out() {
    let mut interpreter = interpreter();
    load_module(
        &mut interpreter,
        "their",
        "(record rgb x) (record hsv x) (type-group pixel rgb) (export rgb hsv pixel)",
    );
    load_module(&mut interpreter, "mine", "(require their) (type-group their:pixel their:rgb)");
    load_module(
        &mut interpreter,
        "their",
        "(record rgb x) (record hsv x) (type-group pixel hsv) (export rgb hsv pixel)",
    );
    assert_eq!(main(&mut interpreter, &["their"], "(group-types 'their:pixel)"), "(their:hsv their:rgb)");
    load_module(&mut interpreter, "mine", "1");
    assert_eq!(main(&mut interpreter, &["their"], "(group-types 'their:pixel)"), "(their:hsv)");
}

#[test]
fn type_group_tells_a_group_from_a_type_and_from_anything_else() {
    each(&[(
        "(map 'type-group? (list :sequence :int :vector 'pixel 'shade :list :uint8 'rgb '(vector :uint8) 'gray 5 \"a\"))",
        "(true true true true true false false false false false false false)",
    )]);
}

#[test]
fn series_holds_every_type_for_goes_over() {
    each(&[(
        "(map (fn (x) (type? x :series)) (list '(1) [1] {} \"s\" 5 (pow 2 70) (stream 1) 1.5 'a (fn (x) x) g true))",
        "(true true true true true true true false false false false false)",
    )]);
}

#[test]
fn series_is_core_and_holds_collections_integers_and_streams() {
    each(&[(
        "(list (group-types :series) (type-groups :int) (type-groups :stream) (type-groups :collection))",
        "((:collection :int :stream) (:number :series) (:series) (:series))",
    )]);
}

#[test]
fn a_method_on_series_takes_what_for_goes_over() {
    each(&[(
        "(method f ([s :series]) 'series) (method f (x) 'other) (map 'f (list '(1) 5 (stream 1) 1.5 \"s\"))",
        "(series series series other series)",
    )]);
}

#[test]
fn a_long_chain_of_groups_holds_through_and_changes_with_its_first() {
    let chain = "(macro groups (n) (let ((forms (list '(type-group g0 :int))))
  (for (i (range 1 (+ n 1))) (set forms (cons `(type-group ,(symbol (string \"g\" i)) ,(symbol (string \"g\" (- i 1)))) forms)))
  (cons 'begin (reverse forms))))
(groups 3000)";
    let mut interpreter = interpreter();
    interpreter.load(chain).unwrap();
    let held = "(list (type? 1 'g3000) (type? 1.5 'g3000) (type? 1 'g1500))";
    assert_eq!(shown(interpreter.load(held)), "(true false true)");
    interpreter.load("(type-group g0 :float)").unwrap();
    assert_eq!(shown(interpreter.load(held)), "(false true false)");
    interpreter.load("(type-group g1500 :string)").unwrap();
    assert_eq!(
        shown(interpreter.load("(list (type? 1.5 'g3000) (type? \"a\" 'g3000) (type? 1.5 'g1499))")),
        "(false true true)"
    );
}
