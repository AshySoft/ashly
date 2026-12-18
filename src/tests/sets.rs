use super::{interpreter, load, read};
use crate::layout::Counted;
use crate::reader::DEPTH_LIMIT;
use crate::{HostValue, Value};

fn each(cases: &[(&str, &str)]) {
    for (text, shown) in cases {
        assert_eq!(load(text), *shown, "{text}");
    }
}

#[test]
fn a_set_literal_holds_its_bare_members_once_each_in_the_order_written() {
    each(&[
        ("#{elf 1 \"two\" :k true false () 1.5}", "#{elf 1 \"two\" :k true false () 1.5}"),
        ("#{}", "#{}"),
        ("'#{b a}", "#{b a}"),
        ("(list #{a} #{})", "(#{a} #{})"),
        ("{k #{a b}}", "{k #{a b}}"),
        ("(let ((elf 1)) #{elf})", "#{elf}"),
    ]);
    assert_eq!(read("#{a b} #{}"), "#{a b} #{}");
}

#[test]
fn the_reader_refuses_a_member_named_twice_or_no_set_can_hold() {
    each(&[
        ("#{a b a}", "1:7: named twice: a"),
        ("#{1 1.0}", "1:5: named twice: 1.0"),
        ("#{a\n (1 2)}", "2:2: not a key: (1 2)"),
        ("#{{a 1}}", "1:3: not a key: {a 1}"),
        ("#{[1]}", "1:3: not a key: [1]"),
        ("#{#{a}}", "1:3: not a key: #{a}"),
        ("#{,a}", "1:3: comma outside a backquote"),
    ]);
}

#[test]
fn an_unfinished_or_mismatched_set_is_refused() {
    each(&[("(a\n #{b 1", "2:2: unclosed set"), ("#{a)", "1:4: unmatched )"), ("#{a ']", "1:5: nothing after '")]);
}

#[test]
fn a_set_counts_as_one_level_of_nesting() {
    let nested = |levels: usize| format!("{}#{{}}{}", "(".repeat(levels - 1), ")".repeat(levels - 1));
    assert_eq!(read(&nested(DEPTH_LIMIT)), nested(DEPTH_LIMIT));
    let deeper = format!("1:{}: lists nested more than 1_000 deep", DEPTH_LIMIT + 1);
    assert_eq!(read(&nested(DEPTH_LIMIT + 1)), deeper);
}

#[test]
fn a_backquoted_set_fills_its_members_and_those_filled_in_equal_stand_once() {
    each(&[
        ("(let ((x 'orc) (xs '(1 2 1))) `#{elf ,x ,@xs})", "#{elf orc 1 2}"),
        ("(let ((x 1) (y 1.0)) `#{,x ,y})", "#{1}"),
        ("(let ((xs [3 4])) `#{,@xs 3})", "#{3 4}"),
        ("`#{a b}", "#{a b}"),
        ("(let ((x '(1))) `#{,x})", "1:17: not a key: (1)"),
        ("(let ((xs #{1})) `#{,@xs})", "1:19: not of type :sequence: #{1}"),
        ("'`#{,x ,@y a}", "`#{,x ,@y a}"),
        ("(let ((x 1)) `(a `#{,,x b}))", "(a `#{,1 b})"),
        ("(macro m (x) `#{,x 1}) (m 2)", "#{2 1}"),
    ]);
}

#[test]
fn set_of_makes_a_set_of_its_arguments_keeping_the_first_kind_of_each_number() {
    each(&[
        ("(set-of)", "#{}"),
        ("(set-of 'b 'a 'b)", "#{b a}"),
        ("(list (set-of 1 1.0) (set-of 1.0 1))", "(#{1} #{1.0})"),
        ("(set-of '(x y x)... [1 2]...)", "#{x y 1 2}"),
        ("(set-of '(1 2))", "1:1: not a key: (1 2)"),
        ("(set-of (fn () 1))", "1:1: not a key: #[function]"),
    ]);
}

#[test]
fn set_tells_a_set_and_its_type_is_set_in_collection_and_series() {
    each(&[
        ("(list (set? #{}) (set? {}) (set? '(a)) (type #{a}))", "(true false false :set)"),
        (
            "(list (type? #{} :set) (type? #{} :collection) (type? #{} :series) (type? #{} :sequence))",
            "(true true true false)",
        ),
        ("(type-groups :set)", "(:collection)"),
        ("(typecase #{} (:table 'table) (:set 'set))", "set"),
        ("(record r (s :set)) (list (r) (r :s #{a}))", "(#[r :s #{}] #[r :s #{a}])"),
        ("(record r (s :set)) (r :s {})", "1:21: not of type :set: {}, in field :s"),
    ]);
}

#[test]
fn has_finds_a_member_by_equality_and_refuses_what_no_set_can_hold() {
    each(&[
        (
            "(list (has? #{a b} 'b) (has? #{a b} 'c) (has? #{1} 1.0) (has? #{\"x\"} \"x\") (has? #{} ()))",
            "(true false true true false)",
        ),
        ("(has? #{a} '(a))", "1:1: not a key: (a)"),
    ]);
}

#[test]
fn union_intersection_and_difference_keep_the_first_sets_order() {
    each(&[
        ("(union #{a b} #{c a} #{d})", "#{a b c d}"),
        ("(intersection #{a b c} #{c a} #{a c z})", "#{a c}"),
        ("(difference #{a b c} #{b} #{z})", "#{a c}"),
        ("(list (union #{a}) (intersection #{a}) (difference #{a}))", "(#{a} #{a} #{a})"),
        ("(list (union #{1} #{1.0 2}) (intersection #{1.0} #{1}) (difference #{1 2} #{2.0}))", "(#{1 2} #{1.0} #{1})"),
        ("(list (union #{} #{}) (intersection #{a} #{}) (difference #{} #{a}))", "(#{} #{} #{})"),
        ("(let ((sets (list #{a} #{b}))) (union sets...))", "#{a b}"),
    ]);
}

#[test]
fn intersection_and_difference_over_fewer_other_members_keep_the_first_sets_members_and_order() {
    let made = "(const s (collect (range 1 40) :as #{}))";
    each(&[
        (&format!("{made} (collect (intersection s #{{30.0 3 20 99}}))"), "(3 20 30)"),
        (&format!("{made} (collect (intersection s #{{7 3 5}} #{{5 7 11 13 99}}))"), "(5 7)"),
        (&format!("{made} (collect (difference s (collect (range 4 39) :as #{{}}) #{{1.0 99}}))"), "(2 3 40)"),
        (&format!("{made} (intersection #{{5 1 4}} #{{4.0 1.0 2 3 6}} s)"), "#{1 4}"),
        (&format!("{made} (difference #{{5 1 4 0}} #{{4.0 2 3 6}} s)"), "#{0}"),
        (
            &format!("{made} (let ((u (append s 'z))) (list (intersection s #{{2 1 z}}) (length s) (length u)))"),
            "(#{1 2} 40 41)",
        ),
        (&format!("{made} (let ((u (append s 'z))) (list (difference u s) (length s) (length u)))"), "(#{z} 40 41)"),
        ("(let ((s (collect 40 :as #{}))) (set s (intersection s #{3 1})) (set s (append s 2)) s)", "#{1 3 2}"),
        (
            "(let ((s (collect 40 :as #{}))) (set s (difference s (collect 38 :as #{}))) (set s (append s 0)) s)",
            "#{38 39 0}",
        ),
    ]);
}

#[test]
fn the_set_operations_take_sets_alone() {
    for call in ["(union #{a} x)", "(intersection #{a} x)", "(difference #{a} x)", "(union x #{a})", "(subset? x #{a})"]
    {
        for (other, shown) in [("'(a)", "(a)"), ("{a 1}", "{a 1}"), ("[1]", "[1]"), ("'a", "a")] {
            assert_eq!(load(&call.replace('x', other)), format!("1:1: not of type :set: {shown}"), "{call}");
        }
    }
    for name in ["union", "intersection", "difference", "subset?", "set?"] {
        assert_eq!(load(&format!("({name})")), format!("1:1: wrong number of arguments: {name}"));
    }
    assert_eq!(load("(subset? #{a} #{a} #{a})"), "1:1: wrong number of arguments: subset?");
}

#[test]
fn subset_tells_whether_the_other_holds_every_member() {
    each(&[(
        "(list (subset? #{a} #{a b}) (subset? #{a c} #{a b}) (subset? #{} #{a}) (subset? #{a} #{a}) (subset? #{a b} #{a}) (subset? #{1} #{1.0}))",
        "(true false true true false true)",
    )]);
}

#[test]
fn append_without_and_only_add_drop_and_keep_members() {
    each(&[
        ("(append #{a} 'b 'a '(c d)... #{e}... [f]...)", "#{a b c d e f}"),
        ("(append #{1} 1.0 2)", "#{1 2}"),
        ("(without #{a b c} 'b 'z)", "#{a c}"),
        ("(only #{a b c} 'c 'a 'z)", "#{a c}"),
        ("(append #{a} '(1))", "1:1: not a key: (1)"),
        ("(append #{a} 'b...)", "1:1: not of type :sequence, :table or :set: b"),
        ("(without #{a} '(1))", "1:1: not a key: (1)"),
        ("(only #{a} {})", "1:1: not a key: {}"),
        ("(append '(a) #{b c}... ) ", "(a b c)"),
        ("(append [a] #{b}...)", "[a b]"),
        ("(append (vector :uint8 1) #{2 3}...)", "[1 2 3]"),
    ]);
}

#[test]
fn a_change_that_fails_leaves_the_set_as_it_was() {
    each(&[
        ("(let ((s #{a})) (try (set s (append s 'b '(1))) (fn (e k) ())) s)", "#{a}"),
        ("(let ((s #{a})) (try (set s (union s #{b} 1)) (fn (e k) ())) s)", "#{a}"),
        ("(let ((s #{a b})) (try (set s (without s 'a '(1))) (fn (e k) ())) s)", "#{a b}"),
        ("(let ((s #{a b})) (try (set s (only s 'a '(1))) (fn (e k) ())) s)", "#{a b}"),
    ]);
}

#[test]
fn a_set_made_from_another_leaves_the_other_as_it_was() {
    let changes = [
        "(append s 'z)",
        "(without s 'a)",
        "(only s 'b)",
        "(union s #{z})",
        "(intersection s #{b})",
        "(difference s #{a})",
    ];
    for change in changes {
        for start in ["#{a b}", "(append (collect 40 :as #{}) 'a 'b)"] {
            let text =
                format!("(let ((s {start}) (u ())) (set u s s {change}) (list (has? u 'a) (has? u 'b) (has? u 'z)))");
            assert_eq!(load(&text), "(true true false)", "{change} of {start}");
        }
    }
    let text = "(let ((s #{})) (for (i 100) (set s (append s i))) (for (i 50) (set s (without s (* i 2)))) s)";
    assert_eq!(load(&format!("(length {text})")), "50");
    assert_eq!(load(&format!("(= {text} (collect (filter 'odd? 100) :as #{{}}))")), "true");
}

#[test]
fn a_large_set_keeps_its_order_and_finds_and_drops_every_member() {
    let made = "(const s (collect (range 1 300) :as #{}))";
    each(&[
        (
            &format!("{made} (list (length s) (every? (fn (n) (has? s n)) (range 1 300)) (has? s 0))"),
            "(300 true false)",
        ),
        (&format!("{made} (= (collect s) (range 1 300))"), "true"),
        (&format!("{made} (collect (without s (range 2 299)...))"), "(1 300)"),
        (&format!("{made} (collect (intersection s #{{5 299 1000}}))"), "(5 299)"),
        (&format!("{made} (length (difference s (collect (range 1 150) :as #{{}})))"), "150"),
        (&format!("{made} (= s (collect (reverse (range 1 300)) :as #{{}}))"), "true"),
        (
            &format!("{made} (list (subset? (set-of 7 8) s) (subset? s (set-of 7 8)) (subset? s s))"),
            "(true false true)",
        ),
        (&format!("{made} (take (append (only s 3 1 2) 0) 4)"), "#{1 2 3 0}"),
    ]);
}

#[test]
fn sets_are_equal_with_the_same_members_in_any_order() {
    each(&[
        ("(list (= #{a b} #{b a}) (= #{a} #{a b}) (= #{1} #{1.0}) (= #{} #{}))", "(true false true true)"),
        ("(list (= #{a} '(a)) (= #{a} [a]) (= #{a} {a ()}) (= #{} ()))", "(false false false false)"),
        ("(list (= (list #{a b}) (list #{b a})) (distinct (list #{a b} #{b a} #{c})))", "(true (#{a b} #{c}))"),
        ("(< #{a} #{b})", "1:1: can't be ordered: #{a}"),
        ("(sort (list #{b} #{a}))", "1:1: can't be ordered: #{b}"),
        ("{#{a} 1}", "1:2: not a key: #{a}"),
    ]);
}

#[test]
fn the_series_functions_go_over_a_sets_members_and_keep_its_kind() {
    each(&[
        ("(let ((seen ())) (for (m #{c a b}) (set seen (cons m seen))) seen)", "(b a c)"),
        (
            "(list (filter 'odd? #{1 2 3}) (remove 'odd? #{1 2 3}) (separate 'odd? #{1 2 3}))",
            "(#{1 3} #{2} (#{1 3} #{2}))",
        ),
        (
            "(list (take #{a b c} 2) (drop #{a b c} -1) (slice #{a b c} :from 1) (cut #{a b c}))",
            "(#{a b} #{a b} #{b c} (#{a b} #{c}))",
        ),
        (
            "(list (sort #{3 1 2}) (sort #{3 1 2} :reverse true) (partition #{a b c} 2))",
            "(#{1 2 3} #{3 2 1} (#{a b} #{c}))",
        ),
        ("(list (take-while 'symbol? #{a b 1 c}) (drop-until 'int? #{a 1 b}))", "(#{a b} #{b})"),
        (
            "(list (map 'identity #{a b}) (zip #{a b} '(1 2)) (chain (list #{a} '(b))) (reduce '+ #{1 2 3} 0))",
            "((a b) ((a 1) (b 2)) (a b) 6)",
        ),
        (
            "(list (count 'odd? #{1 2 3}) (find 'even? #{1 2 3}) (position 'even? #{1 2 3}) (any? 'even? #{1}))",
            "(2 2 1 false)",
        ),
        (
            "(list (length #{a b}) (empty? #{}) (empty? #{a}) (join #{\"a\" \"b\"} :separator \",\"))",
            "(2 true false \"a,b\")",
        ),
        (
            "(list (collect #{a b}) (collect #{a b} :as []) (collect (stream #{a b})) (collect (take (cycle #{a b}) 3)))",
            "((a b) [a b] (a b) (a b a))",
        ),
        (
            "(list (collect '(b a b 1 1.0) :as #{}) (collect 3 :as #{}) (collect (stream '(x x)) :as #{}))",
            "(#{b a 1} #{0 1 2} #{x})",
        ),
        ("(let ((s #{a})) (= (collect s :as #{}) s))", "true"),
        ("(collect '(a b) :as #{a})", "1:1: not empty: #{a}"),
        ("(collect '((1)) :as #{})", "1:1: not a key: (1)"),
        ("(interleave #{a b} '(1 2))", "#{a 1 b 2}"),
    ]);
}

#[test]
fn a_set_spreads_into_a_call_as_its_members() {
    each(&[("(list #{a b}...)", "(a b)"), ("(max #{1 5 2}...)", "5"), ("(+ #{}...)", "0")]);
}

#[test]
fn the_mapping_and_sequence_functions_refuse_a_set() {
    each(&[
        ("(get #{a} 'a)", "1:1: not of type :sequence, :table or a record: #{a}"),
        ("(has-key? #{a} 'a)", "1:1: not of type :sequence, :table or a record: #{a}"),
        ("(put #{a} 'a 1)", "1:1: not of type :sequence, :table or a record: #{a}"),
        ("(with #{a} #{b})", "1:1: not of type :list, :table or a record: #{a}"),
        ("(keys #{a})", "1:1: not of type :list, :table or a record: #{a}"),
        ("(nth #{a} 0)", "1:1: not of type :sequence or :string: #{a}"),
        ("(first #{a})", "1:1: not of type :list: #{a}"),
        ("(reverse #{a})", "1:1: not of type :sequence or :string: #{a}"),
        ("(distinct #{a})", "1:1: not of type :sequence, :string or :stream: #{a}"),
        ("(search #{a} '(a))", "1:1: not of type :sequence, :string, :int or :stream: #{a}"),
        ("(+ #{1} 1)", "1:1: not of type :number: #{1}"),
    ]);
}

#[test]
fn a_set_error_is_of_kind_type_or_value() {
    each(&[("(try (union #{} 1) (fn (e k) k))", ":type"), ("(try (set-of '(1)) (fn (e k) k))", ":value")]);
}

#[test]
fn a_method_is_chosen_by_a_set_argument() {
    each(&[(
        "(method kind ([s :set]) 'set) (method kind ([t :table]) 'table) (method kind ([c :collection]) 'other)
         (list (kind #{}) (kind {}) (kind '()) (kind #{a}))",
        "(set table other set)",
    )]);
}

#[test]
fn a_host_reads_a_sets_members_as_elements() {
    let mut interpreter = interpreter();
    let set = interpreter.load("#{3 \"a\" 1}").unwrap();
    let members = set.elements().map(|elements| HostValue::list(elements).unwrap().to_string());
    assert_eq!(members.as_deref(), Some("(3 \"a\" 1)"));
}

#[test]
fn a_cycle_through_a_comma_in_a_set_is_freed_when_its_call_returns() {
    let mut interpreter = interpreter();
    let Ok(Value::Function(held)) = interpreter.load("(const held (fn () 1)) held").map(HostValue::into_value) else {
        panic!("a function");
    };
    interpreter.load("(let ((kept held) (b 1)) (set b `(x `#{,,(fn () (list b kept))})) 1)").unwrap();
    assert_eq!(Counted::count(&held), 2);
}

#[test]
fn only_finds_each_value_by_its_hash_and_a_set_is_a_subset_of_itself() {
    let kept = "(let ((s (collect 200_000 :as #{})) (k (collect (range 0 200_000 :by 10)))) (length (only s k...)))";
    assert_eq!(load(kept), "20_000");
    each(&[("(only #{1 2 3} 3.0 1)", "#{1 3}"), ("(let ((s (collect 10 :as #{}))) (subset? s s))", "true")]);
}
