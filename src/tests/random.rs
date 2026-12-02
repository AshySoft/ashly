use super::{interpreter, load, shown};

fn random(text: &str) -> String {
    load(&format!("(load /random)\n{text}"))
}

#[test]
fn random_is_loaded_by_a_file_that_asks_for_it() {
    assert_eq!(load("(#random/int 0)"), "1:1: no module random: #random/int");
    assert_eq!(random("(list (#random/int 0) (#/random/int 0) (int 1.5))"), "(0 0 1)");
}

#[test]
fn a_standard_modules_names_are_reached_only_in_a_file_that_loads_it() {
    assert_eq!(load("(#/random/int 0)"), "1:1: /random is not loaded here: #/random/int");
    assert_eq!(load("(fn f () #/random/x)"), "1:1: /random is not loaded here: #/random/x");
    assert_eq!(load("(list '#/random/int)"), "(#/random/int)");
    let mut interpreter = interpreter();
    interpreter.load_module("lib/dice", "(load /random :as r)").unwrap();
    assert_eq!(
        shown(interpreter.load_module("lib/game", "(#/random/int 0)")),
        "lib/game.ash:1:1: /random is not loaded here: #/random/int"
    );
    assert_eq!(shown(interpreter.load("(#/random/int 0)")), "1:1: /random is not loaded here: #/random/int");
}

#[test]
fn a_template_reaches_a_standard_module_by_the_macros_file() {
    let mut interpreter = interpreter();
    interpreter.load_module("lib/dice", "(load /random) (macro roll () `(#random/int 0)) (export roll)").unwrap();
    assert_eq!(shown(interpreter.load("(#lib/dice/roll)")), "0");
    interpreter.load_module("lib/coin", "(macro flip () '(#/random/int 1)) (export flip)").unwrap();
    assert_eq!(
        shown(interpreter.load("(load /random)\n(#lib/coin/flip)")),
        "2:1: /random is not loaded here: #/random/int"
    );
}

#[test]
fn call_reaches_a_standard_module_once_any_file_has_loaded_it() {
    let mut interpreter = interpreter();
    assert_eq!(shown(interpreter.load("(call '#/random/int 0)")), "1:1: undefined function: #/random/int");
    interpreter.load_module("lib/dice", "(load /random)").unwrap();
    assert_eq!(shown(interpreter.load("(call '#/random/int 0)")), "0");
}

#[test]
fn int_gives_an_integer_up_to_its_limit() {
    for limit in ["0", "1", "6", "255", "256", "uint64-max", "100_000_000_000_000_000_000"] {
        let drawn = format!("(let ((n (#random/int {limit}))) (and (int? n) (<= 0 n {limit})))");
        assert_eq!(random(&drawn), "true", "{limit}");
    }
}

#[test]
fn int_reaches_its_limit() {
    let drawn = "(let ((seen {})) (for (_ 300) (set seen (put seen (#random/int 2) true))) (sort (keys seen)))";
    assert_eq!(random(drawn), "(0 1 2)");
}

#[test]
fn int_takes_an_integer_not_below_zero() {
    for (limit, error) in [
        ("-1", "below 0: -1"),
        ("-100_000_000_000_000_000_000", "below 0: -100_000_000_000_000_000_000"),
        ("1.5", "not of type :int: 1.5"),
        ("[6]", "not of type :int: [6]"),
        ("", "wrong number of arguments: #/random/int"),
    ] {
        assert_eq!(random(&format!("(#random/int {limit})")), format!("2:1: {error}"));
    }
}
