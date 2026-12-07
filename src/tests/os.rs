use std::ffi::OsString;
use std::time::{SystemTime, UNIX_EPOCH};

use super::{interpreter, load, loaded_in_turn, shown};

fn os(text: &str) -> String {
    load(&format!("(require (ashly os))\n{text}"))
}

#[test]
fn os_is_loaded_by_a_file_that_asks_for_it() {
    assert_eq!(load("(urandom 8)"), "1:1: undefined function: urandom");
    assert_eq!(load("(os:urandom 8)"), "1:2: no module os: os:urandom");
    assert_eq!(load("(require (ashly os) :as o) (os:urandom 8)"), "1:29: no module os: os:urandom");
    assert_eq!(os("(list (os:urandom 0) (os:urandom 0))"), "(0 0)");
    assert_eq!(load("(require (ashly os) :as host) (host:urandom 0)"), "0");
    assert_eq!(loaded_in_turn(&["(require (ashly os))", "(os:urandom 0)"]), "0");
}

#[test]
fn os_reaches_no_built_in_for_others() {
    assert_eq!(load("(inner 'urandom 8)"), "1:1: undefined function: inner");
    assert_eq!(os("(os:urandom)"), "2:1: wrong number of arguments: os:urandom");
}

#[test]
fn urandom_gives_an_integer_of_that_many_bits() {
    for count in [1, 8, 53, 63, 64, 65, 200] {
        let drawn = format!("(let ((n (os:urandom {count}))) (and (int? n) (<= 0 n) (< n (pow 2 {count}))))");
        assert_eq!(os(&drawn), "true", "{count}");
    }
    assert_eq!(os("(= (os:urandom 128) (os:urandom 128))"), "false");
}

#[test]
fn urandom_takes_a_count_up_to_a_million() {
    for (count, error) in
        [("-1", "count below 0: -1"), ("1.5", "not of type :int: 1.5"), ("1_000_001", "integer too large: os:urandom")]
    {
        assert_eq!(os(&format!("(os:urandom {count})")), format!("2:1: {error}"));
    }
    assert_eq!(os("(require (ashly bits)) (<= (bits:length (os:urandom 1_000_000)) 1_000_000)"), "true");
}

#[test]
fn the_host_loads_no_builtin_module_at_a_place() {
    for name in ["ashly/os", "ashly/random", "ashly"] {
        assert_eq!(shown(interpreter().load_at(name, 1, 1, "1")), format!("1:1: reserved name: {name}"));
    }
}

#[test]
fn time_gives_the_system_clocks_microseconds_since_1970() {
    let micros = || SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_micros();
    let before = micros();
    let shown = os("(os:time)");
    let after = micros();
    let time: u128 = shown.replace('_', "").parse().unwrap();
    assert!((before..=after).contains(&time), "{before} {time} {after}");
}

#[test]
fn monotonic_gives_nanoseconds_that_never_go_back() {
    assert_eq!(
        os(
            "(let ((before (os:monotonic))) (sleep 0.01) (let ((after (os:monotonic))) (list (int? before) (<= before after) (>= (- after before) 10_000_000))))"
        ),
        "(true true true)"
    );
    assert_eq!(
        os("(let ((readings (collect (take (produce (os:monotonic)) 1000)))) (= readings (sort readings)))"),
        "true"
    );
    assert_eq!(os("(os:monotonic 1)"), "2:1: wrong number of arguments: os:monotonic");
}

#[test]
fn time_takes_nothing() {
    assert_eq!(os("(os:time 1)"), "2:1: wrong number of arguments: os:time");
}

#[test]
fn arguments_are_the_words_the_host_passed_each_not_text_as_its_units() {
    assert_eq!(os("(os:arguments)"), "()");
    assert_eq!(os("(os:arguments 1)"), "2:1: wrong number of arguments: os:arguments");
    let mut interpreter = interpreter();
    interpreter.pass_arguments([OsString::from("~/music"), OsString::from("two words"), not_text()]);
    let expected = if cfg!(windows) { "[66 55_296]" } else { "[66 255]" };
    assert_eq!(
        shown(interpreter.load("(require (ashly os)) (os:arguments)")),
        format!(r#"("~/music" "two words" {expected})"#)
    );
}

#[cfg(unix)]
fn not_text() -> OsString {
    std::os::unix::ffi::OsStringExt::from_vec(vec![0x42, 0xff])
}

#[cfg(windows)]
fn not_text() -> OsString {
    std::os::windows::ffi::OsStringExt::from_wide(&[0x42, 0xD800])
}
