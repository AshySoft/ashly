use super::{LONG, digits, load};
use crate::sort::arranged;

fn each(cases: &[(&str, &str)]) {
    for (form, shown) in cases {
        assert_eq!(load(form), *shown, "{form}");
    }
}

#[test]
fn sort_gives_items_in_order_as_their_kind() {
    each(&[
        ("(list (sort '(3 1 2)) (sort ()) (sort '(1)) (sort 3))", "((1 2 3) () (1) (0 1 2))"),
        ("(list (sort \"élan\") (sort \"\"))", "(\"alné\" \"\")"),
        ("(list (sort {b 2 a 3}) (sort {}) (sort {b 1 a '(x)}))", "({a 3 b 2} {} {a (x) b 1})"),
        ("(let ((l '(2 1))) (list (sort l) l))", "((1 2) (2 1))"),
        (&format!("(= (sort (reverse (range 1 {LONG}))) (range 1 {LONG}))"), "true"),
    ]);
}

#[test]
fn each_kind_has_its_order() {
    each(&[
        ("(sort '(2 1.5 -1 2.5 -0.5 2.0))", "(-1 -0.5 1.5 2 2.0 2.5)"),
        ("(sort '(9007199254740993 9007199254740992.0))", "(9_007_199_254_740_992.0 9_007_199_254_740_993)"),
        (
            "(list (sort '(\"elf\" \"Orc\" \"ant\" \"\")) (sort '(orc elf)) (sort '(:b :a)))",
            "((\"\" \"Orc\" \"ant\" \"elf\") (elf orc) (:a :b))",
        ),
        ("(sort '(true false true))", "(false true true)"),
        ("(sort '((1 b) () (1) (0 c) (1 a) ((2)) (1 a 0)))", "1:1: can't be ordered: (2)"),
        ("(sort '((1 b) () (1) (0 c) (1 a) (1 a 0)))", "(() (0 c) (1) (1 a) (1 a 0) (1 b))"),
        ("(sort '(((2) 1) ((1 5) 1) ((1) 2)))", "(((1) 2) ((1 5) 1) ((2) 1))"),
    ]);
}

#[test]
fn by_gives_what_is_ordered() {
    each(&[
        (
            "(list (sort '(\"bb\" \"a\" \"cc\") :by 'length) (sort '(1 -2 -3) :by 'abs))",
            "((\"a\" \"bb\" \"cc\") (1 -2 -3))",
        ),
        ("(sort {a 3 b 2} :by (fn ((_ v)) v))", "{b 2 a 3}"),
        ("(let ((n 0)) (sort '(3 1 2) :by (fn (x) (set n (+ n 1)) x)) n)", "3"),
        (
            "(list (sort '(1 2 3 4) :by 'even?) (sort 4 :by '-) (sort \"bac\" :by 'keyword))",
            "((1 3 2 4) (3 2 1 0) \"abc\")",
        ),
    ]);
}

#[test]
fn equal_items_keep_their_places() {
    each(&[
        ("(sort '((1 b) (0 c) (1 a) (0 a)) :by 'first)", "((0 c) (0 a) (1 b) (1 a))"),
        ("(sort '((1 b) (0 c) (1 a) (0 a)) :by 'first :reverse true)", "((1 b) (1 a) (0 c) (0 a))"),
        ("(list (sort '(1.0 1 0)) (sort '(1.0 1 0) :reverse true))", "((0 1.0 1) (1.0 1 0))"),
        (
            "(list (sort '(3 1 2) :reverse true) (sort {b 2 a 3} :reverse true) (sort \"elf\" :reverse true))",
            "((3 2 1) {b 2 a 3} \"lfe\")",
        ),
    ]);
}

#[test]
fn sort_of_a_stream_is_a_stream() {
    each(&[
        (
            "(let ((n 0) (g (sort (map (fn (x) (set n (+ n 1)) (- 0 x)) (stream 3))))) (list n (stream? g) (collect g) n (call g 'x)))",
            "(0 true (-2 -1 0) 3 x)",
        ),
        ("(collect (sort (stream '(\"bb\" \"a\")) :by 'length :reverse true))", "(\"bb\" \"a\")"),
    ]);
}

#[test]
fn what_has_no_order_is_an_error() {
    for (call, error) in [
        ("(sort '(1 a))", "can't be ordered: a"),
        ("(sort '(a 1))", "can't be ordered: 1"),
        ("(sort '(:a a))", "can't be ordered: a"),
        ("(sort '(1 2 \"a\" 3))", "can't be ordered: \"a\""),
        ("(sort '({a 1}))", "can't be ordered: {a 1}"),
        ("(sort (list (fn () 1) 2))", "can't be ordered: #[function]"),
        ("(sort '((1 a) (1 2)))", "can't be ordered: a"),
        ("(sort '((1 2) (1 a)))", "can't be ordered: a"),
        ("(sort '(1 2) :by (fn (x) {a x}))", "can't be ordered: {a 1}"),
        ("(sort {a 1 :b 2})", "can't be ordered: :b"),
        ("(sort 'a)", "not of type :series: a"),
        ("(sort '(1) 2)", "not a keyword: 2"),
        ("(sort)", "wrong number of arguments: sort"),
    ] {
        assert_eq!(load(&format!("(list\n  {call})")), format!("2:3: {error}"), "{call}");
    }
}

#[test]
fn many_values_of_mixed_kinds_are_refused_and_never_a_crash() {
    each(&[
        (
            &format!("(sort (map (fn (n) (list 1 (if (even? (mod (* n 7919) 13)) n 'a))) {LONG}))"),
            "1:1: can't be ordered: a",
        ),
        (&format!("(length (sort (map (fn (n) (mod (* n 7919) 1009)) {LONG})))"), &digits(LONG)),
    ]);
}

#[test]
fn comparisons_go_by_the_order_of_sort() {
    each(&[
        (
            "(list (< \"ant\" \"elf\") (< \"elf\" \"ant\") (< \"elf\" \"elf\") (< \"Orc\" \"ant\"))",
            "(true false false true)",
        ),
        (
            "(list (<= \"a\" \"e\" \"z\") (<= \"a\" \"E\" \"z\") (>= \"b\" \"b\" \"a\") (> \"b\" \"b\"))",
            "(true false true false)",
        ),
        ("(filter (fn (c) (<= \"a\" c \"z\")) \"Elf-King\")", "\"lfing\""),
        ("(list (> 'orc 'elf) (< :a :b) (< false true) (>= true false))", "(true true true true)"),
        (
            "(list (< '(1 2) '(1 3)) (< '(1) '(1 0)) (< () '(1)) (<= '(1) '(1.0)) (< '(1) '(1.0)))",
            "(true true true true false)",
        ),
        (
            "(list (< 1 1.5 2) (<= 9007199254740992.0 9007199254740993) (< \"a\") (< 'a) (< '(a)))",
            "(true true true true true)",
        ),
    ]);
}

#[test]
fn min_and_max_go_by_the_order_of_sort() {
    each(&[
        ("(list (min \"elf\" \"ant\" \"orc\") (max \"elf\" \"ant\" \"orc\") (min \"a\"))", "(\"ant\" \"orc\" \"a\")"),
        ("(list (max 'elf 'orc) (min :b :a) (max false true) (min '(2) '(1 5) '(1)))", "(orc :a true (1))"),
        ("(list (max '(1) '(1.0)) (min '(1.0) '(1)))", "((1) (1.0))"),
    ]);
}

#[test]
fn comparisons_of_what_has_no_order_are_errors() {
    for (call, error) in [
        ("(< 1 \"a\")", "can't be ordered: \"a\""),
        ("(> 'a 1)", "can't be ordered: 1"),
        ("(<= \"b\" \"a\" 'c)", "can't be ordered: c"),
        ("(>= 1 0 ())", "can't be ordered: ()"),
        ("(< {a 1} {a 2})", "can't be ordered: {a 1}"),
        ("(< {a 1})", "can't be ordered: {a 1}"),
        ("(< '(1 a) '(1 2))", "can't be ordered: a"),
        ("(< '(2) '(1) '(a))", "can't be ordered: a"),
        ("(max '(1) '(a))", "can't be ordered: a"),
        ("(min 1 \"a\")", "can't be ordered: \"a\""),
        ("(<)", "wrong number of arguments: <"),
    ] {
        assert_eq!(load(&format!("(list\n  {call})")), format!("2:3: {error}"), "{call}");
    }
}

#[test]
fn items_of_every_arrangement_are_put_in_order_with_equal_ones_in_their_places() {
    let mixed = |at: usize| at.wrapping_mul(2_654_435_761) >> 7;
    let arrangements: [(&str, &dyn Fn(usize) -> usize); 10] = [
        ("mixed", &mixed),
        ("rising", &|at| at),
        ("falling", &|at| usize::MAX - at),
        ("equal", &|_| 7),
        ("two values", &|at| mixed(at) % 2),
        ("few values", &|at| mixed(at) % 30),
        ("rising to a mixed end", &|at| if at < 900 { at } else { mixed(at) % 1000 }),
        ("teeth", &|at| at % 130),
        ("falling teeth", &|at| 130 - at % 130),
        ("rising with mixed stretches", &|at| if at / 100 % 3 == 1 { mixed(at) % 5000 } else { at }),
    ];
    for (arrangement, key) in arrangements {
        for length in [0, 1, 2, 3, 15, 16, 17, 18, 63, 64, 65, 200, 1000, 5000] {
            let items: Vec<(usize, usize)> = (0..length).map(|at| (key(at), at)).collect();
            let mut expected = items.clone();
            expected.sort_by_key(|&(key, _)| key);
            let ordered = arranged(items, &mut |one, other| Ok(one.0 < other.0));
            assert!(ordered.is_ok_and(|ordered| ordered == expected), "{arrangement} of {length}");
        }
    }
}

#[test]
fn items_whose_order_is_made_against_the_sort_take_bounded_comparisons() {
    const COUNT: usize = 20_000;
    let (mut keys, mut settled, mut last) = (vec![COUNT; COUNT], 0, 0);
    let mut compared = 0_usize;
    let ordered = arranged((0..COUNT).collect(), &mut |one: usize, other: usize| {
        compared += 1;
        if keys[one] == COUNT && keys[other] == COUNT {
            keys[if one == last { one } else { other }] = settled;
            settled += 1;
        }
        if keys[one] == COUNT {
            last = one;
        } else if keys[other] == COUNT {
            last = other;
        }
        Ok(keys[one] < keys[other])
    });
    assert!(ordered.is_ok_and(|ordered| ordered.is_sorted_by_key(|&at| keys[at])));
    assert!(compared < COUNT * 200, "{compared}");
}

#[test]
fn comparisons_that_contradict_each_other_never_crash() {
    for length in [5, 17, 100, 3000] {
        let mut seed = 42_u64;
        let ordered = arranged((0..length).collect::<Vec<usize>>(), &mut |_, _| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            Ok(seed >> 63 == 1)
        });
        let mut ordered = ordered.unwrap_or_default();
        ordered.sort_unstable();
        assert!(ordered.into_iter().eq(0..length), "{length}");
    }
}
