use std::cell::RefCell;
use std::rc::Rc;

use super::interpreter;

fn disassembled(text: &str) -> Vec<String> {
    let mut interpreter = interpreter();
    let listings = Rc::new(RefCell::new(Vec::new()));
    let into = Rc::clone(&listings);
    interpreter.disassemble(move |listing| into.borrow_mut().push(listing.to_owned()));
    interpreter.load_named("a.ash", text).unwrap();
    listings.take()
}

#[test]
fn each_top_level_form_lists_its_instructions_beside_their_lines_and_columns() {
    let listings = disassembled("(var a 1)\n(+ a\n  (- 2))");
    let first = "top level a.ash:1:1\n     0  1:1       constant 1\n     1  1:1       define-var user/a\n     \
        2  1:1       constant user/a\n     3  1:1       return\n";
    let second = "top level a.ash:2:1\n     0  2:1       get-global user/a\n     1  3:3       constant 2\n     \
        2  3:3       builtin - 1\n     3  2:1       arithmetic +\n     4  2:1       return\n";
    assert_eq!(listings, [first, second]);
}

#[test]
fn each_function_lists_after_the_form_holding_it() {
    let listings = disassembled("(fn f (x) (flet ((g () x)) (fn () (g))))");
    let titles: Vec<&str> = listings[0].lines().filter(|line| !line.starts_with(' ') && !line.is_empty()).collect();
    assert_eq!(titles, ["top level a.ash:1:1", "fn user/f a.ash:1:1", "fn a.ash:1:28", "flet g a.ash:1:18"]);
}

#[test]
fn a_call_ending_a_function_lists_as_a_tail_call() {
    let listing = disassembled("(fn f (n) (if n (f n) (list (f n))))").remove(0);
    assert!(listing.contains("call user/f 1 tail\n"), "{listing}");
    assert!(listing.contains("call user/f 1\n"), "{listing}");
}
