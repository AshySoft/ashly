use super::{interpreter, load, read, shown};
use crate::reader::DEPTH_LIMIT;

#[test]
fn a_table_literal_reads_and_prints_as_written() {
    assert_eq!(read("{} {:a 1} { a  2 \"s\" (x {y z}) 1.5 () }"), "{} {:a 1} {a 2 \"s\" (x {y z}) 1.5 ()}");
    assert_eq!(read("({a 1}{b 2})'{c d}"), "({a 1} {b 2}) '{c d}");
}

#[test]
fn braces_end_a_token() {
    assert_eq!(read("a{b c}d"), "a {b c} d");
}

#[test]
fn a_comment_may_stand_in_a_table() {
    assert_eq!(read("{a ; first\n 1 ; second\n}"), "{a 1}");
}

#[test]
fn a_table_literal_evaluates_its_values_in_order_and_no_key() {
    assert_eq!(load("(let ((a 1) (b 2)) {a a b (+ a b) :c 'a})"), "{a 1 b 3 :c a}");
    assert_eq!(load("(let ((seen ())) (fn f (x) (set seen (cons x seen)) x) {:b (f 1) :a (f 2)} seen)"), "(2 1)");
}

#[test]
fn a_table_literal_makes_its_table_each_time_it_runs() {
    assert_eq!(load("(fn f (n) {:n n}) (list (f 1) (f 2))"), "({:n 1} {:n 2})");
}

#[test]
fn a_quoted_table_is_data() {
    assert_eq!(load("'{:a b :c (d {e f})}"), "{:a b :c (d {e f})}");
    assert_eq!(load("(get (first '({:a b})) :a)"), "b");
}

#[test]
fn tables_nest() {
    assert_eq!(load("(get (get {north {1 \"gate\" 2 (+ 1 1)}} 'north) 2)"), "2");
}

#[test]
fn a_literal_equals_the_table_the_function_makes() {
    assert_eq!(load("(= {:a 1 b (list 2)} (table 'b '(2) :a 1))"), "true");
}

#[test]
fn a_table_literal_may_stand_wherever_a_form_may() {
    let text =
        "(fn f (t :u {:k t}) (if (has-key? t :x) {:got (get t :x)} u)) (list (f {:x 1}) (f {}) (call (fn () {:z 1})))";
    assert_eq!(load(text), "({:got 1} {:k {}} {:z 1})");
    assert_eq!(load("(fn f (n) (block b {:a (if (= n 0) (return b 'out) n)})) (list (f 0) (f 1))"), "(out {:a 1})");
}

#[test]
fn a_key_of_a_literal_is_a_bare_atom() {
    let refused = [
        ("{(a) 1}", "1:2: not a key: (a)"),
        ("{:a 1 'b 2}", "1:7: not a key: 'b"),
        ("{:a 1 {} 2}", "1:7: not a key: {}"),
        ("`{,a 1}", "1:3: not a key: ,a"),
    ];
    for (text, error) in refused {
        assert_eq!(load(text), error);
    }
}

#[test]
fn a_key_named_twice_is_refused_where_it_stands() {
    assert_eq!(load("{:a 1\n :b 2 :a 3}"), "2:7: named twice: :a");
    assert_eq!(load("'{a 1 A 2}"), "1:7: named twice: a");
    assert_eq!(read("{1 a 1.0 b}"), "1:6: named twice: 1.0");
    assert_eq!(read("{1 a 1.5 b}"), "{1 a 1.5 b}");
}

#[test]
fn a_key_without_a_value_is_refused_where_it_stands() {
    assert_eq!(load("{:a}"), "1:2: no value for key: :a");
    assert_eq!(load("{:a 1 :b}"), "1:7: no value for key: :b");
}

#[test]
fn an_unfinished_or_mismatched_table_is_refused() {
    let refused = [
        ("(a\n {:b 1", "2:2: unclosed table"),
        ("}", "1:1: unmatched }"),
        ("(a })", "1:4: unmatched }"),
        ("{:a (b }", "1:8: unmatched }"),
        ("{:a 1)", "1:6: unmatched )"),
        ("{:a ')}", "1:5: nothing after '"),
        ("{:a '}", "1:5: nothing after '"),
        ("{:a . 1}", "1:5: unreadable token: ."),
    ];
    for (text, error) in refused {
        assert_eq!(load(text), error, "{text}");
    }
}

#[test]
fn a_template_fills_in_a_tables_values() {
    assert_eq!(load("(let ((x 1)) `{:a ,x :b (c ,x ,@(list x x)) :d {e ,x} f x})"), "{:a 1 :b (c 1 1 1) :d {e 1} f x}");
    assert_eq!(load("`(a {:b c})"), "(a {:b c})");
    assert_eq!(load("(let ((x 1)) `(a `(b {:c ,(d ,x)})))"), "(a `(b {:c ,(d 1)}))");
}

#[test]
fn a_template_splices_nothing_into_a_tables_value() {
    assert_eq!(load("`{:a ,@(list 1)}"), "1:2: malformed backquote");
    assert_eq!(load("``{:a ,(b ,@(list 1 2))}"), "`{:a ,(b 1 2)}");
    assert_eq!(load("``{:a ,,@(list 1)}"), "1:3: malformed backquote");
}

#[test]
fn a_macro_takes_and_builds_tables() {
    assert_eq!(load("(macro m (t) `(list ,t ,(get t :a) {:b ,(get t :a)})) (m {:a (+ 1 2)})"), "({:a 3} 3 {:b 3})");
}

#[test]
fn macros_in_a_tables_values_expand() {
    assert_eq!(load("{:a (and 1 2) :b {:c (or false 3)}}"), "{:a 2 :b {:c 3}}");
}

#[test]
fn a_bare_name_in_a_table_names_the_table() {
    assert_eq!(load("(list\n  {:a 1\n   :b x})"), "2:3: undefined variable: x");
    assert_eq!(load("{:a\n (first x)}"), "2:2: undefined variable: x");
    assert_eq!(load("(macro m (t) `(list ,t))\n(m\n {:a x})"), "3:2: undefined variable: x");
    assert_eq!(load("(macro m () '(list {:a x}))\n\n(m)"), "3:1: undefined variable: x");
}

#[test]
fn a_table_counts_as_one_level_of_nesting() {
    let nested = |levels: usize| format!("{}1{}", "{:a ".repeat(levels), "}".repeat(levels));
    assert_eq!(read(&nested(DEPTH_LIMIT)), nested(DEPTH_LIMIT));
    assert_eq!(load(&nested(DEPTH_LIMIT)), nested(DEPTH_LIMIT));
    let deeper = format!("1:{}: lists nested more than 1_000 deep", DEPTH_LIMIT * 4 + 1);
    assert_eq!(read(&nested(DEPTH_LIMIT + 1)), deeper);
}

#[test]
fn a_constant_table_compiles_to_a_constant() {
    let mut interpreter = interpreter();
    let listing = std::rc::Rc::new(std::cell::RefCell::new(String::new()));
    let into = std::rc::Rc::clone(&listing);
    interpreter.disassemble(move |text| into.borrow_mut().push_str(text));
    assert_eq!(shown(interpreter.load("{:a 'b :c {:d 1}}")), "{:a b :c {:d 1}}");
    assert!(listing.borrow().contains("constant {:a b :c {:d 1}} to 0\n"));
}

#[test]
fn expand_all_expands_the_values_of_a_table() {
    assert_eq!(
        load("(expand-all '(f {:a (and b c) :d {:e (and f g)}}))"),
        "(f {:a (if b c false) :d {:e (if f g false)}})"
    );
    assert_eq!(load("(expand-all '{a (and 1 2)})"), "{a (if 1 2 false)}");
}

#[test]
fn a_table_is_no_function_parameter_or_name() {
    assert_eq!(load("({:a 1} 2)"), "1:1: not a name: {:a 1}");
    assert_eq!(load("(fn f ({a b}) 1)"), "1:7: not a name: {a b}");
    assert_eq!(load("(let (({a b} 1)) 1)"), "1:7: not a name: {a b}");
    assert_eq!(load("(case 1 ({} 1))"), "1:9: malformed case");
}

#[test]
fn a_printed_table_reads_back_as_itself() {
    let text = "{:a (1 2) b \"x \\\" y\" 1.5 {c (d 'e)} true () () false}";
    assert_eq!(read(text), text);
    assert_eq!(load(&format!("(= '{text} '{})", read(text))), "true");
}
