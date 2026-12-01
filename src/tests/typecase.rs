use super::{DEPTH_LIMIT, load};

#[test]
fn typecase_runs_the_first_clause_holding_a_type_the_key_is_of() {
    let text = "(fn f (x) (typecase x (:string 'text) ((:symbol :list) 1 'name-or-list) (:number 'number)))
        (list (f \"a\") (f 'a) (f ()) (f 1) (f 1.5))";
    assert_eq!(load(text), "(text name-or-list name-or-list number number)");
}

#[test]
fn a_type_is_any_type_takes_a_group_included() {
    let text = "(record point x y) (record gray v) (type-group shade gray :float64)
        (fn f (x) (typecase x (#point 'point) (#shade 'shade) ((vector :uint8) 'bytes) (:sequence 'sequence)))
        (list (f (point :x 1 :y 2)) (f (gray :v 1)) (f 1.5) (f [:uint8 1]) (f [1]) (f ()))";
    assert_eq!(load(text), "(point shade shade bytes sequence sequence)");
}

#[test]
fn a_vector_type_stands_among_others_in_a_list_of_types() {
    let text = "(record pixel (v :uint8))
        (fn f (x) (typecase x (((vector :uint8) :string) 'one) ((vector #pixel) 'pixels) (:vector 'other)))
        (list (f [:uint8 1]) (f \"a\") (f ['#pixel (pixel :v 1)]) (f [1]))";
    assert_eq!(load(text), "(one one pixels other)");
}

#[test]
fn an_integer_width_tells_whether_the_key_fits_it() {
    let text =
        "(fn f (n) (typecase n (:uint8 'byte) (:int8 'signed-byte) (:uint64 'word) (:bigint 'big) (:float64 'float)))
        (list (f 255) (f -1) (f 256) (f (expt 2 64)) (f 1.0))";
    assert_eq!(load(text), "(byte signed-byte word big float)");
}

#[test]
fn a_name_of_neither_a_type_nor_a_group_is_refused_at_load() {
    assert_eq!(load("(fn f (x) (typecase x (:int 1) (#rgb 2)))"), "1:11: not a type: #user/rgb");
    assert_eq!(load("(record rgb r) (fn f (x) (typecase x (rgb 1)))"), "1:26: not a type: rgb");
    assert_eq!(load("(fn f (x) (typecase x ((vector #rgb) 1)))"), "1:11: not a type: (vector #user/rgb)");
    assert_eq!(load("(fn f (x) (typecase x (#point 1))) (record point x)"), "1:11: not a type: #user/point");
}

#[test]
fn the_key_is_evaluated_once() {
    assert_eq!(load("(let ((n 0)) (typecase (set n (+ n 1)) (:string 'text) (:int n)))"), "1");
}

#[test]
fn only_the_matching_clause_runs() {
    assert_eq!(
        load("(let ((n 0)) (typecase 'b (:int (set n 1)) (:symbol (set n (+ n 2))) (:symbol (set n 9))) n)"),
        "2"
    );
}

#[test]
fn a_key_no_clause_holds_is_an_error_naming_it() {
    assert_eq!(load("(list\n  (typecase 'dwarf (:string 1)))"), "2:3: no typecase for: dwarf");
    assert_eq!(load("(typecase 300 (:uint8 1))"), "1:1: no typecase for: 300");
    assert_eq!(load("(typecase \"elf\" (:int 1))"), "1:1: no typecase for: \"elf\"");
    assert_eq!(load("(typecase :elf (:int 1))"), "1:1: no typecase for: :elf");
}

#[test]
fn a_clauses_last_form_is_in_tail_position() {
    let turns = DEPTH_LIMIT * 3;
    let text = format!("(fn f (n) (typecase (if (= n 0) 'done n) (:symbol 'done) (:int 1 (f (- n 1))))) (f {turns})");
    assert_eq!(load(&text), "done");
}

#[test]
fn a_clause_sees_its_surroundings_and_returns_from_them() {
    assert_eq!(
        load("(fn f (x) (list (typecase x (:symbol (call (fn () x))) (:int (return f 2))))) (list (f 'a) (f 1))"),
        "((a) 2)"
    );
}
