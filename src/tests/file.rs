use std::fs;
use std::rc::Rc;

use super::{interpreter, load, shown};
use crate::system::ELEMENT;
use crate::{HostValue, Value};

const LENGTH: usize = 20_000;

fn made(test: &str) -> String {
    let directory = format!("target/tests/file/{test}");
    let _ = fs::remove_dir_all(&directory);
    fs::create_dir_all(format!("{directory}/music/inner")).unwrap();
    fs::write(format!("{directory}/long.bin"), (0..LENGTH).map(|at| (at % 251) as u8).collect::<Vec<_>>()).unwrap();
    fs::write(format!("{directory}/music/b.mpc"), b"MPCK").unwrap();
    fs::write(format!("{directory}/music/a.txt"), b"").unwrap();
    linked(&format!("{directory}/music/linked"));
    directory
}

#[cfg(unix)]
fn linked(link: &str) {
    std::os::unix::fs::symlink("inner", link).unwrap();
}

#[cfg(windows)]
fn linked(link: &str) {
    std::os::windows::fs::symlink_dir("inner", link).unwrap();
}

fn emptied(test: &str) -> String {
    let directory = format!("target/tests/file/{test}");
    let _ = fs::remove_dir_all(&directory);
    fs::create_dir_all(&directory).unwrap();
    directory
}

fn file(text: &str) -> String {
    load(&format!("(require (ashly file))\n{text}"))
}

#[test]
fn file_is_loaded_by_a_file_that_asks_for_it() {
    let long = format!("{}/long.bin", made("loaded"));
    assert_eq!(load(&format!("(file:size {long:?})")), "1:2: no module file: file:size");
    assert_eq!(file(&format!("(list (file:size {long:?}) (file:size {long:?}))")), "(20_000 20_000)");
    assert_eq!(file("(file:size)"), "2:1: wrong number of arguments: file:size");
}

#[test]
fn a_variable_given_to_a_change_of_a_file_keeps_its_value() {
    let directory = emptied("given");
    let changes = format!(
        "(fn f (data path new)
           (file:write data path 0) (file:append data path) (file:resize path 2) (file:replace data path)
           (file:copy path new) (file:remove new) (file:rename path new) (file:make-directory path)
           (list data path new))
         (= (f \"a\" \"{directory}/a\" \"{directory}/b\") '(\"a\" \"{directory}/a\" \"{directory}/b\"))"
    );
    assert_eq!(file(&changes), "true");
}

#[test]
fn read_fills_a_buffer_with_the_files_bytes_from_a_position() {
    let long = format!("{}/long.bin", made("read"));
    for (length, at) in [(0, 0), (1, 0), (5, 3), (8192, 0), (8193, 1), (16_384, 100), (LENGTH - 7, 7), (0, LENGTH)] {
        let read = format!("(file:read (fill :uint8 {length}) {long:?} {at})");
        let wanted = format!("(collect (map (fn (i) (mod (+ i {at}) 251)) {length}) :as (vector :uint8))");
        assert_eq!(file(&format!("(= {read} {wanted})")), "true", "{length} {at}");
    }
}

#[test]
fn read_fills_a_buffer_cut_from_another_held_or_not() {
    let long = format!("{}/long.bin", made("cut"));
    let wanted = "(collect (map (fn (i) (mod (+ i 100) 251)) 16000) :as (vector :uint8))";
    for held in ["buffer", "0"] {
        let read = format!(
            "(let ((buffer (fill :uint8 19000 :with 9)) (cut (slice buffer :from 300 :to 16300)) (kept {held})) (set cut (file:read cut {long:?} 100)) (list (= cut {wanted}) (if (= kept 0) 9 (get kept 301))))"
        );
        assert_eq!(file(&read), "(true 9)", "{held}");
    }
}

#[test]
fn byte_gives_the_byte_at_a_position() {
    let long = format!("{}/long.bin", made("byte"));
    assert_eq!(file(&format!("(map (fn (at) (file:byte {long:?} at)) '(0 1 250 251 19999))")), "(0 1 250 0 170)");
}

#[test]
fn reading_below_zero_or_past_the_end_is_missing() {
    let long = format!("{}/long.bin", made("past"));
    let buffer = |length: usize| format!("(fill :uint8 {length})");
    for (read, at) in [
        (format!("(file:read {} {long:?} 19999)", buffer(2)), "20_000"),
        (format!("(file:read {} {long:?} 20001)", buffer(0)), "20_001"),
        (format!("(file:read {} {long:?} -1)", buffer(1)), "-1"),
        (format!("(file:byte {long:?} 20000)"), "20_000"),
        (format!("(file:byte {long:?} -1)"), "-1"),
        (format!("(file:byte {long:?} (pow 2 70))"), "1_180_591_620_717_411_303_424"),
        (format!("(file:byte {long:?} int64-max)"), "9_223_372_036_854_775_807"),
        (format!("(file:read {} {long:?} (pow 2 70))", buffer(0)), "1_180_591_620_717_411_303_424"),
    ] {
        assert_eq!(file(&read), format!("2:1: no such byte in {long}: {at}"), "{read}");
        assert_eq!(file(&format!("(try {read} (fn (e kind) kind))")), ":missing", "{read}");
    }
}

#[test]
fn a_buffer_is_a_uint8_vector_and_a_path_a_string_or_bytes() {
    let long = format!("{}/long.bin", made("types"));
    for (read, error) in [
        (format!("(file:read [1 2] {long:?} 0)"), "not of type (vector :uint8): [1 2]"),
        (format!("(file:read \"ab\" {long:?} 0)"), "not of type (vector :uint8): \"ab\""),
        ("(file:size 3)".to_owned(), "not a path: 3"),
        ("(file:list (vector :int8 97))".to_owned(), "not a path: [97]"),
        ("(file:directory? 'a)".to_owned(), "not a path: a"),
        (format!("(file:byte {long:?} 1.5)"), "not of type :int: 1.5"),
    ] {
        let error = error.replace("not a path", &format!("not of type :string or (vector :{})", ELEMENT.name()));
        assert_eq!(file(&read), format!("2:1: {error}"), "{read}");
    }
}

#[test]
fn a_path_that_cannot_be_read_or_listed_is_a_system_error() {
    let directory = made("system");
    for (read, error) in [
        ("(file:size \"no-such-file\")".to_owned(), "cannot read no-such-file".to_owned()),
        (format!("(file:size {directory:?})"), format!("cannot read {directory}")),
        (format!("(file:byte {directory:?} 0)"), format!("cannot read {directory}")),
        (format!("(file:read (vector :uint8 0) {directory:?} 0)"), format!("cannot read {directory}")),
        (format!("(file:list \"{directory}/long.bin\")"), format!("cannot list {directory}/long.bin")),
        ("(file:size (string \"no\" (character 27) \"[2J\"))".to_owned(), "cannot read no\\u001b[2J".to_owned()),
        (
            "(file:size (string \"nope\" (character 10) \"fake:1:1: forged\" (character 9) \"line\"))".to_owned(),
            "cannot read nope\\nfake:1:1: forged\\tline".to_owned(),
        ),
    ] {
        let given = file(&read);
        let reason = given.strip_prefix(&format!("2:1: {error}: "));
        assert!(reason.is_some_and(|reason| !reason.is_empty()), "{read} {given}");
        assert_eq!(file(&format!("(try {read} (fn (e kind) kind))")), ":system", "{read}");
    }
}

#[test]
fn size_gives_a_files_size_in_bytes() {
    let directory = made("size");
    assert_eq!(
        file(&format!("(map 'file:size '(\"{directory}/long.bin\" \"{directory}/music/a.txt\"))")),
        "(20_000 0)"
    );
}

#[test]
fn list_gives_a_directorys_entries_joined_to_its_path_and_sorted_by_their_bytes() {
    let directory = made("list");
    let names = ["a.txt", "b.mpc", "inner", "linked"].map(|name| format!("\"{directory}/music/{name}\""));
    let listed = format!("(file:list \"{directory}/music\")");
    assert_eq!(file(&listed), format!("({})", names.join(" ")));
    assert_eq!(file(&format!("(= {listed} (file:list \"{directory}/music/\"))")), "true");
    assert_eq!(file(&format!("(file:list \"{directory}/music/inner\")")), "()");
}

#[test]
#[cfg(not(any(target_os = "macos", windows)))]
fn a_name_that_is_not_utf8_is_its_bytes_and_reaches_its_file() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    let directory = made("bytes");
    fs::write(OsStr::from_bytes(&[directory.as_bytes(), b"/music/Bj\xf6rk"].concat()), b"x").unwrap();
    let first = format!("(first (file:list \"{directory}/music\"))");
    assert_eq!(file(&format!("(join (map 'character {first}))")), format!("\"{directory}/music/Björk\""));
    assert_eq!(
        file(&format!("(list (file:size {first}) (file:byte {first} 0) (file:directory? {first}))")),
        "(1 120 false)"
    );
    let shown_bytes = file(&first);
    assert!(shown_bytes.starts_with("[116 97 114") && shown_bytes.ends_with("66 106 246 114 107]"), "{shown_bytes}");
}

#[test]
fn directory_tells_whether_a_path_is_a_directory() {
    let directory = made("directory");
    let paths = ["music", "music/linked", "long.bin", "no-such-file", "long.bin/below"];
    let tested = paths.map(|path| format!("(file:directory? \"{directory}/{path}\")")).join(" ");
    assert_eq!(file(&format!("(list {tested})")), "(true true false false false)");
}

#[test]
fn a_buffer_nothing_else_holds_is_written_over_and_a_held_one_is_left_alone() {
    let long = format!("{}/long.bin", made("place"));
    let mut interpreter = interpreter();
    let address = |value: Result<HostValue, _>| match value.map(HostValue::into_value) {
        Ok(Value::Vector(_, vector)) => Rc::as_ptr(&vector).addr(),
        _ => panic!("a vector"),
    };
    let text = format!(
        "(require (ashly file)) (let ((v (fill :uint8 9000))) (fn change () (set v (file:read v {long:?} 3))) (fn held () v)) (held)"
    );
    let before = address(interpreter.load(&text));
    assert_eq!(address(interpreter.load("(change)")), before);
    let held = interpreter.load("(held)");
    assert_ne!(address(interpreter.load("(change)")), address(held));
    let shared = format!("(let ((a (fill :uint8 3)) (b a)) (list (file:read a {long:?} 1) b))");
    assert_eq!(file(&shared), "([1 2 3] [0 0 0])");
    let zeros = "(fill :uint8 20000)";
    let pattern = "(collect (map (fn (i) (mod i 251)) 16384) :as (vector :uint8))";
    let sliced =
        format!("(let ((a {zeros})) (list (= (file:read (slice a :to 16384) {long:?} 0) {pattern}) (= a {zeros})))");
    assert_eq!(file(&sliced), "(true true)");
}

#[test]
fn a_variable_keeps_its_buffer_when_reading_is_an_error() {
    let long = format!("{}/long.bin", made("kept"));
    let mut interpreter = interpreter();
    let text = format!(
        "(require (ashly file)) (let ((v (fill :uint8 3 :with 7))) (fn change () (set v (file:read v {long:?} 19999))) (fn held () v))"
    );
    assert!(interpreter.load(&text).is_ok());
    assert!(interpreter.load("(change)").is_err());
    assert_eq!(shown(interpreter.load("(held)")), "[7 7 7]");
}

#[test]
fn the_file_kept_open_is_closed_when_the_hosts_call_returns() {
    let directory = made("closed");
    let mut interpreter = interpreter();
    let byte = format!("(require (ashly file)) (file:byte \"{directory}/kept\" 0)");
    fs::write(format!("{directory}/kept"), [1]).unwrap();
    assert_eq!(shown(interpreter.load(&byte)), "1");
    fs::write(format!("{directory}/other"), [2]).unwrap();
    fs::rename(format!("{directory}/other"), format!("{directory}/kept")).unwrap();
    assert_eq!(shown(interpreter.load(&byte)), "2");
}

#[test]
#[cfg(not(any(target_os = "macos", windows)))]
fn list_sorts_by_code_point_a_byte_utf8_lacks_by_its_own_value() {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    let directory = emptied("points");
    fs::write(format!("{directory}/\u{ff}"), b"").unwrap();
    fs::write(OsStr::from_bytes(&[directory.as_bytes(), b"/\xf6"].concat()), b"").unwrap();
    let listed = format!("(file:list \"{directory}\")");
    let shown = file(&format!("(list (map 'string? {listed}) (rest {listed}))"));
    assert_eq!(shown, format!("((false true) (\"{directory}/\u{ff}\"))"));
}

#[test]
#[cfg(windows)]
fn list_sorts_by_code_point_where_utf16_units_would_not() {
    let directory = emptied("points");
    for name in ["\u{1f600}", "\u{ff61}"] {
        fs::write(format!("{directory}/{name}"), b"").unwrap();
    }
    let listed = file(&format!("(file:list \"{directory}\")"));
    assert_eq!(listed, format!("(\"{directory}/\u{ff61}\" \"{directory}/\u{1f600}\")"));
}

#[test]
#[cfg(windows)]
fn list_joins_with_a_slash_whatever_separates_the_directorys_path() {
    let directory = emptied("joined");
    fs::write(format!("{directory}/a.txt"), b"").unwrap();
    let backslashed = directory.replace('/', "\\");
    let listed = file(&format!("(file:list {backslashed:?})"));
    assert_eq!(listed, format!("(\"{}/a.txt\")", backslashed.replace('\\', "\\\\")));
}

#[test]
#[cfg(windows)]
fn a_name_that_is_not_unicode_is_its_units_and_reaches_its_file() {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;

    let directory = made("units");
    let start = format!("{directory}/music/Bj");
    let name: Vec<u16> = start.encode_utf16().chain([0xD800]).chain("rk".encode_utf16()).collect();
    fs::write(OsString::from_wide(&name), b"x").unwrap();
    let first = format!("(first (file:list \"{directory}/music\"))");
    assert_eq!(
        file(&format!("(list (file:size {first}) (file:byte {first} 0) (file:directory? {first}))")),
        "(1 120 false)"
    );
    let shown_units = file(&first);
    assert!(shown_units.starts_with("[116 97 114") && shown_units.ends_with("66 106 55_296 114 107]"), "{shown_units}");
}

fn bytes(path: &str) -> Vec<u8> {
    fs::read(path).unwrap()
}

#[test]
fn write_puts_data_over_a_file_from_a_position_and_gives_it_back() {
    let path = format!("{}/written", emptied("write"));
    assert_eq!(file(&format!("(file:write \"hello\" {path:?} 0)")), "\"hello\"");
    assert_eq!(file(&format!("(file:write (vector :uint8 74) {path:?} 0)")), "[74]");
    assert_eq!(file(&format!("(file:write \", world\" {path:?} 4)")), "\", world\"");
    assert_eq!(bytes(&path), b"Jell, world");
    assert_eq!(file(&format!("(file:write \"\" {path:?} 11)")), "\"\"");
    file(&format!("(file:write \"!\\n\" {path:?} 11)"));
    assert_eq!(bytes(&path), b"Jell, world!\n");
}

#[test]
fn a_vector_is_written_from_every_leaf() {
    let path = format!("{}/long", emptied("leaves"));
    let long = format!("(collect (map (fn (i) (mod i 251)) {LENGTH}) :as (vector :uint8))");
    file(&format!("(file:write {long} {path:?} 0)"));
    assert_eq!(bytes(&path), (0..LENGTH).map(|at| (at % 251) as u8).collect::<Vec<_>>());
    file(&format!("(file:write (slice {long} :from 9000) {path:?} 3)"));
    let wanted: Vec<u8> = (0..3).chain(9000..LENGTH).chain(LENGTH - 8997..LENGTH).map(|at| (at % 251) as u8).collect();
    assert_eq!(bytes(&path), wanted);
}

#[test]
fn writing_appending_and_resizing_create_a_missing_file_but_no_directory() {
    let directory = emptied("create");
    for (call, made) in [
        ("(file:write \"a\" \"{directory}/written\" 0)", b"a".as_slice()),
        ("(file:append \"b\" \"{directory}/appended\")", b"b"),
        ("(file:resize \"{directory}/resized\" 2)", &[0, 0]),
    ] {
        let call = call.replace("{directory}", &directory);
        file(&call);
        let name = call.split('"').nth(call.matches('"').count() - 1).unwrap();
        assert_eq!(bytes(name), made, "{call}");
        let missing = call.replace(&directory, &format!("{directory}/no-such-directory"));
        assert!(file(&missing).starts_with(&format!("2:1: cannot write {directory}/no-such-directory/")), "{missing}");
    }
}

#[test]
fn writing_below_zero_or_past_the_end_is_missing_and_makes_no_file() {
    let directory = emptied("write-past");
    fs::write(format!("{directory}/five"), b"12345").unwrap();
    for (path, at, shown) in [
        ("five", "6", "6"),
        ("five", "-1", "-1"),
        ("missing", "1", "1"),
        ("five", "(pow 2 70)", "1_180_591_620_717_411_303_424"),
    ] {
        let write = format!("(file:write \"x\" \"{directory}/{path}\" {at})");
        assert_eq!(file(&write), format!("2:1: no such byte in {directory}/{path}: {shown}"));
        assert_eq!(file(&format!("(try {write} (fn (e kind) kind))")), ":missing");
    }
    assert_eq!(bytes(&format!("{directory}/five")), b"12345");
    assert!(!fs::exists(format!("{directory}/missing")).unwrap());
}

#[test]
fn append_writes_after_the_last_byte_and_gives_its_data_back() {
    let path = format!("{}/log", emptied("append"));
    let appended = format!("(list (file:append \"one\\n\" {path:?}) (file:append (vector :uint8 50 10) {path:?}))");
    assert_eq!(file(&appended), "(\"one\n\" [50 10])");
    file(&format!("(file:append \"three\\n\" {path:?})"));
    assert_eq!(bytes(&path), b"one\n2\nthree\n");
}

#[test]
fn resize_cuts_a_file_or_pads_it_with_zeros_and_gives_its_path_back() {
    let path = format!("{}/sized", emptied("resize"));
    fs::write(&path, b"abcdef").unwrap();
    assert_eq!(file(&format!("(file:resize {path:?} 2)")), format!("{path:?}"));
    assert_eq!(bytes(&path), b"ab");
    file(&format!("(file:resize {path:?} 4)"));
    assert_eq!(bytes(&path), b"ab\0\0");
    assert_eq!(file(&format!("(file:resize {path:?} -1)")), "2:1: below 0: -1");
    assert_eq!(file(&format!("(try (file:resize {path:?} -1) (fn (e kind) kind))")), ":value");
    assert_eq!(file(&format!("(file:resize {path:?} 1.5)")), "2:1: not of type :int: 1.5");
}

#[test]
fn data_is_a_string_or_a_uint8_vector_refused_before_any_file_is_made() {
    let directory = emptied("data");
    for data in ["3", "[1 2]", "(vector :int8 1)", "[a]", "'a"] {
        for call in ["(file:write {data} {path} 0)", "(file:append {data} {path})", "(file:replace {data} {path})"] {
            let call = call.replace("{data}", data).replace("{path}", &format!("\"{directory}/made\""));
            let culprit = file(&format!("(string {data})"));
            let wanted = format!("2:1: not of type :string or (vector :uint8): {}", &culprit[1..culprit.len() - 1]);
            assert_eq!(file(&call), wanted, "{call}");
            assert_eq!(file(&format!("(try {call} (fn (e kind) kind))")), ":type", "{call}");
        }
    }
    assert!(!fs::exists(format!("{directory}/made")).unwrap());
    let path = "(file:write \"a\" 3 0)";
    assert_eq!(file(path), format!("2:1: not of type :string or (vector :{}): 3", ELEMENT.name()));
}

#[test]
fn a_path_that_cannot_be_written_is_a_system_error() {
    let directory = emptied("unwritable");
    for call in [
        format!("(file:write \"a\" {directory:?} 0)"),
        format!("(file:append \"a\" {directory:?})"),
        format!("(file:resize {directory:?} 0)"),
        format!("(file:replace \"a\" {directory:?})"),
    ] {
        let given = file(&call);
        let reason = given.strip_prefix(&format!("2:1: cannot write {directory}: "));
        assert!(reason.is_some_and(|reason| !reason.is_empty()), "{call} {given}");
        assert_eq!(file(&format!("(try {call} (fn (e kind) kind))")), ":system", "{call}");
    }
}

#[test]
fn reads_and_writes_share_the_file_kept_open() {
    let path = format!("{}/shared", emptied("shared"));
    let calls = format!(
        "(list (file:write \"abc\" {path:?} 0) (file:byte {path:?} 2) (file:append \"d\" {path:?}) (file:size {path:?}) (file:write \"X\" {path:?} 0) (file:read (fill :uint8 4) {path:?} 0) (file:resize {path:?} 1) (file:size {path:?}))"
    );
    assert_eq!(file(&calls), format!("(\"abc\" 99 \"d\" 4 \"X\" [88 98 99 100] {path:?} 1)"));
}

#[test]
fn an_append_after_another_program_renamed_the_file_makes_a_new_one() {
    let directory = emptied("renamed");
    let (path, renamed) = (format!("{directory}/log"), format!("{directory}/log.1"));
    let mut interpreter = interpreter();
    let (from, to) = (path.clone(), renamed.clone());
    interpreter.print(move |_| fs::rename(&from, &to).unwrap());
    let text = format!("(file:append \"one\" {path:?}) (print 1) (file:append \"two\" {path:?})");
    assert_eq!(shown(interpreter.load(&format!("(require (ashly file)) {text}"))), "\"two\"");
    assert_eq!((bytes(&renamed), bytes(&path)), (b"one".to_vec(), b"two".to_vec()));
}

#[test]
fn replace_makes_a_file_hold_exactly_its_data_and_leaves_nothing_beside_it() {
    let directory = emptied("replace");
    let path = format!("{directory}/whole");
    fs::write(&path, b"a much longer old file").unwrap();
    assert_eq!(file(&format!("(file:replace \"new\" {path:?})")), "\"new\"");
    assert_eq!(bytes(&path), b"new");
    assert_eq!(file(&format!("(file:replace (vector :uint8 1 2) \"{directory}/made\")")), "[1 2]");
    assert_eq!(bytes(&format!("{directory}/made")), [1, 2]);
    let names: Vec<_> = fs::read_dir(&directory).unwrap().map(|entry| entry.unwrap().file_name()).collect();
    assert_eq!(names.len(), 2, "{names:?}");
}

#[test]
fn replace_closes_the_file_kept_open_so_a_read_after_it_sees_the_new_file() {
    let path = format!("{}/kept", emptied("replace-kept"));
    fs::write(&path, b"A").unwrap();
    let calls = format!("(list (file:byte {path:?} 0) (file:replace \"B\" {path:?}) (file:byte {path:?} 0))");
    assert_eq!(file(&calls), "(65 \"B\" 66)");
}

#[test]
fn replace_refuses_a_directory_and_leaves_the_old_file_when_it_fails() {
    let directory = emptied("replace-refused");
    fs::create_dir(format!("{directory}/inner")).unwrap();
    let refused = file(&format!("(file:replace \"x\" \"{directory}/inner\")"));
    assert!(refused.starts_with(&format!("2:1: cannot write {directory}/inner: ")), "{refused}");
    assert_eq!(fs::read_dir(&directory).unwrap().count(), 1);
}

#[test]
#[cfg(unix)]
fn replace_keeps_permissions_and_refuses_what_the_script_cannot_write() {
    use std::os::unix::fs::PermissionsExt;

    let directory = emptied("replace-modes");
    let path = format!("{directory}/mode");
    fs::write(&path, b"old").unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).unwrap();
    file(&format!("(file:replace \"new\" {path:?})"));
    assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o640);
    fs::set_permissions(&path, fs::Permissions::from_mode(0o440)).unwrap();
    let refused = file(&format!("(file:replace \"newer\" {path:?})"));
    assert!(refused.starts_with(&format!("2:1: cannot write {path}: ")), "{refused}");
    assert_eq!(bytes(&path), b"new");
    assert_eq!(file("(file:replace \"x\" \"/dev/null\")"), "2:1: cannot write /dev/null: not a file");
    assert_eq!(fs::read_dir(&directory).unwrap().count(), 1);
}

#[test]
#[cfg(unix)]
fn copy_and_replace_drop_the_set_user_id_set_group_id_and_sticky_bits() {
    use std::os::unix::fs::PermissionsExt;

    let directory = emptied("special-bits");
    let (tool, copied) = (format!("{directory}/tool"), format!("{directory}/copied"));
    fs::write(&tool, b"#!/bin/sh\n").unwrap();
    let special = |mode| fs::set_permissions(&tool, fs::Permissions::from_mode(mode));
    special(0o7755).or_else(|_| special(0o6755)).unwrap();
    file(&format!("(file:copy {tool:?} {copied:?})"));
    assert_eq!(fs::metadata(&copied).unwrap().permissions().mode() & 0o7777, 0o755);
    file(&format!("(file:replace \"#!/bin/sh\nid\n\" {tool:?})"));
    assert_eq!(fs::metadata(&tool).unwrap().permissions().mode() & 0o7777, 0o755);
}

#[test]
#[cfg(unix)]
fn replace_follows_a_link_to_the_file_it_names_and_leaves_other_hard_links() {
    use std::os::unix::fs::symlink;

    let directory = emptied("replace-links");
    fs::write(format!("{directory}/target"), b"old").unwrap();
    symlink("target", format!("{directory}/near")).unwrap();
    symlink("near", format!("{directory}/far")).unwrap();
    fs::hard_link(format!("{directory}/target"), format!("{directory}/hard")).unwrap();
    file(&format!("(file:replace \"new\" \"{directory}/far\")"));
    assert!(fs::symlink_metadata(format!("{directory}/far")).unwrap().file_type().is_symlink());
    assert_eq!(bytes(&format!("{directory}/far")), b"new");
    assert_eq!(bytes(&format!("{directory}/hard")), b"old");
    symlink("absent", format!("{directory}/dangling")).unwrap();
    file(&format!("(file:replace \"made\" \"{directory}/dangling\")"));
    assert_eq!(bytes(&format!("{directory}/absent")), b"made");
}

#[test]
#[cfg(unix)]
fn a_file_the_script_may_write_but_not_read_is_written() {
    use std::os::unix::fs::PermissionsExt;

    let path = format!("{}/write-only", emptied("write-only"));
    fs::write(&path, b"ab").unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o200)).unwrap();
    let calls = format!("(list (file:write \"c\" {path:?} 2) (file:append \"d\" {path:?}) (file:resize {path:?} 5))");
    assert_eq!(file(&calls), format!("(\"c\" \"d\" {path:?})"));
    assert!(file(&format!("(file:size {path:?})")).starts_with(&format!("2:1: cannot read {path}: ")));
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
    assert_eq!(bytes(&path), b"abcd\0");
}

fn kind(call: &str) -> String {
    file(&format!("(try {call} (fn (e kind) kind))"))
}

#[test]
fn make_directory_makes_each_missing_directory_and_leaves_one_already_there() {
    let directory = made("make");
    let deep = format!("{directory}/new/deeper/deepest");
    assert_eq!(file(&format!("(file:make-directory {deep:?})")), format!("{deep:?}"));
    assert!(fs::metadata(&deep).unwrap().is_dir());
    for there in ["music", "music/linked"] {
        let there = format!("{directory}/{there}");
        assert_eq!(file(&format!("(file:make-directory {there:?})")), format!("{there:?}"));
    }
    for blocked in ["long.bin", "long.bin/below"] {
        let call = format!("(file:make-directory \"{directory}/{blocked}\")");
        assert!(file(&call).starts_with(&format!("2:1: cannot make {directory}/{blocked}: ")), "{call}");
        assert_eq!(kind(&call), ":system");
    }
}

#[test]
fn remove_removes_a_file_a_link_or_a_whole_directory_and_follows_no_link_out() {
    let directory = made("remove");
    let music = format!("{directory}/music");
    assert_eq!(file(&format!("(file:remove \"{music}/b.mpc\")")), format!("\"{music}/b.mpc\""));
    file(&format!("(file:remove \"{music}/linked\")"));
    assert!(fs::metadata(format!("{music}/inner")).unwrap().is_dir());
    fs::write(format!("{music}/inner/kept"), b"x").unwrap();
    fs::create_dir(format!("{directory}/outside")).unwrap();
    fs::write(format!("{directory}/outside/kept"), b"x").unwrap();
    symlinked_directory(&format!("{directory}/outside"), &format!("{music}/inner/out"));
    file(&format!("(file:remove {music:?})"));
    assert!(!fs::exists(&music).unwrap());
    assert_eq!(bytes(&format!("{directory}/outside/kept")), b"x");
    let missing = format!("(file:remove \"{directory}/no-such-file\")");
    assert!(file(&missing).starts_with(&format!("2:1: cannot remove {directory}/no-such-file: ")));
    assert_eq!(kind(&missing), ":system");
}

#[cfg(unix)]
fn symlinked_directory(target: &str, link: &str) {
    std::os::unix::fs::symlink(fs::canonicalize(target).unwrap(), link).unwrap();
}

#[cfg(windows)]
fn symlinked_directory(target: &str, link: &str) {
    std::os::windows::fs::symlink_dir(fs::canonicalize(target).unwrap(), link).unwrap();
}

#[test]
fn remove_refuses_a_root_and_a_path_ending_in_dot_or_dot_dot() {
    let directory = made("unremovable");
    for path in [".", "..", "/", "//", &format!("{directory}/music/.."), &format!("{directory}/music/./")] {
        let call = format!("(file:remove {path:?})");
        assert_eq!(file(&call), format!("2:1: cannot remove a root, . or ..: {path}"), "{call}");
        assert_eq!(kind(&call), ":value");
    }
    assert!(fs::metadata(format!("{directory}/music/a.txt")).is_ok());
}

#[test]
fn rename_moves_a_file_or_directory_and_replaces_a_file_already_there() {
    let directory = made("rename");
    let music = format!("{directory}/music");
    let moved = format!("(file:rename \"{music}/a.txt\" \"{music}/moved.txt\")");
    assert_eq!(file(&moved), format!("\"{music}/moved.txt\""));
    assert_eq!(
        file(&format!("(file:rename \"{music}/b.mpc\" \"{music}/moved.txt\")")),
        format!("\"{music}/moved.txt\"")
    );
    assert_eq!(bytes(&format!("{music}/moved.txt")), b"MPCK");
    assert!(!fs::exists(format!("{music}/b.mpc")).unwrap());
    file(&format!("(file:rename \"{music}/inner\" \"{directory}/inner\")"));
    assert!(fs::metadata(format!("{directory}/inner")).unwrap().is_dir());
}

#[test]
fn rename_refuses_a_move_onto_a_directory_or_of_a_directory_onto_anything() {
    let directory = made("rename-refused");
    fs::create_dir(format!("{directory}/empty")).unwrap();
    for (path, new) in [("long.bin", "music"), ("music/inner", "empty"), ("music/inner", "long.bin"), ("absent", "new")]
    {
        let call = format!("(file:rename \"{directory}/{path}\" \"{directory}/{new}\")");
        let wanted = format!("2:1: cannot rename {directory}/{path} to {directory}/{new}: ");
        assert!(file(&call).starts_with(&wanted), "{call} {}", file(&call));
        assert_eq!(kind(&call), ":system");
    }
    assert!(fs::metadata(format!("{directory}/music/inner")).unwrap().is_dir());
    assert_eq!(bytes(&format!("{directory}/long.bin")).len(), LENGTH);
}

#[test]
fn copy_gives_a_new_path_the_files_bytes_and_replaces_a_file_already_there() {
    let directory = made("copy");
    let copied = format!("(file:copy \"{directory}/music/b.mpc\" \"{directory}/copy\")");
    assert_eq!(file(&copied), format!("\"{directory}/copy\""));
    file(&format!("(file:copy \"{directory}/long.bin\" \"{directory}/copy\")"));
    assert_eq!(bytes(&format!("{directory}/copy")), bytes(&format!("{directory}/long.bin")));
    assert_eq!(bytes(&format!("{directory}/music/b.mpc")), b"MPCK");
    assert_eq!(fs::read_dir(&directory).unwrap().count(), 3);
}

#[test]
fn copy_refuses_a_directory_and_the_file_it_copies_however_its_path_is_spelled() {
    let directory = made("copy-refused");
    for (path, new, reason) in [
        ("music", "new", None),
        ("long.bin", "music", None),
        ("long.bin", "long.bin", Some("the same file")),
        ("long.bin", "./long.bin", Some("the same file")),
        ("music/b.mpc", "music/linked/../b.mpc", Some("the same file")),
    ] {
        let call = format!("(file:copy \"{directory}/{path}\" \"{directory}/{new}\")");
        let given = file(&call);
        let wanted = format!("2:1: cannot copy {directory}/{path} to {directory}/{new}: ");
        assert!(given.starts_with(&wanted), "{call} {given}");
        assert!(reason.is_none_or(|reason| given.ends_with(reason)), "{given}");
        assert_eq!(kind(&call), ":system");
    }
    assert_eq!(bytes(&format!("{directory}/long.bin")).len(), LENGTH);
}

#[test]
#[cfg(unix)]
fn copy_keeps_the_files_permissions_and_copies_over_a_hard_link_to_it_unharmed() {
    use std::os::unix::fs::PermissionsExt;

    let directory = made("copy-modes");
    let (path, new) = (format!("{directory}/long.bin"), format!("{directory}/copy"));
    fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).unwrap();
    file(&format!("(file:copy {path:?} {new:?})"));
    assert_eq!(fs::metadata(&new).unwrap().permissions().mode() & 0o777, 0o640);
    fs::hard_link(&path, format!("{directory}/hard")).unwrap();
    file(&format!("(file:copy {path:?} \"{directory}/hard\")"));
    assert_eq!(bytes(&path).len(), LENGTH);
    assert_eq!(bytes(&format!("{directory}/hard")).len(), LENGTH);
}

#[test]
fn changing_a_path_closes_the_file_kept_open_and_a_path_is_checked_first() {
    let directory = made("change-kept");
    let (long, mpc) = (format!("{directory}/long.bin"), format!("{directory}/music/b.mpc"));
    let renamed = format!("(list (file:byte {long:?} 1) (file:rename {mpc:?} {long:?}) (file:byte {long:?} 1))");
    assert_eq!(file(&renamed), format!("(1 {long:?} 80)"));
    let copied =
        format!("(list (file:byte {long:?} 1) (file:copy \"{directory}/music/a.txt\" {long:?}) (file:size {long:?}))");
    assert_eq!(file(&copied), format!("(80 {long:?} 0)"));
    let removed = format!("(list (file:size {long:?}) (file:remove {long:?}) (file:size {long:?}))");
    assert!(file(&removed).contains(&format!(": cannot read {long}: ")));
    let typed = format!("(file:rename \"{directory}/music/a.txt\" 3)");
    assert_eq!(file(&typed), format!("2:1: not of type :string or (vector :{}): 3", ELEMENT.name()));
    assert!(fs::exists(format!("{directory}/music/a.txt")).unwrap());
}

#[test]
fn info_describes_a_file_a_directory_and_a_link_itself() {
    let directory = made("info");
    let long = format!("{directory}/long.bin");
    let moment = std::time::UNIX_EPOCH + std::time::Duration::from_micros(1_700_000_000_123_456);
    fs::File::options().write(true).open(&long).unwrap().set_modified(moment).unwrap();
    let file_info = file(&format!("(file:info {long:?})"));
    assert!(
        file_info.starts_with("{:kind :file :size 20_000 :modified 1_700_000_000_123_456 :permissions "),
        "{file_info}"
    );
    let described = |path: &str, key: &str| file(&format!("(get (file:info \"{directory}/{path}\") {key})"));
    assert_eq!(described("music", ":kind"), ":directory");
    assert_eq!(described("music", ":size"), "0");
    assert_eq!(described("music/linked", ":kind"), ":link");
    assert_eq!(described("music/linked", ":target"), "\"inner\"");
    assert_eq!(described("music/linked", ":size"), "0");
    assert_eq!(file(&format!("(has-key? (file:info {long:?}) :target)")), "false");
}

#[test]
fn info_describes_a_link_that_names_nothing_and_refuses_a_path_that_does() {
    let directory = made("info-missing");
    linked(&format!("{directory}/dangling"));
    let dangling = file(&format!("(file:info \"{directory}/dangling\")"));
    assert!(dangling.starts_with("{:kind :link :size 0 :modified "), "{dangling}");
    assert!(dangling.ends_with(":target \"inner\"}"), "{dangling}");
    let missing = format!("(file:info \"{directory}/no-such-file\")");
    assert!(file(&missing).starts_with(&format!("2:1: cannot read {directory}/no-such-file: ")));
    assert_eq!(kind(&missing), ":system");
    assert_eq!(file("(file:info 3)"), format!("2:1: not of type :string or (vector :{}): 3", ELEMENT.name()));
}

#[test]
#[cfg(unix)]
fn info_gives_unix_permission_bits_and_other_for_anything_but_a_file_directory_or_link() {
    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::net::UnixListener;

    let directory = made("info-unix");
    fs::set_permissions(format!("{directory}/long.bin"), fs::Permissions::from_mode(0o640)).unwrap();
    fs::set_permissions(format!("{directory}/music"), fs::Permissions::from_mode(0o1755)).unwrap();
    let permissions = |path: &str| file(&format!("(get (file:info \"{directory}/{path}\") :permissions)"));
    assert_eq!(permissions("long.bin"), "416");
    assert_eq!(permissions("music"), "1_005");
    let _listener = UnixListener::bind(format!("{directory}/socket")).unwrap();
    assert_eq!(file(&format!("(get (file:info \"{directory}/socket\") :kind)")), ":other");
    let early = std::time::UNIX_EPOCH - std::time::Duration::from_hours(24);
    fs::File::options().write(true).open(format!("{directory}/long.bin")).unwrap().set_modified(early).unwrap();
    assert_eq!(file(&format!("(get (file:info \"{directory}/long.bin\") :modified)")), "-86_400_000_000");
}

#[test]
#[cfg(windows)]
fn info_gives_windows_read_only_flag_as_permission_bits() {
    let directory = made("info-windows");
    let long = format!("{directory}/long.bin");
    assert_eq!(file(&format!("(get (file:info {long:?}) :permissions)")), "438");
    let mut permissions = fs::metadata(&long).unwrap().permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&long, permissions).unwrap();
    assert_eq!(file(&format!("(get (file:info {long:?}) :permissions)")), "292");
}

#[test]
fn walk_gives_every_path_below_a_directory_each_before_its_entries_and_never_through_a_link() {
    let directory = made("walk");
    fs::write(format!("{directory}/music/inner/deep.txt"), b"").unwrap();
    let names =
        ["long.bin", "music", "music/a.txt", "music/b.mpc", "music/inner", "music/inner/deep.txt", "music/linked"];
    let wanted = names.map(|name| format!("\"{directory}/{name}\"")).join(" ");
    assert_eq!(file(&format!("(collect (file:walk {directory:?}))")), format!("({wanted})"));
    assert_eq!(file(&format!("(stream? (file:walk {directory:?}))")), "true");
}

#[test]
fn walk_goes_into_a_directory_only_when_into_gives_anything_but_false() {
    let directory = made("walk-into");
    fs::write(format!("{directory}/music/inner/deep.txt"), b"").unwrap();
    let asked = format!(
        "(let ((asked ())) (list (collect (file:walk \"{directory}/music\" :into (fn (path) (set asked (cons path asked)) (if (ends-with? path \"inner\") false ())))) asked))"
    );
    let music = format!("{directory}/music");
    assert_eq!(
        file(&asked),
        format!("((\"{music}/a.txt\" \"{music}/b.mpc\" \"{music}/inner\" \"{music}/linked\") (\"{music}/inner\"))")
    );
}

#[test]
fn walk_reads_a_directory_only_when_asked_for_the_item_after_it() {
    let directory = made("walk-lazy");
    let mut interpreter = interpreter();
    let text =
        format!("(require (ashly file)) (let ((walk (file:walk \"{directory}/music\"))) (fn step () (next walk)))");
    assert!(interpreter.load(&text).is_ok());
    let steps: Vec<_> = (0..3).map(|_| shown(interpreter.load("(step)"))).collect();
    assert_eq!(steps, ["a.txt", "b.mpc", "inner"].map(|name| format!("\"{directory}/music/{name}\"")));
    fs::write(format!("{directory}/music/inner/late.txt"), b"").unwrap();
    assert_eq!(shown(interpreter.load("(step)")), format!("\"{directory}/music/inner/late.txt\""));
    let missing = format!("(file:walk \"{directory}/no-such-directory\")");
    assert_eq!(file(&format!("(stream? {missing})")), "true");
}

#[test]
fn walk_is_the_error_file_list_gives_where_it_reaches_what_it_cannot_list() {
    let directory = made("walk-unlisted");
    for path in ["long.bin", "no-such-directory"] {
        let call = format!("(next (file:walk \"{directory}/{path}\"))");
        assert!(file(&call).starts_with(&format!("2:1: cannot list {directory}/{path}: ")), "{}", file(&call));
        assert_eq!(kind(&call), ":system");
    }
}
