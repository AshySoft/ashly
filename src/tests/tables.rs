use super::{LONG, interpreter, load};
use crate::layout::Counted;
use crate::{HostValue, Value};

#[test]
fn table_holds_values_by_key_in_the_order_added() {
    assert_eq!(load("(table)"), "{}");
    assert_eq!(load("(table :b 1 'a (+ 1 1) \"s\" '(x y) 1 ())"), "{:b 1 a 2 \"s\" (x y) 1 ()}");
}

#[test]
fn a_key_is_any_atom_matched_by_equality() {
    let text = "(const t (table 'a 1 :a 2 \"a\" 3 1 4 1.5 5 true 6 false 7 () 8))
        (list (get t 'a) (get t :a) (get t \"a\") (get t 1.0) (get t 1.5) (get t true) (get t false) (get t ()))";
    assert_eq!(load(text), "(1 2 3 4 5 6 7 8)");
    assert_eq!(
        load(
            "(let ((g (gensym))) (list (get (table g 1) g) (has-key? (table g 1) (gensym)) (has-key? (table g 1) 'g1)))"
        ),
        "(1 false false)"
    );
}

#[test]
fn a_whole_float_is_the_key_its_integer_is() {
    assert_eq!(
        load("(list (get {1 'a} 1.0) (get {1.0 'a} 1) (has-key? {1 'a} 1.5) (without {1 'a 2 'b} 2.0))"),
        "(a a false {1 a})"
    );
    assert_eq!(load("(list (with {1 'a} {1.0 'b}) (table 1.0 'a 1 'b) (= {1 2.0} {1.0 2}))"), "({1 b} {1.0 b} true)");
    assert_eq!(load("'{1 a 1.0 b}"), "1:7: named twice: 1.0");
    let far = "(let ((t (table 9007199254740992 'a 9223372036854775807 'b))) (list (get t 9007199254740992.0)";
    assert_eq!(
        load(&format!("{far} (has-key? t 9223372036854775808.0) (has-key? t 1{}.0)))", "0".repeat(60))),
        "(a false false)"
    );
    assert_eq!(load("(list (get '((1 a)) 1.0) (get '(1.0 a) 1) (with '((1 a)) '((1.0 b))))"), "(a a ((1 b)))");
}

#[test]
fn a_collection_or_a_function_is_no_key() {
    for (key, shown) in [("'(a)", "(a)"), ("(table)", "{}"), ("(fn () 1)", "#[function]")] {
        for call in ["(table {} 1)", "(get (table) {})", "(has-key? (table) {})", "(without (table) {})"] {
            assert_eq!(load(&call.replace("{}", key)), format!("1:1: not a key: {shown}"), "{call}");
        }
    }
}

#[test]
fn with_gives_a_table_with_the_keys_of_others_added_or_replaced_in_place() {
    let text = "(const t (table :a 1 :b 2)) (list (with t {:c 3 :a 4}) (with t) t)";
    assert_eq!(load(text), "({:a 4 :b 2 :c 3} {:a 1 :b 2} {:a 1 :b 2})");
}

#[test]
fn with_merges_tables_from_left_to_right() {
    assert_eq!(load("(with {a 1 b 2} {b 3 c 4} {a 5 d 6})"), "{a 5 b 3 c 4 d 6}");
    assert_eq!(load("(let ((tables '({a 1} {b 2} {a 3}))) (list (with tables...) (with {} ()...)))"), "({a 3 b 2} {})");
    assert_eq!(load("(let ((key 'a)) (with {a 1} (table key 2)))"), "{a 2}");
    assert_eq!(
        load("(let ((a {x 1}) (b {x {y 2}})) (list (with a b) (with b a) a b))"),
        "({x {y 2}} {x 1} {x 1} {x {y 2}})"
    );
    let filled = "(fn filled (from to) (table (chain (zip (range from to) (range from to)))...))";
    let merged =
        "(let ((t (with (filled 1 500) (filled 400 900)))) (list (length t) (get t 900) (= t (filled 1 900))))";
    assert_eq!(load(&format!("{filled} {merged}")), "(900 900 true)");
}

#[test]
fn with_merges_a_table_with_nothing_but_tables() {
    for (other, shown) in [("'a", "a"), ("'(a 1)", "(a 1)"), ("'((a 1))", "((a 1))"), ("()", "()")] {
        assert_eq!(load(&format!("(with {{a 1}} {other})")), format!("1:1: not of type :table: {shown}"));
    }
    assert_eq!(load("(with)"), "1:1: wrong number of arguments: with");
}

#[test]
fn a_key_given_twice_takes_its_last_value() {
    assert_eq!(load("(list (table :a 1 :b 2 :a 3) (with {} {:a 1} {:a 2}))"), "({:a 3 :b 2} {:a 2})");
}

#[test]
fn without_gives_a_table_without_keys() {
    let text = "(const t (table :a 1 :b 2 :c 3)) (list (without t :a :c) (without t :x) (without t) (with (without t :a) {:a 4}) t)";
    assert_eq!(load(text), "({:b 2} {:a 1 :b 2 :c 3} {:a 1 :b 2 :c 3} {:b 2 :c 3 :a 4} {:a 1 :b 2 :c 3})");
}

#[test]
fn get_gives_a_value_and_a_missing_key_is_an_error() {
    assert_eq!(load("(list (get (table :a false) :a) (get (table :a ()) :a))"), "(false ())");
    assert_eq!(load("(list\n  (get (table :a 1) :b))"), "2:3: no such key: :b");
    assert_eq!(load("(get (table :a 1))"), "1:1: wrong number of arguments: get");
}

#[test]
fn has_key_tells_whether_a_key_is_there() {
    assert_eq!(load("(let ((t (table :a false))) (list (has-key? t :a) (has-key? t :b)))"), "(true false)");
}

#[test]
fn has_tells_whether_a_table_holds_a_value() {
    let text = "(let ((t {a 1 b '(1 2) c {d 1}})) (list (has? t 1) (has? t 'a) (has? t 2)))";
    assert_eq!(load(text), "(true false false)");
    let text = "(list (has? '{a (1 2)} '(1 2)) (has? '{a {b 1}} {b 1}) (has? '{a b} 'b) (has? {} 1))";
    assert_eq!(load(text), "(true true true false)");
}

#[test]
fn pairs_gives_a_list_of_the_keys_and_values_in_order() {
    assert_eq!(load("(pairs (table :b 1 :a '(2)))"), "((:b 1) (:a (2)))");
    assert_eq!(
        load("(list (pairs (table)) (count (fn (pair) (> (first (rest pair)) 1)) (pairs (table :a 1 :b 2 :c 3))))"),
        "(() 2)"
    );
}

#[test]
fn the_lists_pairs_gives_make_the_table_again() {
    assert_eq!(load("(let ((t {:a 1 :b '(2)})) (= t (table (chain (pairs t))...)))"), "true");
    assert_eq!(load("(let ((((k v) others...) (pairs {:a 1 :b 2}))) (list k v others))"), "(:a 1 ((:b 2)))");
}

#[test]
fn table_predicate_is_true_only_of_a_table() {
    assert_eq!(load("(list (table? (table)) (table? '(a)) (table? 1) (list? (table)))"), "(true false false false)");
}

#[test]
fn tables_are_equal_with_the_same_keys_and_equal_values_in_any_order() {
    assert_eq!(load("(= (table :a 1 :b '(1 2)) (table :b '(1 2) :a 1))"), "true");
    assert_eq!(
        load(
            "(list (= (table :a 1) (table :a 1.5)) (= (table :a 1) (table :b 1)) (= (table) (table :a 1)) (= (table) ()))"
        ),
        "(false false false false)"
    );
    assert_eq!(load("(= (table :a (table :b (list (table)))) (table :a (table :b (list (table)))))"), "true");
}

#[test]
fn a_table_or_set_equals_itself_and_never_a_changed_version_sharing_its_structure() {
    let made = "(let ((t (collect (map (fn (i) (list i (list i))) (range 0 40)) :as {})) (s (collect 40 :as #{})))";
    assert_eq!(
        load(&format!("{made} (list (= t t) (= s s) (= t t t) (= (list t s) (list t s))))")),
        "(true true true true)"
    );
    assert_eq!(
        load(&format!(
            "{made} (let ((u (put t 3 '(4))) (r (without s 3)) (v (put t 40 0))) (list (= t u) (= s r) (= t v) (= u t))))"
        )),
        "(false false false false)"
    );
    assert_eq!(load("(let ((t {a 1})) (let ((u (put t 'a 2))) (list (= t t) (= u u) (= t u))))"), "(true true false)");
}

#[test]
fn an_argument_that_is_no_table_is_an_error() {
    for call in ["(with {} 5)", "(with {} {} 5)"] {
        assert_eq!(load(call), "1:1: not of type :table: 5");
    }
}

#[test]
fn a_key_without_a_value_is_an_error() {
    assert_eq!(load("(table :a 1 :b)"), "1:1: no value for key: :b");
}

#[test]
fn each_table_function_refuses_a_wrong_number_of_arguments() {
    for call in
        ["(with)", "(without)", "(get (table))", "(has-key? (table))", "(has? (table))", "(pairs)", "(table? 1 2)"]
    {
        let name = call[1..].split([' ', ')']).next().unwrap();
        assert_eq!(load(call), format!("1:1: wrong number of arguments: {name}"));
    }
}

#[test]
fn a_large_table_finds_every_key() {
    let text = "(fn filled (n t) (if (= n 0) t (filled (- n 1) (with t (table n (* n n))))))
        (fn check (n t) (if (= n 0) true (and (= (get t n) (* n n)) (check (- n 1) t))))
        (let ((t (filled 2000 (table)))) (list (check 2000 t) (has-key? t 0) (has-key? t 2001) (first (pairs t))))";
    assert_eq!(load(text), "(true false false (2_000 4_000_000))");
}

#[test]
fn a_large_table_is_gone_over_in_the_order_its_keys_were_added() {
    let text = "(let ((t (table)) (seen ()))
  (for (i 40) (set t (put t (- 40 i) i)))
  (set t (put (put (without t 39) 5 'again) 39 'last))
  (for ((k v) t) (set seen (cons (list k v) seen)))
  (list (= (reverse seen) (pairs t)) (take (reverse seen) 2) (first seen) (get t 5) (collect (take (stream t) 2))))";
    assert_eq!(load(text), "(true ((40 0) (38 2)) (39 last) again ((40 0) (38 2)))");
}

#[test]
fn a_walk_goes_over_each_of_sixteen_entries_when_its_body_grows_the_table_or_set_past_sixteen() {
    let numbers: Vec<String> = (0..16).map(|n| n.to_string()).collect();
    let pairs: Vec<String> = numbers.iter().map(|n| format!("{n} {n}")).collect();
    let table = format!(
        "(let ((t {{{}}}) (seen ())) (for ((k v) t) (set seen (cons k seen)) (set t (put t (+ k 100) k))) (list (length (reverse seen)) (length t)))",
        pairs.join(" ")
    );
    assert_eq!(load(&table), "(16 32)");
    let set = format!(
        "(let ((s #{{{}}}) (seen ())) (for (m s) (set seen (cons m seen)) (if (= m 4) (begin (set s (append s 100)) (set s (without s 3))) ())) (reverse seen))",
        numbers.join(" ")
    );
    assert_eq!(load(&set), format!("({})", numbers.join(" ")));
}

#[test]
fn a_long_chain_of_tables_drops_prints_and_compares_without_exhausting_the_stack() {
    let build = format!("(fn build (n t) (if (= n 0) t (build (- n 1) (table :a (list t))))) (build {LONG} 1)");
    assert!(load(&build).starts_with("{:a ({:a ({:a "));
    let text = format!(
        "(fn build (n t) (if (= n 0) t (build (- n 1) (table :a (list t))))) (= (build {LONG} 1) (build {LONG} 1))"
    );
    assert_eq!(load(&text), "true");
}

#[test]
fn a_chain_of_tables_and_closures_drops_without_exhausting_the_stack() {
    let text = format!(
        "(fn build (n t) (if (= n 0) t (build (- n 1) (with (table :a 1) (table :b (fn () t)))))) (begin (build {LONG} 1) 1)"
    );
    assert_eq!(load(&text), "1");
}

#[test]
fn a_chain_of_tables_of_many_keys_drops_without_exhausting_the_stack() {
    let many = "(table (chain (zip (range 1 20) (range 1 20)))...)";
    let build = "(fn build (n t) (if (= n 0) t (build (- n 1) (put m :next t))))";
    assert_eq!(load(&format!("(const m {many}) {build} (begin (build {LONG} 1) 1)")), "1");
}

#[test]
fn a_cycle_through_a_table_is_freed_when_its_call_returns() {
    let mut interpreter = interpreter();
    let Ok(Value::Function(held)) = interpreter.load("(const held (fn () 1)) held").map(HostValue::into_value) else {
        panic!("a function")
    };
    interpreter
        .load("(let ((kept held) (t 1)) (set t (with (table :a (fn () (list t kept)) :b 2) {:c 3})) 1)")
        .unwrap();
    assert_eq!(Counted::count(&held), 2);
}

#[test]
fn a_cycle_through_two_tables_sharing_their_entries_is_freed() {
    let mut interpreter = interpreter();
    let Ok(Value::Function(held)) = interpreter.load("(const held (fn () 1)) held").map(HostValue::into_value) else {
        panic!("a function")
    };
    let text = "(let ((kept held) (t 1) (u 1)) (set t (table :a (fn () (list t u kept))) u (with t {:b 2})) 1)";
    interpreter.load(text).unwrap();
    assert_eq!(Counted::count(&held), 2);
}

#[test]
fn a_table_the_host_holds_keeps_what_it_reaches() {
    let mut interpreter = interpreter();
    let table = interpreter.load("(let ((t 1)) (set t (table :a (fn () t))))").unwrap();
    interpreter.load("1").unwrap();
    assert_eq!(table.to_string(), "{:a #[function]}");
}

#[test]
fn a_function_in_a_table_a_macro_builds_into_code_is_refused() {
    assert_eq!(load("(macro m () (list 'quote (table :a (fn () 1))))\n(m)"), "2:1: function object in code");
}

#[test]
fn a_cycle_through_a_table_of_many_keys_is_freed_when_its_call_returns() {
    let mut interpreter = interpreter();
    let Ok(Value::Function(held)) = interpreter.load("(const held (fn () 1)) held").map(HostValue::into_value) else {
        panic!("a function")
    };
    let many = "(table (chain (zip (range 1 20) (range 1 20)))...)";
    let text = format!("(let ((kept held) (t 1)) (set t (with {many} (table :a (fn () (list t kept))))) 1)");
    interpreter.load(&text).unwrap();
    assert_eq!(Counted::count(&held), 2);
}

#[test]
fn a_table_grown_past_its_first_keys_is_equal_to_one_that_was_not() {
    let many = "(with {a 1 b 2} (table (chain (zip (range 1 20) (range 1 20)))...))";
    assert_eq!(load(&format!("(without {many} (range 1 20)...)")), "{a 1 b 2}");
    assert_eq!(load(&format!("(= {{b 2 a 1}} (without {many} (range 1 20)...) {{a 1 b 2}})")), "true");
    assert_eq!(load(&format!("(length (distinct (list {{b 2 a 1}} (without {many} (range 1 20)...))))")), "1");
    assert_eq!(load(&format!("(only {many} 3 'b 2 'z 3 'a)")), "{a 1 b 2 2 2 3 3}");
    assert_eq!(load("(only {a 1 b 2 c 3} 'c 'z 'a 'c)"), "{a 1 c 3}");
    assert_eq!(load("(only {a 1} '(b))"), "1:1: not a key: (b)");
}

#[test]
fn a_function_holding_65_536_constants_or_more_reads_and_puts_keys() {
    let many = r#"(macro many () `(list ,@(map (fn (i) (string "s" i)) (range 1 70000))))"#;
    let reads = "(fn f (t v) (many) (list (get t :a) (get v 0) (get v 2) (put t :a 3)))";
    assert_eq!(load(&format!("{many} {reads} (f {{:a 1}} [5 6 7])")), "(1 5 7 {:a 3})");
}
