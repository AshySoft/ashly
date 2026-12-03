use super::{DEPTH_LIMIT, interpreter, load, shown};
use crate::{ErrorKind, Interpreter};

fn rooted() -> Interpreter {
    Interpreter::new("src/tests/files", DEPTH_LIMIT)
}

const COUNTED: &str = "(let ((n 0)) (fn loaded () (set n (+ n 1))) (fn loads () n)) (export loaded loads)";

fn main(text: &str) -> String {
    shown(rooted().load_module("main", text)).replace("src/tests/files/", "")
}

fn from(module: &str, text: &str) -> String {
    shown(rooted().load_module(module, text)).replace("src/tests/files/", "")
}

#[test]
fn load_runs_a_modules_forms_and_returns_true() {
    assert_eq!(main(&format!("{COUNTED} (require util)")), "true");
    assert_eq!(main(&format!("{COUNTED} (require util) (list (loads) (#util/util))")), "(1 util)");
}

#[test]
fn forms_after_a_load_use_the_modules_macros() {
    assert_eq!(main(&format!("{COUNTED} (require util) (#util/twice 'a)")), "(a a)");
}

#[test]
fn a_module_goes_by_its_whole_name_or_the_nickname_given_after_as() {
    assert_eq!(main("(require user1/foo) (#user1/foo/same 1 1)"), "true");
    assert_eq!(main("(require user1/foo) (#foo/same 1 1)"), "main.ash:1:21: no module foo: #foo/same");
    assert_eq!(main("(require user1/foo :as f) (#f/same 1 1)"), "true");
    assert_eq!(main("(require user1/foo :as f) (#foo/same 1 1)"), "main.ash:1:27: no module foo: #foo/same");
}

#[test]
fn a_full_name_is_refused_at_load_only_when_its_module_is_neither_loaded_nor_a_file() {
    assert_eq!(main("(fn f () (#user1/zz/x))"), "main.ash:1:10: no module user1/zz: #user1/zz/x");
    assert_eq!(main("(fn f () #user1/zz/x)"), "main.ash:1:1: no module user1/zz: #user1/zz/x");
    assert_eq!(main("(fn f () (#nope/x))"), "main.ash:1:10: no module nope: #nope/x");
    assert_eq!(main("(fn f () (#user1/foo/same 1 1)) (require user1/foo) (f)"), "true");
    assert_eq!(main(&format!("{COUNTED} (fn f () (#util/util)) (require util) (f)")), "util");
    assert_eq!(main("(fn f () (#user1/foo/same 1 1)) (f)"), "main.ash:1:10: undefined function: #user1/foo/same");
}

#[test]
fn modules_with_one_last_part_stay_apart() {
    let text = "(require user1/foo) (require user3/foo :as other) (list (#user1/foo/same 1 1) (#other/same 1 1) (#other/check))";
    assert_eq!(main(text), "(true false (false true))");
}

#[test]
fn one_nickname_for_two_modules_is_an_error() {
    let expected = "main.ash:2:1: foo already stands for user1/foo, choose another nickname";
    assert_eq!(main("(require user1/foo :as foo)\n(require user3/foo :as foo)"), expected);
    assert_eq!(main("(require user1/foo :as foo)\n(require late :as foo)"), expected);
    assert_eq!(
        main("(require user1/foo) (require user3/foo) (list (#user1/foo/same 1 1) (#user3/foo/same 1 1))"),
        "(true false)"
    );
    assert_eq!(main("(require late :as core) '#core/a"), "#late/a");
    assert_eq!(main("(require user1/core) '#core/a"), "#core/a");
    assert_eq!(main("(require user1/foo :as f) (require user1/foo :as f) (#f/same 1 1)"), "true");
}

#[test]
fn a_nickname_the_file_read_further_up_as_a_modules_name_is_an_error() {
    assert_eq!(
        main("(list '#foo/a) (require user1/foo :as foo)"),
        "main.ash:1:16: foo already names module foo above, choose another nickname"
    );
    assert_eq!(main("(begin (require user1/foo :as foo) '#foo/a)"), "#foo/a");
}

#[test]
fn a_file_may_give_another_its_own_last_part_as_a_nickname() {
    assert_eq!(
        from("mine/foo", "(require user1/foo :as foo) (fn same (x y) 'mine) (list (#foo/same 1 1) (#same 1 1))"),
        "(true mine)"
    );
    assert_eq!(
        from("foo", "(require user1/foo :as f) (fn same (x y) 'mine) (list (#f/same 1 1) (#same 1 1) (#foo/same 1 1))"),
        "(true mine mine)"
    );
}

#[test]
fn a_nickname_is_read_as_its_module_in_code_data_and_templates() {
    let text =
        "(require user1/foo :as f) (macro m () `(list '#f/same {#f/key ,(#f/same 1 1)} #f/hits)) (cons '#f/a (m))";
    assert_eq!(main(text), "(#user1/foo/a #user1/foo/same {#user1/foo/key true} 0)");
    assert_eq!(main("(require user1/foo :as f) (list :#f/same (call '#f/same 1 1))"), "(:#f/same true)");
}

#[test]
fn a_nickname_never_leaves_its_file() {
    assert_eq!(main("(require user2/bar) (#f/same 1 1)"), "main.ash:1:21: no module f: #f/same");
    assert_eq!(main("(require user2/bar) (list (#user2/bar/same? 1 1) (#user1/foo/same 1 2))"), "(true false)");
}

#[test]
fn a_nickname_holds_from_the_next_form_read() {
    assert_eq!(main("(list '#f/a (begin '#f/a))"), "(#f/a #f/a)");
    let text = "(begin (require user1/foo :as f) (#f/same 1 1))";
    assert_eq!(main(text), "main.ash:1:34: no module f: #f/same");
    assert_eq!(main("(begin (require user1/foo :as f) (#user1/foo/same 1 1))"), "true");
}

#[test]
fn a_hash_stands_for_the_files_own_module() {
    assert_eq!(from("user1/mine", "(fn f () 1) (list (#f) (#user1/mine/f) '#f)"), "(1 1 #user1/mine/f)");
    assert_eq!(
        from("user1/mine", "(fn #f () 1) (const #v 2) (list (f) v (map '#g '(1)))"),
        "user1/mine.ash:1:39: undefined function: g"
    );
    assert_eq!(
        from("user1/mine", "(fn g (x) (list x)) (list (map '#g 2) (call '#g 1) `(a ,(#g 1) #b))"),
        "(((0) (1)) (1) (a (1) #user1/mine/b))"
    );
    assert_eq!(main("(require user1/foo) (require user2/bar) (list '#a (#user2/bar/same? 1 1))"), "(#main/a true)");
}

#[test]
fn a_file_calls_its_own_operator_of_a_core_name_by_a_hash_and_others_by_a_nickname() {
    let text = "(require user1/max :as own) (list (#own/max 3 3) (#own/same 3 3) (max 3 3) (#own/both 3 3))";
    assert_eq!(main(text), "(mine mine 3 (mine mine))");
    let text = "(require user1/max :as own) (fn #max (x y) 'main) (list (#max 1 1) (#own/max 1 1) (#own/same 1 1))";
    assert_eq!(main(text), "(main mine mine)");
}

#[test]
fn a_file_does_not_know_itself_by_its_last_part() {
    assert_eq!(from("user1/mine", "(fn f () 1) (#mine/f)"), "user1/mine.ash:1:13: no module mine: #mine/f");
    assert_eq!(from("user1/mine", "(fn #mine/f () 1)"), "user1/mine.ash:1:1: another module's name: #mine/f");
}

#[test]
fn a_macro_means_its_own_modules_names_wherever_it_is_used() {
    assert_eq!(main("(const hits 'mine) (require user1/foo :as f) (list #hits (#f/hit))"), "(mine 1)");
}

fn calls(form: &str) -> String {
    main(&format!("(require user1/calls :as c) (fn helper (x) (list 'main x)) {form}"))
}

#[test]
fn an_operator_a_template_spells_out_is_the_macros_files() {
    assert_eq!(calls("(list (#c/use 1) (#c/quoted) (#c/calling helper 1))"), "((lib 1) (lib 1) (main 1))");
    assert_eq!(calls("(#c/nested 1)"), "((lib 1) (wrapped (lib 2)) (lib 3))");
    assert_eq!(calls("(fn f () (#c/use 2)) (list (f) (helper 1))"), "((lib 2) (main 1))");
    assert_eq!(calls("(#c/wrap (helper 1))"), "(wrapped (main 1))");
    assert_eq!(calls("(#c/use (#c/wrap (helper (#c/use 1))))"), "(lib (wrapped (main (lib 1))))");
}

#[test]
fn an_operator_a_macro_makes_or_takes_is_its_users() {
    assert_eq!(calls("(list (#c/built 1) (#c/named))"), "((main 1) (main 3))");
}

#[test]
fn a_templates_operator_is_a_local_function_of_the_expansion_alone() {
    let local = "(flet ((helper (x) (list 'flet x))) (list (#c/use 1) (#c/calling helper 1) (#c/wrap (helper 2))))";
    assert_eq!(calls(local), "((lib 1) (flet 1) (wrapped (flet 2)))");
    assert_eq!(calls("(#c/local 1)"), "(local 1)");
    assert_eq!(calls("(flet ((helper (x) 'flet)) (list (#c/local 1) (helper 1)))"), "((local 1) flet)");
}

#[test]
fn a_template_in_a_template_keeps_its_file() {
    assert_eq!(calls("(#c/maker mine) (list (mine 5) (expand '(mine 5)))"), "((lib 5) (helper 5))");
}

#[test]
fn a_templates_variable_is_looked_up_where_the_macro_is_used() {
    assert_eq!(calls("(const count 2) (#c/counted)"), "(2 1)");
    assert_eq!(calls("(let ((count 3)) (#c/counted))"), "(3 1)");
}

#[test]
fn text_without_a_file_keeps_its_short_names_and_definitions() {
    let mut interpreter = rooted();
    interpreter.load("(require user1/foo :as f) (fn g () (#f/same 1 1))").unwrap();
    assert_eq!(shown(interpreter.load("(list (#f/same 1 1) (g) (#user/g))")), "(true true true)");
    assert_eq!(interpreter.read("#f/a").unwrap()[0].to_string(), "#user1/foo/a");
}

#[test]
fn a_macro_expands_the_forms_it_is_given_as_the_file_holding_its_call_would() {
    let text = "(require user1/walk :as walk) (macro tag (x) `(list 'main ,x))
        (list (#walk/single (tag 1)) (#walk/all (first (tag 1))) (#walk/by-helper (tag 1)) (#walk/calling (tag 1)) (#walk/own))";
    let expected = "((list 'main 1) (first (list 'main 1)) (list 'main 1) (main 1) (list 'walk 1))";
    assert_eq!(main(text), expected);
    assert_eq!(
        main("(require user1/walk :as walk) (fn tag (x) x) (list (#walk/single (tag 1)) (#walk/single (#tag 1)))"),
        "((tag 1) (#main/tag 1))"
    );
}

#[test]
fn a_function_expands_a_form_as_the_file_it_is_written_in_would() {
    let text = "(require user1/walk :as walk) (macro tag (x) `(list 'main ,x)) (#walk/single (tag 1))
        (list (#walk/helped '(tag 1)) (#walk/helped '(#tag 1)) (expand '(tag 1)))";
    assert_eq!(main(text), "((list 'main 1) (list 'main 1) (list 'main 1))");
    let mut interpreter = rooted();
    assert!(interpreter.load_module("main", "(require user1/walk :as walk) (#walk/single 1 2)").is_err());
    assert_eq!(
        shown(interpreter.load_module("main", "(require user1/walk :as walk) (#walk/helped '(tag 1))")),
        "(tag 1)"
    );
    let made = "(require user1/walk :as walk) (list (#walk/helped (list 'tag 1)) (expand (list 'tag 1)))";
    assert_eq!(shown(interpreter.load_module("main", made)), "((list 'walk 1) (tag 1))");
}

#[test]
fn a_file_defines_its_names_again_in_the_hosts_next_load() {
    let mut interpreter = rooted();
    for _ in 0..2 {
        let loaded =
            interpreter.load_module("main", "(require user1/foo) (fn f () 1) (fn same () 2) (list (f) (same))");
        assert_eq!(shown(loaded), "(1 2)");
    }
    let twice = interpreter.load_module("main", "(require user1/foo) (fn f () 1) (fn f () 2)");
    assert_eq!(shown(twice), "src/tests/files/main.ash:1:33: defined twice: f");
    assert_eq!(shown(interpreter.load_module("main", "(fn f () 3) (f)")), "3");
}

#[test]
fn a_file_loaded_again_starts_without_nicknames() {
    let mut interpreter = rooted();
    interpreter.load_module("main", "(require user1/foo :as f)").unwrap();
    assert_eq!(shown(interpreter.load_module("main", "'#f/a")), "#f/a");
}

#[test]
fn a_relative_name_is_found_from_the_loading_files_directory() {
    assert_eq!(from("user1/mine", "(require ./foo) (#user1/foo/same 1 1)"), "true");
    assert_eq!(from("user1/mine", "(require ../user1/foo :as foo) (#foo/same 1 1)"), "true");
    assert_eq!(
        from("user1/deep/mine", "(require ../foo :as foo) (require ../../late :as l) (list (#foo/same 1 1) '#l/a)"),
        "(true #late/a)"
    );
    assert_eq!(from("other/mine", "(require ../inner/up :as up) '#up/a"), "#inner/up/a");
    assert_eq!(shown(rooted().load("(require ./user1/foo :as foo) (#foo/same 1 1)")), "true");
}

#[test]
fn a_relative_name_above_the_module_path_is_an_error() {
    assert_eq!(main("(require ../late)"), "main.ash:1:10: above the module path: ../late");
    assert_eq!(from("user1/mine", "(require ../../late)"), "user1/mine.ash:1:10: above the module path: ../../late");
    assert_eq!(load("(require ../late)"), "1:10: above the module path: ../late");
}

#[test]
fn a_relative_name_is_read_as_its_whole_one_wherever_it_is_written() {
    assert_eq!(
        from("user1/mine", "(list './util '../a/b `(c ./d) {./e ./f} :./g)"),
        "user1/mine.ash:1:32: another module's name needs its #: #user1/f"
    );
    assert_eq!(
        from("user1/mine", "(list './util '../a/b `(c ./d) '{./e 1} :./g '../late)"),
        "(user1/util a/b (c user1/d) {user1/e 1} :./g late)"
    );
}

#[test]
fn a_relative_name_in_a_macro_is_found_from_the_macros_file() {
    let mut interpreter = rooted();
    interpreter
        .load_module(
            "inner/uses",
            "(macro use () '(require ./up :as up)) (macro use-of (name nickname) `(require ,name :as ,nickname)) (export use use-of)",
        )
        .unwrap();
    assert_eq!(shown(interpreter.load_module("user1/mine", "(#inner/uses/use) '#up/a")), "#inner/up/a");
    assert_eq!(shown(interpreter.load_module("user1/mine", "(#inner/uses/use-of ./foo foo) '#foo/a")), "#user1/foo/a");
}

#[test]
fn a_modules_whole_name_is_never_taken_for_a_nickname() {
    assert_eq!(main("(require user3/foo :as user1) (require user1/foo) (#user1/foo/same 1 1)"), "true");
}

#[test]
fn a_nickname_is_its_loading_files_alone() {
    assert_eq!(main("(require user1/foo :as late) (#late/same 1 1)"), "true");
    assert_eq!(main("(require user1/foo :as main) (#main/same 1 1)"), "true");
    assert_eq!(main("(require user1/foo :as user) (#user/same 1 1)"), "true");
    let mut interpreter = rooted();
    interpreter.load_module("foo", "(fn same (x y) 'root) (export same)").unwrap();
    assert_eq!(shown(interpreter.load_module("main", "(require user1/foo :as foo) (#foo/same 1 1)")), "true");
    assert_eq!(shown(interpreter.load_module("other", "(#foo/same 1 1)")), "root");
}

#[test]
fn a_standard_module_and_a_file_of_one_name_are_two_modules() {
    for text in ["(require /os) (require os)", "(require os) (require /os)"] {
        assert_eq!(main(&format!("{text} (list (int? (#/os/time)) (#os/time))")), "(true mine)", "{text}");
    }
    assert_eq!(main("(require /os) (#os/time)"), "main.ash:1:15: undefined function: #os/time");
    assert_eq!(main("(require os) (#/os/time)"), "main.ash:1:14: /os is not loaded here: #/os/time");
    assert_eq!(
        main("(require os) (#os/time) (require /os :as os)"),
        "main.ash:1:25: os already names module os above, choose another nickname"
    );
}

#[test]
fn a_files_loads_leave_root_modules_of_their_names_alone() {
    let mut interpreter = rooted();
    interpreter.load_module("random", "(fn rng () 'mine) (export rng)").unwrap();
    interpreter.load_module("b", "(fn count () 'mine) (export count)").unwrap();
    let text = "(require /bits :as b) (require /random) (list (#b/count 7) (#/random/uint8 (#/random/rng :seed 7)))";
    assert_eq!(shown(interpreter.load_module("main", text)), "(3 14)");
    assert_eq!(shown(interpreter.load_module("other", "(list (#random/rng) (#b/count))")), "(mine mine)");
}

#[test]
fn a_module_two_files_load_loads_once() {
    let text =
        format!("{COUNTED} (require elf) (require dwarf) (require util) (list (#elf/elf) (#dwarf/dwarf) (loads))");
    assert_eq!(main(&text), "((elf util util) (dwarf util util) 1)");
}

#[test]
fn a_module_loads_once_in_an_interpreters_life_unless_reloaded() {
    let mut interpreter = rooted();
    interpreter.load_module("main", COUNTED).unwrap();
    for _ in 0..2 {
        interpreter.load_module("main", "(export loaded loads) (require elf)").unwrap();
    }
    interpreter.load_entry("(require util)").unwrap();
    assert_eq!(shown(interpreter.load("(#main/loads)")), "1");
    interpreter.load_entry("(require util :reload true)").unwrap();
    assert_eq!(shown(interpreter.load("(#main/loads)")), "2");
    interpreter.load_module("util", &std::fs::read_to_string("src/tests/files/util.ash").unwrap()).unwrap();
    interpreter.load_entry("(require util)").unwrap();
    assert_eq!(shown(interpreter.load("(#main/loads)")), "3");
}

#[test]
fn require_takes_as_and_reload_in_either_order_and_reload_takes_true_or_false() {
    assert_eq!(main("(require user1/foo :reload true :as f) (#f/same 1 1)"), "true");
    assert_eq!(main("(require user1/foo :as f :reload false) (#f/same 1 1)"), "true");
    for text in
        ["(require user1/foo :reload 1)", "(require user1/foo :as f :as g)", "(require user1/foo :reload)", "(require)"]
    {
        assert_eq!(main(text), "main.ash:1:1: malformed require", "{text}");
    }
}

#[test]
fn modules_that_load_each_other_are_an_error_showing_the_way_there() {
    let expected = "cycle-b.ash:3:1: circular load: cycle-a\n  called from cycle-a.ash:2:1\n  called from main.ash:1:1";
    assert_eq!(main("(require cycle-a)"), expected);
}

#[test]
fn a_module_that_loads_itself_is_an_error() {
    assert_eq!(main("(require itself)"), "itself.ash:1:1: circular load: itself\n  called from main.ash:1:1");
    assert_eq!(main("(require ./main)"), "main.ash:1:1: circular load: main");
}

#[test]
fn a_module_loading_the_hosts_own_is_an_error() {
    let expected = "cycle-b.ash:3:1: circular load: cycle-a\n  called from cycle-a.ash:1:1";
    assert_eq!(from("cycle-a", "(require cycle-b)"), expected);
}

#[test]
fn a_load_after_a_circular_one_starts_afresh() {
    let mut interpreter = rooted();
    assert!(interpreter.load_module("main", "(require cycle-a)").is_err());
    assert_eq!(shown(interpreter.load_module("main", &format!("{COUNTED} (require util)"))), "true");
}

#[test]
fn an_error_in_a_module_lists_the_loads_that_led_to_it() {
    let expected = "broken.ash:2:3: first of ()\n  called from loads-broken.ash:1:1\n  called from main.ash:2:1";
    assert_eq!(main("1\n(require loads-broken)"), expected);
}

#[test]
fn a_reader_error_in_a_module_lists_the_load_too() {
    assert_eq!(main("(require unclosed)"), "unclosed.ash:1:1: unclosed list\n  called from main.ash:1:1");
    assert_eq!(main("(require empty)"), "empty.ash:1:1: no forms\n  called from main.ash:1:1");
}

#[test]
fn an_error_in_a_function_a_module_defined_lists_only_the_call() {
    let expected = "late.ash:2:13: first of ()\n  called from main.ash:2:1";
    assert_eq!(main("(require late)\n(#late/late)"), expected);
    assert_eq!(
        main("(require inner/up :as up)\n(#up/up)"),
        expected.replace("main.ash:2:1", "inner/up.ash:3:11\n  called from main.ash:2:1")
    );
}

#[test]
fn an_error_names_the_functions_and_variables_of_other_modules_in_full() {
    assert_eq!(main("(require late) (#late/late 1)"), "main.ash:1:16: wrong number of arguments: #late/late");
    assert_eq!(main("(require late) #late/nothing"), "main.ash:1:16: undefined variable: #late/nothing");
    assert_eq!(main("(fn f () 1) (#main/f 1)"), "main.ash:1:13: wrong number of arguments: f");
}

#[test]
#[cfg(windows)]
fn a_place_writes_the_module_paths_parts_with_slashes() {
    let error = Interpreter::new(r"src\tests\files", DEPTH_LIMIT).load_module("user1/foo", "\n(first ())");
    assert_eq!(shown(error), "src/tests/files/user1/foo.ash:2:1: first of ()");
}

#[test]
fn a_file_that_cannot_be_read_is_an_error_giving_its_path_and_the_reason() {
    let error = interpreter().load("(require src/tests/files/missing)").expect_err("the file is missing");
    assert_eq!(error.kind(), ErrorKind::Module);
    let error = error.to_string();
    let reason = error.strip_prefix("1:1: cannot load src/tests/files/missing.ash: ");
    assert!(reason.is_some_and(|reason| !reason.is_empty()), "{error}");
    let long = "a".repeat(60);
    assert!(main(&format!("(require {long})")).contains(&format!("cannot load {long}.ash: ")));
}

#[test]
fn a_name_that_is_no_modules_is_refused() {
    for name in ["1/a", "a/1", "a/1.0", "a.b", "a//b", "a/", "-a", "é", "a/b!", "_", "1", "true", "\"a\""] {
        let error = load(&format!("(require {name})"));
        assert!(
            error.starts_with("1:1: module names begin with a letter and hold only a-z, 0-9, - and _: "),
            "{error}"
        );
    }
    for name in ["./", "./1", "../a/../b", "./a.b", "./."] {
        let error = load(&format!("(require {name})"));
        assert!(error.starts_with("1:10: "), "{error}");
    }
    assert_eq!(load("(require user)"), "1:1: reserved name: user");
    for name in ["/", "/geometry", "//a", "/os/a"] {
        assert_eq!(load(&format!("(require {name})")), format!("1:1: no standard module: {name}"));
    }
}

#[test]
fn a_modules_name_after_load_is_no_name_with_its_module() {
    for name in ["#late", "#/late", "#foo/late"] {
        let error = load(&format!("(require {name})"));
        assert!(error.contains(": module names begin with a letter and hold only"), "{error}");
    }
    assert!(main("(require user1/foo) (require foo/bar)").starts_with("main.ash:1:21: cannot load foo/bar.ash: "));
}

#[test]
fn a_list_headed_load_that_loads_nothing_reads_as_any_other() {
    assert_eq!(main("(require user1/foo :as foo)\n(let ((require #foo/hits)) require)"), "0");
    assert_eq!(
        main("(require user1/foo)\n(const v 2) (let ((require #v)) (list require '(require foo/a)))"),
        "(2 (require foo/a))"
    );
    assert_eq!(main("(fn load (x) (list x)) (load 3)"), "(3)");
}

#[test]
fn a_name_after_as_is_one_part_of_a_modules_name() {
    assert_eq!(load("(require late :as #)"), "1:19: unreadable token: #");
    for name in ["a/b", "a!", "-"] {
        let error = load(&format!("(require src/tests/files/late :as {name})"));
        assert!(error.ends_with(&format!("- and _: {name}")), "{error}");
    }
}

#[test]
fn the_host_loads_only_text_of_a_modules_name() {
    for name in ["Foo", "a.ash", "1", "", "/", "/a", "a//b", "./a"] {
        assert!(interpreter().load_module(name, "1").is_err(), "{name}");
    }
    assert_eq!(shown(interpreter().load_module("user", "1")), "1:1: reserved name: user");
    assert_eq!(shown(interpreter().load_module("a/b_c-1", "(fn f () 1)")), "#a/b_c-1/f");
    assert_eq!(shown(interpreter().load_module("true", "(fn f () 1)")), "#true/f");
}

#[test]
fn load_stands_only_at_top_level() {
    assert_eq!(main(&format!("{COUNTED} (begin (require util) (#util/util))")), "util");
    assert_eq!(load("(fn f () (require a))"), "1:10: misplaced require");
    assert_eq!(load("(let () (require a))"), "1:9: misplaced require");
    assert_eq!(load("(list (require a))"), "1:7: misplaced require");
}

#[test]
fn a_macro_call_at_top_level_may_expand_into_a_load() {
    assert_eq!(main("(macro use (name) `(require ,name)) (use late) '#late/a"), "#late/a");
    assert_eq!(main("(macro use (name short) `(require ,name :as ,short)) (use ./user1/foo f) (#f/same 1 1)"), "true");
}

#[test]
fn load_takes_a_module_and_perhaps_a_short_name_after_as() {
    for parts in ["", "late 1", "late f", "late :as", "late :as \"f\"", "late :is f", "late :as f g"] {
        assert_eq!(main(&format!("(require {parts})")), "main.ash:1:1: malformed require", "{parts}");
    }
}
