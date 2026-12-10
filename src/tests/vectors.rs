use super::{interpreter, load, loaded_in_turn, shown};

fn each(cases: &[(&str, &str)]) {
    for (form, shown) in cases {
        assert_eq!(loaded_in_turn(&["(require (ashly math)) (require (ashly bits))", form]), *shown, "{form}");
    }
}

#[test]
fn a_literal_is_a_vector_of_what_it_holds() {
    each(&[
        ("[1 2 3]", "[1 2 3]"),
        ("[1.5 2.0]", "[1.5 2.0]"),
        ("(vector :uint8 1 2 3)", "[1 2 3]"),
        ("(vector :float64 1 2.5)", "[1.0 2.5]"),
        ("(list (vector :int64) (vector :float64) (vector :uint8) (vector :int64 1) [])", "([] [] [] [1] [])"),
        ("(list [1] '[1] '([1] a) '{a [1]} {a [1 2]})", "([1] [1] ([1] a) {a [1]} {a [1 2]})"),
        ("(list[1 2][3])", "([1 2] [3])"),
        ("[0xff 0b11 -4]", "[255 3 -4]"),
        ("(vector :uint64 18_446_744_073_709_551_615)", "[18_446_744_073_709_551_615]"),
        ("[a (f x) \"s\" :k [1] {b c}]", "[a (f x) \"s\" :k [1] {b c}]"),
        (
            "(map 'type (list [1 2] [1.5] [1.0f] [] [1 2.5] [a] [18446744073709551615] [:uint8 1]))",
            "((vector :int64) (vector :float64) (vector :float32) (vector :any) (vector :any) (vector :any) (vector :any) (vector :any))",
        ),
    ]);
}

#[test]
fn an_empty_literal_is_a_vector_of_any_values() {
    each(&[
        ("(list [] [[]] (type []) (type (nth [[]] 0)) (length [[]]))", "([] [[]] (vector :any) (vector :any) 1)"),
        (
            "(list (append [] 1 'a) (collect '(1 2) :as []) (type (collect '(1 2) :as [])))",
            "([1 a] [1 2] (vector :any))",
        ),
        ("(list (length '[xs...]) (nth [xs...] 1))", "(2...)"),
        ("(list [... a] [a ... ...] [... ...])", "([... a] [a... ...] [... ...])"),
    ]);
}

#[test]
fn a_literals_elements_are_never_computed() {
    each(&[
        ("(let ((x 1)) [x (+ x 1) 3])", "[x (+ x 1) 3]"),
        ("(let ((l '(2 3))) [1 l... 4])", "[1 l... 4]"),
        ("(list [uint8-max] (= [a b] '[a b]) (nth [(f x)] 0))", "([uint8-max] true (f x))"),
        ("[x]", "[x]"),
        (
            "(let ((x 1)) (list `[,x ,(+ x 1) 3] (type `[,x 2]) (type `[1 2])))",
            "([1 2 3] (vector :any) (vector :int64))",
        ),
    ]);
}

#[test]
fn a_literal_of_numbers_of_different_kinds_holds_any_values() {
    each(&[
        ("(list [1 2 3.5] [1.0f 2.0] [:uint8 1 300] [:int 1])", "([1 2 3.5] [1.0f 2.0] [:uint8 1 300] [:int 1])"),
        ("(map 'vector-type (list [1 2 3.5] [1.0f 2.0] [:uint8 1 300] [:int]))", "(:any :any :any :any)"),
    ]);
}

#[test]
fn a_template_of_a_vector_holds_any_values_whatever_is_filled_in() {
    each(&[
        ("(let ((x 'a)) `[1 ,x])", "[1 a]"),
        ("(let ((x 1)) (list `[,x 2] (vector-type `[,x 2]) (vector-type `[,@(list 1 2)])))", "([1 2] :any :any)"),
        ("(let ((x 1)) (+ `[,x 2] 1))", "1:14: not of type :number: [1 2]"),
        ("(let ((x [1 2])) (+ (vector :int64 x...) 1))", "[2 3]"),
    ]);
}

#[test]
fn each_type_holds_its_numbers_and_no_others() {
    let mut interpreter = interpreter();
    for kind in ["int8", "int16", "int32", "int64", "uint8", "uint16", "uint32", "uint64"] {
        let mut load = |form: &str| shown(interpreter.load(&form.replace("KIND", kind)));
        let ends = load("(list KIND-min KIND-max)");
        assert_eq!(load("(collect (vector :KIND KIND-min KIND-max))"), ends);
        for past in ["(- KIND-min 1)", "(+ KIND-max 1)"] {
            let refused = format!("1:1: out of range for {kind}: {}", load(past));
            assert_eq!(load(&format!("(vector :KIND {past})")), refused);
        }
        assert_eq!(load("(vector :KIND 1.0)"), "1:1: not of type :int: 1.0");
        assert_eq!(
            load("(list (vector-type (vector :KIND)) (vector-type (vector :KIND 1)))"),
            format!("(:{kind} :{kind})")
        );
    }
    each(&[
        ("(vector :float64 1 2.5 -0.0 18446744073709551616)", "[1.0 2.5 0.0 18_446_744_073_709_552_000.0]"),
        (
            "(list (vector-type (vector :int64)) (vector-type [1]) (vector-type [1.5]) (vector-type [1.5f]) (vector-type []))",
            "(:int64 :int64 :float64 :float32 :any)",
        ),
    ]);
}

#[test]
fn vector_takes_a_type_and_its_elements() {
    each(&[
        ("(vector :uint8 1 2 3)", "[1 2 3]"),
        (
            "(list (vector :int16 4) (vector :int64 (range 1 3)...) (vector :float64) (vector :any))",
            "([4] [1 2 3] [] [])",
        ),
        (
            "(list (vector :uint8 [1 2]...) (vector :float64 (vector :int8 1 -2)...) (vector :any [1 2] 'a) (vector :any [1]...))",
            "([1 2] [1.0 -2.0] [[1 2] a] [1])",
        ),
        (
            "(map 'vector-type (list (vector :uint8 1) (vector :any 1) (collect (map '+ (stream '(1 2))) :as (vector :uint8))))",
            "(:uint8 :any :uint8)",
        ),
        ("(vector :uint8 \"ab\")", "1:1: not of type :number: \"ab\""),
        ("(vector :uint8 1 'a)", "1:1: not of type :number: a"),
        ("(vector :uint8 '(1 2))", "1:1: not of type :number: (1 2)"),
        ("(vector :uint8 1 300)", "1:1: out of range for uint8: 300"),
        ("(vector :int 1)", "1:1: not a vector's type: :int"),
        ("(vector :float 1.5)", "1:1: not a vector's type: :float"),
        ("(vector 'uint8 1)", "1:1: not a vector's type: uint8"),
        ("(vector)", "1:1: wrong number of arguments: vector"),
        ("(vector-type '(1))", "1:1: not of type :vector: (1)"),
        (
            "(list (vector? [1]) (vector? '(1)) (vector? {a 1}) (type [1]) (list? [1]) (vector? []))",
            "(true false false (vector :int64) false true)",
        ),
    ]);
}

#[test]
fn fill_makes_a_vector_of_one_value_at_every_position() {
    each(&[
        ("(fill :uint64 4)", "[0 0 0 0]"),
        ("(fill :uint32 2 :with 0xff000000)", "[4_278_190_080 4_278_190_080]"),
        ("(list (fill :float64 2 :with 1) (fill :int8 0))", "([1.0 1.0] [])"),
        (
            "(let ((v (fill :int16 20000 :with -3))) (list (length v) (= v (collect (take (repeat -3) 20000) :as (vector :int16)))))",
            "(20_000 true)",
        ),
        (
            "(list (fill :any 3 :with 'a) (fill :any 2) (fill :any 0) (vector-type (fill :any 1)))",
            "([a a a] [0 0] [] :any)",
        ),
        (
            "(let ((v (fill :any 70 :with [1]))) (list (length v) (nth v 69) (= v (collect (take (repeat [1]) 70) :as []))))",
            "(70 [1] true)",
        ),
        ("(fill :uint8 -1)", "1:1: count below 0: -1"),
        ("(fill :uint8 2 :with 300)", "1:1: out of range for uint8: 300"),
        ("(fill :uint8 2 :with 1.5)", "1:1: not of type :int: 1.5"),
        ("(fill :int 2)", "1:1: not a vector's type: :int"),
        ("(fill :float 2)", "1:1: not a vector's type: :float"),
        ("(fill :uint8 (pow 10 30))", "1:1: vector too long"),
        ("(fill :any (pow 10 30))", "1:1: vector too long"),
    ]);
}

#[test]
fn a_position_reads_an_element() {
    each(&[
        ("(let ((v [10 20 30])) (list (get v 0) (nth v 2) (get-each v 2 0) (get-each v)))", "(10 30 (30 10) ())"),
        (
            "(list (has-key? [1 2] 1) (has-key? [1 2] 2) (has-key? [1 2] -1) (has-key? (vector :int64) 0))",
            "(true false false false)",
        ),
        (
            "(list (length [1 2]) (length (vector :int64)) (empty? (vector :int64)) (empty? [1]) (has? [1 2] 2.0) (has? [1 2] 3))",
            "(2 0 true false true false)",
        ),
        ("(get [1 2] 2)", "1:1: no such element: 2"),
        ("(nth [1 2] -1)", "1:1: no such element: -1"),
        ("(get-each [1 2] 0 9)", "1:1: no such element: 9"),
        ("(nth [1 2] (pow 2 64))", "1:1: no such element: 18_446_744_073_709_551_616"),
        ("(get [1 2] 'a)", "1:1: not of type :int: a"),
        ("(get [1 2] 1.0)", "1:1: not of type :int: 1.0"),
        ("(has-key? [1 2] 'a)", "1:1: not of type :int: a"),
    ]);
}

#[test]
fn going_over_a_vector_gives_its_elements() {
    each(&[
        ("(let ((sum 0)) (for (n [1 2 3]) (set sum (+ sum n))) sum)", "6"),
        (
            "(list (map '- [1 2]) (map 'list [1.5]) (collect (vector :uint8 1 2)) (reduce '+ [1 2 3] 0))",
            "((-1 -2) ((1.5)) (1 2) 6)",
        ),
        (
            "(list (count 'even? [1 2 4]) (find 'even? [1 2 4]) (position 'even? [1 2 4]) (any? 'odd? [2]) (every? 'odd? [1]))",
            "(2 2 1 false true)",
        ),
        (
            "(list (zip [1 2] '(a b)) (zip '(a b) [1 2]) (zip '(a b c) [1 2]))",
            "(((1 a) (2 b)) ((a 1) (b 2)) ((a 1) (b 2)))",
        ),
        ("(let ((seen ())) (for ((a b) (zip [1 2] [3 4])) (set seen (cons (+ a b) seen))) seen)", "(6 4)"),
        (
            "(list (join [1 2] :separator \"-\") (flatten (list [1] '([2]))) (chain '([1 2] (3))))",
            "(\"1-2\" ([1] [2]) (1 2 3))",
        ),
        (
            "(list (collect (stream [1 2])) (collect (take (stream [1 2 3]) 2)) (distinct (list [1] [1.0] (vector :uint8 1))))",
            "((1 2) (1 2) ([1]))",
        ),
        ("(list (min (collect [3 1 2])...) (max (list [1])...))", "(1 [1])"),
    ]);
}

#[test]
fn what_keeps_the_kind_of_a_series_gives_a_vector_of_the_same_type() {
    each(&[
        (
            "(list (filter 'even? (vector :uint8 1 2 3 4)) (remove 'even? (vector :uint8 1 2 3 4)) (filter 'even? (vector :uint8 1)))",
            "([2 4] [1 3] [])",
        ),
        (
            "(list (separate 'even? [1 2 3]) (partition [1 2 3] 2) (cut (vector :int8 1 2 3)))",
            "(([2] [1 3]) ([1 2] [3]) ([1 2] [3]))",
        ),
        (
            "(list (take [1 2 3] 2) (take [1 2 3] -2) (take [1] 9) (drop [1 2 3] 1) (drop [1 2 3] -1) (drop (vector :int8 1) 2))",
            "([1 2] [2 3] [1] [2 3] [1 2] [])",
        ),
        ("(list (slice [1 2 3 4] :from 1 :to 3) (slice [1 2] :from 5) (slice [1 2] :from 1 :to 0))", "([2 3] [] [])"),
        (
            "(list (take-while 'odd? [1 3 4 5]) (drop-while 'odd? [1 3 4 5]) (take-until 'even? [1 2 3]) (drop-until 'even? [1 2 3]))",
            "([1 3] [4 5] [1 2] [3])",
        ),
        (
            "(list (sort (vector :uint8 3 1 2)) (sort [3 1 2] :reverse true) (sort [1.5 -2.5] :by 'abs) (reverse (vector :int8 1 2 3)))",
            "([1 2 3] [3 2 1] [1.5 -2.5] [3 2 1])",
        ),
        (
            "(list (replace (vector :uint8 1 2 1) '(1) [7 8]) (interleave [1 2] (vector :uint8 3 4)) (interleave '(a) [1]))",
            "([7 8 2 7 8] [1 3 2 4] (a 1))",
        ),
        (
            "(list (search [1 2 3] '(2 3)) (search '(1 2) [2]) (mismatch [1 2] '(1 3)) (starts-with? [1 2] [1]) (ends-with? [1 2] '(2)))",
            "(1 1 1 true true)",
        ),
        ("(replace (vector :uint8 1) [1] [300])", "1:1: out of range for uint8: 300"),
        ("(interleave [1] '(a))", "1:1: not of type :number: a"),
    ]);
}

#[test]
fn append_of_vectors_gives_one_of_the_firsts_type() {
    each(&[
        ("(append [1 2] [3]... (vector :int64)... 4 [5 6]... '(7)...)", "[1 2 3 4 5 6 7]"),
        ("(list (append (vector :uint8 1) [2]...) (append [1.5] 2) (append (vector :uint8)))", "([1 2] [1.5 2.0] [])"),
        ("(let ((v [1 2])) (list (append v 3) (append v [4]...) v))", "([1 2 3] [1 2 4] [1 2])"),
        ("(append (vector :uint8 1) 300)", "1:1: out of range for uint8: 300"),
        ("(append (vector :uint8 1) 2 [300]...)", "1:1: out of range for uint8: 300"),
        ("(append [1] 2.5)", "1:1: not of type :int: 2.5"),
        ("(append [1] [2.5]...)", "1:1: not of type :int: 2.5"),
        ("(append [1] '(2))", "1:1: not of type :number: (2)"),
        ("(append [1] [2])", "1:1: not of type :number: [2]"),
        ("(append [1] '(2 a)...)", "1:1: not of type :number: a"),
        ("(append [1] 2...)", "1:1: not of type :sequence, :table or :set: 2"),
        ("(append '(1) [2])", "(1 [2])"),
    ]);
}

#[test]
fn vectors_are_equal_by_their_elements() {
    each(&[
        (
            "(list (= [1 2] (vector :uint8 1 2) [1.0 2.0]) (= [1 2] [1 3]) (= [1] [1 2]) (= (vector :int64) (vector :float64)))",
            "(true false false true)",
        ),
        (
            "(list (= [1 2] '(1 2)) (= (vector :int64) ()) (= [1] 1) (= '([1]) '([1.0])) (= {a [1]} {a [1.0]}))",
            "(false false false true true)",
        ),
        ("(= (vector :uint64 18446744073709551615) [18446744073709552000.0])", "false"),
        ("(list (< [1] [2]))", "1:7: can't be ordered: [1]"),
        ("(sort '([2] [1]))", "1:1: can't be ordered: [2]"),
        ("(table [1] 2)", "1:1: not a key: [1]"),
        ("{[1] 2}", "1:2: not a key: [1]"),
        ("(distinct (list [1 2] (vector :uint8 1 2) [2 1]))", "([1 2] [2 1])"),
    ]);
}

#[test]
fn a_vector_whose_copy_was_appended_to_and_let_go_equals_one_of_its_numbers() {
    each(&[(
        "(let ((v (fill :int64 1024 :with 7))) (let ((w v)) (set w (append w 1))) (list (= v (fill :int64 1024 :with 7)) (= (fill :int64 1024 :with 7) v) (= v (fill :int64 1025 :with 7)) (length v)))",
        "(true true false 1_024)",
    )]);
}

#[test]
fn a_vector_cut_anywhere_is_read_compared_changed_and_added_up_as_a_whole_one() {
    let cut = |form: &str| {
        format!("(let ((v (collect 5000 :as (vector :int64))) (a (drop v 3)) (b (slice v :from 2 :to 4999))) {form})")
    };
    each(&[
        (&cut("(list (length a) (get a 0) (get a 1020) (get a 1021) (get a 4996) (has-key? a 4997))"), "(4_997 3 1_023 1_024 4_999 false)"),
        (&cut("(list (= a (collect (range 3 4999) :as (vector :int64))) (= a b) (= (+ b 1) a) (= (drop b 1) (take a 4996)))"), "(true false true true)"),
        (&cut("(let ((s (+ a b)) (d (- a b))) (list (get s 0) (get s 1021) (get s 4996) (reduce '+ d 0)))"), "(5 2_047 9_997 4_997)"),
        (&cut("(let ((w (put (put a 1021 0) 0 [7 8]))) (list (take w 3) (get w 1021) (take a 3) (get v 1024)))"), "([7 8 5] 0 [3 4 5] 1_024)"),
        (&cut("(let ((w (append a b... 9))) (list (length w) (get w 4997) (get w 9993) (get w 9994) (reduce '+ w 0)))"), "(9_995 2 4_998 9 24_990_006)"),
        (&cut("(let (([x y rest...] a)) (list x y (length rest) (get rest 1019) (get rest -1)))"), "1:158: no such element: -1"),
    ].map(|(form, shown): (&String, &str)| (form.as_str(), shown)));
}

#[test]
fn a_long_vector_reads_back_every_element() {
    each(&[
        (
            "(let ((v (collect 40000 :as (vector :int64)))) (list (length v) (get v 0) (get v 1023) (get v 1024) (get v 33792) (get v 39999)))",
            "(40_000 0 1_023 1_024 33_792 39_999)",
        ),
        (
            "(let ((v (collect 5000 :as (vector :int32))) (at 0)) (for (n v) (if (= n at) (set at (+ at 1)) ())) at)",
            "5_000",
        ),
        (
            "(= (collect 15000 :as (vector :int16)) (collect 15000 :as (vector :float64)) (append (collect 7500 :as (vector :int16)) (vector :int16 (range 7500 14999)...)...))",
            "true",
        ),
        (
            "(let ((v (collect (take (repeat 0) 70000) :as (vector :uint8)))) (list (length v) (has? v 1)))",
            "(70_000 false)",
        ),
        (
            "(let ((v (collect 2000 :as (vector :float64)))) (= (reverse (reverse v)) v (slice (collect 3000 :as (vector :int64)) :to 2000)))",
            "true",
        ),
        (
            "(let ((v (collect 40000 :as []))) (list (length v) (get v 0) (get v 1055) (get v 39999) (= v (collect 40000 :as (vector :int64)))))",
            "(40_000 0 1_055 39_999 true)",
        ),
        (
            "(let ((v (collect 40000 :as [])) (at 0)) (for (n v) (if (= n at) (set at (+ at 1)) ())) (list at (= (reverse (reverse v)) v)))",
            "(40_000 true)",
        ),
    ]);
}

#[test]
fn a_literal_is_the_same_data_in_code_as_quoted() {
    each(&[
        ("(list '[x 2] [x 2])", "([x 2] [x 2])"),
        ("(list (list? '[x 2]) (vector? [x 2]) (nth [x 2] 0) (length [:uint8 x]))", "(false true x 2)"),
        ("'(f [x xs... (g y)] [1])", "(f [x xs... (g y)] [1])"),
        ("(expand-all '(and [(and a b) 1] c))", "(if [(and a b) 1] c false)"),
        ("(vector-of 1 2)", "1:1: undefined function: vector-of"),
    ]);
}

#[test]
fn a_template_fills_a_literal_in() {
    each(&[
        ("(let ((x 3)) `[,x 2])", "[3 2]"),
        ("(let ((l '(1 2))) `(a [,@l 3] [,@l x]))", "(a [1 2 3] [1 2 x])"),
        ("`[x 2]", "[x 2]"),
        (
            "(macro pair (a b) `[,a ,b]) (let ((x 1)) (list (pair x 2) (pair 3 4) (pair 1.5 2.0)))",
            "([x 2] [3 4] [1.5 2.0])",
        ),
        (
            "(macro m (x) `(list ,x ,(list? x) ,(vector? x))) (let ((a 1)) (list (m [a 1]) (m [1 2])))",
            "(([a 1] false true) ([1 2] false true))",
        ),
        ("`(a `[,,(+ 1 2) x])", "(a `[,3 x])"),
        ("(let ((v [1 2])) `[,v ,@v [,@v]])", "[[1 2] 1 2 [1 2]]"),
    ]);
}

#[test]
fn a_literal_is_no_syntax() {
    for (form, error) in [
        ("(let [a 1] a)", "1:1: malformed let"),
        ("(let ([a 1]) a)", "1:1: malformed let"),
        ("(fn [a b] a)", "1:1: malformed fn"),
        ("(for [x 3] x)", "1:1: malformed for"),
        ("(for [x] x)", "1:1: malformed for"),
        ("(flet [f () 1] 1)", "1:1: malformed flet"),
        ("(case 1 [x 1])", "1:1: malformed case"),
        ("(case 1 ([1 x] 1))", "1:1: malformed case"),
        ("(case 1 ([1] 1))", "1:1: malformed case"),
    ] {
        let shown = load(form);
        assert_eq!(shown.split_once(": ").unwrap().1, error.split_once(": ").unwrap().1, "{form}");
    }
}

#[test]
fn brackets_match() {
    each(&[
        ("[1 2", "1:1: unclosed vector"),
        ("(list [1 2)", "1:11: unmatched )"),
        ("(list 1]", "1:8: unmatched ]"),
        ("[(+ 1 2]", "1:8: unmatched ]"),
        ("]", "1:1: unmatched ]"),
        ("['", "1:2: nothing after '"),
        ("[1 ']", "1:4: nothing after '"),
        ("(list 'a[1]'b)", "(a [1] b)"),
        ("(symbol \"a[b\")", "1:1: not a name: \"a[b\""),
    ]);
    let deep = format!("'{}{}", "[a ".repeat(1001), "]".repeat(1001));
    assert_eq!(load(&deep), "1:2999: lists nested more than 1_000 deep");
}

#[test]
fn a_vector_spreads_into_a_call_and_a_template() {
    each(&[
        (
            "(list (+ [1 2 3]...) (max [1.5 2.5]...) (list 0 [1 2]... '(a)... []...) (call 'list [1 2]...) (list [a b]...))",
            "(6 2.5 (0 1 2 a) (1 2) (a b))",
        ),
        (
            "(let ((v [1 2])) (list `[0 ,@v 0] (vector :int64 v... v...) (vector :uint8 v...) (vector :int64 v... [3]...) v))",
            "([0 1 2 0] [1 2 1 2] [1 2] [1 2 3] [1 2])",
        ),
        ("(let ((v [1 2])) `(a ,@v [,@v 3] {b ,(first `(,@v))}))", "(a 1 2 [1 2 3] {b 1})"),
        ("(fn f (a :b 1) (list a b)) (f [5]... :b 2)", "(5 2)"),
        ("(let ((v [1.5])) (vector :int64 1 v...))", "1:18: not of type :int: 1.5"),
        ("(list \"ab\"...)", "1:1: not of type :sequence, :table or :set: \"ab\""),
    ]);
}

#[test]
fn arithmetic_goes_position_by_position() {
    each(&[
        (
            "(list (+ [1 2 3] [4 5 6]) (- [5 7] [1 2]) (* [1 2] [3 4] [5 6]) (/ [7 -7] [2 2]))",
            "([5 7 9] [4 5] [15 48] [3 -3])",
        ),
        ("(list (mod [-1 7] [5 5]) (rem [-1 7] [5 5]) (mod [7 8] 5) (rem 7 [4 5]))", "([4 2] [-1 2] [2 3] [3 2])"),
        (
            "(list (* [1 2 3] 2) (* 2 [1 2 3]) (+ 1 [1 2] 10) (- 10 [1 2]) (/ [8 9] 2))",
            "([2 4 6] [2 4 6] [12 13] [9 8] [4 4])",
        ),
        (
            "(list (+ [1 2]) (- [1 -2]) (* [1.5]) (/ [2.0 4.0]) (- (vector :uint8 0)))",
            "([1 2] [-1 2] [1.5] [0.5 0.25] [0])",
        ),
        (
            "(list (+ [1.5 2.5] [0.5 0.5]) (* [1 2] 0.5) (+ (vector :uint8 1) [0.5]) (+ [1] 2 0.5))",
            "([2.0 3.0] [0.5 1.0] [1.5] [3.5])",
        ),
        (
            "(list (+ (vector :int64) (vector :int64)) (* (vector :int64) 2) (+ (vector :int64) 0.5) (+ (vector :uint8) [1.0 2.0]...))",
            "([] [] [] [])",
        ),
        (
            "(list (reduce '+ '([1 2] [3 4] [5 6]) [0 0]) (+ (* [1 2 3] [4 5 6])...) (/ (reduce '+ '([1.0 2.0] [2.0 4.0]) [0.0 0.0]) 2))",
            "([9 12] 32 [1.5 3.0])",
        ),
    ]);
}

#[test]
fn arithmetic_of_vectors_gives_the_firsts_type() {
    each(&[
        (
            "(list (+ (vector :uint8 1) (vector :int32 2)) (+ (vector :int32 2) (vector :uint8 1)) (* 3 (vector :int16 4)) (+ (vector :uint8 200) 100 -100))",
            "([3] [3] [12] [200])",
        ),
        (
            "(list (+ (vector :uint64 18_446_744_073_709_551_614) 1) (- (vector :uint64 18_446_744_073_709_551_615) (vector :uint64 18_446_744_073_709_551_615)))",
            "([18_446_744_073_709_551_615] [0])",
        ),
        (
            "(list (+ [1] (pow 2 64) (- (pow 2 64))) (* (vector :float64 2) (pow 2 64)))",
            "([1] [36_893_488_147_419_103_000.0])",
        ),
        ("(+ (vector :uint8 1 200) (vector :uint8 100 100))", "1:1: out of range for uint8: 300"),
        ("(- (vector :uint8 1) 2)", "1:1: out of range for uint8: -1"),
        ("(+ [9_223_372_036_854_775_807] 1)", "1:1: out of range for int64: 9_223_372_036_854_775_808"),
        (
            "(* (vector :uint64 18_446_744_073_709_551_615) 2)",
            "1:1: out of range for uint64: 36_893_488_147_419_103_230",
        ),
        ("(- (vector :int8 -128))", "1:1: out of range for int8: 128"),
    ]);
}

#[test]
fn arithmetic_of_vectors_takes_numbers_and_vectors_of_one_length() {
    each(&[
        ("(list\n  (+ [1 2] [1 2 3]))", "2:3: lengths differ: 2 and 3"),
        ("(+ (vector :int64) 1 [1])", "1:1: lengths differ: 0 and 1"),
        ("(+ [1] '(2))", "1:1: not of type :number: (2)"),
        ("(+ [1] 'a)", "1:1: not of type :number: a"),
        ("(+ '(1) [2])", "1:1: not of type :number: (1)"),
        ("(/ [1 2] [1 0])", "1:1: division by zero"),
        ("(/ [1.0 2.0] [1.0 0.0])", "1:1: division by zero"),
        ("(mod [1 2] 0)", "1:1: division by zero"),
        ("(* (vector :float64 1.0 float64-max) 2)", "1:1: float out of range: *"),
        ("(mod [1])", "1:1: wrong number of arguments: mod"),
        ("(< [1] [2])", "1:1: can't be ordered: [1]"),
    ]);
}

#[test]
fn arithmetic_of_long_vectors_reaches_every_position() {
    each(&[
        (
            "(= (+ (collect 3000 :as (vector :int64)) (collect 3000 :as (vector :int32))) (collect (map (fn (n) (* 2 n)) 3000) :as (vector :int64)))",
            "true",
        ),
        (
            "(= (* (collect 3000 :as (vector :float64)) 2) (collect (map (fn (n) (* 2.0 n)) 3000) :as (vector :float64)))",
            "true",
        ),
        (
            "(= (+ (collect 3000 :as (vector :int64)) (collect 3000 :as (vector :int64))) (collect (map (fn (n) (* 2 n)) 3000) :as (vector :int64)))",
            "true",
        ),
        (
            "(+ (collect (map (fn (n) (if (= n 29999) 255 0)) 30000) :as (vector :uint8)) 1)",
            "1:1: out of range for uint8: 256",
        ),
    ]);
}

#[test]
fn broadcast_calls_a_function_at_every_position() {
    each(&[
        (
            "(list (broadcast 'sqrt [1 4 9]) (broadcast 'pow [1 2 3] 2) (broadcast 'pow 2 [1 2 3]))",
            "([1.0 2.0 3.0] [1 4 9] [2 4 8])",
        ),
        ("(broadcast (fn (x y) (if (> x y) x y)) [1 5] [4 2])", "[4 5]"),
        (
            "(list (broadcast 'get '((1 10) (2 20)) [2 1]) (broadcast 'max [1 5] (vector :uint8 4 2) 3))",
            "([20 10] [4 5])",
        ),
        (
            "(list (broadcast 'abs (vector :int64)) (broadcast 'int [1.5 2.5]) (broadcast 'list? [1]))",
            "1:67: not of type :number or a record: false",
        ),
        (
            "(list (broadcast 'abs (vector :int64)) (broadcast 'int [1.5 2.5]) (broadcast (always 7) (vector :int8 1 2)))",
            "([] [1 2] [7 7])",
        ),
        ("(let ((seen ())) (broadcast (fn (x) (set seen (cons x seen)) x) [1 2]) seen)", "(2 1)"),
        ("(broadcast '+ [1 2] [1])", "1:1: lengths differ: 2 and 1"),
        ("(broadcast 'sqrt 4)", "1:1: not of type :vector: 4"),
        ("(broadcast 'sqrt '(4))", "1:1: not of type :vector: (4)"),
        ("(broadcast (fn (x) (if (= x 1) 1 0.5)) [1 2])", "1:1: not all of one kind: 0.5"),
        ("(broadcast 'sqrt)", "1:1: wrong number of arguments: broadcast"),
        ("(broadcast 'sqrt [1] [2])", "1:1: wrong number of arguments: sqrt"),
    ]);
}

#[test]
fn distinct_of_a_vector_keeps_the_first_of_equal_numbers() {
    each(&[(
        "(list (distinct [3 1 3 2 1]) (distinct (vector :uint8 1 1)) (distinct [1.5 1.5 2.0]) (distinct (vector :int64)))",
        "([3 1 2] [1] [1.5 2.0] [])",
    )]);
}

#[test]
fn vectors_are_near_when_their_numbers_are() {
    each(&[
        (
            "(list (~= [0.1 0.2] [0.1 0.2000001]) (~= [0.1] [0.2]) (~= [1 2] (vector :float64 1 2)) (~= (vector :int64) (vector :int64)))",
            "(true false true true)",
        ),
        ("(list (~= [1.0 2.0] [1.0]) (~= [1.0] [1.4] :abs 0.5) (~= [1.0] [1.4] :rel 0 :abs 0))", "(false true false)"),
        ("(~= [1.0] 1.0)", "1:1: not of type :number: [1.0]"),
        ("(~= 1.0 [1.0])", "1:1: not of type :number: [1.0]"),
        ("(~= [1.0] [1.0] :abs -1)", "1:1: below 0: -1"),
    ]);
}

#[test]
fn functions_from_numbers_to_a_number_go_position_by_position() {
    each(&[
        (
            "(list (abs (vector :int8 -3 4)) (sign [-2.5 3.0]) (floor [1.5 -1.5]) (ceiling [1.2]) (round [1.5 2.5]) (abs [1 -2]))",
            "([3 4] [-1.0 1.0] [1.0 -2.0] [2.0] [2.0 2.0] [1 2])",
        ),
        (
            "(list (sqrt [1 4 9]) (math:log [1 8] :base 2) (math:log 8 :base [2 8]) (math:sin [0]) (math:cosh (vector :float64)))",
            "([1.0 2.0 3.0] [0.0 3.0] [3.0 1.0] [0.0] [])",
        ),
        (
            "(list (pow [1 2 3] 2) (pow 2 [1 2 3]) (pow [2.0 3.0] -1) (pow [2 3] [2 3]))",
            "([1 4 9] [2 4 8] [0.5 0.3333333333333333] [4 27])",
        ),
        (
            "(list (max [1 5] [4 2]) (min [1 5] 3) (max [1 5] 2.5) (max [1 5 2]) (min (max [-5 100 300] 0) 255))",
            "([4 5] [1 3] [2.5 5.0] [1 5 2] [0 100 255])",
        ),
        ("(list (gcd [12 18] 8) (lcm [2 3] (vector :uint8 3 4)) (gcd [4]))", "([4 2] [6 12] [4])"),
        (
            "(list (sqrt (vector :int64)) (abs (vector :float64)) (abs (vector :int64)) (gcd (vector :uint8)) (broadcast 'abs [-1]))",
            "([] [] [] [] [1])",
        ),
        ("(= (sqrt (collect 2000 :as (vector :int32))) (collect (map 'sqrt 2000) :as (vector :float64)))", "true"),
    ]);
}

#[test]
fn a_conversion_of_a_vector_gives_one_of_its_type() {
    each(&[
        (
            "(list (float64 (vector :uint8 1 2)) (int [1.5 -2.5]) (int (vector :uint8 7)) (uint8 [300 -1]) (int8 (vector :uint8 200)) (uint64 [-1]) (int64 (vector :uint64 18446744073709551615)))",
            "([1.0 2.0] [1 -2] [7] [44 255] [-56] [18_446_744_073_709_551_615] [-1])",
        ),
        ("(int [1.0 1000000000000000000000.0])", "1:1: out of range for int64: 1_000_000_000_000_000_000_000"),
        ("(uint8 [1.5])", "1:1: not of type :int: 1.5"),
    ]);
}

#[test]
fn bit_operators_keep_as_many_bits_as_a_vectors_type_has() {
    each(&[
        (
            "(list (bits:and [1 255 256] 0xff) (bits:or (vector :uint8 1 2) 4) (bits:xor [1 2] [3 3]) (bits:not (vector :uint8 1)) (bits:not [1]))",
            "([1 255 0] [5 6] [2 1] [254] [-2])",
        ),
        (
            "(list (bits:+ (vector :uint8 200) (vector :uint8 100)) (bits:- (vector :uint8 1) 2) (bits:* (vector :int8 100) 2) (bits:+ [9223372036854775807] 1) (bits:- (vector :uint16 1)))",
            "([44] [255] [-56] [-9_223_372_036_854_775_808] [65_535])",
        ),
        (
            "(list (bits:<< (vector :uint8 200 1) 1) (bits:>> (vector :int8 -128) 1) (bits:<< [1] [4]) (bits:rotate-left (vector :uint8 129) 1 :length 8) (bits:count [255 -1]) (bits:length (vector :uint8 255)))",
            "([144 2] [-64] [16] [3] [8 0] [8])",
        ),
        (
            "(list (bits:field [0xabcd] :from 4 :to 12) (bits:not (vector :uint64 0)))",
            "([188] [18_446_744_073_709_551_615])",
        ),
    ]);
}

#[test]
fn what_gives_no_number_does_not_go_into_vectors() {
    each(&[
        ("(even? [2])", "1:1: not of type :int: [2]"),
        ("(zero? [0])", "1:1: not of type :number: [0]"),
        ("(bits:set? [1] 0)", "1:1: not of type :int: [1]"),
        ("(bits:string [1])", "1:1: not of type :int: [1]"),
        ("(bits:wide* [1] 2)", "1:1: not of type :int: [1]"),
        ("(abs [1] [2])", "1:1: wrong number of arguments: abs"),
        ("(abs (vector :int64) (vector :int64))", "1:1: wrong number of arguments: abs"),
        ("(pow [1 2] [1])", "1:1: lengths differ: 2 and 1"),
        ("(pow [1 2] 'a)", "1:1: not of type :number: a"),
        ("(sqrt [4 -1])", "1:1: below 0: -1"),
        ("(abs (vector :int8 -128))", "1:1: out of range for int8: 128"),
        ("(max [1] \"a\")", "1:1: can't be ordered: \"a\""),
        ("(abs '([1]))", "1:1: not of type :number: ([1])"),
        ("(decimals [1] 2)", "1:1: not of type :number: [1]"),
    ]);
}

#[test]
fn a_call_on_empty_vectors_is_checked_as_any_other() {
    each(&[
        (
            "(list (pow (vector :int64) -1) (math:log (vector :int64) :base 1) (math:log (vector :int64) :base (vector :int64)) (math:acosh (vector :int64)) (uint8 (vector :int64)) (int (vector :float64)) (bits:not (vector :uint8)))",
            "([] [] [] [] [] [] [])",
        ),
        ("(pow (vector :int64) 'a)", "1:1: not of type :number: a"),
        ("(gcd (vector :int64) 1.5)", "1:1: not of type :int: 1.5"),
        ("(max (vector :int64) \"a\")", "1:1: can't be ordered: \"a\""),
        ("(math:atan (vector :int64) :y 1)", "1:1: unknown keyword: :y"),
        ("(math:atan (vector :int64) :x)", "1:1: no value for keyword: :x"),
        ("(pow (vector :int64))", "1:1: wrong number of arguments: pow"),
        ("(pow (vector :int64) [1])", "1:1: lengths differ: 0 and 1"),
    ]);
}

#[test]
fn a_stream_goes_into_a_vector_through_collect() {
    each(&[
        ("(collect (take (stream (always 7)) 3) :as (vector :uint64))", "[7 7 7]"),
        ("(vector :uint8 (stream '(1 2)))", "1:1: not of type :number: #[stream in stream]"),
        ("(vector :uint8 (stream '(1 2))...)", "1:1: not of type :sequence, :table or :set: #[stream in stream]"),
    ]);
}

#[test]
fn an_integer_past_the_greatest_float_is_out_of_range_in_a_vector_too() {
    let refused = format!("1:1: float out of range: 10{}", "_000".repeat(133));
    assert_eq!(load("(vector :float64 (pow 10 400))"), refused);
    assert_eq!(load("(+ [1.0] (pow 10 400))"), refused);
}

#[test]
fn a_vector_of_any_values_takes_and_gives_any_value() {
    each(&[
        (
            "(let ((v [a (b) \"c\"])) (list (get v 1) (nth v 2) (get-each v 0 2) (has-key? v 3)))",
            "((b) \"c\" (a \"c\") false)",
        ),
        (
            "(list (put [a b] 1 [1 2]) (put-nth [a b] 0 '(c)) (put [{k 1}] 0 :k 2) (get [{k [1 2]}] 0 'k 1))",
            "([a [1 2]] [(c) b] [{k 1 :k 2}] 2)",
        ),
        ("(let ((v [a [b [c]]])) (list (put v 1 1 0 'd) v))", "([a [b [d]]] [a [b [c]]])"),
        ("(append [a] [b] '(c)... [d e]... (vector :uint8 1)... '{k v}...)", "[a [b] c d e 1 k v]"),
        ("(list (append [] 1 2.5 \"s\") (append [a]))", "([1 2.5 \"s\"] [a])"),
        ("(append [a] 'b...)", "1:1: not of type :sequence, :table or :set: b"),
        (
            "(list (has? [a [1]] [1.0]) (has? [a] 'b) (distinct [a b a [1] [1.0] (1)]) (reverse [a [b]]))",
            "(true false [a b [1] (1)] [[b] a])",
        ),
        (
            "(map 'vector-type (list (filter 'symbol? [a 1]) (remove 'symbol? [a 1]) (take [a b] 1) (drop [a b] 1) (sort [\"b\" \"a\"]) (reverse [a]) (distinct [a a]) (slice [a b] :from 1) (cut [a b c])... (replace [a b] '(a) '(c)) (interleave [a] '(b))))",
            "(:any :any :any :any :any :any :any :any :any :any :any :any)",
        ),
        (
            "(list (filter 'symbol? [a 1 b]) (separate 'symbol? [a 1]) (sort [\"b\" \"a\"]) (cut [a b c]))",
            "([a b] ([a] [1]) [\"a\" \"b\"] ([a b] [c]))",
        ),
        (
            "(list (collect [a b]) (map 'list [a b]) (zip [a b] '(1 2)) (reduce 'list [a b] ()))",
            "((a b) ((a) (b)) ((a 1) (b 2)) ((() a) b))",
        ),
        ("(let (([a [b c] rest...] [1 [2 3] 4 5])) (list a b c rest (vector-type rest)))", "(1 2 3 [4 5] :any)"),
        (
            "(let ((v (collect 100 :as []))) (list (nth (put v 99 'x) 99) (length (append v 1)) (nth v 99)))",
            "(x 101 99)",
        ),
        ("(get [a b] 2)", "1:1: no such element: 2"),
        ("(put [a b] 2 'c)", "1:1: no such element: 2"),
        ("(get [a] 0 'k)", "1:1: not of type :sequence, :table or a record: a"),
    ]);
}

#[test]
fn a_vector_of_any_values_is_no_vector_of_numbers() {
    each(&[
        ("(+ [1 2.5] 1)", "1:1: not of type :number: [1 2.5]"),
        ("(+ 1 (vector :any 1 2))", "1:1: not of type :number: [1 2]"),
        ("(sqrt [])", "1:1: not of type :number: []"),
        ("(float64 [1 a])", "1:1: not of type :number: [1 a]"),
        ("(bits:not [a])", "1:1: not of type :int: [a]"),
        ("(~= [1 2.5] [1 2.5])", "1:1: not of type :number: [1 2.5]"),
        ("(broadcast 'abs [1 a])", "1:1: not of type :number: [1 a]"),
        ("(collect [1 2.5] :as (vector :float64))", "[1.0 2.5]"),
        ("(vector :float64 [1 2.5]...)", "[1.0 2.5]"),
    ]);
}

#[test]
fn a_vector_of_any_values_nested_deep_is_compared_printed_and_freed() {
    each(&[
        (
            "(let ((v [])) (for (_ 100000) (set v (vector :any v))) (list (= v v) (= v (put v 0 0)) (length (string v))))",
            "(true false 200_002)",
        ),
        ("(let ((a []) (b [])) (for (_ 100000) (set a (vector :any a 1) b (vector :any b 1))) (= a b))", "true"),
    ]);
}
