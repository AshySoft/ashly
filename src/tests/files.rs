use std::fs;

use super::{in_files, interpreter, load, shown, traced};
use crate::{ErrorKind, Interpreter};

fn from(file: &str, text: &str) -> String {
    in_files(&shown(interpreter().load_file(format!("src/tests/files/{file}.ash"), text)))
}

fn main(text: &str) -> String {
    from("main", text)
}

fn backtrace_from(file: &str, text: &str) -> String {
    in_files(&traced(interpreter().load_file(format!("src/tests/files/{file}.ash"), text)))
}

fn backtrace(text: &str) -> String {
    backtrace_from("main", text)
}

fn loaded_in_turn(interpreter: &mut Interpreter, file: &str, text: &str) -> String {
    in_files(&shown(interpreter.load_file(format!("src/tests/files/{file}.ash"), text)))
}

#[test]
fn require_runs_a_modules_forms_once_and_gives_true() {
    assert_eq!(main("(require util)"), "true");
    assert_eq!(main("(require util) (require counter) (list (counter:loads) (util:util))"), "(1 util:util)");
}

#[test]
fn forms_after_a_require_use_the_modules_macros() {
    assert_eq!(main("(require util) (util:twice 'a)"), "(a a)");
}

#[test]
fn a_require_names_its_module_by_its_paths_last_part_or_the_name_after_as() {
    assert_eq!(main("(require user1/foo) (foo:same 1 1)"), "true");
    assert_eq!(main("(require user1/foo :as f) (f:same 1 1)"), "true");
    assert_eq!(main("(require user1/foo :as f) (foo:same 1 1)"), "main.ash:1:28: no module foo: foo:same");
    assert_eq!(main("(require user1/foo) (user1/foo:same 1 1)"), "main.ash:1:22: no module user1/foo: user1/foo:same");
    assert_eq!(main("(require (ashly bits)) (require (ashly random) :as rng) (rng:uint8 (rng:rng :seed 7))"), "14");
}

#[test]
fn another_modules_name_in_code_is_refused_unless_a_require_of_the_module_named_it() {
    assert_eq!(main("(fn f () (nope:x))"), "main.ash:1:11: no module nope: nope:x");
    assert_eq!(main("(fn f () nope:x)"), "main.ash:1:10: no module nope: nope:x");
    assert_eq!(main("(list 'nope:x)"), "main.ash:1:8: no module nope: nope:x");
    assert_eq!(main("(fn f () (os:time))"), "main.ash:1:11: no module os: os:time");
    assert_eq!(main("(fn f () (os/time))"), "f");
    assert_eq!(main("(fn f () (ashly:list 1))"), "main.ash:1:11: no module ashly: ashly:list");
}

#[test]
fn modules_with_one_last_part_stay_apart() {
    let text = "(require user1/foo) (require user3/foo :as other) (list (foo:same 1 1) (other:same 1 1) (other:check))";
    assert_eq!(main(text), "(true false (false))");
}

#[test]
fn a_name_given_twice_in_one_unit_is_an_error() {
    let expected = "main.ash:2:1: foo already names module user1/foo";
    assert_eq!(main("(require user1/foo)\n(require user3/foo)"), expected);
    assert_eq!(main("(require user1/foo)\n(require late :as foo)"), expected);
    assert_eq!(main("(require user1/foo)\n(require user1/foo)"), expected);
    let error = interpreter().load_file("src/tests/files/main.ash", "(require late) (require late)").unwrap_err();
    assert_eq!(error.kind(), ErrorKind::Module);
    assert_eq!(main("(require (ashly os))\n(require os)"), "main.ash:2:1: os already names module ashly/os");
    assert_eq!(main("(require late :as core) 'core:late"), "core:late");
}

#[test]
fn a_require_after_another_form_of_its_unit_is_an_error() {
    assert_eq!(main("(list 1) (require late)"), "main.ash:1:10: require after another form");
    assert_eq!(main("(export x) (require late)"), "main.ash:1:12: require after another form");
    assert_eq!(
        main("(require late) (begin (require util) 1) (require counter)"),
        "main.ash:1:41: require after another form"
    );
    assert_eq!(main("(begin (require late) (require util)) 'late:late"), "late:late");
    let error = interpreter().load_file("src/tests/files/main.ash", "1 (require late)").unwrap_err();
    assert_eq!(error.kind(), ErrorKind::Module);
}

#[test]
fn a_file_may_give_another_its_own_last_part() {
    let text = "(require user1/foo) (fn same (x y) 'mine) (list (foo:same 1 1) (same 1 1))";
    assert_eq!(from("foo", text), "(true mine)");
}

#[test]
fn a_name_is_read_as_its_module_in_code_data_and_templates() {
    let text = "(require user1/foo :as f) (macro m () `(list 'f:same {f:hits ,(f:same 1 1)} f:hits)) (cons 'f:hit (m))";
    assert_eq!(main(text), "(f:hit f:same {f:hits true} 0)");
    assert_eq!(main("(require user1/foo :as f) (list :same (call 'f:same 1 1))"), "(:same true)");
}

#[test]
fn a_name_never_leaves_its_module() {
    assert_eq!(main("(require user2/bar) (f:and 1 1)"), "main.ash:1:22: no module f: f:and");
    assert_eq!(main("(require user2/bar) (list (bar:masks? 3 1) (bar:masks? 2 1))"), "(true false)");
}

#[test]
fn a_files_own_symbols_print_plainly_in_it() {
    assert_eq!(from("user1/mine", "(fn f () 1) (list (f) 'f)"), "(1 f)");
    assert_eq!(
        from("user1/mine", "(fn f () 1) (const v 2) (list (f) v (map 'g '(1)))"),
        "user1/mine.ash:1:37: undefined function: g"
    );
    assert_eq!(
        from("user1/mine", "(fn g (x) (list x)) (list (map 'g 2) (call 'g 1) `(a ,(g 1) b))"),
        "(((0) (1)) (1) (a (1) b))"
    );
}

#[test]
fn a_module_shadowing_a_core_name_defines_it_and_others_call_it_by_their_names() {
    let text = "(require user1/max :as own) (list (own:max 3 3) (own:same 3 3) (max 3 3) (own:both 3 3))";
    assert_eq!(main(text), "(own:mine own:mine 3 (own:mine own:mine))");
    let text = "(require user1/max :as own) (shadow (max) :as base) (fn max (x y) 'main)
        (list (max 1 1) (own:max 1 1) (own:same 1 1) (base:max 1 2))";
    assert_eq!(main(text), "(main own:mine own:mine 2)");
}

#[test]
fn a_file_does_not_know_itself_by_its_last_part() {
    assert_eq!(from("user1/mine", "(fn f () 1) (mine:f)"), "user1/mine.ash:1:14: no module mine: mine:f");
    assert_eq!(from("user1/mine", "(fn mine:f () 1)"), "user1/mine.ash:1:5: no module mine: mine:f");
}

#[test]
fn a_macro_means_its_own_modules_names_wherever_it_is_used() {
    assert_eq!(main("(require user1/foo :as f) (const hits 'mine) (list hits (f:hit))"), "(mine 1)");
}

fn calls(form: &str) -> String {
    main(&format!("(require user1/calls :as c) (fn helper (x) (list 'main x)) {form}"))
}

#[test]
fn an_operator_a_template_spells_out_is_the_macros_files() {
    assert_eq!(calls("(list (c:use 1) (c:quoted) (c:calling helper 1))"), "((c:lib 1) (c:lib 1) (main 1))");
    assert_eq!(calls("(c:nested 1)"), "((c:lib 1) (c:wrapped (c:lib 2)) (c:lib 3))");
    assert_eq!(calls("(fn f () (c:use 2)) (list (f) (helper 1))"), "((c:lib 2) (main 1))");
    assert_eq!(calls("(c:wrap (helper 1))"), "(c:wrapped (main 1))");
    assert_eq!(calls("(c:use (c:wrap (helper (c:use 1))))"), "(c:lib (c:wrapped (main (c:lib 1))))");
}

#[test]
fn an_operator_a_macro_builds_is_the_symbol_it_quoted() {
    assert_eq!(calls("(list (c:built 1) (c:named))"), "((c:lib 1) (c:lib 3))");
}

#[test]
fn a_templates_operator_is_a_local_function_of_the_expansion_alone() {
    let local = "(flet ((helper (x) (list 'flet x))) (list (c:use 1) (c:calling helper 1) (c:wrap (helper 2))))";
    assert_eq!(calls(local), "((c:lib 1) (flet 1) (c:wrapped (flet 2)))");
    assert_eq!(calls("(c:local 1)"), "(c:local 1)");
    assert_eq!(calls("(flet ((helper (x) 'flet)) (list (c:local 1) (helper 1)))"), "((c:local 1) flet)");
}

#[test]
fn a_template_in_a_template_keeps_its_file() {
    assert_eq!(calls("(c:maker mine) (list (mine 5) (expand '(mine 5)))"), "((c:lib 5) (c:helper 5))");
}

#[test]
fn a_templates_variable_is_the_macros_modules() {
    assert_eq!(calls("(const tally 2) (c:counted)"), "(1 1)");
    assert_eq!(calls("(let ((tally 3)) (c:counted))"), "(1 1)");
}

#[test]
fn text_without_a_file_keeps_its_names_and_definitions() {
    let mut interpreter = interpreter();
    interpreter.load("(require (ashly bits) :as b) (fn g () (b:and 1 1))").unwrap();
    assert_eq!(shown(interpreter.load("(list (b:and 1 1) (g) (g))")), "(1 1 1)");
    assert_eq!(interpreter.read("b:and").unwrap()[0].to_string(), "b:and");
}

#[test]
fn a_macro_expands_the_forms_it_is_given_by_their_head_symbols() {
    let text = "(require user1/walk :as walk) (macro tag (x) `(list 'main ,x))
        (list (walk:single (tag 1)) (walk:all (first (tag 1))) (walk:by-helper (tag 1)) (walk:calling (tag 1)) (walk:own))";
    let expected = "((list 'main 1) (first (list 'main 1)) (list 'main 1) (main 1) (list 'walk:walk 1))";
    assert_eq!(main(text), expected);
    let text = "(require user1/walk :as walk) (fn tag (x) x) (list (walk:single (tag 1)) (walk:helped '(walk:tag 1)))";
    assert_eq!(main(text), "((tag 1) (list 'walk:walk 1))");
}

#[test]
fn a_file_defines_its_names_again_in_the_hosts_next_load() {
    let mut interpreter = interpreter();
    for _ in 0..2 {
        let loaded = loaded_in_turn(
            &mut interpreter,
            "main",
            "(require user1/foo) (fn f () 1) (fn same () 2) (list (f) (same))",
        );
        assert_eq!(loaded, "(1 2)");
    }
    let twice = loaded_in_turn(&mut interpreter, "main", "(require user1/foo) (fn f () 1) (fn f () 2)");
    assert_eq!(twice, "main.ash:1:33: defined twice: f");
    assert_eq!(loaded_in_turn(&mut interpreter, "main", "(fn f () 3) (f)"), "3");
}

#[test]
fn a_files_whole_text_starts_its_names_afresh() {
    let mut interpreter = interpreter();
    loaded_in_turn(&mut interpreter, "main", "(require user1/foo :as f)");
    assert_eq!(loaded_in_turn(&mut interpreter, "main", "'f:a"), "main.ash:1:2: no module f: f:a");
}

#[test]
fn a_plain_path_is_found_below_the_requiring_files_directory() {
    assert_eq!(from("user1/mine", "(require foo) (foo:same 1 1)"), "true");
    assert_eq!(from("other", "(require user1/foo) (foo:same 1 1)"), "true");
    assert_eq!(from("user1/mine", "(require late)"), "user1/mine.ash:1:1: no module user1/late");
    assert_eq!(main("(require inner/up :as up) 'up:up"), "up:up");
    assert_eq!(load("(require late)"), "1:1: relative path with no file: late");
    assert_eq!(interpreter().load("(require late)").unwrap_err().kind(), ErrorKind::Module);
}

#[test]
fn dots_name_no_module() {
    for path in ["../late", "./late", "inner/../late"] {
        assert_eq!(
            from("inner/up", &format!("(require {path})")),
            format!("inner/up.ash:1:1: module names begin with a letter and hold only a-z, 0-9 and -: {path}")
        );
    }
    assert_eq!(main("(list './util '../a/b)"), "(./util ../a/b)");
}

#[test]
fn a_require_a_macro_expands_into_finds_its_path_from_the_file_of_the_unit_it_runs_in() {
    assert_eq!(main("(require user1/macros) (macros:use-of late) 'late:late"), "late:late");
    assert_eq!(from("user1/mine", "(require macros) (macros:use-of foo) (foo:same 1 1)"), "true");
}

#[test]
fn a_name_is_its_modules_alone() {
    assert_eq!(main("(require user1/foo :as late) (late:same 1 1)"), "true");
    assert_eq!(main("(require user1/foo :as main) (main:same 1 1)"), "true");
    assert_eq!(main("(require user1/foo :as user) (user:same 1 1)"), "true");
    let mut interpreter = interpreter();
    loaded_in_turn(&mut interpreter, "main", "(require user1/foo)");
    assert_eq!(loaded_in_turn(&mut interpreter, "other", "(foo:same 1 1)"), "other.ash:1:2: no module foo: foo:same");
}

#[test]
fn a_builtin_module_and_a_file_of_one_name_are_two_modules() {
    let text = "(require (ashly os)) (require os :as mine) (list (int? (os:time)) (mine:time))";
    assert_eq!(main(text), "(true mine:mine)");
    assert_eq!(main("(require os) (os:time)"), "os:mine");
}

#[test]
fn a_files_loads_leave_builtin_modules_of_their_names_alone() {
    let mut interpreter = interpreter();
    loaded_in_turn(&mut interpreter, "random", "(fn rng () 'mine) (export rng)");
    let text =
        "(require (ashly bits) :as b) (require (ashly random)) (list (b:count 7) (random:uint8 (random:rng :seed 7)))";
    assert_eq!(loaded_in_turn(&mut interpreter, "main", text), "(3 14)");
}

#[test]
fn a_module_two_files_require_loads_once() {
    let text = "(require elf) (require dwarf) (require counter) (list (elf:elf) (dwarf:dwarf) (counter:loads))";
    assert_eq!(main(text), "((elf:elf util:util util:util) (dwarf:dwarf util:util util:util) 1)");
}

#[test]
fn a_module_loads_once_in_an_interpreters_life_and_a_hosts_load_runs_it_again() {
    let mut interpreter = interpreter();
    for _ in 0..2 {
        loaded_in_turn(&mut interpreter, "main", "(require util)");
    }
    loaded_in_turn(&mut interpreter, "other", "(require util)");
    assert_eq!(loaded_in_turn(&mut interpreter, "main", "(require counter) (counter:loads)"), "1");
    interpreter
        .load_file("src/tests/files/util.ash", &fs::read_to_string("src/tests/files/util.ash").unwrap())
        .unwrap();
    assert_eq!(loaded_in_turn(&mut interpreter, "main", "(require counter) (counter:loads)"), "2");
}

#[test]
fn as_is_requires_only_option() {
    for text in
        ["(require user1/foo :reload true)", "(require user1/foo :as f :reload true)", "(require user1/foo :as)"]
    {
        assert_eq!(main(text), "main.ash:1:1: malformed require", "{text}");
    }
}

#[test]
fn modules_that_require_each_other_are_an_error_showing_the_way_there() {
    let expected =
        "cycle-b.ash:3:1: circular load: cycle-a\n  in top level at cycle-a.ash:2:1\n  in top level at main.ash:1:1";
    assert_eq!(backtrace("(require cycle-a)"), expected);
    let error = interpreter().load_file("src/tests/files/main.ash", "(require cycle-a)").unwrap_err();
    assert_eq!(error.kind(), ErrorKind::Module);
}

#[test]
fn a_module_that_requires_itself_is_an_error() {
    assert_eq!(backtrace("(require itself)"), "itself.ash:1:1: circular load: itself\n  in top level at main.ash:1:1");
}

#[test]
fn a_module_requiring_the_hosts_own_is_an_error() {
    let expected = "cycle-b.ash:3:1: circular load: cycle-a\n  in top level at cycle-a.ash:1:1";
    assert_eq!(backtrace_from("cycle-a", "(require cycle-b)"), expected);
}

#[test]
fn a_load_after_a_circular_one_starts_afresh() {
    let mut interpreter = interpreter();
    assert!(interpreter.load_file("src/tests/files/main.ash", "(require cycle-a)").is_err());
    assert_eq!(loaded_in_turn(&mut interpreter, "main", "(require util)"), "true");
}

#[test]
fn an_error_in_a_module_lists_the_requires_that_led_to_it() {
    let expected = "broken.ash:2:3: first of ()\n  in top level at broken.ash:2:3\n  in top level at loads-broken.ash:1:1\n  in top level at main.ash:1:1";
    assert_eq!(backtrace("(require loads-broken)\n(require late)"), expected);
}

#[test]
fn a_reader_error_in_a_module_lists_the_require_too() {
    assert_eq!(backtrace("(require unclosed)"), "unclosed.ash:1:1: unclosed list\n  in top level at main.ash:1:1");
    assert_eq!(backtrace("(require empty)"), "empty.ash:1:1: no forms\n  in top level at main.ash:1:1");
}

#[test]
fn an_error_in_a_function_a_module_defined_lists_its_frame_and_the_call() {
    let expected = "late.ash:2:13: first of ()\n  in late at late.ash:2:13\n  in top level at main.ash:2:1";
    assert_eq!(backtrace("(require late)\n(late:late)"), expected);
    let tail = "reached by tail calls, the last at inner/up.ash:3:11";
    assert_eq!(
        backtrace("(require inner/up :as up)\n(up:up)"),
        format!(
            "inner/late.ash:2:13: first of ()\n  in late at inner/late.ash:2:13, {tail}\n  in top level at main.ash:2:1"
        )
    );
}

#[test]
fn an_error_names_the_functions_and_variables_of_other_modules_in_full() {
    assert_eq!(main("(require late) (late:late 1)"), "main.ash:1:16: wrong number of arguments: late:late");
    assert_eq!(main("(require late) late:late"), "main.ash:1:16: undefined variable: late:late");
    assert_eq!(main("(fn f () 1) (f 1)"), "main.ash:1:13: wrong number of arguments: f");
}

#[test]
#[cfg(windows)]
fn a_place_writes_the_paths_parts_with_slashes() {
    let error = interpreter().load_file(r"src\tests\files\user1\foo.ash", "\n(first ())");
    assert_eq!(shown(error), "src/tests/files/user1/foo.ash:2:1: first of ()");
    let error = interpreter().load_file(r"src\tests\files\main.ash", "(require inner/up)\n(up:up)");
    assert!(traced(error).contains("the last at src/tests/files/inner/up.ash:3:11"));
}

#[test]
fn a_module_that_does_not_exist_is_an_error_naming_it() {
    let error = interpreter().load_file("src/tests/files/main.ash", "(require missing) (print 1)").unwrap_err();
    assert_eq!(error.kind(), ErrorKind::Module);
    assert_eq!(in_files(&error.to_string()), "main.ash:1:1: no module missing");
    assert_eq!(main("(require user1)"), "main.ash:1:1: no module user1");
}

#[test]
fn a_file_that_cannot_be_read_is_an_error_giving_its_path_and_the_reason() {
    let root = "target/tests/files/unreadable";
    fs::create_dir_all(root).unwrap();
    fs::write(format!("{root}/bytes.ash"), b"\xff\xfe").unwrap();
    let error = interpreter().load_file(format!("{root}/main.ash"), "(require bytes)").unwrap_err();
    assert_eq!(error.kind(), ErrorKind::Module);
    let message = error.to_string();
    let reason = message.strip_prefix(&format!("{root}/main.ash:1:1: cannot load {root}/bytes.ash: "));
    assert!(reason.is_some_and(|reason| !reason.is_empty()), "{message}");
}

#[test]
fn a_path_whose_parts_are_no_names_is_refused() {
    for path in ["1/a", "a/1", "a/1.0", "a.b", "a//b", "a/", "-a", "é", "a/b!", "_", "a_b"] {
        let error = main(&format!("(require {path})"));
        assert_eq!(
            error,
            format!("main.ash:1:1: module names begin with a letter and hold only a-z, 0-9 and -: {path}")
        );
    }
    for form in
        ["(require 1)", "(require \"a\")", "(require true)", "(require (lib a))", "(require (ashly))", "(require ())"]
    {
        assert_eq!(main(form), "main.ash:1:1: malformed require", "{form}");
    }
    for form in ["(require (ashly a b))", "(require (pkg))", "(require (pkg \"a\"))", "(require (ashly os) :as)"] {
        assert_eq!(main(form), "main.ash:1:1: malformed require", "{form}");
    }
}

#[test]
fn ashly_names_a_builtin_module_alone() {
    assert_eq!(main("(require (ashly nope))"), "main.ash:1:1: no module ashly/nope");
    assert_eq!(main("(require (ashly os/time))"), "main.ash:1:1: no module ashly/os/time");
    assert_eq!(main("(require (ashly late))"), "main.ash:1:1: no module ashly/late");
    assert_eq!(main("(require os) (os:time)"), "os:mine");
}

#[test]
fn a_list_headed_require_that_loads_nothing_reads_as_any_other() {
    assert_eq!(main("(require user1/foo)\n(let ((require foo:hits)) require)"), "0");
    assert_eq!(
        main("(require user1/foo)\n(const v 2) (let ((require v)) (list require '(require foo/a)))"),
        "(2 (require foo/a))"
    );
    assert_eq!(main("(fn load (x) (list x)) (load 3)"), "(3)");
}

#[test]
fn a_name_after_as_is_one_part() {
    assert_eq!(load("(require late :as #)"), "1:19: unreadable token: #");
    for name in ["a/b", "a!", "-"] {
        let error = main(&format!("(require late :as {name})"));
        assert!(error.ends_with(&format!("0-9 and -: {name}")), "{error}");
    }
}

#[test]
fn a_host_loads_a_file_anywhere_as_the_module_its_path_names() {
    let place = if cfg!(windows) { "C:/elsewhere/Dir/a b_c" } else { "/elsewhere/Dir/a b_c" };
    let mut interpreter = interpreter();
    assert_eq!(shown(interpreter.load_file(format!("{place}.ash"), "(export f) (fn f () 'f)")), "f");
    assert_eq!(shown(interpreter.call(Some(&format!("{{{place}}}")), "f", &[])), format!("{place}:f"));
    assert_eq!(from("user1/mine", "(fn f () 1)"), "f");
}

#[test]
fn a_name_a_require_gives_reaches_the_forms_after_it_in_the_same_begin() {
    assert_eq!(load("(begin (require (ashly os)) (int? (os:time)))"), "true");
    assert_eq!(main("(begin (require late) (begin 'late:late))"), "late:late");
    assert_eq!(load("(begin)"), "1:1: malformed begin");
    assert_eq!(load("'(begin (require (ashly os)) os:time)"), "1:30: no module os: os:time");
}

#[test]
fn a_read_error_in_a_top_level_begin_stops_after_the_forms_before_it_ran() {
    let mut interpreter = interpreter();
    assert_eq!(shown(interpreter.load("(begin (fn f () 1)\n  (g]")), "2:5: unmatched ]");
    assert_eq!(shown(interpreter.load("(f)")), "1");
}

#[test]
fn require_stands_only_at_top_level() {
    assert_eq!(main("(begin (require util) (require late))"), "true");
    assert_eq!(load("(fn f () (require a))"), "1:10: misplaced require");
    assert_eq!(load("(let () (require a))"), "1:9: misplaced require");
    assert_eq!(load("(list (require a))"), "1:7: misplaced require");
}

#[test]
fn require_takes_a_path_and_perhaps_a_name_after_as() {
    for parts in
        ["", "late 1", "late f", "late :as", "late :as \"f\"", "late :is f", "late :as f g", "late :as f :as g"]
    {
        assert_eq!(main(&format!("(require {parts})")), "main.ash:1:1: malformed require", "{parts}");
    }
}

#[test]
fn a_hosts_load_of_a_file_is_its_module_however_the_path_is_written() {
    let mut interpreter = interpreter();
    loaded_in_turn(&mut interpreter, "main", "(require util)");
    let again = interpreter.load_file("src/tests/files/../files/./util.ash", "(export util) (fn util () 'again)");
    assert_eq!(in_files(&shown(again)), "util");
    assert_eq!(loaded_in_turn(&mut interpreter, "main", "(require util) (util:util)"), "util:again");
}

#[test]
fn a_files_first_line_starting_with_hash_bang_is_skipped_however_the_file_loads() {
    assert_eq!(main("#!/usr/bin/env -S ashly --script\n(first ())"), "main.ash:2:1: first of ()");
    assert_eq!(main("#!x"), "main.ash:1:1: no forms");
    assert_eq!(main("(require shebang) shebang:where"), r#""shebang""#);
    assert_eq!(main("(list 1)\n#!x"), "main.ash:2:1: unreadable token: #!x");
    assert_eq!(load("#!x\n1"), "1:1: unreadable token: #!x");
}
