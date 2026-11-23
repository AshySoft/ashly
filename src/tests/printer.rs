use std::rc::Rc;

use super::{LONG, interpreter, load, read};
use crate::{Operator, Value};

#[test]
fn true_false_and_the_empty_list_print_as_written() {
    assert_eq!(read("true false ()"), "true false ()");
}

#[test]
fn an_integral_float_prints_with_a_point() {
    assert_eq!(read("3.0 100000000000000000000.0"), "3.0 100000000000000000000.0");
}

#[test]
fn a_string_prints_quoted_with_its_quotes_and_backslashes_escaped() {
    assert_eq!(read(r#""say \"hi\" \\ now""#), r#""say \"hi\" \\ now""#);
}

#[test]
fn a_keyword_prints_with_its_colon() {
    assert_eq!(read(":title"), ":title");
}

#[test]
fn a_quote_or_backquote_form_prints_short() {
    assert_eq!(read("(quote x) (backquote (a b))"), "'x `(a b)");
}

#[test]
fn a_quote_or_backquote_form_in_a_lists_tail_prints_dotted_and_short() {
    assert_eq!(read("(a quote x) (a . `(b ,c))"), "(a . 'x) (a . `(b ,c))");
}

#[test]
fn a_quote_list_of_another_shape_prints_in_full() {
    assert_eq!(read("(quote) (quote x y) (quote . x)"), "(quote) (quote x y) (quote . x)");
}

#[test]
fn a_comma_before_a_symbol_starting_with_an_at_sign_prints_apart_from_a_comma_at() {
    assert_eq!(read("`(, @x ,@x)"), "`(, @x ,@x)");
}

#[test]
fn a_function_prints_with_its_name_when_it_has_one() {
    let mut interpreter = interpreter();
    interpreter.load("(fn greet () 1)").unwrap();
    let Some(Some(Operator::Function(greet))) = interpreter.operators.values.last() else { panic!("a function") };
    let greet = Value::Function(Rc::clone(greet));
    assert_eq!(format!("{greet} {}", load("(fn () 1)")), "#<function /user/greet> #<function>");
}

#[test]
fn a_list_nested_past_the_stacks_reach_prints() {
    let text = format!("(fn wrap (&rest r) r) (var a 1) {}a", "(set a (wrap a)) ".repeat(LONG));
    assert_eq!(load(&text), format!("{}1{}", "(".repeat(LONG), ")".repeat(LONG)));
}
