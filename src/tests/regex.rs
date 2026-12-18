use super::load;
use crate::regex::{Patterns, Scan};
use crate::value::{Symbols, Value};

fn regex(text: &str) -> String {
    load(&format!("(require (ashly regex) :as re)\n{text}"))
}

#[test]
fn find_gives_the_first_match_its_place_in_characters_and_its_groups() {
    assert_eq!(
        regex(r##"(re:find "paid 2026-12-03, due 2026-12-09" #"(\d+)-(\d+)-(\d+)")"##),
        r#"{:text "2026-12-03" :start 5 :end 15 :groups ("2026" "12" "03")}"#
    );
    assert_eq!(regex(r##"(re:find "héllo wörld" #"w\w+")"##), r#"{:text "wörld" :start 6 :end 11 :groups ()}"#);
    assert_eq!(regex(r##"(re:find "no dates" #"\d+")"##), "false");
}

#[test]
fn a_group_that_took_no_part_is_false() {
    assert_eq!(regex(r##"(get (re:find "b" #"(a)|(?<second>b)") :groups)"##), r#"(false "b")"#);
}

#[test]
fn find_all_gives_the_matches_from_the_left_and_no_empty_one_where_a_match_ends() {
    assert_eq!(
        regex(r##"(map (fn (m) (list (get m :text) (get m :start))) (re:find-all "a1 b22 c333" #"\d+"))"##),
        r#"(("1" 1) ("22" 4) ("333" 8))"#
    );
    assert_eq!(regex(r##"(map (fn (m) (get m :start)) (re:find-all "baaab" #"a*"))"##), "(0 1 5)");
    assert_eq!(regex(r##"(re:find-all "" #"x")"##), "()");
}

#[test]
fn split_gives_the_text_between_the_matches_one_part_more_than_matches() {
    assert_eq!(regex(r##"(re:split "a, b,c" #",\s*")"##), r#"("a" "b" "c")"#);
    assert_eq!(regex(r##"(re:split ",a,,b," #",")"##), r#"("" "a" "" "b" "")"#);
    assert_eq!(regex(r##"(re:split "ab" #"")"##), r#"("" "a" "b" "")"#);
    assert_eq!(regex(r##"(re:split "a1b" #"(\d)")"##), r#"("a" "b")"#);
}

#[test]
fn replace_puts_a_string_as_written_or_a_functions_text_in_place_of_every_match() {
    assert_eq!(regex(r##"(re:replace "a  b   c" #" +" " ")"##), r#""a b c""#);
    assert_eq!(regex(r##"(re:replace "ab" #"(a)" "$1\\1")"##), r#""$1\\1b""#);
    assert_eq!(regex(r##"(re:replace "elf orc" #"\w+" (fn (m) (up-case (get m :text))))"##), r#""ELF ORC""#);
    assert_eq!(regex(r##"(re:replace "x=1 y=22" #"\d+" (fn (m) (* 2 (length (get m :text)))))"##), r#""x=2 y=4""#);
    assert_eq!(regex(r##"(re:replace "abc" #"" "-")"##), r#""-a-b-c-""#);
    assert_eq!(regex(r##"(re:replace "a" #"a" 3)"##), "2:1: not of type :string or :fn: 3");
}

#[test]
fn escape_gives_a_pattern_matching_its_string_exactly() {
    assert_eq!(regex(r#"(re:escape "1+1=(2)")"#), r#""1\\+1=\\(2\\)""#);
    assert_eq!(regex(r#"(get (re:find "is 1+1=(2)?" (re:escape "1+1=(2)")) :start)"#), "3");
}

#[test]
fn patterns_take_backreferences_lookaround_and_flags() {
    assert_eq!(regex(r##"(get (re:find "the the cat" #"(\w+)\s+\1") :text)"##), r#""the the""#);
    assert_eq!(regex(r##"(get (re:find "$12 and 3" #"(?<=\$)\d+") :text)"##), r#""12""#);
    assert_eq!(regex(r##"(get (re:find "an ELF" #"(?i)elf") :text)"##), r#""ELF""#);
    assert_eq!(regex(r##"(get (re:find "a٢٣b" #"\d+") :text)"##), r#""٢٣""#);
    assert_eq!(regex(r##"(re:find "٢٣" #"[0-9]")"##), "false");
}

#[test]
fn a_pattern_the_engine_refuses_is_a_value_error_with_its_reason() {
    assert_eq!(
        regex(r##"(re:find "x" #"(")"##),
        r#"2:1: not a pattern: "(", opening parenthesis without closing parenthesis"#
    );
    assert_eq!(
        regex(r##"(re:find "x" #"\p{Nope}")"##),
        r#"2:1: not a pattern: "\\p{Nope}", Unicode property not found"#
    );
    assert_eq!(regex(r##"(try (re:split "x" #"[z-a]") (fn (e kind) kind))"##), ":value");
}

#[test]
fn a_call_or_condition_naming_a_group_the_pattern_lacks_is_refused_wherever_it_stands() {
    for (pattern, reason) in [
        (r#"(a)(?(6)b|c)"#, "invalid condition on non-existent group 6"),
        (r#"\g<999999999999>"#, "invalid subroutine call to non-existent group 999999999999"),
        (r#"\g<5>{0}a"#, "invalid subroutine call to non-existent group 5"),
        (r#"(?=\g<5>)a"#, "invalid subroutine call to non-existent group 5"),
    ] {
        let refused = format!(r##"(try (re:find "ab" #"{pattern}") (fn (e kind) (list kind (get e :message))))"##);
        assert_eq!(
            regex(&refused),
            format!(r#"(:value "not a pattern: \"{}\", {reason}")"#, pattern.replace('\\', r"\\\\"))
        );
    }
    assert_eq!(regex(r##"(get (re:find "ab" #"(a)(?(1)b|c)") :text)"##), r#""ab""#);
    assert_eq!(regex(r##"(get (re:find "aa" #"(a)\g<1>") :text)"##), r#""aa""#);
}

#[test]
fn keep_out_inside_a_lookaround_or_a_group_one_calls_is_refused() {
    for pattern in [r#"(?<=\K..)b"#, r#"(?=ab\K)a"#, r#"(a\K)(?<=\g<1>)b"#] {
        for call in ["find-all", "split"] {
            let refused =
                format!(r##"(try (re:{call} "aabbab" #"{pattern}") (fn (e kind) (list kind (get e :message))))"##);
            assert!(regex(&refused).ends_with(r#", \\K not permitted in lookahead/lookbehind")"#), "{call} {pattern}");
        }
    }
    assert_eq!(regex(r##"(map (fn (m) (get m :text)) (re:find-all "aabbab" #"a\Kb"))"##), r#"("b" "b")"#);
}

#[test]
fn a_search_that_backtracks_past_ten_million_steps_is_a_value_error() {
    let text = "a".repeat(40);
    assert_eq!(
        regex(&format!(r##"(try (re:find "{text}" #"(?:a(?=a)|a)+b") (fn (e kind) (list kind (get e :message))))"##)),
        r#"(:value "pattern backtracks past 10000000 steps: \"(?:a(?=a)|a)+b\"")"#
    );
}

#[test]
fn text_and_pattern_are_strings() {
    assert_eq!(regex(r##"(re:find 3 #"a")"##), "2:1: not of type :string: 3");
    assert_eq!(regex("(re:find-all \"a\" 'a)"), "2:1: not of type :string: a");
    assert_eq!(regex("(re:escape :a)"), "2:1: not of type :string: :a");
}

#[test]
fn the_patterns_kept_are_the_64_compiled_last() {
    let (mut patterns, mut symbols) = (Patterns::default(), Symbols::default());
    let text = |text: &str| Value::string(text.to_owned());
    for at in 0..70 {
        let found = patterns.compute(Scan::Find, &[text(&format!("x{at}")), text(&format!("x{at}"))], &mut symbols);
        assert!(matches!(found, Ok(Value::Table(..))));
    }
    assert_eq!(patterns.kept(), 64);
    assert!(!patterns.keeps("x5") && patterns.keeps("x6") && patterns.keeps("x69"));
}
