use super::{in_files, load, packages, shown, traced};
use crate::{ErrorKind, Interpreter};

fn entered(entries: &[&str]) -> String {
    let mut interpreter = packages();
    let last = entries.iter().map(|entry| shown(interpreter.load_entry(entry))).last();
    in_files(&last.unwrap_or_default())
}

const FOO: &str = "(require (pkg user1/foo))";

#[test]
fn an_entry_is_text_of_the_module_the_prompt_is_in() {
    assert_eq!(entered(&[FOO, "(in-module 'foo)", "(list (same 1 1) hits hits)"]), "(true 0 0)");
    assert_eq!(entered(&[FOO, "(in-module 'foo)", "(fn twice (x) (* x 2))"]), "twice");
    assert_eq!(entered(&[FOO, "(in-module 'foo)", "(require calls) (calls:ready)"]), "true");
}

#[test]
fn an_entry_requires_after_earlier_entries_ran_other_forms_and_gives_its_names_anew() {
    assert_eq!(entered(&["(+ 1 2)", "(require (ashly bits) :as b)", "(b:and 3 5)"]), "1");
    assert_eq!(entered(&["(require (ashly bits) :as b)", "(require (ashly math) :as b)", "b:pi"]), "3.141592653589793");
    assert_eq!(entered(&["1 (require (ashly bits))"]), "1:3: require after another form");
    assert_eq!(
        entered(&["(require (ashly bits) :as b) (require (ashly math) :as b)"]),
        "1:30: b already names module ashly/bits"
    );
}

#[test]
fn a_relative_path_at_the_prompt_is_found_from_the_file_of_its_module() {
    assert_eq!(entered(&["(require late)"]), "1:1: relative path with no file: late");
    assert_eq!(entered(&[FOO, "(in-module 'foo)", "(require calls :as c) (c:ready)"]), "true");
    assert_eq!(entered(&[FOO, "(in-module 'foo)", "(require late)"]), "1:1: no module pkg/user1/late");
}

#[test]
fn in_module_takes_a_name_the_current_module_gave_quoted() {
    assert_eq!(entered(&["(in-module 'foo)"]), "1:1: no module foo");
    assert_eq!(entered(&[FOO, "(in-module 'user1/foo)"]), "1:1: no module user1/foo");
    assert_eq!(entered(&["(require (pkg user1/foo) :as mine)", "(in-module 'mine)", "(same 1 1)"]), "true");
    assert_eq!(entered(&[FOO, "(in-module 'foo)", "(in-module 'foo)"]), "1:1: no module foo");
    assert_eq!(entered(&[FOO, "(in-module 'foo)", "(in-module)", "(same 1 1)"]), "1:1: undefined function: same");
    assert_eq!(entered(&["(require (ashly os))", "(in-module 'os)"]), "1:1: reserved name: ashly/os");
    assert_eq!(entered(&["(in-module 1)"]), "1:1: not of type :symbol or :string: 1");
    assert_eq!(entered(&["(in-module 'a 'b)"]), "1:1: wrong number of arguments: in-module");
    assert_eq!(packages().load_entry("(in-module 'a)").unwrap_err().kind(), ErrorKind::Module);
}

#[test]
fn in_module_takes_a_files_path_from_the_directory_the_run_started_in() {
    assert_eq!(entered(&[FOO, "(in-module \"src/tests/files/user1/foo.ash\")", "(same 1 1)"]), "true");
    let whole = format!("{}/src/tests/files/user1/foo.ash", env!("CARGO_MANIFEST_DIR").replace('\\', "/"));
    assert_eq!(entered(&[FOO, &format!("(in-module {whole:?})"), "hits"]), "0");
    assert_eq!(entered(&["(in-module \"src/tests/files/late.ash\")"]), "1:1: not loaded: late");
    assert_eq!(entered(&["(in-module \"late\")"]), "1:1: not loaded: late");
}

#[test]
fn in_module_with_no_argument_goes_back_to_user_whatever_module_is_named_user() {
    let typed = [FOO, "(require (pkg user1/foo) :as user)", "(in-module 'user)", "(in-module)", "(fn same () 'mine)"];
    assert_eq!(entered(&typed), "same");
}

#[test]
fn in_module_switches_once_the_top_level_form_calling_it_has_run() {
    assert_eq!(entered(&[FOO, "(begin (in-module 'foo) (same 1 1))"]), "1:25: undefined function: same");
    assert_eq!(entered(&[FOO, "(begin (in-module 'foo) 1) (same 1 1)"]), "true");
    assert_eq!(entered(&[FOO, "(fn f () (in-module 'foo))", "(f) (same 1 1)"]), "true");
}

#[test]
fn in_module_is_cores_and_an_error_outside_the_repl() {
    let mut interpreter = packages();
    assert_eq!(shown(interpreter.load("(in-module 'user)")), "1:1: misplaced in-module");
    assert_eq!(shown(interpreter.load_entry("(macro go () '(in-module))")), "go");
    assert_eq!(shown(interpreter.load("(go)")), "1:1: misplaced in-module");
    assert_eq!(entered(&["(fn in-module (x) x)"]), "1:1: core's name: in-module");
    assert_eq!(entered(&[FOO, "(macro go (m) `(in-module ',m))", "(go foo) (same 1 1)"]), "true");
    assert_eq!(load("(require (ashly repl))"), "1:1: no module ashly/repl");
}

#[test]
fn an_error_in_an_entry_is_placed_by_the_entrys_lines() {
    assert_eq!(entered(&[FOO, "(in-module 'foo)", "\n(first ())"]), "2:1: first of ()");
    let mut interpreter = packages();
    for entry in ["(require (pkg user2/fails))", "(in-module 'fails)"] {
        interpreter.load_entry(entry).unwrap();
    }
    let crossed = in_files(&traced(interpreter.load_entry("(list\n (fails))")));
    assert_eq!(crossed, "user2/fails.ash:2:14: first of ()\n  in fails at user2/fails.ash:2:14\n  in top level at 2:2");
}

#[test]
fn a_type_an_earlier_entry_defined_is_known_in_the_module_the_prompt_is_in() {
    let defined = [FOO, "(in-module 'foo)", "(record bar (x :uint8))"];
    let after = |entry| entered(&[&defined[..], &[entry]].concat());
    assert_eq!(after("(type-group group bar)"), "group");
    assert_eq!(after("(method f ([b bar]) 1) (f (bar :x 1))"), "1");
    assert_eq!(after("(record held (b bar)) (type (held :b (bar :x 1)))"), "held");
}

#[test]
fn the_last_three_entries_values_are_hash_one_to_three() {
    assert_eq!(entered(&["#1", "(+ 1 2)", "(* #1 10)", "(list #1 #2 #3)"]), "(30 3 ())");
    assert_eq!(entered(&["1", "2", "(first ())", "(list #1 #2)"]), "(2 1)");
    assert_eq!(entered(&[FOO, "5", "(in-module 'foo)", "#2"]), "5");
}

#[test]
fn a_function_reading_a_last_value_keeps_the_one_it_was_compiled_with() {
    assert_eq!(entered(&["(+ 1 2)", "(fn f () #1)", "10", "(list (f) #1)"]), "(3 10)");
}

#[test]
fn no_name_hides_the_last_values() {
    assert_eq!(entered(&["(const value1 9)", "7", "(list value1 #1)"]), "(9 7)");
    assert_eq!(entered(&["7", "(let ((x #1)) x)"]), "7");
    assert_eq!(entered(&["(let ((#1 5)) 1)"]), "1:7: misplaced #1");
}

#[test]
fn a_marker_counts_where_code_is_evaluated_and_is_refused_in_quoted_data() {
    assert_eq!(entered(&["(macro twice (x) `(list ,x ,x))", "5", "(twice #1)"]), "(5 5)");
    assert_eq!(entered(&["5", "'#1"]), "1:2: misplaced #1");
    assert_eq!(entered(&["5", "(list 1\n '(2 #1))"]), "2:6: misplaced #1");
    assert_eq!(entered(&["5", "`(a #1 ,#1)"]), "1:5: misplaced #1");
    assert_eq!(entered(&["5", "`(a ,#1 {:b ,#1})"]), "(a 5 {:b 5})");
    assert_eq!(entered(&["(fn f () 1)", "(list #1 (list #1))"]), "(f (f))");
    assert_eq!(packages().load_entry("'#1").unwrap_err().kind(), ErrorKind::Form);
}

#[test]
fn hash_and_a_digit_reads_only_at_the_prompt_and_only_to_three() {
    for token in ["#0", "#4", "#01", "#10"] {
        assert_eq!(entered(&[token]), format!("1:1: unreadable token: {token}"));
    }
    let mut interpreter = packages();
    assert_eq!(shown(interpreter.load("#1")), "1:1: unreadable token: #1");
    let file = interpreter.load_file("src/tests/files/mine.ash", "#2");
    assert_eq!(shown(file), "src/tests/files/mine.ash:1:1: unreadable token: #2");
    assert_eq!(entered(&["#1+"]), "1:1: unreadable token: #1+");
}

fn kept(entries: &[&str]) -> (String, usize) {
    let mut interpreter = packages();
    interpreter.keep_history();
    let last = entries.iter().map(|entry| shown(interpreter.load_entry(entry))).last();
    (last.unwrap_or_default(), interpreter.history_len())
}

#[test]
fn a_host_keeping_a_history_numbers_each_entrys_value_from_zero() {
    assert_eq!(kept(&["(+ 1 2)", "(first ())", "'a", "(list ##0 ##1)"]), ("(3 a)".to_owned(), 3));
    assert_eq!(kept(&["1", "2", "(macro m (x) `(list ,x 'v)) (m ##1)"]), ("(2 v)".to_owned(), 3));
    assert_eq!(kept(&["1", "'(##0 ##12)"]), ("1:3: misplaced ##0".to_owned(), 1));
    assert_eq!(kept(&["##1"]), ("1:1: not in the history: 1".to_owned(), 0));
    assert_eq!(kept(&["1", "(list 2\n  ##1)"]), ("2:3: not in the history: 1".to_owned(), 1));
    assert_eq!(kept(&["1", "##0"]), ("1".to_owned(), 2));
    assert_eq!(kept(&["(history 0)"]).0, "1:1: undefined function: history");
}

#[test]
fn hash_hash_and_digits_read_only_at_the_prompt_of_a_host_keeping_a_history() {
    assert_eq!(entered(&["1", "##0"]), "1:1: unreadable token: ##0");
    for token in ["##", "##01", "##-1", "##1.5", "##a", "##99999999999999999999"] {
        assert_eq!(kept(&[token]).0, format!("1:1: unreadable token: {token}"));
    }
    let mut interpreter = packages();
    interpreter.keep_history();
    interpreter.load_entry("1").expect("the entry loads");
    assert_eq!(shown(interpreter.load("##0")), "1:1: unreadable token: ##0");
}

#[test]
fn clearing_the_history_numbers_from_zero_again_and_forgets_the_last_values() {
    let mut interpreter: Interpreter = packages();
    interpreter.keep_history();
    for entry in ["1", "2"] {
        interpreter.load_entry(entry).expect("the entry loads");
    }
    interpreter.clear_history();
    assert_eq!(interpreter.history_len(), 0);
    assert_eq!(shown(interpreter.load_entry("(list #1 #2 #3)")), "(() () ())");
    assert_eq!(shown(interpreter.load_entry("(list ##0 ##1)")), "1:11: not in the history: 1");
    assert_eq!(shown(interpreter.load_entry("##0")), "(() () ())");
}
