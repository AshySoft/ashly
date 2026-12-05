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

#[cfg(not(target_os = "macos"))]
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
fn read_fills_a_buffer_with_the_files_bytes_from_a_position() {
    let long = format!("{}/long.bin", made("read"));
    for (length, at) in [(0, 0), (1, 0), (5, 3), (8192, 0), (8193, 1), (16_384, 100), (LENGTH - 7, 7), (0, LENGTH)] {
        let read = format!("(file:read (fill :uint8 {length}) {long:?} {at})");
        let wanted = format!("(vector :uint8 (map (fn (i) (mod (+ i {at}) 251)) {length}))");
        assert_eq!(file(&format!("(= {read} {wanted})")), "true", "{length} {at}");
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
        ("(file:list [:int8 97])".to_owned(), "not a path: [:int8 97]"),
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
        (format!("(file:read [:uint8 0] {directory:?} 0)"), format!("cannot read {directory}")),
        (format!("(file:list \"{directory}/long.bin\")"), format!("cannot list {directory}/long.bin")),
        ("(file:size (string \"no\" (character 27) \"[2J\"))".to_owned(), "cannot read no\\u001b[2J".to_owned()),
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
    assert!(
        shown_bytes.starts_with("[:uint8 116 97 114") && shown_bytes.ends_with("66 106 246 114 107]"),
        "{shown_bytes}"
    );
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
        Ok(Value::Vector(vector)) => Rc::as_ptr(&vector).addr(),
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
    assert_eq!(file(&shared), "([:uint8 1 2 3] [:uint8 0 0 0])");
    let zeros = "(fill :uint8 20000)";
    let pattern = "(vector :uint8 (map (fn (i) (mod i 251)) 16384))";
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
    assert_eq!(shown(interpreter.load("(held)")), "[:uint8 7 7 7]");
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
    assert!(
        shown_units.starts_with("[:uint16 116 97 114") && shown_units.ends_with("66 106 55_296 114 107]"),
        "{shown_units}"
    );
}
