use super::{interpreter, load, shown};

const MAIN: &str = "src/tests/files/main.ash";

fn main(text: &str) -> String {
    shown(interpreter().load_named(MAIN, text)).replace("src/tests/files/", "")
}

#[test]
fn load_runs_a_files_forms_and_returns_true() {
    assert_eq!(main("(var loads 0) (load \"util.ash\")"), "true");
    assert_eq!(main("(var loads 0) (load \"util.ash\") (list loads (util))"), "(1 util)");
}

#[test]
fn forms_after_a_load_use_the_files_macros() {
    assert_eq!(main("(var loads 0) (load \"util.ash\") (twice 'a)"), "(a a)");
}

#[test]
fn a_path_is_relative_to_the_file_holding_the_load() {
    assert_eq!(main("(var loads 0) (load \"inner/up.ash\") (util)"), "util");
}

#[test]
fn a_path_in_text_without_a_name_is_relative_to_the_working_directory() {
    assert_eq!(load("(var loads 0) (load \"src/tests/files/inner/up.ash\") (util)"), "util");
}

#[test]
fn a_path_from_the_root_stands_as_it_is() {
    let path = std::env::current_dir().unwrap().join("src/tests/files/util.ash");
    assert_eq!(main(&format!("(var loads 0) (load \"{}\") (util)", path.display())), "util");
}

#[test]
fn a_file_two_files_load_loads_once() {
    let text = "(var loads 0) (load \"elf.ash\") (load \"dwarf.ash\") (list (elf) (dwarf) loads)";
    assert_eq!(main(text), "((elf util util) (dwarf util util) 1)");
}

#[test]
fn a_file_reached_by_two_paths_loads_once() {
    assert_eq!(main("(var loads 0) (load \"inner/up.ash\") (load \"util.ash\") loads"), "1");
    assert_eq!(main("(var loads 0) (load \"util.ash\") (load \"inner/../util.ash\")"), "true");
}

#[test]
fn a_file_loads_again_in_the_hosts_next_load() {
    let mut interpreter = interpreter();
    interpreter.load("(var loads 0)").unwrap();
    for _ in 0..2 {
        interpreter.load_named(MAIN, "(load \"elf.ash\")").unwrap();
    }
    assert_eq!(shown(interpreter.load("loads")), "2");
}

#[test]
fn files_that_load_each_other_are_an_error_showing_the_way_there() {
    let expected =
        "cycle-b.ash:3:1: circular load: cycle-a.ash\n  called from cycle-a.ash:2:1\n  called from main.ash:1:1";
    assert_eq!(main("(load \"cycle-a.ash\")"), expected);
}

#[test]
fn a_file_that_loads_itself_is_an_error() {
    assert_eq!(main("(load \"itself.ash\")"), "itself.ash:1:1: circular load: itself.ash\n  called from main.ash:1:1");
}

#[test]
fn a_file_loading_the_hosts_own_is_an_error() {
    let mut interpreter = interpreter();
    let loaded = interpreter.load_named("src/tests/files/cycle-a.ash", "(load \"cycle-b.ash\")");
    let expected = "cycle-b.ash:3:1: circular load: cycle-a.ash\n  called from cycle-a.ash:1:1";
    assert_eq!(shown(loaded).replace("src/tests/files/", ""), expected);
}

#[test]
fn a_load_after_a_circular_one_starts_afresh() {
    let mut interpreter = interpreter();
    assert!(interpreter.load_named(MAIN, "(load \"cycle-a.ash\")").is_err());
    assert_eq!(shown(interpreter.load_named(MAIN, "(var loads 0) (load \"util.ash\")")), "true");
}

#[test]
fn an_error_in_a_file_lists_the_loads_that_led_to_it() {
    let expected = "broken.ash:2:3: car of ()\n  called from loads-broken.ash:1:1\n  called from main.ash:2:1";
    assert_eq!(main("1\n(load \"loads-broken.ash\")"), expected);
}

#[test]
fn a_reader_error_in_a_file_lists_the_load_too() {
    assert_eq!(main("(load \"unclosed.ash\")"), "unclosed.ash:1:1: unclosed list\n  called from main.ash:1:1");
    assert_eq!(main("(load \"empty.ash\")"), "empty.ash:1:1: no forms\n  called from main.ash:1:1");
}

#[test]
fn an_error_in_a_function_a_file_defined_lists_only_the_call() {
    assert_eq!(main("(load \"late.ash\")\n(late)"), "late.ash:1:13: car of ()\n  called from main.ash:2:1");
}

#[test]
fn a_file_that_cannot_be_read_is_an_error_giving_its_path_and_the_reason() {
    let expected = "1:1: cannot load src/tests/files/missing.ash: No such file or directory (os error 2)";
    assert_eq!(load("(load \"src/tests/files/missing.ash\")"), expected);
    assert_eq!(main("1\n(load \"inner\")"), "main.ash:2:1: cannot load inner: Is a directory (os error 21)");
}

#[test]
fn load_stands_only_at_top_level() {
    assert_eq!(main("(var loads 0) (progn (load \"util.ash\") (util))"), "util");
    assert_eq!(load("(fn f () (load \"a.ash\"))"), "1:10: misplaced load");
    assert_eq!(load("(let () (load \"a.ash\"))"), "1:9: misplaced load");
    assert_eq!(load("(list (load \"a.ash\"))"), "1:7: misplaced load");
}

#[test]
fn a_macro_call_at_top_level_may_expand_into_a_load() {
    assert_eq!(main("(var loads 0) (macro use (name) `(load ,name)) (use \"util.ash\") (util)"), "util");
}

#[test]
fn load_takes_one_string_written_out() {
    assert_eq!(load("(load)"), "1:1: malformed load");
    assert_eq!(load("(load 'a)"), "1:1: malformed load");
    assert_eq!(load("(var a \"a.ash\") (load a)"), "1:17: malformed load");
    assert_eq!(load("(load \"a.ash\" \"b.ash\")"), "1:1: malformed load");
}

#[test]
fn load_is_a_reserved_name() {
    assert_eq!(load("(fn load (x) x)"), "1:1: reserved name: load");
}
