use super::{LONG, digits, load};

fn each(cases: &[(&str, &str)]) {
    for (text, shown) in cases {
        assert_eq!(load(text), *shown, "{text}");
    }
}

#[test]
fn get_finds_a_key_in_a_list_of_keys_and_values_in_turn() {
    each(&[
        ("(get '(:size 3 :color red) :color)", "red"),
        ("(get '(:a (1 2) :b {c 1}) :a)", "(1 2)"),
        ("(list (get '(\"a\" 1) \"a\") (get '(1 2 1.5 3) 1.5) (get '(false 1) false) (get '(() 1) ()))", "(1 3 1 1)"),
        ("(fn f (options...) (get options :size)) (f :color 'red :size 3)", "3"),
    ]);
}

#[test]
fn get_finds_a_key_in_a_list_of_pairs() {
    each(&[
        ("(get '((elf 1) (dwarf 2)) 'dwarf)", "2"),
        ("(get '(((0 1) wall) ((1 1) floor)) '(1 1))", "floor"),
        ("(get '(({a 1} x) (b y)) {a 1})", "x"),
        ("(get (pairs {elf 1 orc '(2)}) 'elf)", "1"),
        ("(get (zip '(a b) '(1 2)) 'b)", "2"),
    ]);
}

#[test]
fn the_first_match_counts_and_nothing_after_it_is_read() {
    each(&[
        ("(get '((elf 5) (elf 1)) 'elf)", "5"),
        ("(get '(:a 5 :a 1) :a)", "5"),
        ("(list (get '((a 1) 5) 'a) (get '(a 1 (b) 2) 'a) (get '(a 1 b) 'a))", "(1 1 1)"),
    ]);
}

#[test]
fn a_key_that_is_not_there_is_an_error() {
    each(&[
        ("(get '(:size 3) :color)", "1:1: no such key: :color"),
        ("(get '(:color :size) :size)", "1:1: no such key: :size"),
        ("(get '((elf 1)) 1)", "1:1: no such key: 1"),
        ("(get '((0 1) (2 3)) '(0 1))", "1:1: no such key: (0 1)"),
        ("(get '(:size 3) '(0 1))", "1:1: no such key: (0 1)"),
        ("(list\n  (get () 'a))", "2:3: no such key: a"),
    ]);
}

#[test]
fn get_each_gives_the_values_of_keys_in_their_order() {
    each(&[
        ("(list (get-each {a 1 b 2 c 3} 'c 'a) (get-each {a 1} 'a 'a) (get-each {a 1}))", "((3 1) (1 1) ())"),
        ("(list (get-each '(a 1 b 2) 'b 'a) (get-each '((a 1) (b 2)) 'b) (get-each ()))", "((2 1) (2) ())"),
        ("(get-each '(((0 1) x) (0 y)) 0 '(0 1))", "(y x)"),
        ("(get-each '(a 1 b 2) '(b a)...)", "(2 1)"),
        ("(let (((name hp) (get-each {hp 5 name \"Elf\"} 'name 'hp))) (list name hp))", "(\"Elf\" 5)"),
    ]);
}

#[test]
fn a_key_get_each_does_not_find_is_an_error() {
    each(&[
        ("(list\n  (get-each {a 1} 'a 'z))", "2:3: no such key: z"),
        ("(get-each '(a 1) 'z 'a)", "1:1: no such key: z"),
        ("(get-each {a 1} '(a))", "1:1: not a key: (a)"),
        ("(get-each '((a 1) 5) 'a 'b)", "1:1: not a pair: 5"),
        ("(get-each 5)", "1:1: not of type :sequence, :table or a record: 5"),
        ("(get-each)", "1:1: wrong number of arguments: get-each"),
    ]);
}

#[test]
fn has_key_tells_whether_get_finds_a_key_in_a_list() {
    each(&[
        ("(list (has-key? '(:size 3) :size) (has-key? '(:color :size) :size))", "(true false)"),
        (
            "(list (has-key? '((elf 1)) 'elf) (has-key? '((elf 1)) 1) (has-key? '(((0 1) x)) '(0 1)))",
            "(true false true)",
        ),
        ("(list (has-key? () 'a) (has-key? '(:size 3) '(0 1)) (has-key? '(:a false) :a))", "(false false true)"),
    ]);
}

#[test]
fn a_list_that_holds_no_keys_and_values_is_an_error_where_it_is_read() {
    for function in ["get", "has-key?"] {
        for (list, error) in [
            ("((elf 1) 5)", "not a pair: 5"),
            ("((elf 1) ())", "not a pair: ()"),
            ("((elf) (orc 1))", "not a pair: (elf)"),
            ("((elf 1 2))", "not a pair: (elf 1 2)"),
            ("(:size 3 :color)", "no value for key: :color"),
            ("(:size 3 (0 1) 4)", "not a key: (0 1)"),
            ("({a 1} 3)", "not a key: {a 1}"),
        ] {
            assert_eq!(load(&format!("({function} '{list} 'x)")), format!("1:1: {error}"));
        }
    }
}

#[test]
fn anything_but_a_table_or_a_list_holds_no_keys() {
    for function in ["get", "has-key?"] {
        assert_eq!(load(&format!("({function} 5 'a)")), "1:1: not of type :sequence, :table or a record: 5");
        assert_eq!(load(&format!("({function} \"ab\" 0)")), "1:1: not of type :sequence, :table or a record: \"ab\"");
    }
}

#[test]
fn a_long_list_is_searched_to_its_end() {
    assert_eq!(load(&format!("(get (zip (range 1 {LONG}) (range 2 {LONG})) (- {LONG} 1))")), digits(LONG));
    assert_eq!(load(&format!("(has-key? (range 1 {LONG}) 0)")), "false");
    assert_eq!(load(&format!("(length (keys (range 1 {LONG})))")), digits(LONG / 2));
}

#[test]
fn keys_and_values_list_those_of_a_table_in_its_order() {
    each(&[
        ("(list (keys {a 1 b 2}) (values {a 1 b 2}))", "((a b) (1 2))"),
        ("(list (keys {}) (values {}))", "(() ())"),
        ("(let ((t (with {a 1 b 2} {c 3 a 4}))) (list (keys t) (values t)))", "((a b c) (4 2 3))"),
        ("(values {a '(1) b {c 1}})", "((1) {c 1})"),
    ]);
}

#[test]
fn keys_and_values_list_those_of_a_list() {
    each(&[
        ("(list (keys ()) (values ()))", "(() ())"),
        ("(list (keys '(a 1 b 2)) (values '(a 1 b 2)))", "((a b) (1 2))"),
        ("(list (keys '((a 1) (b 2) (c 3))) (values '((a 1) (b 2) (c 3))))", "((a b c) (1 2 3))"),
        ("(list (keys '(((0 1) x))) (values '(:a (1 2))))", "(((0 1)) ((1 2)))"),
        ("(list (keys '(a 1 a 2)) (values '((a 1) (a 2))))", "((a a) (1 2))"),
        ("(let ((l '(a 1 b 2))) (zip (keys l) (values l)))", "((a 1) (b 2))"),
    ]);
}

#[test]
fn pairs_lists_those_of_a_list() {
    each(&[
        ("(list (pairs ()) (pairs '(a 1 b (2))) (pairs '((a 1) (b (2)))))", "(() ((a 1) (b (2))) ((a 1) (b (2))))"),
        ("(pairs '(a 1 a 2))", "((a 1) (a 2))"),
        ("(let ((l '(a 1 b 2))) (= (pairs l) (zip (keys l) (values l))))", "true"),
    ]);
}

#[test]
fn pairs_keys_and_values_read_the_whole_list() {
    for function in ["pairs", "keys", "values"] {
        for (list, error) in [
            ("((a 1) 5)", "not a pair: 5"),
            ("((a 1) (b))", "not a pair: (b)"),
            ("(a 1 b)", "no value for key: b"),
            ("(a 1 (b) 2)", "not a key: (b)"),
        ] {
            assert_eq!(load(&format!("(list\n  ({function} '{list}))")), format!("2:3: {error}"));
        }
        assert_eq!(load(&format!("({function} 5)")), "1:1: not of type :list, :table or a record: 5");
        assert_eq!(load(&format!("({function})")), format!("1:1: wrong number of arguments: {function}"));
    }
}

#[test]
fn without_gives_a_list_without_any_entry_of_its_keys() {
    each(&[
        ("(list (without '(a 1 b 2 c 3) 'a 'c) (without '(a 1 b 2 c 3) '(a c)...))", "((b 2) (b 2))"),
        ("(list (without '((a 1) (b 2)) 'a) (without '(((0 1) x) (0 y)) '(0 1)))", "(((b 2)) ((0 y)))"),
        ("(list (without '(a 1 b 2 a 3) 'a) (without '((a 1) (b 2) (a 3)) 'a))", "((b 2) ((b 2)))"),
        ("(list (without '(a 1) 'a) (without '((a 1)) 'a) (without () 'a))", "(() () ())"),
        (
            "(list (without '(a 1 a 2) 'x) (without '((a 1) (a 2))) (without '(a 1) '(a)))",
            "((a 1 a 2) ((a 1) (a 2)) (a 1))",
        ),
        ("(without '(1 a 1.5 b \"1\" c) 1.0 \"1\")", "(1.5 b)"),
        ("(let ((l '(a 1 b 2))) (list (without l 'a) l))", "((b 2) (a 1 b 2))"),
    ]);
}

#[test]
fn only_keeps_what_without_would_take_out() {
    each(&[
        ("(list (only {a 1 b 2 c 3} 'c 'a) (only {a 1} 'z) (only {a 1}))", "({a 1 c 3} {} {})"),
        ("(list (only '(a 1 b 2 c 3) 'c 'a) (only '(a 1 b 2 c 3) '(c a)...))", "((a 1 c 3) (a 1 c 3))"),
        ("(list (only '((a 1) (b 2)) 'b) (only '(((0 1) x) (0 y)) '(0 1)))", "(((b 2)) (((0 1) x)))"),
        ("(list (only '(a 1 b 2 a 3) 'a) (only '((a 1) (b 2) (a 3)) 'a 'a))", "((a 1 a 3) ((a 1) (a 3)))"),
        ("(list (only '(a 1) 'z) (only '((a 1))) (only () 'a) (only '(a 1) '(a)))", "(() () () ())"),
        ("(list (only {a 1 b 2} 'b 'b) (length (only {a 1 b 2} 'b 'b)))", "({b 2} 1)"),
        ("(with (only {a 1 b 2 c 3} 'c 'a) {b 4})", "{a 1 c 3 b 4}"),
        ("(only {a 1} '(a))", "1:1: not a key: (a)"),
    ]);
    let split = "(fn joined (m keys...) (with (only m keys...) (without m keys...)))";
    let joined = "(map (fn (m) (= (joined m 'a 'c) m)) '({a 1 b 2 c 3} (a 1 c 3 b 2) ((a 1) (c 2) (b 3)) () {}))";
    assert_eq!(load(&format!("{split} {joined}")), "(true true true true true)");
}

#[test]
fn without_and_only_read_the_whole_list() {
    for (list, error) in
        [("((a 1) 5)", "not a pair: 5"), ("(a 1 b)", "no value for key: b"), ("(a 1 (b) 2)", "not a key: (b)")]
    {
        for function in ["without", "only"] {
            assert_eq!(load(&format!("(list\n  ({function} '{list} 'a))")), format!("2:3: {error}"));
        }
    }
    for function in ["without", "only"] {
        assert_eq!(load(&format!("({function} 5)")), "1:1: not of type :list or :table: 5");
        assert_eq!(load(&format!("({function})")), format!("1:1: wrong number of arguments: {function}"));
    }
}

#[test]
fn with_merges_lists_of_one_shape() {
    each(&[
        ("(with '(a 1 b 2) '(b 3 c 4))", "(a 1 b 3 c 4)"),
        ("(with '((a 1) (b 2)) '((b 3) (c 4)))", "((a 1) (b 3) (c 4))"),
        ("(with '(((0 1) wall)) '(((1 1) floor)) '(((0 1) door)))", "(((0 1) door) ((1 1) floor))"),
        ("(list (with '(a 1)) (with '((a 1))) (with ()))", "((a 1) ((a 1)) ())"),
        (
            "(let ((key 'b)) (list (with '(a 1) (list key 2)) (with '((a 1)) (list (list key 2)))))",
            "((a 1 b 2) ((a 1) (b 2)))",
        ),
        ("(let ((lists '((a 1) (b 2) (a 3)))) (with () lists...))", "(a 3 b 2)"),
        ("(let ((l '(a 1))) (list (with l '(a 2)) l))", "((a 2) (a 1))"),
    ]);
}

#[test]
fn the_first_list_with_anything_in_it_decides_the_shape() {
    each(&[
        ("(list (with () '(a 1)) (with () '((a 1))) (with () ()))", "((a 1) ((a 1)) ())"),
        ("(list (with '(a 1) ()) (with '((a 1)) () '((b 2))))", "((a 1) ((a 1) (b 2)))"),
        ("(with () (list '(x 1) '(y 2)))", "((x 1) (y 2))"),
        ("(with () () '(a 1) '((b 2)))", "1:1: not a key: (b 2)"),
    ]);
}

#[test]
fn with_gives_each_key_of_a_list_once() {
    each(&[
        ("(list (with '(a 1 a 2)) (with '(a 1 a 2) '(b 3)))", "((a 1) (a 1 b 3))"),
        ("(list (with '(a 1) '(a 2 a 3)) (with '((b 0)) '((a 1) (a 2))))", "((a 2) ((b 0) (a 1)))"),
        ("(fn f (:a 0 :b 0) (list a b)) (f (with '(:a 1 :a 2) '(:b 3))...)", "(1 3)"),
    ]);
}

#[test]
fn a_mapping_of_another_shape_is_an_error() {
    for (call, error) in [
        ("(with '(a 1) '((b 2)))", "not a key: (b 2)"),
        ("(with '((a 1)) '(b 2))", "not a pair: b"),
        ("(with '(a 1) {b 2})", "not of type :list: {b 2}"),
        ("(with () {b 2})", "not of type :list: {b 2}"),
        ("(with '(a 1) 5)", "not of type :list: 5"),
        ("(with '(a 1 b) '(c 3))", "no value for key: b"),
        ("(with 5 '(a 1))", "not of type :list, :table or a record: 5"),
    ] {
        assert_eq!(load(&format!("(list\n  {call})")), format!("2:3: {error}"));
    }
}

#[test]
fn long_lists_merge_and_lose_keys() {
    let numbers = format!("(zip (range 1 {LONG}) (range 1 {LONG}))");
    assert_eq!(load(&format!("(length (with {numbers} {numbers}))")), digits(LONG));
    assert_eq!(load(&format!("(without {numbers} (range 2 {LONG})...)")), "((1 1))");
}

#[test]
fn alists_and_plists_are_what_mapping_functions_read() {
    for (value, alist, plist) in [
        ("()", true, true),
        ("'((a 1) (b 2))", true, false),
        ("'(((0 1) wall) ((1 1) floor))", true, false),
        ("'((a 1) (a 2))", true, false),
        ("'((a 1) b)", false, false),
        ("'((a 1) (b))", false, false),
        ("'((a 1) (b 2 3))", false, false),
        ("'((a 1) ())", false, false),
        ("'(:size 3 :color red)", false, true),
        ("'(tom bob)", false, true),
        ("'(a (1 2) b {c 1})", false, true),
        ("'(() 1)", false, true),
        ("'(a 1 b)", false, false),
        ("'(a 1 (b) 2)", false, false),
        ("'(a)", false, false),
        ("{a 1}", false, false),
        ("\"ab\"", false, false),
        ("(fn () 1)", false, false),
        ("2", false, false),
        ("'a", false, false),
    ] {
        let form = format!("(list (alist? {value}) (plist? {value}))");
        assert_eq!(load(&form), format!("({alist} {plist})"), "{value}");
    }
    assert_eq!(load("(alist? () ())"), "1:1: wrong number of arguments: alist?");
    assert_eq!(load("(plist?)"), "1:1: wrong number of arguments: plist?");
    assert_eq!(load(&format!("(plist? (range 1 {LONG}))")), LONG.is_multiple_of(2).to_string());
}
