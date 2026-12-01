use super::{interpreter, load};
use crate::Shown;

fn shown(text: &str) -> String {
    Shown(&interpreter().load(text).unwrap()).to_string()
}

fn widest(text: &str) -> usize {
    text.lines().map(|line| line.chars().count()).max().unwrap_or(0)
}

#[test]
fn a_value_that_fits_stands_on_one_line() {
    assert_eq!(shown("(list 1 \"a\" {b 2} [:uint8 3] ''(c d))"), "(1 \"a\" {b 2} [:uint8 3] '(c d))");
}

#[test]
fn a_list_too_wide_fills_its_lines_below_its_first_element() {
    let text = shown("(range 0 60)");
    assert_eq!(text.lines().count(), 2);
    assert!(text.lines().nth(1).unwrap().starts_with(" 3"), "{text}");
    assert!(widest(&text) <= 100, "{text}");
}

#[test]
fn an_element_that_breaks_stands_on_lines_of_its_own() {
    let text = shown("(list 'a (range 0 40) 'b)");
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines[0], "(a");
    assert!(lines[1].starts_with(" (0 1 2"), "{text}");
    assert!(lines[2].starts_with("  3"), "{text}");
    assert_eq!(*lines.last().unwrap(), " b)");
}

#[test]
fn the_closing_delimiters_count_toward_the_width() {
    let text = shown("(list (list (list (range 0 31) 'abcdefg)))");
    assert!(text.lines().count() > 1);
    assert!(widest(&text) <= 100, "{text}");
}

#[test]
fn a_tables_key_and_value_and_a_records_field_and_value_stand_together() {
    let table = shown("(let ((t {})) (for (n (range 1 30)) (set t (with t (table (keyword (string 'key n)) n)))) t)");
    assert!(table.lines().count() > 1);
    assert!(table.lines().all(|line| line.trim_start_matches([' ', '{']).split(' ').count() % 2 == 0), "{table}");
    let record = shown("(record point x y) (point :x (range 0 40) :y 2)");
    assert!(record.starts_with("#[user/point\n  :x (0 1 2"), "{record}");
    assert!(record.ends_with("\n  :y 2]"), "{record}");
}

#[test]
fn an_atom_wider_than_a_line_stands_whole_on_its_own() {
    let long = "x".repeat(150);
    assert_eq!(shown(&format!("(list 1 \"{long}\" 2)")), format!("(1\n \"{long}\"\n 2)"));
}

#[test]
fn a_string_keeps_its_newlines() {
    assert_eq!(shown("(list 1 \"a\nb\" 2)"), "(1\n \"a\nb\"\n 2)");
}

#[test]
fn nesting_deeper_than_a_line_runs_past_it() {
    assert_eq!(
        shown("(let ((a 0)) (for (_ 120) (set a (list a))) a)"),
        format!("{}0{}", "(".repeat(120), ")".repeat(120))
    );
}

#[test]
fn what_is_shown_stops_within_ten_thousand_characters_with_every_delimiter_closed() {
    let text = shown("(range 0 100000)");
    assert!(text.ends_with("...)"), "{}", &text[text.len() - 20..]);
    assert!(text.chars().count() <= 10_000);
    let string = shown(&format!("(list (list \"{}\"))", "x".repeat(20_000)));
    assert!(string.ends_with("x...\"))"), "{}", &string[string.len() - 20..]);
    assert!(string.chars().count() <= 10_000);
}

#[test]
fn a_value_that_shares_itself_shows_only_up_to_the_bound() {
    let text = shown("(let ((a 0)) (for (_ 80) (set a (list a a))) a)");
    assert!(text.ends_with(")))") && text.chars().count() <= 10_000);
    assert_eq!(text.matches('(').count(), text.matches(')').count());
}

#[test]
fn an_error_names_a_value_on_one_line_up_to_the_bound() {
    let error = load("(let ((a 0)) (for (_ 60) (set a (list a a))) (+ a))");
    assert!(!error.contains('\n'));
    assert!(error.contains("...") && error.ends_with(')'), "{}", &error[error.len() - 80..]);
    assert_eq!(error.matches('(').count(), error.matches(')').count());
}
