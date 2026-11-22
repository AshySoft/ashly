use std::rc::Rc;

use super::read;
use crate::value::{Function, Symbols, Value};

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
    let greet = Value::Function(Rc::new(Function { name: Some(Symbols::default().intern("greet")) }));
    let lambda = Value::Function(Rc::new(Function { name: None }));
    assert_eq!(format!("{greet} {lambda}"), "#<function greet> #<function>");
}
