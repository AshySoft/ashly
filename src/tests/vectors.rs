use super::{interpreter, load, loaded_in_turn, shown};

fn each(cases: &[(&str, &str)]) {
    for (form, shown) in cases {
        assert_eq!(loaded_in_turn(&["(load /math) (load /bits)", form]), *shown, "{form}");
    }
}

#[test]
fn a_literal_is_a_vector_of_its_numbers() {
    each(&[
        ("[1 2 3]", "[1 2 3]"),
        ("[1.5 2.0]", "[1.5 2.0]"),
        ("[:uint8 1 2 3]", "[:uint8 1 2 3]"),
        ("[:float64 1 2.5]", "[1.0 2.5]"),
        ("(list [:int64] [:float64] [:uint8] [:int64 1] [:int64])", "([:int64] [:float64] [:uint8] [1] [:int64])"),
        ("(list [1] '[1] '([1] a) '{a [1]} {a [1 2]})", "([1] [1] ([1] a) {a [1]} {a [1 2]})"),
        ("(list[1 2][3])", "([1 2] [3])"),
        ("[0xff 0b11 -4]", "[255 3 -4]"),
        ("[:uint64 18_446_744_073_709_551_615]", "[:uint64 18_446_744_073_709_551_615]"),
    ]);
}

#[test]
fn a_literal_without_its_type_holds_an_element_that_is_not_spliced() {
    let refused = |written: &str| format!("no element to take its type from: {written}, write its type first");
    each(&[
        ("(list\n  [])", &format!("2:3: {}", refused("[]"))),
        ("(let ((xs '(1))) [xs...])", &format!("1:18: {}", refused("[xs...]"))),
        ("(macro m (xs...) `[,@xs]) (m 1)", &format!("1:19: {}", refused("[,@xs]"))),
        ("(vector-of)", &format!("1:1: {}", refused("(vector-of)"))),
        ("(let ((xs ())) (list [:uint8 xs...] [1 xs...] [:float64]))", "([:uint8] [1] [:float64])"),
    ]);
}

#[test]
fn a_literals_elements_are_evaluated() {
    each(&[
        ("(let ((x 1)) [x (+ x 1) 3])", "[1 2 3]"),
        ("(let ((x 1)) [:uint8 x (+ x 1)])", "[:uint8 1 2]"),
        ("(let ((x 1.5)) [x 2.0])", "[1.5 2.0]"),
        ("(let ((l '(2 3))) [1 l... 4 l...])", "[1 2 3 4 2 3]"),
        ("(let ((l ())) (list [:int64 l...] [:float64 l...]))", "([:int64] [:float64])"),
        (
            "(let ((seen ())) (list [(begin (set seen (cons 1 seen)) 1) (begin (set seen (cons 2 seen)) 2)] seen))",
            "([1 2] (2 1))",
        ),
        ("(list [uint8-max] [:float64 int8-max])", "([255] [127.0])"),
    ]);
}

#[test]
fn an_element_a_literal_has_no_room_for_is_an_error_where_it_stands() {
    each(&[
        ("(list\n  [1 2 3.5])", "2:8: not all of one kind: 3.5"),
        ("[1.5\n 2]", "2:2: not all of one kind: 2"),
        ("'[:uint8 1 300]", "1:12: out of range for uint8: 300"),
        ("[:int64 1.5]", "1:9: not of type :int: 1.5"),
        ("[18446744073709551615]", "1:2: out of range for int64: 18_446_744_073_709_551_615"),
        ("[:int 1]", "1:2: not a vector's type: :int"),
        ("[:float 1.5]", "1:2: not a vector's type: :float"),
        ("[:int]", "1:2: not a vector's type: :int"),
    ]);
}

#[test]
fn an_element_a_literal_evaluates_to_is_a_number_of_its_type() {
    each(&[
        ("(list\n  [(first '(a)) 1])", "2:3: not of type :number or a record: a"),
        ("(let ((x 'a)) [1 x])", "1:15: not of type :number: a"),
        ("(let ((x 300)) [:uint8 x])", "1:16: out of range for uint8: 300"),
        ("(let ((x 1)) [x 2.5])", "1:14: not all of one kind: 2.5"),
        ("(let ((x 2.5)) [:int8 x])", "1:16: not of type :int: 2.5"),
        ("(let ((x :uint8)) [x 1])", "1:19: not of type :number or a record: :uint8"),
        ("(let ((x 1)) [:int x])", "1:14: not a vector's type: :int"),
        ("(let ((x 1)) [1 x 2 :a])", "1:14: not of type :number: :a"),
        ("[x]", "1:1: undefined variable: x"),
        ("[[1] 2]", "1:1: not of type :number or a record: [1]"),
    ]);
}

#[test]
fn each_type_holds_its_numbers_and_no_others() {
    let mut interpreter = interpreter();
    for kind in ["int8", "int16", "int32", "int64", "uint8", "uint16", "uint32", "uint64"] {
        let mut load = |form: &str| shown(interpreter.load(&form.replace("KIND", kind)));
        let ends = load("(list KIND-min KIND-max)");
        assert_eq!(load("(collect (vector :KIND (list KIND-min KIND-max)))"), ends);
        for past in ["(- KIND-min 1)", "(+ KIND-max 1)"] {
            let refused = format!("1:1: out of range for {kind}: {}", load(past));
            assert_eq!(load(&format!("(vector :KIND (list {past}))")), refused);
        }
        assert_eq!(load("(vector :KIND '(1.0))"), "1:1: not of type :int: 1.0");
        assert_eq!(load("(list (vector-type [:KIND]) (vector-type [:KIND 1]))"), format!("(:{kind} :{kind})"));
    }
    each(&[
        ("(vector :float64 '(1 2.5 -0.0 18446744073709551616))", "[1.0 2.5 0.0 18_446_744_073_709_552_000.0]"),
        ("(list (vector-type [:int64]) (vector-type [1]) (vector-type [1.5]))", "(:int64 :int64 :float64)"),
    ]);
}

#[test]
fn vector_takes_a_type_and_a_series() {
    each(&[
        ("(vector :uint8 '(1 2 3))", "[:uint8 1 2 3]"),
        (
            "(list (vector :int16 4) (vector :int64 (range 1 3)) (vector :float64 ()))",
            "([:int16 0 1 2 3] [1 2 3] [:float64])",
        ),
        (
            "(list (vector :uint8 [1 2]) (vector :float64 [:int8 1 -2]) (vector :int64 [1 2]))",
            "([:uint8 1 2] [1.0 -2.0] [1 2])",
        ),
        ("(vector :uint8 (map '+ (generator '(1 2))))", "[:uint8 1 2]"),
        ("(vector :uint8 \"ab\")", "1:1: not of type :number: \"a\""),
        ("(vector :uint8 '(1 a))", "1:1: not of type :number: a"),
        ("(vector :uint8 [1 300])", "1:1: out of range for uint8: 300"),
        ("(vector :int '(1))", "1:1: not a vector's type: :int"),
        ("(vector :float '(1.5))", "1:1: not a vector's type: :float"),
        ("(vector 'uint8 '(1))", "1:1: not a vector's type: uint8"),
        ("(vector :uint8 'a)", "1:1: not of type :series: a"),
        ("(vector '(1 2))", "1:1: wrong number of arguments: vector"),
        ("(vector-type '(1))", "1:1: not of type :vector: (1)"),
        (
            "(list (vector? [1]) (vector? '(1)) (vector? {a 1}) (type [1]) (list? [1]))",
            "(true false false (vector :int64) false)",
        ),
    ]);
}

#[test]
fn fill_makes_a_vector_of_one_value_at_every_position() {
    each(&[
        ("(fill :uint64 4)", "[:uint64 0 0 0 0]"),
        ("(fill :uint32 2 :with 0xff000000)", "[:uint32 4_278_190_080 4_278_190_080]"),
        ("(list (fill :float64 2 :with 1) (fill :int8 0))", "([1.0 1.0] [:int8])"),
        (
            "(let ((v (fill :int16 20000 :with -3))) (list (length v) (= v (vector :int16 (take (repeat -3) 20000)))))",
            "(20_000 true)",
        ),
        ("(fill :uint8 -1)", "1:1: count below 0: -1"),
        ("(fill :uint8 2 :with 300)", "1:1: out of range for uint8: 300"),
        ("(fill :uint8 2 :with 1.5)", "1:1: not of type :int: 1.5"),
        ("(fill :int 2)", "1:1: not a vector's type: :int"),
        ("(fill :float 2)", "1:1: not a vector's type: :float"),
        ("(fill :uint8 (expt 10 30))", "1:1: vector too long"),
    ]);
}

#[test]
fn a_position_reads_an_element() {
    each(&[
        ("(let ((v [10 20 30])) (list (get v 0) (nth v 2) (get-each v 2 0) (get-each v)))", "(10 30 (30 10) ())"),
        (
            "(list (has-key? [1 2] 1) (has-key? [1 2] 2) (has-key? [1 2] -1) (has-key? [:int64] 0))",
            "(true false false false)",
        ),
        (
            "(list (length [1 2]) (length [:int64]) (empty? [:int64]) (empty? [1]) (has? [1 2] 2.0) (has? [1 2] 3))",
            "(2 0 true false true false)",
        ),
        ("(get [1 2] 2)", "1:1: no such element: 2"),
        ("(nth [1 2] -1)", "1:1: no such element: -1"),
        ("(get-each [1 2] 0 9)", "1:1: no such element: 9"),
        ("(nth [1 2] (expt 2 64))", "1:1: no such element: 18_446_744_073_709_551_616"),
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
            "(list (map '- [1 2]) (map 'list [1.5]) (collect [:uint8 1 2]) (reduce '+ [1 2 3] 0))",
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
            "(list (collect (generator [1 2])) (collect (take (generator [1 2 3]) 2)) (distinct (list [1] [1.0] [:uint8 1])))",
            "((1 2) (1 2) ([1]))",
        ),
        ("(list (min (collect [3 1 2])...) (max (list [1])...))", "(1 [1])"),
    ]);
}

#[test]
fn what_keeps_the_kind_of_a_series_gives_a_vector_of_the_same_type() {
    each(&[
        (
            "(list (filter 'even? [:uint8 1 2 3 4]) (remove 'even? [:uint8 1 2 3 4]) (filter 'even? [:uint8 1]))",
            "([:uint8 2 4] [:uint8 1 3] [:uint8])",
        ),
        (
            "(list (separate 'even? [1 2 3]) (partition [1 2 3] 2) (cut [:int8 1 2 3]))",
            "(([2] [1 3]) ([1 2] [3]) ([:int8 1 2] [:int8 3]))",
        ),
        (
            "(list (take [1 2 3] 2) (take [1 2 3] -2) (take [1] 9) (drop [1 2 3] 1) (drop [1 2 3] -1) (drop [:int8 1] 2))",
            "([1 2] [2 3] [1] [2 3] [1 2] [:int8])",
        ),
        (
            "(list (slice [1 2 3 4] :from 1 :to 3) (slice [1 2] :from 5) (slice [1 2] :from 1 :to 0))",
            "([2 3] [:int64] [:int64])",
        ),
        (
            "(list (take-while 'odd? [1 3 4 5]) (drop-while 'odd? [1 3 4 5]) (take-until 'even? [1 2 3]) (drop-until 'even? [1 2 3]))",
            "([1 3] [4 5] [1 2] [3])",
        ),
        (
            "(list (sort [:uint8 3 1 2]) (sort [3 1 2] :reverse true) (sort [1.5 -2.5] :by 'abs) (reverse [:int8 1 2 3]))",
            "([:uint8 1 2 3] [3 2 1] [1.5 -2.5] [:int8 3 2 1])",
        ),
        (
            "(list (replace [:uint8 1 2 1] '(1) [7 8]) (interleave [1 2] [:uint8 3 4]) (interleave '(a) [1]))",
            "([:uint8 7 8 2 7 8] [1 3 2 4] (a 1))",
        ),
        (
            "(list (search [1 2 3] '(2 3)) (search '(1 2) [2]) (mismatch [1 2] '(1 3)) (starts-with? [1 2] [1]) (ends-with? [1 2] '(2)))",
            "(1 1 1 true true)",
        ),
        ("(replace [:uint8 1] [1] [300])", "1:1: out of range for uint8: 300"),
        ("(interleave [1] '(a))", "1:1: not of type :number: a"),
    ]);
}

#[test]
fn append_of_vectors_gives_one_of_the_firsts_type() {
    each(&[
        ("(append [1 2] [3]... [:int64]... 4 [5 6]... '(7)...)", "[1 2 3 4 5 6 7]"),
        ("(list (append [:uint8 1] [2]...) (append [1.5] 2) (append [:uint8]))", "([:uint8 1 2] [1.5 2.0] [:uint8])"),
        ("(let ((v [1 2])) (list (append v 3) (append v [4]...) v))", "([1 2 3] [1 2 4] [1 2])"),
        ("(append [:uint8 1] 300)", "1:1: out of range for uint8: 300"),
        ("(append [:uint8 1] 2 [300]...)", "1:1: out of range for uint8: 300"),
        ("(append [1] 2.5)", "1:1: not of type :int: 2.5"),
        ("(append [1] [2.5]...)", "1:1: not of type :int: 2.5"),
        ("(append [1] '(2))", "1:1: not of type :number: (2)"),
        ("(append [1] [2])", "1:1: not of type :number: [2]"),
        ("(append [1] '(2 a)...)", "1:1: not of type :number: a"),
        ("(append [1] 2...)", "1:1: not of type :sequence or :table: 2"),
        ("(append '(1) [2])", "(1 [2])"),
    ]);
}

#[test]
fn vectors_are_equal_by_their_elements() {
    each(&[
        (
            "(list (= [1 2] [:uint8 1 2] [1.0 2.0]) (= [1 2] [1 3]) (= [1] [1 2]) (= [:int64] [:float64]))",
            "(true false false true)",
        ),
        (
            "(list (= [1 2] '(1 2)) (= [:int64] ()) (= [1] 1) (= '([1]) '([1.0])) (= {a [1]} {a [1.0]}))",
            "(false false false true true)",
        ),
        ("(= [:uint64 18446744073709551615] [18446744073709552000.0])", "false"),
        ("(list (< [1] [2]))", "1:7: can't be ordered: [1]"),
        ("(sort '([2] [1]))", "1:1: can't be ordered: [2]"),
        ("(table [1] 2)", "1:1: not a key: [1]"),
        ("{[1] 2}", "1:2: not a key: [1]"),
        ("(distinct '([1 2] [:uint8 1 2] [2 1]))", "([1 2] [2 1])"),
    ]);
}

#[test]
fn a_long_vector_reads_back_every_element() {
    each(&[
        (
            "(let ((v (vector :int64 40000))) (list (length v) (get v 0) (get v 1023) (get v 1024) (get v 33792) (get v 39999)))",
            "(40_000 0 1_023 1_024 33_792 39_999)",
        ),
        ("(let ((v (vector :int32 5000)) (at 0)) (for (n v) (if (= n at) (set at (+ at 1)) ())) at)", "5_000"),
        (
            "(= (vector :int16 (collect 15000)) (vector :float64 15000) (append (vector :int16 7500) (vector :int16 (range 7500 14999))...))",
            "true",
        ),
        ("(let ((v (vector :uint8 (take (repeat 0) 70000)))) (list (length v) (has? v 1)))", "(70_000 false)"),
        (
            "(= (reverse (reverse (vector :float64 2000))) (vector :float64 2000) (slice (vector :int64 3000) :to 2000))",
            "true",
        ),
    ]);
}

#[test]
fn a_literal_of_anything_but_numbers_is_a_list_as_data() {
    each(&[
        ("'[x 2]", "[x 2]"),
        (
            "(list (list? '[x 2]) (first '[x 2]) (length '[:uint8 x]) (= '[x 2] '(vector-of x 2)))",
            "(true vector-of 3 true)",
        ),
        (
            "(list '(vector-of 1 2) '(vector-of) '(vector-of :uint8 1) '(vector-of :a) '[:a x] '[1 :a] '(a vector-of x))",
            "((vector-of 1 2) (vector-of) (vector-of :uint8 1) (vector-of :a) [:a x] [1 :a] (a vector-of x))",
        ),
        ("'(f [x xs... (g y)] [1])", "(f [x xs... (g y)] [1])"),
        ("(list (vector-of 1 2) (vector-of :uint8 3) (vector-of :int64))", "([1 2] [:uint8 3] [:int64])"),
        ("(expand-all '(and [(and a b) 1] c))", "(if [(if a b false) 1] c false)"),
    ]);
}

#[test]
fn a_template_fills_a_literal_in() {
    each(&[
        ("(let ((x 3)) `[,x 2])", "[3 2]"),
        ("(let ((x 3)) `[:uint8 ,x 2])", "[:uint8 3 2]"),
        ("(let ((l '(1 2))) `(a [,@l 3] [,@l x]))", "(a [1 2 3] [1 2 x])"),
        ("`[x 2]", "[x 2]"),
        ("(let ((x 300)) `[:uint8 ,x])", "1:16: out of range for uint8: 300"),
        (
            "(macro pair (a b) `[,a ,b]) (let ((x 1)) (list (pair x 2) (pair 3 4) (pair 1.5 2.0)))",
            "([1 2] [3 4] [1.5 2.0])",
        ),
        (
            "(macro m (x) `(list ,x ,(list? x) ,(vector? x))) (let ((a 1)) (list (m [a 1]) (m [1 2])))",
            "(([1 1] true false) ([1 2] false true))",
        ),
        ("`(a `[,,(+ 1 2) x])", "(a `[,3 x])"),
    ]);
}

#[test]
fn a_literal_is_no_syntax() {
    for (form, error) in [
        ("(let [a 1] a)", "1:1: malformed let"),
        ("(let ([a 1]) a)", "1:1: malformed let"),
        ("(fn [a b] a)", "1:1: malformed parameter list"),
        ("(for [x 3] x)", "1:1: malformed for"),
        ("(for [x] x)", "1:1: malformed for"),
        ("(flet [f () 1] 1)", "1:1: malformed flet"),
        ("(case 1 [x 1])", "1:1: malformed case"),
        ("(case 1 ([1 x] 1))", "1:1: malformed case"),
        ("(case 1 ([1] 1))", "1:1: malformed case"),
        ("(fn vector-of (x) x)", "1:1: reserved name: vector-of, write #vector-of to define your own"),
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
fn a_vector_spreads_into_a_call_a_literal_and_a_template() {
    each(&[
        (
            "(list (+ [1 2 3]...) (max [1.5 2.5]...) (list 0 [1 2]... '(a)... [:int64]...) (call 'list [1 2]...))",
            "(6 2.5 (0 1 2 a) (1 2))",
        ),
        (
            "(let ((v [1 2])) (list [0 v... 0] [:int64 v... v...] [:uint8 v...] [:int64 v... [3]...] v))",
            "([0 1 2 0] [1 2 1 2] [:uint8 1 2] [1 2 3] [1 2])",
        ),
        ("(let ((v [1 2])) `(a ,@v [,@v 3] {b ,(first `(,@v))}))", "(a 1 2 [1 2 3] {b 1})"),
        ("(fn f (a :b 1) (list a b)) (f [5]... :b 2)", "(5 2)"),
        ("(let ((v [1.5])) [1 v...])", "1:18: not all of one kind: 1.5"),
        ("(list \"ab\"...)", "1:1: not of type :sequence or :table: \"ab\""),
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
            "(list (+ [1 2]) (- [1 -2]) (* [1.5]) (/ [2.0 4.0]) (- [:uint8 0]))",
            "([1 2] [-1 2] [1.5] [0.5 0.25] [:uint8 0])",
        ),
        (
            "(list (+ [1.5 2.5] [0.5 0.5]) (* [1 2] 0.5) (+ [:uint8 1] [0.5]) (+ [1] 2 0.5))",
            "([2.0 3.0] [0.5 1.0] [1.5] [3.5])",
        ),
        (
            "(list (+ [:int64] [:int64]) (* [:int64] 2) (+ [:int64] 0.5) (+ [:uint8] [1.0 2.0]...))",
            "([:int64] [:int64] [:float64] [:float64])",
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
            "(list (+ [:uint8 1] [:int32 2]) (+ [:int32 2] [:uint8 1]) (* 3 [:int16 4]) (+ [:uint8 200] 100 -100))",
            "([:uint8 3] [:int32 3] [:int16 12] [:uint8 200])",
        ),
        (
            "(list (+ [:uint64 18_446_744_073_709_551_614] 1) (- [:uint64 18_446_744_073_709_551_615] [:uint64 18_446_744_073_709_551_615]))",
            "([:uint64 18_446_744_073_709_551_615] [:uint64 0])",
        ),
        (
            "(list (+ [1] (expt 2 64) (- (expt 2 64))) (* [:float64 2] (expt 2 64)))",
            "([1] [36_893_488_147_419_103_000.0])",
        ),
        ("(+ [:uint8 1 200] [:uint8 100 100])", "1:1: out of range for uint8: 300"),
        ("(- [:uint8 1] 2)", "1:1: out of range for uint8: -1"),
        ("(+ [9_223_372_036_854_775_807] 1)", "1:1: out of range for int64: 9_223_372_036_854_775_808"),
        ("(* [:uint64 18_446_744_073_709_551_615] 2)", "1:1: out of range for uint64: 36_893_488_147_419_103_230"),
        ("(- [:int8 -128])", "1:1: out of range for int8: 128"),
    ]);
}

#[test]
fn arithmetic_of_vectors_takes_numbers_and_vectors_of_one_length() {
    each(&[
        ("(list\n  (+ [1 2] [1 2 3]))", "2:3: lengths differ: 2 and 3"),
        ("(+ [:int64] 1 [1])", "1:1: lengths differ: 0 and 1"),
        ("(+ [1] '(2))", "1:1: not of type :number: (2)"),
        ("(+ [1] 'a)", "1:1: not of type :number: a"),
        ("(+ '(1) [2])", "1:1: not of type :number: (1)"),
        ("(/ [1 2] [1 0])", "1:1: division by zero"),
        ("(/ [1.0 2.0] [1.0 0.0])", "1:1: division by zero"),
        ("(mod [1 2] 0)", "1:1: division by zero"),
        ("(* [1.0 float64-max] 2)", "1:1: float out of range: *"),
        ("(mod [1])", "1:1: wrong number of arguments: mod"),
        ("(< [1] [2])", "1:1: can't be ordered: [1]"),
    ]);
}

#[test]
fn arithmetic_of_long_vectors_reaches_every_position() {
    each(&[
        ("(= (+ (vector :int64 3000) (vector :int32 3000)) (vector :int64 (map (fn (n) (* 2 n)) 3000)))", "true"),
        ("(= (* (vector :float64 3000) 2) (vector :float64 (map (fn (n) (* 2.0 n)) 3000)))", "true"),
        ("(= (+ (vector :int64 3000) (vector :int64 3000)) (vector :int64 (map (fn (n) (* 2 n)) 3000)))", "true"),
        ("(+ (vector :uint8 (map (fn (n) (if (= n 29999) 255 0)) 30000)) 1)", "1:1: out of range for uint8: 256"),
    ]);
}

#[test]
fn broadcast_calls_a_function_at_every_position() {
    each(&[
        (
            "(list (broadcast 'sqrt [1 4 9]) (broadcast 'expt [1 2 3] 2) (broadcast 'expt 2 [1 2 3]))",
            "([1.0 2.0 3.0] [1 4 9] [2 4 8])",
        ),
        ("(broadcast (fn (x y) (if (> x y) x y)) [1 5] [4 2])", "[4 5]"),
        ("(list (broadcast 'get '((1 10) (2 20)) [2 1]) (broadcast 'max [1 5] [:uint8 4 2] 3))", "([20 10] [4 5])"),
        (
            "(list (broadcast 'abs [:int64]) (broadcast 'int [1.5 2.5]) (broadcast 'list? [1]))",
            "1:60: not of type :number or a record: false",
        ),
        (
            "(list (broadcast 'abs [:int64]) (broadcast 'int [1.5 2.5]) (broadcast (always 7) [:int8 1 2]))",
            "([:int64] [1 2] [7 7])",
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
    each(&[
        (
            "(list (distinct [3 1 3 2 1]) (distinct [:uint8 1 1]) (distinct [1.5 1.5 2.0]) (distinct [:int64]))",
            "([3 1 2] [:uint8 1] [1.5 2.0] [:int64])",
        ),
        ("(distinct \"aa\")", "1:1: not of type :sequence: \"aa\""),
    ]);
}

#[test]
fn vectors_are_near_when_their_numbers_are() {
    each(&[
        (
            "(list (~= [0.1 0.2] [0.1 0.2000001]) (~= [0.1] [0.2]) (~= [1 2] [:float64 1 2]) (~= [:int64] [:int64]))",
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
            "(list (abs [:int8 -3 4]) (sign [-2.5 3.0]) (floor [1.5 -1.5]) (ceiling [1.2]) (round [1.5 2.5]) (abs [1 -2]))",
            "([:int8 3 4] [-1.0 1.0] [1.0 -2.0] [2.0] [2.0 2.0] [1 2])",
        ),
        (
            "(list (sqrt [1 4 9]) (#math/log [1 8] :base 2) (#math/log 8 :base [2 8]) (#math/sin [0]) (#math/cosh [:float64]))",
            "([1.0 2.0 3.0] [0.0 3.0] [3.0 1.0] [0.0] [:float64])",
        ),
        (
            "(list (expt [1 2 3] 2) (expt 2 [1 2 3]) (expt [2.0 3.0] -1) (expt [2 3] [2 3]))",
            "([1 4 9] [2 4 8] [0.5 0.3333333333333333] [4 27])",
        ),
        (
            "(list (max [1 5] [4 2]) (min [1 5] 3) (max [1 5] 2.5) (max [1 5 2]) (min (max [-5 100 300] 0) 255))",
            "([4 5] [1 3] [2.5 5.0] [1 5 2] [0 100 255])",
        ),
        ("(list (gcd [12 18] 8) (lcm [2 3] [:uint8 3 4]) (gcd [4]))", "([4 2] [6 12] [4])"),
        (
            "(list (sqrt [:int64]) (abs [:float64]) (abs [:int64]) (gcd [:uint8]) (broadcast 'abs [-1]))",
            "([:float64] [:float64] [:int64] [:uint8] [1])",
        ),
        ("(= (sqrt (vector :int32 2000)) (vector :float64 (map 'sqrt 2000)))", "true"),
    ]);
}

#[test]
fn a_conversion_of_a_vector_gives_one_of_its_type() {
    each(&[
        (
            "(list (float64 [:uint8 1 2]) (int [1.5 -2.5]) (int [:uint8 7]) (uint8 [300 -1]) (int8 [:uint8 200]) (uint64 [-1]) (int64 [:uint64 18446744073709551615]))",
            "([1.0 2.0] [1 -2] [:uint8 7] [:uint8 44 255] [:int8 -56] [:uint64 18_446_744_073_709_551_615] [-1])",
        ),
        ("(int [1.0 1000000000000000000000.0])", "1:1: out of range for int64: 1_000_000_000_000_000_000_000"),
        ("(uint8 [1.5])", "1:1: not of type :int: 1.5"),
    ]);
}

#[test]
fn bit_operators_keep_as_many_bits_as_a_vectors_type_has() {
    each(&[
        (
            "(list (#bits/and [1 255 256] 0xff) (#bits/or [:uint8 1 2] 4) (#bits/xor [1 2] [3 3]) (#bits/not [:uint8 1]) (#bits/not [1]))",
            "([1 255 0] [:uint8 5 6] [2 1] [:uint8 254] [-2])",
        ),
        (
            "(list (#bits/+ [:uint8 200] [:uint8 100]) (#bits/- [:uint8 1] 2) (#bits/* [:int8 100] 2) (#bits/+ [9223372036854775807] 1) (#bits/- [:uint16 1]))",
            "([:uint8 44] [:uint8 255] [:int8 -56] [-9_223_372_036_854_775_808] [:uint16 65_535])",
        ),
        (
            "(list (#bits/<< [:uint8 200 1] 1) (#bits/>> [:int8 -128] 1) (#bits/<< [1] [4]) (#bits/rotate-left [:uint8 129] 1 :length 8) (#bits/count [255 -1]) (#bits/length [:uint8 255]))",
            "([:uint8 144 2] [:int8 -64] [16] [:uint8 3] [8 0] [:uint8 8])",
        ),
        (
            "(list (#bits/field [0xabcd] :from 4 :to 12) (#bits/not [:uint64 0]))",
            "([188] [:uint64 18_446_744_073_709_551_615])",
        ),
    ]);
}

#[test]
fn what_gives_no_number_does_not_go_into_vectors() {
    each(&[
        ("(even? [2])", "1:1: not of type :int: [2]"),
        ("(zero? [0])", "1:1: not of type :number: [0]"),
        ("(#bits/set? [1] 0)", "1:1: not of type :int: [1]"),
        ("(#bits/string [1])", "1:1: not of type :int: [1]"),
        ("(#bits/wide* [1] 2)", "1:1: not of type :int: [1]"),
        ("(abs [1] [2])", "1:1: wrong number of arguments: abs"),
        ("(abs [:int64] [:int64])", "1:1: wrong number of arguments: abs"),
        ("(expt [1 2] [1])", "1:1: lengths differ: 2 and 1"),
        ("(expt [1 2] 'a)", "1:1: not of type :number: a"),
        ("(sqrt [4 -1])", "1:1: below 0: -1"),
        ("(abs [:int8 -128])", "1:1: out of range for int8: 128"),
        ("(max [1] \"a\")", "1:1: can't be ordered: \"a\""),
        ("(abs '([1]))", "1:1: not of type :number: ([1])"),
        ("(decimals [1] 2)", "1:1: not of type :number: [1]"),
    ]);
}

#[test]
fn a_call_on_empty_vectors_is_checked_as_any_other() {
    each(&[
        (
            "(list (expt [:int64] -1) (#math/log [:int64] :base 1) (#math/log [:int64] :base [:int64]) (#math/acosh [:int64]) (uint8 [:int64]) (int [:float64]) (#bits/not [:uint8]))",
            "([:int64] [:float64] [:float64] [:float64] [:uint8] [:int64] [:uint8])",
        ),
        ("(expt [:int64] 'a)", "1:1: not of type :number: a"),
        ("(gcd [:int64] 1.5)", "1:1: not of type :int: 1.5"),
        ("(max [:int64] \"a\")", "1:1: can't be ordered: \"a\""),
        ("(#math/atan [:int64] :y 1)", "1:1: unknown keyword: :y"),
        ("(#math/atan [:int64] :x)", "1:1: no value for keyword: :x"),
        ("(expt [:int64])", "1:1: wrong number of arguments: expt"),
        ("(expt [:int64] [1])", "1:1: lengths differ: 0 and 1"),
    ]);
}

#[test]
fn vector_takes_no_count_and_holds_an_endless_generator_through_take() {
    each(&[
        ("(vector :uint64 (take (generator (always 7)) 3))", "[:uint64 7 7 7]"),
        ("(vector :uint8 '(1 2) :n 1)", "1:1: wrong number of arguments: vector"),
    ]);
}

#[test]
fn an_integer_past_the_greatest_float_is_out_of_range_in_a_vector_too() {
    let refused = format!("1:1: float out of range: 10{}", "_000".repeat(133));
    assert_eq!(load("(vector :float64 (list (expt 10 400)))"), refused);
    assert_eq!(load("(+ [1.0] (expt 10 400))"), refused);
}
