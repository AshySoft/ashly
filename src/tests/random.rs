use super::load;

fn random(text: &str) -> String {
    load(&format!("(load /random)\n{text}"))
}

#[test]
fn random_is_loaded_by_a_file_that_asks_for_it() {
    assert_eq!(load("(#random/int 0)"), "1:1: no module is loaded as random: #random/int");
    assert_eq!(random("(list (#random/int 0) (#/random/int 0) (int 1.5))"), "(0 0 1)");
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
        ("1.5", "not an integer: 1.5"),
        ("[6]", "not an integer: [6]"),
        ("", "wrong number of arguments: #/random/int"),
    ] {
        assert_eq!(random(&format!("(#random/int {limit})")), format!("2:1: {error}"));
    }
}
