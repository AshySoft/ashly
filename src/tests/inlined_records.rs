use std::mem::offset_of;

use super::{in_files, interpreter, load, loaded_in_turn, module, shown};
use crate::{HostValue, Value};

const PERSON: &str = "(record hand (fingers :uint8) (rings :uint8 :default 0) (grip :float64))
(record arm (length :float64) (strength :float64) (scars :uint8) (hand hand))
(record person name (id :uint32 :default 1) (arms (vector arm left right)) (height :float64))
(fn hd (n) (hand :fingers n :grip (+ n 0.5)))
(fn ar (n) (arm :length n :strength 5 :scars n :hand (hd n)))
(const bob (person :name \"Bob\" :left (ar 1) :right (ar 2) :height 180))\n";

fn each(cases: &[(&str, &str)]) {
    for (form, shown) in cases {
        assert_eq!(load(&format!("{PERSON}{form}")), *shown, "{form}");
    }
}

#[test]
fn a_record_holds_records_of_numbers_inline() {
    each(&[
        (
            "(get bob :left)",
            "#[user/arm :length 1.0 :strength 5.0 :scars 1 :hand #[user/hand :fingers 1 :rings 0 :grip 1.5]]",
        ),
        ("(get (get bob :right) :hand)", "#[user/hand :fingers 2 :rings 0 :grip 2.5]"),
        (
            "(list (= (get bob :arms) (vector '#arm (map '#ar '(1 2)))) (= (get (get bob :arms) 1) (get bob :right)))",
            "(true true)",
        ),
        (
            "(list (keys bob) (has-key? bob :left) (type (get bob :left)) (vector-type (get bob :arms)))",
            "((:name :id :arms :height) true #user/arm #user/arm)",
        ),
        ("(map 'type (values bob))", "(:string :uint8 (vector #user/arm) :float64)"),
        ("(list (= bob (with bob {:right (ar 2)})) (= bob (with bob {:right (ar 3)})))", "(true false)"),
        (
            "(record mat (m (vector hand c0 c1) :default (vector '#hand (list (hd 1) (hd 2))))) (get (get (mat :c1 (hd 9)) :m) 1)",
            "#[user/hand :fingers 9 :rings 0 :grip 9.5]",
        ),
        ("(record glove (worn hand) (n :default (get worn :fingers))) (get (glove :worn (hd 4)) :n)", "4"),
    ]);
}

#[test]
fn an_inlined_record_is_put_whole() {
    each(&[
        ("(get (get (put bob :left (put (get bob :left) :scars 3)) :left) :scars)", "3"),
        ("(let ((b (put bob :left (ar 9)))) (list (get (get b :left) :scars) (get (get bob :left) :scars)))", "(9 1)"),
        ("(get (get (put bob :arms (reverse (get bob :arms))) :left) :scars)", "2"),
        ("(put bob :left 5)", "7:1: not of type #user/arm: 5"),
        ("(put bob :left (hd 1))", "7:1: not of type #user/arm: #[user/hand :fingers 1 :rings 0 :grip 1.5]"),
        (
            "(put bob :arms (ar 1))",
            "7:1: not of type :vector: #[user/arm :length 1.0 :strength 5.0 :scars 1 :hand #[user/hand :fingers 1 :rings 0 :grip 1.5]]",
        ),
        ("(put bob :arms (vector '#arm (list (ar 1))))", "7:1: lengths differ: 2 and 1"),
        ("(put bob :arms [1 2])", "7:1: not of type #user/arm: 1"),
        ("(get (person :name 1 :height 1 :left (ar 1)) :right :hand :grip)", "0.0"),
        ("(person :name 1 :height 1 :left (ar 1) :right 2)", "7:1: not of type #user/arm: 2, in field :right"),
        ("(arm :length 1 :strength 1 :scars 1 :hand 5)", "7:1: not of type #user/hand: 5, in field :hand"),
    ]);
}

#[test]
fn a_type_held_inline_is_one_of_numbers_defined_before() {
    each(&[
        ("(record t (a (vector person b c)))", "7:14: not a type of numbers: person"),
        ("(record t (a nothing))", "7:11: not a type: nothing"),
        ("(record t (a (vector nothing b)))", "7:14: not a type: nothing"),
        ("(record t (a t))", "7:11: not a type: t"),
        ("(record t (a list))", "7:11: not a type: list"),
        ("(record t (a 5))", "7:11: not a type: 5"),
        ("(record t (a #nope/x))", "7:11: no module nope: #nope/x"),
        ("(record t (a #hand)) (get (t :a (hd 3)) :a)", "#[user/hand :fingers 3 :rings 0 :grip 3.5]"),
        ("(record t (a #user/hand)) (get (t :a (hd 3)) :a)", "#[user/hand :fingers 3 :rings 0 :grip 3.5]"),
        (
            "(macro two (name kind) `(record ,name (a ,kind) (b (vector ,kind c d)))) (two pair hand) (get (pair :a (hd 1) :c (hd 2) :d (hd 3)) :d)",
            "#[user/hand :fingers 3 :rings 0 :grip 3.5]",
        ),
    ]);
}

#[test]
fn a_field_keeps_the_type_it_was_defined_with() {
    let turn = |form: &str| loaded_in_turn(&[PERSON, "(record hand (fingers :uint8))", form]);
    assert_eq!(turn("(get (get (get bob :left) :hand) :grip)"), "1.5");
    assert_eq!(
        turn("(put (get bob :left) :hand (hand :fingers 1))"),
        "1:1: not of type #user/hand: #[user/hand :fingers 1]"
    );
}

fn chain(levels: usize) -> String {
    let more: Vec<String> = (1..levels).map(|at| format!("(record t{at} (a t{}))", at - 1)).collect();
    format!("(record t0 (a :uint8)) {}", more.concat())
}

#[test]
fn types_held_in_each_other_are_bounded() {
    assert_eq!(load(&format!("{} 1", chain(1000))), "1");
    assert_eq!(load(&chain(1001)), "1:21784: record too large: t1000");
    let doubled: Vec<String> = (1..22).map(|at| format!("(record t{at} (a (vector t{} b c)))\n", at - 1)).collect();
    assert_eq!(load(&format!("(record t0 (a :uint8))\n{}", doubled.concat())), "22:1: record too large: t21");
}

#[test]
fn records_held_deep_in_each_other_are_printed_and_compared() {
    let made: Vec<String> = (1..1000).map(|at| format!("(set x (t{at} :a x))")).collect();
    let made = format!("{} (const x (let ((x (t0 :a 1))) {} x)) (const y x)", chain(1000), made.concat());
    let shown = loaded_in_turn(&[&made, &made.replace("(const y x)", "(list (= x y) (length (string x)))")]);
    assert_eq!(shown, "(true 15_891)");
}

#[test]
fn types_held_twice_in_each_other_are_the_same_when_loaded_again() {
    let pairs: Vec<String> = (1..18).map(|at| format!("(record t{at} (a (vector t{} b c)))", at - 1)).collect();
    let pairs = format!("(record t0 (a :uint8)) {} (fn made () (t1 :b (t0 :a 1) :c (t0 :a 2)))", pairs.concat());
    assert_eq!(loaded_in_turn(&[&pairs, "(const x (made))", &pairs, "(= x (made))"]), "true");
}

#[repr(C)]
struct Hand {
    fingers: u8,
    rings: u8,
    grip: f64,
}

#[repr(C)]
struct Arm {
    length: f64,
    strength: f64,
    scars: u8,
    hand: Hand,
}

#[repr(C)]
struct Person {
    id: u32,
    arms: [Arm; 2],
    height: f64,
}

#[test]
fn records_lie_in_a_record_as_structs_do_in_a_c_struct() {
    let Ok(Value::Record(bob)) = interpreter().load(&format!("{PERSON}bob")).map(HostValue::into_value) else {
        panic!("a record")
    };
    let float = |at: usize| f64::from_le_bytes(*bob.bytes[at..].first_chunk().unwrap());
    let right = offset_of!(Person, arms) + size_of::<Arm>();
    assert_eq!(bob.bytes.len(), size_of::<Person>());
    assert_eq!(bob.bytes[offset_of!(Person, id)..][..4], 1_u32.to_le_bytes());
    assert_eq!(float(offset_of!(Person, height)).to_bits(), 180_f64.to_bits());
    assert_eq!(float(right + offset_of!(Arm, length)).to_bits(), 2_f64.to_bits());
    assert_eq!(bob.bytes[right + offset_of!(Arm, scars)], 2);
    assert_eq!(bob.bytes[right + offset_of!(Arm, hand) + offset_of!(Hand, fingers)], 2);
    assert_eq!(float(right + offset_of!(Arm, hand) + offset_of!(Hand, grip)).to_bits(), 2.5_f64.to_bits());
}

#[test]
fn small_records_lie_in_a_record_as_small_structs_do() {
    let text = "(record p (a :uint8) (b :uint16)) (record q (c :uint8) (ps (vector p p0 p1 p2)) (d :uint8))
        (fn mp (n) (p :a n :b n)) (q :c 1 :p0 (mp 2) :p1 (mp 3) :p2 (mp 4) :d 5)";
    let Ok(Value::Record(q)) = interpreter().load(text).map(HostValue::into_value) else { panic!("a record") };
    assert_eq!(*q.bytes, [1, 0, 2, 0, 2, 0, 3, 0, 3, 0, 4, 0, 4, 0, 5, 0]);
}

#[test]
fn gets_within_gets_give_what_each_alone_does() {
    each(&[
        ("(get (get (get bob :left) :hand) :grip)", "1.5"),
        ("(get (get (get (get bob :arms) 1) :hand) :fingers)", "2"),
        (
            "(get (get bob :arms) 1)",
            "#[user/arm :length 2.0 :strength 5.0 :scars 2 :hand #[user/hand :fingers 2 :rings 0 :grip 2.5]]",
        ),
        ("(get (get (vector '#hand (map '#hd 3)) 2) :fingers)", "2"),
        ("(get (get {a '(b {c 5})} 'a) 'b)", "{c 5}"),
        ("(let ((k :left)) (get (get bob k) :scars))", "1"),
        ("(get (get (person :name {:x 4} :left (ar 1) :right (ar 2) :height 1) :name) :x)", "4"),
        ("(get\n(get bob :left)\n'x)", "7:1: no such key: x"),
        ("(get\n(get\n(get bob 'lefty) :hand)\n'x)", "9:1: no such key: lefty"),
        ("(get\n(get\n(get bob :arms) 2)\n'hand)", "8:1: no such element: 2"),
        ("(get\n(get bob :id)\n'x)", "7:1: not of type :sequence, :table or a record: 1"),
        ("(get\n(get bob :name)\n'x)", "7:1: not of type :sequence, :table or a record: \"Bob\""),
        ("(get (get bob :left))", "7:1: wrong number of arguments: get"),
        ("(get (get bob) :left)", "7:6: wrong number of arguments: get"),
    ]);
}

#[test]
fn types_of_one_plain_name_are_told_apart_where_they_are_shown() {
    let mut interpreter = interpreter();
    module(&mut interpreter, "geo/vec2f", "(record vec2 (x :float64)) (export vec2)").unwrap();
    module(&mut interpreter, "geo/vec2i", "(record vec2 (x :int32)) (export vec2)").unwrap();
    let text = "(require geo/vec2f) (require geo/vec2i) (const f (#vec2f/vec2 :x 1)) (record line (start #vec2i/vec2))";
    module(&mut interpreter, "main", text).unwrap();
    let mut shown = |form: &str| in_files(&shown(module(&mut interpreter, "main", &format!("{text}\n{form}"))));
    assert_eq!(shown("f"), "#[{geo/vec2f}/vec2 :x 1.0]");
    assert_eq!(shown("(vector '#vec2f/vec2 (list f f))"), "[#{geo/vec2f}/vec2 #[:x 1.0] #[:x 1.0]]");
    assert_eq!(shown("(line :start (#vec2i/vec2 :x 2))"), "#[{main}/line :start #[{geo/vec2i}/vec2 :x 2]]");
    let refused = "main.ash:2:1: not of type #{geo/vec2i}/vec2: #[{geo/vec2f}/vec2 :x 1.0], in field :start";
    assert_eq!(shown("(line :start f)"), refused);
}

#[test]
fn a_type_may_have_the_name_of_one_of_cores_operators() {
    let definitions =
        "(record vector (x :float64) (y :float64)) (record ray (from vector) (ends (vector vector a b)))\n";
    for (form, shown) in [
        ("(vector :x 1 :y 2)", "#[user/vector :x 1.0 :y 2.0]"),
        ("(list (#/vector :uint8 '(1 2)) [1 2 3])", "([:uint8 1 2] [1 2 3])"),
        ("(list (type (vector :x 1 :y 2)) (type [1 2]))", "(#user/vector (vector :int64))"),
        ("(case (type (vector :x 1 :y 2)) (vector 'core) (#vector 'own))", "own"),
        ("(#/vector '#vector (list (vector :x 1 :y 2)))", "[#user/vector #[:x 1.0 :y 2.0]]"),
        ("(get (ray :from (vector :x 1 :y 2) :a (vector :x 3 :y 4) :b (vector :x 5 :y 6)) :b :x)", "5.0"),
        ("(list (vector? (vector :x 1 :y 2)) (vector? [1]) (broadcast (fn (n) (* n 2)) [1 2]))", "(false true [2 4])"),
    ] {
        assert_eq!(load(&format!("{definitions}{form}")), shown, "{form}");
    }
    assert_eq!(load("(record get x) (list (get :x 1) (#/get (get :x 3) :x))"), "(#[user/get :x 1] 3)");
}
