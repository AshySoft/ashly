use std::cell::RefCell;
use std::rc::Rc;

use super::{in_files, interpreter};

fn disassembled(text: &str) -> Vec<String> {
    let mut interpreter = interpreter();
    let listings = Rc::new(RefCell::new(Vec::new()));
    let into = Rc::clone(&listings);
    interpreter.disassemble(move |listing| into.borrow_mut().push(listing.to_owned()));
    interpreter.load_file("a.ash", text).unwrap();
    listings.take().iter().map(|listing| in_files(listing)).collect()
}

#[test]
fn each_top_level_form_lists_its_instructions_beside_their_lines_and_columns() {
    let listings = disassembled("(const a '(1))\n(cons (first a)\n  (rest a))");
    let first = "top level a.ash:1:1\n     0  1:10      constant (1) to 0\n     1  1:1       define-const a\n     \
        2  1:1       constant a to 0\n     3  1:1       return 0\n";
    let second = "top level a.ash:2:1\n     0  2:7       constant (1) to 0\n     1  2:7       first 0 to 0\n     \
        2  3:3       constant (1) to 1\n     3  3:3       rest 1 to 1\n     4  2:1       cons 0 1 to 0\n     \
        5  2:1       return 0\n";
    assert_eq!(listings, [first, second]);
}

#[test]
fn each_function_lists_after_the_form_holding_it() {
    let listings = disassembled("(fn f (x) (flet ((g () x)) (fn () (g))))");
    let titles: Vec<&str> = listings[0].lines().filter(|line| !line.starts_with(' ') && !line.is_empty()).collect();
    assert_eq!(titles, ["top level a.ash:1:1", "fn f a.ash:1:1", "fn a.ash:1:28", "flet g a.ash:1:18"]);
}

#[test]
fn a_call_ending_a_function_lists_as_a_tail_call() {
    let listing = disassembled("(fn f (n) (if n (f n) (list (f n))))").remove(0);
    assert!(listing.contains("call f 1 at 1 tail\n"), "{listing}");
    assert!(listing.contains("call f 1 at 1\n"), "{listing}");
}

fn body(form: &str) -> Vec<String> {
    let listing = disassembled(&format!("(require (ashly math)) (require (ashly bits)) (fn f (a) {form})")).remove(0);
    let body = listing.lines().skip_while(|line| !line.starts_with("fn f")).skip(1);
    body.map(|line| line[18..].to_owned()).collect()
}

#[test]
fn a_call_of_constant_numbers_lists_as_its_value() {
    for (form, value) in [
        ("(/ math:pi 2)", "1.5707963267948966"),
        ("(* 2 int8-max)", "254"),
        ("(pow 2 (+ 3 5))", "256"),
        ("(+)", "0"),
        ("(- (floor 2.7))", "-2.0"),
        ("(math:log 8 :base 2)", "3.0"),
        ("(min 3 1.5 (max 1 2))", "1.5"),
        ("(math:sin (/ math:pi 2))", "1.0"),
        ("(math:atan 2 :x 0)", "1.5707963267948966"),
        ("(bits:or (bits:<< 1 4) (bits:field 0xabcd :from 12))", "26"),
        ("(gcd 12 18)", "6"),
        ("(lcm 4 6)", "12"),
        ("(mod -7 2)", "1"),
        ("(int (round 2.5))", "2"),
        ("(float64 (abs -3))", "3.0"),
        ("(< 1 math:pi 4)", "true"),
        ("(even? (ceiling 3))", "false"),
        ("(odd? 3)", "true"),
        ("(zero? (- 2 2))", "true"),
    ] {
        assert_eq!(body(form), [&format!("constant {value} to 1"), "return 1"], "{form}");
    }
}

#[test]
fn a_call_of_constant_numbers_folds_where_it_stands() {
    assert_eq!(body("(* a (/ math:pi 2))"), ["constant 1.5707963267948966 to 2", "arithmetic * 0 2 to 1", "return 1"]);
    assert_eq!(body("(list (+ 1 2))"), ["constant 3 to 1", "builtin list 1 at 1", "return 1"]);
    let macro_call = "(require (ashly math)) (macro m (x) `(* ,x (/ math:pi 2))) (fn f () (m 4))";
    assert!(disassembled(macro_call).concat().contains("constant 6.283185307179586 to 0\n"));
}

#[test]
fn a_constant_is_put_in_place_and_folds_as_a_literal_does() {
    let listing = disassembled("(const k 3) (const l '(1)) (fn f (a) (list l (* a (+ k 1))))").concat();
    assert!(listing.contains("constant (1) to 1\n"), "{listing}");
    assert!(listing.contains("arithmetic * 0 with 4 to 2\n"), "{listing}");
}

#[test]
fn a_call_that_would_be_an_error_is_left_to_run() {
    for (form, call) in [
        ("(/ 1 0)", "arithmetic / 1 with 0 to 1"),
        ("(pow 2 1000000)", "builtin pow 2 at 1"),
        ("(+ 1 :a)", "arithmetic + 1 2 to 1"),
        ("(abs)", "builtin abs 0 at 1"),
        ("(math:log 0)", "builtin math:log 1 at 1"),
        ("(bits:>> 1 -1)", "builtin bits:>> 2 at 1"),
        ("(even? 1.5)", "builtin even? 1 at 1"),
    ] {
        let listed = body(form);
        assert_eq!(listed[listed.len() - 2..], [call, "return 1"], "{form}");
    }
}

#[test]
fn a_call_of_anything_but_constant_numbers_is_left_to_run() {
    for (form, call) in [
        ("(+ a 1)", "arithmetic + 0 with 1 to 1"),
        ("(let ((float64-max 1)) (+ float64-max 1))", "arithmetic + 1 with 1 to 2"),
        ("(list 1 2)", "builtin list 2 at 1"),
        ("(number? 1)", "builtin number? 1 at 1"),
        ("(identity 1)", "builtin identity 1 at 1"),
        ("(not 1)", "not 1 to 1"),
    ] {
        assert!(body(form).contains(&call.to_owned()), "{form}: {:?}", body(form));
    }
}

#[test]
fn a_variable_is_taken_where_it_is_read_last() {
    assert_eq!(body("(list a a)"), ["get 0 to 1", "take 0 to 2", "builtin list 2 at 1", "return 1"]);
    let changed = ["take 0 to 1", "constant 1 to 2", "builtin append 2 at 1", "take 1 to 0", "return 0"];
    assert_eq!(body("(begin (set a (append a 1)) a)"), changed);
    assert!(body("(for (i 3) (append a 1))").contains(&"get 0 to 5".to_owned()));
    assert!(body("(for (i 3) (set a (list a)))").contains(&"take 0 to 5".to_owned()));
    assert!(body("(while a (append a 1))").iter().all(|op| !op.starts_with("take 0")));
}

#[test]
fn a_variable_read_again_later_is_lent_to_a_builtin_that_changes_nothing() {
    let lent = ["take 0 to 1", "constant 1 to 2", "builtin has-key? 2 at 1 lent 0", "clear 1 at 1", "return 0"];
    assert_eq!(body("(begin (has-key? a 1) a)"), lent);
    let lent = [
        "get 0 to 1",
        "take 0 to 2",
        "builtin has-key? 2 at 1 lent 0",
        "take 0 to 2",
        "builtin list 2 at 1",
        "return 1",
    ];
    assert_eq!(body("(list (has-key? a a) a)"), lent);
    let later = ["get 0 to 1", "take 0 to 2", "builtin length 1 at 2 lent 0", "builtin has-key? 2 at 1"];
    assert_eq!(body("(list (has-key? a (length a)) a)")[..4], later);
    assert_eq!(body("(list (append a 1) a)")[..3], ["get 0 to 1", "constant 1 to 2", "builtin append 2 at 1"]);
}

#[test]
fn a_branch_that_never_reads_the_holder_of_a_change_waiting_on_it_clears_the_holder() {
    let counted = body("(let ((k 'x)) (put a k (if (has-key? a k) (get a k) 0)))");
    assert_eq!(counted[7..11], ["get-at 0 1 to 4", "jump 11", "clear 1 at 0", "constant 0 to 4"]);
    let listed = body("(let ((k 'x)) (string a (if (has-key? a k) (get a k) 0)))");
    assert!(listed.iter().all(|op| !op.starts_with("clear")));
}

#[test]
fn a_variable_is_read_and_set_where_it_stands() {
    assert_eq!(body("(+ a 1)"), ["arithmetic + 0 with 1 to 1", "return 1"]);
    assert_eq!(body("(begin (set a (+ a 1)) a)"), ["arithmetic + 0 with 1 to 0", "return 0"]);
}

#[test]
fn a_get_of_a_constant_key_reads_its_holder_where_it_stands() {
    assert_eq!(body("(get a 'x)"), ["get-key 0 x to 1", "return 1"]);
    assert_eq!(body("(list (get a :k) a)")[..2], ["get-key 0 :k to 1", "take 0 to 2"]);
}

#[test]
fn a_get_of_any_key_reads_its_holder_and_key_where_they_stand() {
    assert_eq!(body("(list (get a a) a)"), ["get-at 0 0 to 1", "take 0 to 2", "builtin list 2 at 1", "return 1"]);
    assert_eq!(body("(get (list a) (length a))")[3..], ["builtin length 1 at 2", "get-at 1 2 to 1", "return 1"]);
}

#[test]
fn a_put_of_a_constant_key_writes_where_its_holder_stands() {
    assert_eq!(body("(begin (set a (put a 0 1)) a)"), ["constant 1 to 2", "put-key 0 0 2 to 0", "return 0"]);
    assert_eq!(body("(put a 'x (get a 'y))"), ["get 0 to 1", "get-key 0 y to 2", "put-key 1 x 2 to 1", "return 1"]);
}

#[test]
fn a_comparison_deciding_a_branch_jumps_by_itself() {
    let listed =
        ["jump-unless < 0 with 2 to 2", "return 0", "arithmetic - 0 with 1 to 1", "call f 1 at 1 tail", "return 1"];
    assert_eq!(body("(if (< a 2) a (f (- a 1)))"), listed);
}

#[test]
fn and_or_and_not_deciding_a_branch_jump_straight_to_its_choice() {
    let tests = ["jump-unless < 0 with 2 to 4", "jump-when = 0 with 3 to 4"];
    assert_eq!(body("(if (and (< a 2) (not (= a 3))) 1 2)")[..2], tests);
    let tests = ["jump-when < 0 with 2 to 2", "jump-unless > 0 with 9 to 4"];
    assert_eq!(body("(if (or (< a 2) (> a 9)) 1 2)")[..2], tests);
}

#[test]
fn a_loop_tests_for_its_end_after_each_turn() {
    let listed =
        ["constant 3 to 1", "walk", "jump 4", "arithmetic + 0 4 to 0", "loop 1 to 3", "again 1 to 3", "return 1"];
    assert_eq!(body("(for (i 3) (set a (+ a i)))"), listed);
}

#[test]
fn a_call_of_cores_next_asks_the_stream_where_it_stands() {
    assert_eq!(body("(next a)"), ["take 0 to 1", "ask", "asked", "return 1"]);
    assert_eq!(body("(next a a)")[2], "call next 2 at 1 tail");
}

#[test]
fn a_held_variable_is_updated_by_what_makes_its_value_from_it() {
    for (form, op) in [
        ("(fn () (set a (put a 0 1)))", "update captured 0 put\n"),
        ("(begin (fn () a) (set a (append a a...)))", "update cell 0 append\n"),
        ("(fn () (set a (put (list a) 0 1)))", "set-captured 0 from 0\n"),
    ] {
        let listing = disassembled(&format!("(fn f (a) {form})")).concat();
        assert!(listing.contains(op), "{listing}");
    }
}

#[test]
fn only_a_typed_parameter_is_checked_at_the_call_after_its_default_and_where_it_is_set() {
    let listing = disassembled("(fn f ((n : :int) m (:k : :int) 1 :j 2) (set m (+ m 1)) (set n (+ n 1)))").concat();
    let body: Vec<&str> =
        listing.lines().skip_while(|line| !line.starts_with("fn f")).skip(1).map(|line| &line[18..]).collect();
    let typed: Vec<&str> = body.iter().copied().filter(|op| op.starts_with("typed")).collect();
    assert_eq!(typed, ["typed 0 n", "typed 2 k", "typed 4 n"], "{listing}");
    assert!(body.contains(&"arithmetic + 1 with 1 to 1"), "{listing}");
}

#[test]
fn a_declared_local_is_checked_where_it_takes_a_value_and_a_result_before_each_return() {
    let listing =
        disassembled("(fn f (v) (declare (n :int) :result :int) (let ((n v)) (set n (+ n 1)) (if v n (f n))))")
            .concat();
    let body: Vec<&str> =
        listing.lines().skip_while(|line| !line.starts_with("fn f")).skip(1).map(|line| &line[18..]).collect();
    let typed: Vec<&str> =
        body.iter().copied().filter(|op| op.starts_with("typed") || op.starts_with("return")).collect();
    let checked = ["typed 1 n", "typed 2 n", "typed 2 result of f", "return 2", "typed 2 result of f", "return 2"];
    assert_eq!(typed, checked, "{listing}");
    assert!(body.iter().any(|op| op.starts_with("call f 1") && op.ends_with(" tail")), "{listing}");
}

#[test]
fn a_declared_result_is_checked_once_on_each_path_leaving_the_function() {
    let paths = [
        ("(let ((y x)) y)", 1, 1),
        ("(g x)", 1, 1),
        ("(case x (1 'a) (2 'b))", 3, 3),
        ("(try x (fn (e k) 2))", 2, 2),
        ("(return f x)", 2, 2),
        ("(return f (if x 'a 1)) 2", 3, 3),
        ("(block b (return b x))", 2, 2),
        ("(try (return f x) (fn (e k) 2)) 3", 2, 2),
        ("(try (return f (g x)) (fn (e k) 2)) 3", 2, 2),
        ("(+ 1 (try (return f x) (fn (e k) 2)))", 2, 2),
        ("(map (fn (y) (return f y)) x) 3", 1, 2),
        ("(defer 1) (return f x)", 1, 2),
        ("(block b (try (return b x) (fn (e k) 2)))", 2, 2),
        ("(block b (call (fn () (return b x))))", 1, 1),
    ];
    for (body, checks, returns) in paths {
        let listing = disassembled(&format!("(fn g (x) x) (fn f (x) (declare :result :int) {body})")).concat();
        let own: Vec<&str> = listing
            .lines()
            .skip_while(|line| !line.starts_with("fn f"))
            .skip(1)
            .take_while(|line| !line.is_empty())
            .map(|line| &line[18..])
            .collect();
        let checked = own.iter().filter(|op| op.starts_with("typed") && op.ends_with("result of f")).count();
        let returned = own.iter().filter(|op| op.starts_with("return")).count();
        assert_eq!((checked, returned), (checks, returns), "{body}\n{listing}");
    }
}

#[test]
fn a_reference_lists_as_the_function_itself_or_the_local_function_it_takes() {
    let listing = disassembled("(fn f () 1) (list #'f (flet ((g () 2)) #'g))").remove(1);
    assert!(listing.contains("constant #[function f] to 0\n"), "{listing}");
    assert!(listing.contains("local cell 0 0\n"), "{listing}");
}
