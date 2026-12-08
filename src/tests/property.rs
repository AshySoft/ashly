use super::load;

fn checked(text: &str) -> String {
    load(&format!(
        "(require (ashly random))\n(require (ashly property))\n\
         (fn small-list (rng) (collect (take (produce (random:int8 rng)) (random:range rng 0 20))))\n{text}"
    ))
}

fn caught(text: &str) -> String {
    checked(&format!("(try {text} (fn (e kind) (list kind (get e :message))))"))
}

#[test]
fn a_check_gives_true_when_no_input_fails_it() {
    assert_eq!(checked("(property:check (fn (rng) (random:range rng 0 9)) (fn (n) (assert (< n 10))))"), "true");
    let text = "(let ((runs 0)) (property:check 'small-list (fn (_) (inc runs)) :runs 7) runs)";
    assert_eq!(checked(text), "7");
}

#[test]
fn a_failing_input_shrinks_to_a_small_one_named_with_the_seed_at_the_call_of_check() {
    let sum = "(property:check 'small-list (fn (xs) (assert (< (reduce '+ xs 0) 100))) :seed 1)";
    assert_eq!(
        checked(sum),
        "4:1: fails for (100), seed 1: assertion failed: (< (reduce '+ xs 0) 100), as (< 100 100)"
    );
    let long = "(property:check 'small-list (fn (xs) (assert (< (length xs) 5))) :seed 2)";
    assert_eq!(checked(long), "4:1: fails for (0 0 0 0 0), seed 2: assertion failed: (< (length xs) 5), as (< 5 5)");
    let pairs = "(property:check (fn (rng) (list (random:range rng 0 1000) (random:range rng 0 1000)))
                                 (fn ((a b)) (assert (or (< a 500) (< b 500)))) :seed 3)";
    assert_eq!(checked(pairs), "4:1: fails for (500 500), seed 3: assertion failed: (or (< a 500) (< b 500))");
}

#[test]
fn the_same_seed_repeats_a_whole_check() {
    let text = "(property:check 'small-list (fn (xs) (assert (= (distinct xs) xs))) :seed 99)";
    assert_eq!(checked(text), checked(text));
    assert_eq!(
        caught(text),
        r#"(:error "fails for (0 0), seed 99: assertion failed: (= (distinct xs) xs), as (= (0) (0 0))")"#
    );
}

#[test]
fn shrinking_keeps_only_inputs_failing_with_the_same_kind_at_the_same_place() {
    let text = "(property:check (fn (rng) (random:range rng 0 1000))
                                (fn (n) (if (< n 10) (error \"small\") (error \"large\" :kind :value))) :seed 5)";
    assert_eq!(caught(text), r#"(:value "fails for 10, seed 5: large")"#);
}

#[test]
fn the_failure_raised_keeps_the_data_of_the_smallest_inputs_error() {
    let text = "(try (property:check (fn (rng) (random:range rng 0 1000))
                                      (fn (n) (if (< n 10) true (error \"large\" :data {:n n}))) :seed 5)
                     (fn (e kind) (get e :data)))";
    assert_eq!(checked(text), "{:n 10}");
    let plain = "(try (property:check 'small-list (fn (xs) (assert (< (length xs) 5))) :seed 2) (fn (e kind) (has-key? e :data)))";
    assert_eq!(checked(plain), "false");
}

#[test]
fn a_failure_of_a_kind_no_script_raises_is_raised_as_an_error() {
    let text = "(fn deep (n) (+ 1 (deep n)))
                (try (property:check 'small-list 'deep :seed 4) (fn (e kind) (list kind (get e :message))))";
    assert_eq!(checked(text), r#"(:error "fails for (), seed 4: recursion deeper than 100")"#);
}

#[test]
fn an_error_in_making_a_fresh_input_raises_as_it_is() {
    assert_eq!(checked("(property:check (fn (rng) (first ())) (fn (_) true))"), "4:27: first of ()");
}

#[test]
fn runs_are_a_count_of_one_or_more() {
    assert_eq!(caught("(property:check 'small-list 'identity :runs 0)"), r#"(:value "count below 1: 0")"#);
    assert_eq!(caught("(property:check 'small-list 'identity :runs 1.5)"), r#"(:type "not of type :int: 1.5")"#);
}

#[test]
fn property_is_loaded_by_a_file_that_asks_for_it() {
    assert_eq!(load("(property:check 'a 'b)"), "1:2: no module property: property:check");
}
