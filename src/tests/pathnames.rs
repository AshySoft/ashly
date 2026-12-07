use super::load;
use crate::system::ELEMENT;

fn file(text: &str) -> String {
    load(&format!("(require (ashly file))\n{text}"))
}

fn each(cases: &[(&str, &str)]) {
    for (form, shown) in cases {
        assert_eq!(file(form), *shown, "{form}");
    }
}

fn kind(call: &str) -> String {
    file(&format!("(try {call} (fn (e kind) kind))"))
}

#[test]
fn join_puts_one_slash_between_each_part_and_the_next() {
    each(&[
        ("(file:join \"music/\" \"elf\" \"a.mpc\")", "\"music/elf/a.mpc\""),
        ("(file:join \"a//\" \"b\")", "\"a/b\""),
        ("(file:join \"/\" \"x\")", "\"/x\""),
        ("(file:join \"a\" \"\" \"b\")", "\"a/b\""),
        ("(file:join \"\" \"b\")", "\"b\""),
        ("(file:join \"a\")", "\"a\""),
        ("(file:join \"a\" \"b/\")", "\"a/b/\""),
    ]);
}

#[test]
fn join_refuses_an_absolute_part_after_the_first() {
    assert_eq!(file("(file:join \"a\" \"/b\")"), "2:1: absolute after the first part: /b");
    assert_eq!(kind("(file:join \"a\" \"/b\")"), ":value");
    assert_eq!(file("(file:join)"), "2:1: wrong number of arguments: file:join");
}

#[test]
fn name_parent_stem_and_extension_take_a_path_apart() {
    each(&[
        ("(file:name \"music/elf.tar.gz/\")", "\"elf.tar.gz\""),
        ("(file:name \"elf\")", "\"elf\""),
        ("(file:parent \"music/elf.tar.gz\")", "\"music\""),
        ("(file:parent \"/music\")", "\"/\""),
        ("(file:parent \"elf.txt\")", "\".\""),
        ("(file:parent \"a//b/./c/\")", "\"a/b/.\""),
        ("(file:stem \"music/elf.tar.gz\")", "\"elf.tar\""),
        ("(file:extension \"music/elf.tar.gz\")", "\"gz\""),
        ("(file:stem \".bashrc\")", "\".bashrc\""),
        ("(file:extension \".bashrc\")", "\"\""),
        ("(file:stem \"elf.\")", "\"elf\""),
        ("(file:extension \"elf.\")", "\"\""),
        ("(file:extension \"elf\")", "\"\""),
    ]);
}

#[test]
fn a_path_ending_in_a_root_dot_or_dot_dot_has_no_name_and_a_root_no_parent() {
    for (call, wanted) in [
        ("(file:name \"/\")", "no name: /"),
        ("(file:name \"a/..\")", "no name: a/.."),
        ("(file:stem \".\")", "no name: ."),
        ("(file:extension \"\")", "no name: "),
        ("(file:parent \"/\")", "no parent: /"),
        ("(file:parent \"\")", "no parent: "),
    ] {
        assert_eq!(file(call), format!("2:1: {wanted}"), "{call}");
        assert_eq!(kind(call), ":missing", "{call}");
    }
}

#[test]
fn normalize_removes_empty_and_dot_parts_and_each_part_followed_by_dot_dot() {
    each(&[
        ("(file:normalize \"a//./b/../c/\")", "\"a/c\""),
        ("(file:normalize \"../a\")", "\"../a\""),
        ("(file:normalize \"../../x/..\")", "\"../..\""),
        ("(file:normalize \"/..\")", "\"/\""),
        ("(file:normalize \"/a/../../b\")", "\"/b\""),
        ("(file:normalize \"a/..\")", "\".\""),
        ("(file:normalize \"\")", "\".\""),
        ("(file:normalize \"//a\")", "\"/a\""),
    ]);
}

#[test]
fn relative_gives_the_path_naming_one_path_from_a_directory() {
    each(&[
        ("(file:relative \"a/x\" \"a/b\")", "\"../x\""),
        ("(file:relative \"a/b/c\" \"a\")", "\"b/c\""),
        ("(file:relative \"a/./b\" \"a/b/\")", "\".\""),
        ("(file:relative \"/x/y\" \"/x/z/w\")", "\"../../y\""),
        ("(file:relative \"../x\" \"a\")", "\"../../x\""),
        ("(file:relative \"../x\" \"../y\")", "\"../x\""),
    ]);
}

#[test]
fn relative_refuses_paths_text_cannot_relate() {
    for (path, base) in [("/a", "b"), ("a", "/b"), ("x", "../y")] {
        let call = format!("(file:relative {path:?} {base:?})");
        assert_eq!(file(&call), format!("2:1: cannot relate {path} to {base}"), "{call}");
        assert_eq!(kind(&call), ":value");
    }
}

#[test]
fn matches_tests_a_whole_path_against_a_glob_part_by_part() {
    for (path, pattern, wanted) in [
        ("src/a.ash", "src/**/*.ash", true),
        ("src/a/b/c.ash", "src/**/*.ash", true),
        ("src/a.txt", "src/**/*.ash", false),
        ("lib/a.ash", "src/**/*.ash", false),
        ("src", "src/**", true),
        ("a/b", "*", false),
        (".git", "*", true),
        ("abc", "a?c", true),
        ("ac", "a?c", false),
        ("abc", "[a-c]bc", true),
        ("dbc", "[!a-c]bc", true),
        ("abc", "[!a-c]bc", false),
        ("]x", "[]]x", true),
        ("*", "[*]", true),
        ("a", "[*]", false),
        ("/a/b", "/**", true),
        ("a/b", "/**", false),
        ("/a", "a", false),
        ("aXbXc", "a**c", true),
        ("aX/c", "a**c", false),
        ("Elf", "elf", false),
        ("a//b/", "a/b", true),
        ("", "", true),
        ("aaaaaaaaaaaaaaaaaaaaaaaaab", "*a*a*a*a*a*a*a*c", false),
    ] {
        let call = format!("(file:matches? {path:?} {pattern:?})");
        assert_eq!(file(&call), wanted.to_string(), "{call}");
    }
}

#[test]
fn a_pattern_is_a_string_with_every_class_closed() {
    assert_eq!(file("(file:matches? \"a\" \"[a\")"), "2:1: unclosed [ in pattern: [a");
    assert_eq!(kind("(file:matches? \"z\" \"x/[a\")"), ":value");
    assert_eq!(file("(file:matches? \"a\" 3)"), "2:1: not of type :string: 3");
    let path = "(file:matches? 3 \"a\")";
    assert_eq!(file(path), format!("2:1: not of type :string or (vector :{}): 3", ELEMENT.name()));
}

#[test]
#[cfg(not(any(target_os = "macos", windows)))]
fn a_path_that_is_not_text_stays_units_and_matches_by_its_values() {
    assert_eq!(file("(file:name (vector :uint8 97 47 255))"), "[255]");
    assert_eq!(file("(file:parent (vector :uint8 255 47 98))"), "[255]");
    assert_eq!(file("(file:join (vector :uint8 255) \"b\")"), "[255 47 98]");
    assert_eq!(file("(file:matches? (vector :uint8 97 255) \"a?\")"), "true");
    assert_eq!(file("(file:matches? (vector :uint8 97 255) \"a[\\u00ff]\")"), "true");
}

#[test]
#[cfg(windows)]
fn windows_separates_with_a_backslash_too_and_gives_slashes() {
    each(&[
        ("(file:join \"C:\\\\music\" \"elf\")", "\"C:/music/elf\""),
        ("(file:parent \"C:\\\\music\\\\elf\")", "\"C:/music\""),
        ("(file:normalize \"C:\\\\a\\\\..\\\\b\")", "\"C:/b\""),
        ("(file:normalize \"C:..\")", "\"C:..\""),
        ("(file:matches? \"C:\\\\a\\\\b.ash\" \"C:/**/*.ash\")", "true"),
    ]);
    assert_eq!(file("(file:join \"a\" \"C:b\")"), "2:1: absolute after the first part: C:b");
}
