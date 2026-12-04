use super::{in_files, interpreter, load, module, shown};

fn random(text: &str) -> String {
    load(&format!("(require (ashly random))\n{text}"))
}

#[test]
fn random_is_loaded_by_a_file_that_asks_for_it() {
    assert_eq!(load("(#random/rng)"), "1:1: no module random: #random/rng");
    assert_eq!(random("(list (#random/uint8 (#random/rng :seed 7)) (#random/uint8 (#random/rng :seed 7)))"), "(14 14)");
}

#[test]
fn a_builtin_modules_names_are_reached_only_in_a_module_that_requires_it() {
    assert_eq!(load("(#random/rng)"), "1:1: no module random: #random/rng");
    assert_eq!(load("(fn f () #random/x)"), "1:1: no module random: #random/x");
    assert_eq!(load("(list '#random/rng)"), "(#random/rng)");
    let mut interpreter = interpreter();
    module(&mut interpreter, "lib/dice", "(require (ashly random) :as r)").unwrap();
    assert_eq!(
        in_files(&shown(module(&mut interpreter, "lib/game", "(#random/rng)"))),
        "lib/game.ash:1:1: no module random: #random/rng"
    );
    assert_eq!(shown(interpreter.load("(#random/rng)")), "1:1: no module random: #random/rng");
}

#[test]
fn a_template_reaches_a_standard_module_by_the_macros_file() {
    let mut interpreter = interpreter();
    let dice = "(require (ashly random)) (macro roll () `(#random/uint8 (#random/rng :seed 7))) (export roll)";
    module(&mut interpreter, "lib/dice", dice).unwrap();
    assert_eq!(shown(module(&mut interpreter, "main", "(require lib/dice) (#dice/roll)")), "14");
    module(&mut interpreter, "lib/coin", "(macro flip () '(#random/rng)) (export flip)").unwrap();
    assert_eq!(
        in_files(&shown(module(&mut interpreter, "main", "(require (ashly random)) (require lib/coin)\n(#coin/flip)"))),
        "main.ash:2:1: no module random: #random/rng"
    );
}

#[test]
fn call_reaches_a_standard_module_once_any_file_has_loaded_it() {
    let mut interpreter = interpreter();
    assert_eq!(shown(interpreter.load("(call '#ashly/random/rng)")), "1:1: undefined function: #ashly/random/rng");
    module(&mut interpreter, "lib/dice", "(require (ashly random))").unwrap();
    assert_eq!(shown(interpreter.load("(call '#ashly/random/uint8 (call '#ashly/random/rng :seed 7))")), "14");
}

#[test]
fn an_rng_draws_xoshiro256_plus_plus_from_the_lowest_64_bits_of_its_seed() {
    let draws = "(#random/uint64 r) (#random/int64 r) (#random/uint32 r) (#random/int32 r) (#random/uint16 r) \
                 (#random/int16 r) (#random/uint8 r) (#random/int8 r) (#random/boolean r) (#random/float64 r) \
                 (#random/float32 r)";
    assert_eq!(
        random(&format!("(let ((r (#random/rng :seed 7))) (list {draws}))")),
        "(1_021_219_803_524_665_661 3_174_977_118_032_272_916 3_081_966_003 1_834_852_202 63_154 30_520 185 84 true \
         0.07328379104160754 0.11424118f)"
    );
    let same = "(let ((r (#random/rng :seed 7)) (s (#random/rng :seed (+ 7 (pow 2 64))))) (= (#random/uint64 r) (#random/uint64 s)))";
    assert_eq!(random(same), "true");
    assert_eq!(random("(= (#random/uint64 (#random/rng)) (#random/uint64 (#random/rng)))"), "false");
}

#[test]
fn bounded_range_nth_and_shuffle_draw_from_what_they_are_given() {
    let drawn = "(let ((r (#random/rng :seed 7))) (list (#random/bounded r 6) (#random/range r -5 -5) \
                 (#random/range r 10 12) (#random/range r 0 (- (pow 2 64) 1)) (#random/nth r '[a b c]) \
                 (#random/shuffle r [:uint8 1 2 3 4 5 6 7 8]) (#random/shuffle r (list 1 2 3 4 5))))";
    assert_eq!(random(drawn), "(0 -5 12 13_353_728_918_970_868_608 a [:uint8 1 3 2 4 5 8 7 6] (3 2 1 4 5))");
    let long = "(let ((xs (range 1 100)) (shuffled (#random/shuffle (#random/rng :seed 7) xs))) (list (= (sort shuffled) xs) (= shuffled xs)))";
    assert_eq!(random(long), "(true false)");
}

#[test]
fn jump_and_long_jump_move_an_rng_ahead_in_place() {
    let jumped = "(let ((r (#random/rng :seed 7))) (list (#random/jump r) (#random/uint64 r) (#random/long-jump r) (#random/uint64 r)))";
    assert_eq!(random(jumped), "(false 17_670_575_670_617_547_464 false 9_920_363_121_399_046_733)");
}

#[test]
fn random_refuses_what_it_cannot_draw_from() {
    for (form, error) in [
        ("(#random/rng :seed 1.5)", "not of type :int: 1.5"),
        ("(#random/bounded (#random/rng) 0)", "not from 1 to 18446744073709551615: 0"),
        ("(#random/bounded (#random/rng) (pow 2 64))", "not from 1 to 18446744073709551615: 18446744073709551616"),
        ("(#random/range (#random/rng) 3 1)", "no integers from 3 to 1"),
        ("(#random/range (#random/rng) 0 (pow 2 64))", "no integers from 0 to 18446744073709551616"),
        ("(#random/nth (#random/rng) ())", "nth of ()"),
        ("(#random/shuffle (#random/rng) \"abc\")", "not of type :sequence: \"abc\""),
        ("(#random/nth (#random/rng) {a 1})", "not of type :sequence: {a 1}"),
    ] {
        assert_eq!(random(form), format!("2:1: {error}"), "{form}");
    }
}

#[test]
fn an_rng_is_drawn_from_only_through_random_and_its_helpers_are_private() {
    assert_eq!(random("(type (#random/rng))"), "#ashly/random/rng");
    let rng = "#[ashly/random/rng :stream #[stream in make-stream] :jumper #[function in make-jumper]]";
    assert_eq!(random("(next (#random/rng))"), format!("2:1: not of type :stream: {rng}"));
    for helper in ["make-state", "next", "%rng"] {
        assert_eq!(random(&format!("(#random/{helper} 1)")), format!("2:1: private: #ashly/random/{helper}"));
    }
}
