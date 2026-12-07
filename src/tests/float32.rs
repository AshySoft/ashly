use super::load;
use super::numbers::left_to_run;

fn each(cases: &[(&str, &str)]) {
    for (text, expected) in cases {
        assert_eq!(load(text), *expected, "{text}");
        if !text.contains(['\'', '{', '"', '[']) {
            assert_eq!(load(&left_to_run(text)), *expected, "{text}");
        }
    }
}

#[test]
fn a_float32_reads_with_an_f_after_its_digits_and_prints_with_it() {
    each(&[
        ("(list 1.5f -2.25f 0.1f -0.0f 1_000.5f 16777216.0f)", "(1.5f -2.25f 0.1f 0.0f 1_000.5f 16_777_216.0f)"),
        ("340282356779733661637539395458142568447.0f", "340_282_350_000_000_000_000_000_000_000_000_000_000.0f"),
        ("(list 'x 1f)", "1:1: undefined variable: 1f"),
        ("(list 'x 1.5F)", "1:1: undefined variable: 1.5f"),
        ("(list 'x 1.f)", "1:1: undefined variable: 1.f"),
        ("(list 'x 1.5ff)", "1:1: undefined variable: 1.5ff"),
        ("(list (number \"1.5f\") (number \"0.1f\") (number \"1f\"))", "(1.5f 0.1f false)"),
    ]);
    assert_eq!(
        load("340282356779733661637539395458142568448.0f"),
        "1:1: float out of range: 340282356779733661637539395458142568448.0f"
    );
}

#[test]
fn a_float32_is_of_its_own_type_in_the_float_group() {
    each(&[
        (
            "(list (type 1.5f) (type? 1.5f :float) (type? 1.5f :float32) (type? 1.5f :float64) (float? 1.5f) (number? 1.5f))",
            "(:float32 true true false true true)",
        ),
        ("(list (group-types :float) (type-groups :float32))", "((:float32 :float64) (:float))"),
        (
            "(method f ([x :float32]) 'single) (method f ([x :float64]) 'double) (list (f 1.5f) (f 1.5))",
            "(single double)",
        ),
    ]);
}

#[test]
fn a_float32_equals_the_numbers_of_its_exact_value() {
    each(&[
        ("(list (= 0.1f 0.1) (= 1.0f 1 1.0) (= 0.5f 0.5) (< 0.1 0.1f) (max 1 1.0f))", "(false true true true 1)"),
        (
            "(list (get {1.5 'a} 1.5f) (get {1 'b} 1.0f) (case 1.0f (1 'c)) (distinct (list 1 1.0f 1.0 0.5 0.5f)))",
            "(a b c (1 0.5))",
        ),
        ("(get (table (collect 40)... 0.5 'half) 0.5f)", "half"),
        ("(sort (list 1.5 1.25f 2 0.1f))", "(0.1f 1.25f 1.5 2)"),
    ]);
}

#[test]
fn arithmetic_of_float32s_rounds_each_step_and_a_float64_wins() {
    each(&[
        ("(list (+ 1 0.5f) (+ 0.5f 0.5) (* 0.1f 3) (/ 1.0f 3) (- 2.5f))", "(1.5f 1.0 0.3f 0.33333334f -2.5f)"),
        ("(list (+ 16777216.0f 1) (+ 16777216.0f 1.0) (+ 1.0f 2 3.0))", "(16_777_216.0f 16_777_217.0 6.0)"),
        ("(list (mod 5.5f 2) (rem -5.5f 2) (* -0.0f 1))", "(1.5f -1.5f 0.0f)"),
        ("(= (+ 0.0f 1152921573326323713) (+ (pow 2 60) (pow 2 37)))", "true"),
        ("(/ 1.0f 0)", "1:1: division by zero"),
        ("(* float32-max 2)", "1:1: float out of range: *"),
        ("(+ 1.0f (pow 10 39))", "1:1: float out of range: 1_000_000_000_000_000_000_000_000_000_000_000_000_000"),
    ]);
}

#[test]
fn a_function_giving_a_float_gives_a_float32_of_float32s() {
    each(&[
        ("(list (sqrt 4.0f) (sqrt 2.0f) (sqrt 4))", "(2.0f 1.4142135f 2.0)"),
        ("(list (pow 2.0f 3) (pow 2 0.5f) (pow 2.0f 0.5))", "(8.0f 1.4142135f 1.4142135623730951)"),
        ("(list (floor 2.5f) (round 2.5f) (abs -1.5f) (sign -2.0f) (int 2.7f))", "(2.0f 2.0f 1.5f -1.0f 2)"),
    ]);
}

#[test]
fn float32_and_float64_convert_a_number_to_the_nearest_of_their_kind() {
    each(&[
        (
            "(list (float32 0.1) (float32 1) (float32 16777217) (float64 0.1f) (float32 2.5f))",
            "(0.1f 1.0f 16_777_216.0f 0.10000000149011612 2.5f)",
        ),
        ("(float32 340282356779733661637539395458142568447)", "340_282_350_000_000_000_000_000_000_000_000_000_000.0f"),
        (
            "(float32 340282356779733661637539395458142568448)",
            "1:1: float out of range: 340_282_356_779_733_661_637_539_395_458_142_568_448",
        ),
        ("(float32 'a)", "1:1: not of type :number: a"),
        ("(list (= float32-min (- float32-max)) (type float32-max))", "(true :float32)"),
    ]);
}

#[test]
fn text_a_script_makes_writes_a_float32_without_its_f() {
    each(&[
        (
            "(list (string 1.5f) (string [1.5f 2.0f]) (format \"%f %.3f %s\" 0.1f 0.1f 0.1f) (join (list 0.5f 1) :separator \" \"))",
            "(\"1.5\" \"[1.5 2.0]\" \"0.1 0.100 0.1\" \"0.5 1\")",
        ),
        ("(list (decimals 0.1f 12) (format \"%,f\" 1000.5f))", "(\"0.100000001490\" \"1,000.5\")"),
    ]);
}

#[test]
fn a_float32_vector_holds_float32s() {
    each(&[
        (
            "(list [1.5f 2.0f] (vector :float32 1 2.5f) (vector :float32) (vector-type [1.5f]) (nth [1.5f] 0))",
            "([1.5f 2.0f] [1.0f 2.5f] [] :float32 1.5f)",
        ),
        ("(map 'vector-type (list [1.0f 2.0] [1.0 2.0f] [1.0f]))", "(:any :any :float32)"),
        (
            "(list (append [1.5f] 0.5f 2) (fill :float32 2 :with 1) (vector :float32 1 2) (append [1.5] 0.1f))",
            "([1.5f 0.5f 2.0f] [1.0f 1.0f] [1.0f 2.0f] [1.5 0.10000000149011612])",
        ),
        (
            "(append [1.5f] (pow 10 40))",
            "1:1: float out of range: 10_000_000_000_000_000_000_000_000_000_000_000_000_000",
        ),
        (
            "(list (float32 [1 2]) (float32 [0.1 0.2]) (float64 [1.5f]) (int [1.5f]) (= [1.0f 2.0f] [1 2] [1.0 2.0]))",
            "([1.0f 2.0f] [0.1f 0.2f] [1.5] [1] true)",
        ),
    ]);
}

#[test]
fn a_float64_put_into_a_float32_vector_is_a_type_error() {
    each(&[
        ("(vector :float32 1 2.5)", "1:1: not of type :float32: 2.5"),
        ("(append [1.5f] 0.1)", "1:1: not of type :float32: 0.1"),
        ("(fill :float32 2 :with 0.1)", "1:1: not of type :float32: 0.1"),
        ("(put [1.5f] 0 0.5)", "1:1: not of type :float32: 0.5"),
        ("(put (vector :float32 1 2) 0 [1.5 2.5])", "1:1: not of type :float32: 1.5"),
        ("(vector :float32 0.5)", "1:1: not of type :float32: 0.5"),
        ("(collect (list 0.5) :as (vector :float32))", "1:1: not of type :float32: 0.5"),
        ("(try (append [1.5f] 0.1) (fn (e k) k))", ":type"),
    ]);
}

#[test]
fn arithmetic_over_float32_vectors_gives_float32s_unless_a_float64_is_among_its_arguments() {
    each(&[
        (
            "(list (+ [1.5f 2.5f] 1) (+ [1.5f 2.5f] 1.0) (* (vector :uint8 2) 0.5f) (- (vector :float32 1) (vector :int8 3)))",
            "([2.5f 3.5f] [2.5 3.5] [1.0f] [-2.0f])",
        ),
        (
            "(list (sqrt (vector :float32 4 9)) (sqrt (vector :uint8 4 9)) (abs [-1.5f]) (floor (vector :float32)))",
            "([2.0f 3.0f] [2.0 3.0] [1.5f] [])",
        ),
        ("(+ (vector :float32 1) float32-max float32-max)", "1:1: float out of range: +"),
        ("(/ [1.0f] 0)", "1:1: division by zero"),
        (
            "(let ((xs (collect 3000 :as (vector :float32)))) (list (= (+ xs 0.1f) (collect (map (fn (x) (+ x 0.1f)) xs) :as (vector :float32))) (= (* xs xs) (collect (map (fn (x) (* x x)) xs) :as (vector :float32)))))",
            "(true true)",
        ),
        ("(= (+ (vector :float32 0) 1152921573326323713) (vector :float32 1152921642045800448))", "true"),
    ]);
}

#[test]
fn a_float32_field_packs_into_four_bytes_with_a_zero_of_0_0f() {
    each(&[
        (
            "(record p (x :float32) (y :uint8)) (list (p) (p :x 0.5f) (vector 'p (p :x 1)) (get (p :x 2.5f) :x))",
            "(#[p :x 0.0f :y 0] #[p :x 0.5f :y 0] [#[p :x 1.0f :y 0]] 2.5f)",
        ),
        ("(record p (x :float32)) (p :x 0.5)", "1:25: not of type :float32: 0.5, in field :x"),
        ("(record p (x :float32)) (put (p) :x 0.5)", "1:25: not of type :float32: 0.5"),
    ]);
}
