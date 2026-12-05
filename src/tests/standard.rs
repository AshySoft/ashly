use std::cell::{Cell, RefCell};
use std::io;
use std::rc::Rc;

use super::{interpreter, shown};
use crate::{ErrorKind, Input, Interpreter, StandardStream, Terminal};

fn given(input: &'static str) -> Interpreter {
    let mut interpreter = interpreter();
    interpreter.read_input_from(input.as_bytes());
    interpreter
}

fn os(interpreter: &mut Interpreter, text: &str) -> String {
    shown(interpreter.load(&format!("(require (ashly os))\n{text}")))
}

fn kind(interpreter: &mut Interpreter, text: &str) -> Option<ErrorKind> {
    interpreter.load(&format!("(require (ashly os))\n{text}")).err().map(|error| error.kind())
}

struct Counted(Rc<Cell<usize>>);

impl Input for Counted {
    fn line(&mut self, into: &mut Vec<u8>) -> io::Result<usize> {
        self.0.set(self.0.get() + 1);
        into.extend_from_slice(b"line\n");
        Ok(5)
    }

    fn rest(&mut self, _: &mut Vec<u8>) -> io::Result<usize> {
        Ok(0)
    }
}

struct Broken;

impl Input for Broken {
    fn line(&mut self, _: &mut Vec<u8>) -> io::Result<usize> {
        Err(io::Error::other("unplugged"))
    }

    fn rest(&mut self, _: &mut Vec<u8>) -> io::Result<usize> {
        Err(io::Error::other("unplugged"))
    }
}

#[test]
fn input_lines_are_each_line_without_its_ending_a_last_one_without_one_included() {
    let lines = "(collect (os:input-lines))";
    assert_eq!(os(&mut given("a\r\nb\n\nlast\r"), lines), r#"("a" "b" "" "last\u000d")"#);
    assert_eq!(os(&mut given("only\n"), lines), r#"("only")"#);
    assert_eq!(os(&mut given(""), lines), "()");
}

#[test]
fn every_stream_of_lines_reads_on_from_the_same_input_as_bytes_do() {
    let text = "(list (next (os:input-lines)) (next (os:input-lines)) (os:input-bytes) (os:input-bytes))";
    assert_eq!(os(&mut given("one\ntwo\nthree\n"), text), r#"("one" "two" [:uint8 116 104 114 101 101 10] [:uint8])"#);
    assert_eq!(os(&mut given(""), "(next (os:input-lines))"), "2:1: no next item: #[stream in os:input-lines]");
}

#[test]
fn a_stream_of_lines_reads_one_line_for_each_item_asked_and_none_before() {
    let mut interpreter = interpreter();
    let reads = Rc::new(Cell::new(0));
    interpreter.read_input_from(Counted(Rc::clone(&reads)));
    assert_eq!(
        os(&mut interpreter, "(let ((lines (os:input-lines))) (collect (take lines 3)))"),
        r#"("line" "line" "line")"#
    );
    assert_eq!(reads.get(), 3);
    assert_eq!(os(&mut interpreter, "(os:input-lines) 1"), "1");
    assert_eq!(reads.get(), 3);
}

#[test]
fn a_line_not_valid_utf_8_is_a_value_error_naming_its_bytes() {
    let mut bad = interpreter();
    bad.read_input_from(&b"ok\n\xffa\n"[..]);
    assert_eq!(os(&mut bad, "(collect (os:input-lines))"), "2:1: not valid UTF-8: [:uint8 255 97]");
    let mut bad = interpreter();
    bad.read_input_from(&b"\xff\n"[..]);
    assert_eq!(kind(&mut bad, "(next (os:input-lines))"), Some(ErrorKind::Value));
}

#[test]
fn reading_with_no_input_or_a_failing_one_is_a_system_error() {
    for (text, at) in [("(next (os:input-lines))", "2:1"), ("(os:input-bytes)", "2:1")] {
        assert_eq!(os(&mut interpreter(), text), format!("{at}: no standard input"));
        assert_eq!(kind(&mut interpreter(), text), Some(ErrorKind::System));
        let mut broken = interpreter();
        broken.read_input_from(Broken);
        assert_eq!(os(&mut broken, text), format!("{at}: cannot read standard input: unplugged"));
        assert_eq!(kind(&mut broken, text), Some(ErrorKind::System));
    }
}

fn printing(screen: bool, text: &str) -> (String, String, String) {
    let mut interpreter = interpreter();
    let (out, errors) = (Rc::new(RefCell::new(String::new())), Rc::new(RefCell::new(String::new())));
    let (into, complaining) = (Rc::clone(&out), Rc::clone(&errors));
    if screen {
        interpreter.print_on_screen(move |piece| into.borrow_mut().push_str(piece));
        interpreter.print_errors_on_screen(move |piece| complaining.borrow_mut().push_str(piece));
    } else {
        interpreter.print(move |piece| into.borrow_mut().push_str(piece));
        interpreter.print_errors(move |piece| complaining.borrow_mut().push_str(piece));
    }
    let value = os(&mut interpreter, text);
    (out.take(), errors.take(), value)
}

#[test]
fn print_error_writes_to_its_own_place_as_print_does_and_gives_the_value_back() {
    let text = r#"(print "out") (os:print-error 'oops) (os:print-error "same" :end "") (os:print-error 5)"#;
    assert_eq!(printing(false, text), ("out\n".to_owned(), "oops\nsame5\n".to_owned(), "5".to_owned()));
    assert_eq!(os(&mut interpreter(), "(os:print-error (list 1 2))"), "(1 2)");
    assert_eq!(os(&mut interpreter(), "(os:print-error 1 :end 2)"), "2:1: not of type :string: 2");
}

#[test]
fn print_error_on_a_screen_lays_a_value_out_within_the_bound_it_shares_with_print() {
    let (_, errors, _) = printing(true, "(os:print-error (list (range 0 40) 1000))");
    assert!(errors.starts_with("((0 1 2") && errors.contains("\n 1000)\n"), "{errors}");
    let text = "(print (range 0 1500)) (os:print-error (range 0 1500)) (os:print-error 2) (print 3)";
    let (out, errors, _) = printing(true, text);
    assert!(!out.contains("...") && errors.ends_with("...)\n"), "{out}\n{errors}");
    assert!(out.chars().count() + errors.chars().count() <= 10_000, "{} {}", out.len(), errors.len());
}

#[test]
fn exit_ends_the_run_as_a_stop_with_its_status_which_nothing_catches() {
    let mut interpreter = interpreter();
    let text = "(require (ashly os)) (try (os:exit 3) (fn (e k) k))";
    let error = interpreter.load(text).expect_err("an exit ends the load");
    assert_eq!(
        (error.kind(), error.exit_status(), error.message()),
        (ErrorKind::Stopped, Some(3), "exited with status 3".to_owned())
    );
    for status in [0, 255] {
        assert_eq!(
            interpreter.load(&format!("(os:exit {status})")).err().and_then(|error| error.exit_status()),
            Some(status)
        );
    }
    assert_eq!(interpreter.load("(first ())").err().and_then(|error| error.exit_status()), None);
}

#[test]
fn exit_takes_a_status_from_0_to_255_and_nothing_else() {
    for (status, error) in [
        ("256", "not from 0 to 255: 256"),
        ("-1", "not from 0 to 255: -1"),
        ("(pow 2 70)", "not from 0 to 255: 1_180_591_620_717_411_303_424"),
        ("1.0", "not of type :int: 1.0"),
    ] {
        assert_eq!(os(&mut interpreter(), &format!("(os:exit {status})")), format!("2:1: {error}"));
    }
    assert_eq!(os(&mut interpreter(), "(os:exit)"), "2:1: wrong number of arguments: os:exit");
}

fn answered(width: Option<usize>) -> Interpreter {
    let mut interpreter = interpreter();
    interpreter.answer_terminals(move |stream| (stream != StandardStream::Output).then_some(Terminal { width }));
    interpreter
}

#[test]
fn the_host_answers_whether_a_standard_stream_is_a_terminal_and_its_width() {
    let text = "(list (os:terminal? :input) (os:terminal? :output) (os:terminal? :error) (os:terminal-width :output) (os:terminal-width :error))";
    assert_eq!(os(&mut answered(Some(120)), text), "(true false true false 120)");
    assert_eq!(os(&mut answered(Some(0)), text), "(true false true false false)");
    assert_eq!(os(&mut answered(None), text), "(true false true false false)");
    assert_eq!(os(&mut interpreter(), text), "(false false false false false)");
}

#[test]
fn a_stream_is_named_by_its_keyword_and_only_output_and_error_have_widths() {
    for (text, error) in [
        ("(os:terminal? :in)", "not :input, :output or :error: :in"),
        (r#"(os:terminal? "output")"#, r#"not :input, :output or :error: "output""#),
        ("(os:terminal-width :input)", "not :output or :error: :input"),
    ] {
        assert_eq!(os(&mut interpreter(), text), format!("2:1: {error}"));
        assert_eq!(kind(&mut interpreter(), text), Some(ErrorKind::Value));
    }
}
