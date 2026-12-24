use super::{in_files, interpreter, load, module, shown};

fn random(text: &str) -> String {
    load(&format!("(require (ashly random))\n{text}"))
}

#[test]
fn random_is_loaded_by_a_file_that_asks_for_it() {
    assert_eq!(load("(random:rng)"), "1:2: no module random: random:rng");
    assert_eq!(random("(list (random:uint8 (random:rng :seed 7)) (random:uint8 (random:rng :seed 7)))"), "(14 14)");
}

#[test]
fn a_builtin_modules_names_are_reached_only_in_a_module_that_requires_it() {
    assert_eq!(load("(random:rng)"), "1:2: no module random: random:rng");
    assert_eq!(load("(fn f () random:x)"), "1:10: no module random: random:x");
    assert_eq!(load("(list 'random:rng)"), "1:8: no module random: random:rng");
    let mut interpreter = interpreter();
    module(&mut interpreter, "lib/dice", "(require (ashly random) :as r)").unwrap();
    assert_eq!(
        in_files(&shown(module(&mut interpreter, "lib/game", "(random:rng)"))),
        "lib/game.ash:1:2: no module random: random:rng"
    );
    assert_eq!(shown(interpreter.load("(random:rng)")), "1:2: no module random: random:rng");
}

#[test]
fn a_template_reaches_a_standard_module_by_the_macros_file() {
    let mut interpreter = interpreter();
    let dice = "(require (ashly random)) (macro roll () `(random:uint8 (random:rng :seed 7))) (export roll)";
    module(&mut interpreter, "lib/dice", dice).unwrap();
    assert_eq!(shown(module(&mut interpreter, "main", "(require lib/dice) (dice:roll)")), "14");
    let coin = module(&mut interpreter, "lib/coin", "(macro flip () '(random:rng)) (export flip)");
    assert_eq!(in_files(&shown(coin)), "lib/coin.ash:1:18: no module random: random:rng");
}

#[test]
fn an_rng_draws_xoshiro256_plus_plus_from_the_lowest_64_bits_of_its_seed() {
    let draws = "(random:uint64 r) (random:int64 r) (random:uint32 r) (random:int32 r) (random:uint16 r) \
                 (random:int16 r) (random:uint8 r) (random:int8 r) (random:boolean r) (random:float64 r) \
                 (random:float32 r)";
    assert_eq!(
        random(&format!("(let ((r (random:rng :seed 7))) (list {draws}))")),
        "(1_021_219_803_524_665_661 3_174_977_118_032_272_916 3_081_966_003 1_834_852_202 63_154 30_520 185 84 true \
         0.07328379104160754 0.11424118f)"
    );
    let same = "(let ((r (random:rng :seed 7)) (s (random:rng :seed (+ 7 (pow 2 64))))) (= (random:uint64 r) (random:uint64 s)))";
    assert_eq!(random(same), "true");
    assert_eq!(random("(= (random:uint64 (random:rng)) (random:uint64 (random:rng)))"), "false");
}

#[test]
fn bounded_range_nth_and_shuffle_draw_from_what_they_are_given() {
    let drawn = "(let ((r (random:rng :seed 7))) (list (random:bounded r 6) (random:range r -5 -5) \
                 (random:range r 10 12) (random:range r 0 (- (pow 2 64) 1)) (random:nth r '[a b c]) \
                 (random:shuffle r (vector :uint8 1 2 3 4 5 6 7 8)) (random:shuffle r (list 1 2 3 4 5))))";
    assert_eq!(random(drawn), "(0 -5 12 13_353_728_918_970_868_608 a [1 3 2 4 5 8 7 6] (3 2 1 4 5))");
    let long = "(let ((xs (range 1 100)) (shuffled (random:shuffle (random:rng :seed 7) xs))) (list (= (sort shuffled) xs) (= shuffled xs)))";
    assert_eq!(random(long), "(true false)");
}

#[test]
fn jump_and_long_jump_move_an_rng_ahead_in_place() {
    let jumped = "(let ((r (random:rng :seed 7))) (list (random:jump r) (random:uint64 r) (random:long-jump r) (random:uint64 r)))";
    assert_eq!(random(jumped), "(false 17_670_575_670_617_547_464 false 9_920_363_121_399_046_733)");
}

#[test]
fn random_refuses_what_it_cannot_draw_from() {
    for (form, error) in [
        ("(random:rng :seed 1.5)", "not of type :int: 1.5"),
        ("(random:bounded (random:rng) 0)", "not from 1 to 18446744073709551615: 0"),
        ("(random:bounded (random:rng) (pow 2 64))", "not from 1 to 18446744073709551615: 18446744073709551616"),
        ("(random:range (random:rng) 3 1)", "no integers from 3 to 1"),
        ("(random:range (random:rng) 0 (pow 2 64))", "no integers from 0 to 18446744073709551616"),
        ("(random:nth (random:rng) ())", "nth of ()"),
        ("(random:shuffle (random:rng) \"abc\")", "not of type :sequence: \"abc\""),
        (
            "(random:shuffle (random:rng) (join (take (repeat \"abcdefgh\") 10)))",
            "not of type :sequence: \"abcdefghabcdefghabcdefghabcdefghabcdefghabcdefghabcdefghabcdefghabcdefghabcdefgh\"",
        ),
        ("(random:nth (random:rng) {a 1})", "not of type :sequence or :string: {a 1}"),
    ] {
        assert_eq!(random(form), format!("2:1: {error}"), "{form}");
    }
}

#[test]
fn an_rng_is_drawn_from_only_through_random_and_its_helpers_are_private() {
    assert_eq!(random("(type (random:rng))"), "random:rng");
    let rng = "#[random:rng :stream #[stream in random:make-stream] :jumper #[function in random:make-jumper]]";
    assert_eq!(random("(next (random:rng))"), format!("2:1: not of type :stream: {rng}"));
    for helper in ["make-state", "next", "%rng"] {
        assert_eq!(random(&format!("(random:{helper} 1)")), format!("2:2: private: random:{helper}"));
    }
}

#[test]
fn normal_draws_from_a_bell_curve_by_two_draws_of_the_stream() {
    assert_eq!(
        random(
            "(let ((rng (random:rng :seed 7))) (list (random:normal rng) (random:normal rng :mean 100 :deviation 15)))"
        ),
        "(0.15864398364230053 78.59870115579201)"
    );
    assert_eq!(
        random(
            "(let ((a (random:rng :seed 7)) (b (random:rng :seed 7))) (random:normal a) (random:uint64 b) (random:uint64 b) (= (random:uint64 a) (random:uint64 b)))"
        ),
        "true"
    );
    assert_eq!(
        random(
            "(let ((rng (random:rng :seed 3)) (xs (collect (take (produce (random:normal rng :mean 100 :deviation 15)) 10000))) (mean (/ (reduce '+ xs 0) 10000))) (list (< 99.5 mean 100.5) (< 14.5 (sqrt (/ (reduce '+ (map (fn (x) (* (- x mean) (- x mean))) xs) 0) 10000)) 15.5)))"
        ),
        "(true true)"
    );
    assert_eq!(random("(random:normal (random:rng :seed 7) :mean 3 :deviation 0)"), "3.0");
}

#[test]
fn exponential_draws_a_waiting_time_averaging_its_mean() {
    assert_eq!(
        random("(let ((rng (random:rng :seed 7))) (list (random:exponential rng) (random:exponential rng :mean 5)))"),
        "(0.056951838508101524 0.9444102760888505)"
    );
    assert_eq!(
        random(
            "(let ((rng (random:rng :seed 3)) (xs (collect (take (produce (random:exponential rng :mean 5)) 10000)))) (list (< 4.8 (/ (reduce '+ xs 0) 10000) 5.2) (every? (fn (x) (>= x 0)) xs)))"
        ),
        "(true true)"
    );
}

#[test]
fn weighted_draws_a_key_in_proportion_to_its_weight() {
    let counted = |weights: &str| {
        random(&format!(
            "(let ((rng (random:rng :seed 7)) (counts {{}})) (for (_ 10000) (let ((key (random:weighted rng {weights}))) (set counts (put counts key (+ 1 (if (has-key? counts key) (get counts key) 0)))))) counts)"
        ))
    };
    assert_eq!(counted("{:common 70 :rare 25 :none 0 :epic 5}"), "{:common 7_023 :rare 2_493 :epic 484}");
    assert_eq!(counted("{:common 0.7 :rare 0.25f :none 0.0 :epic 0.05}"), "{:common 7_048 :rare 2_451 :epic 501}");
    assert_eq!(random("(random:weighted (random:rng :seed 7) {:only 1 :never 0})"), ":only");
}

#[test]
fn distributions_refuse_what_they_cannot_draw_by() {
    for (call, error) in [
        ("(random:normal (random:rng) :deviation -1)", "below 0: -1"),
        ("(random:normal (random:rng) :mean \"a\")", "not of type :number: \"a\""),
        ("(random:normal (random:rng) :deviation [1.0])", "not of type :number: [1.0]"),
        ("(random:exponential (random:rng) :mean 0)", "not above 0: 0"),
        ("(random:exponential (random:rng) :mean -2.5)", "not above 0: -2.5"),
        ("(random:weighted (random:rng) {:a 0 :b 0})", "no weight above 0: {:a 0 :b 0}"),
        ("(random:weighted (random:rng) {})", "no weight above 0: {}"),
        ("(random:weighted (random:rng) {:a -1 :b 2})", "below 0: -1"),
        ("(random:weighted (random:rng) {:a \"x\"})", "not of type :number: \"x\""),
        ("(random:weighted (random:rng) '(1 2))", "not of type :table: (1 2)"),
    ] {
        assert_eq!(random(call), format!("2:1: {error}"), "{call}");
    }
    assert_eq!(
        random(
            "(list (try (random:exponential (random:rng) :mean 0) (fn (e kind) kind)) (try (random:normal (random:rng) :mean 'a) (fn (e kind) kind)))"
        ),
        "(:value :type)"
    );
}
