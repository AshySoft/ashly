use std::fs;

use super::interpreter;

fn laid(text: &str) -> String {
    interpreter().format(text, None).unwrap_or_else(|error| error.to_string())
}

#[test]
fn a_text_laid_out_already_is_left_as_it_is() {
    for directory in ["src/ash", "src/private", "src/tests/files/layout"] {
        for entry in fs::read_dir(directory).expect("the directory is there") {
            let path = entry.expect("its entry is readable").path();
            let text = fs::read_to_string(&path).expect("the file is text");
            assert_eq!(laid(&text), text, "{}", path.display());
        }
    }
}

#[test]
fn spaces_blank_lines_closers_and_line_ends_are_made_alike() {
    assert_eq!(laid("( f  a\t b )"), "(f a b)\n");
    assert_eq!(laid("\n\n(a)\n\n\n\n(b) (c)\n\n"), "(a)\n\n(b)\n(c)\n");
    assert_eq!(laid("(f a\r\n   b\r\n   )\r\n"), "(f a\n   b)\n");
    assert_eq!(laid("(f '  x ` (a , b ,@ c) #' g)"), "(f 'x `(a ,b ,@c) #'g)\n");
    assert_eq!(laid("(f xs ...) (g (h) ...) (... ...)"), "(f xs...)\n(g (h)...)\n(... ...)\n");
    assert_eq!(laid(""), "");
}

#[test]
fn tokens_strings_and_a_first_line_after_a_hash_bang_are_kept_as_written() {
    let text = "#!/usr/bin/env -S ashly --script\n(f 0xff 1_000 Foo #:g #\"\\d+\" \"two\n   lines\")\n";
    assert_eq!(laid(text), text);
}

#[test]
fn a_form_on_one_line_stays_there_while_it_fits_and_breaks_outermost_first_when_it_does_not() {
    assert_eq!(laid("(if a b c)"), "(if a b c)\n");
    let long = "(and (list? written) (not (empty? written)) (not (= (first written) 'something-long-enough-to-wrap)))";
    assert_eq!(
        laid(long),
        "(and (list? written)\n     (not (empty? written))\n     (not (= (first written) 'something-long-enough-to-wrap)))\n"
    );
}

#[test]
fn a_form_across_lines_stays_broken_and_only_a_last_element_written_across_lines_keeps_its_line() {
    assert_eq!(laid("(if a\n b c)"), "(if a\n    b\n    c)\n");
    assert_eq!(laid("(map (fn (x)\n (* x x)) items)"), "(map (fn (x)\n       (* x x))\n     items)\n");
    assert_eq!(laid("(stream (fn (end)\n (call g end)))"), "(stream (fn (end)\n          (call g end)))\n");
}

#[test]
fn a_broken_call_gives_each_argument_and_each_keyword_pair_a_line_of_its_own() {
    assert_eq!(laid("(sort items\n :by 'length)"), "(sort items\n      :by 'length)\n");
    assert_eq!(laid("(unknown :a 1\n :b 2)"), "(unknown :a 1\n         :b 2)\n");
    assert_eq!(laid("(get user\n :name)"), "(get user\n     :name)\n");
    assert_eq!(
        laid("(fn tag (kind :end 1) kind)\n(tag :warning\n :end 2)"),
        "(fn tag (kind :end 1) kind)\n(tag :warning\n     :end 2)\n"
    );
    let builtin = "(require (ashly os))\n(os:print-error :warning\n :end \"\")";
    assert_eq!(laid(builtin), "(require (ashly os))\n(os:print-error :warning\n                :end \"\")\n");
    assert_eq!(
        laid("(other:tell :warning\n :end \"\")"),
        "(other:tell :warning\n            :end\n            \"\")\n"
    );
    let local = "(flet ((tell (kind :end 1) kind))\n (tell :warning\n :end 2))";
    assert_eq!(laid(local), "(flet ((tell (kind :end 1) kind))\n  (tell :warning\n        :end 2))\n");
}

#[test]
fn a_typed_group_counts_its_names_and_a_typed_keyword_starts_the_pairs() {
    let text = "(fn tag ((kind level : :keyword) (:end : :int) 1) kind)\n(tag :warning :error\n :end 2)";
    assert_eq!(
        laid(text),
        "(fn tag ((kind level : :keyword) (:end : :int) 1) kind)\n(tag :warning\n     :error\n     :end 2)\n"
    );
    let local = "(flet ((tell ((kind : :keyword) (:end : :int) 1) kind))\n (tell :warning\n :end 2))";
    assert_eq!(
        laid(local),
        "(flet ((tell ((kind : :keyword) (:end : :int) 1) kind))\n  (tell :warning\n        :end 2))\n"
    );
}

#[test]
fn a_declare_form_is_laid_as_data_keeping_its_breaks_and_going_on_where_a_line_passes_the_width() {
    let wide = "(fn f (w)\n  (declare (scaled-width scaled-height :float64) (count :int) :result :float64 :inline true :debug false)\n  w)";
    assert_eq!(
        laid(wide),
        "(fn f (w)\n  (declare (scaled-width scaled-height :float64) (count :int) :result :float64 :inline true :debug\n           \
         false)\n  w)\n"
    );
    let broken = "(fn f (w)\n  (declare (alpha\n beta :int)\n (count :int)\n  :result\n :int :inline true)\n  w)";
    assert_eq!(
        laid(broken),
        "(fn f (w)\n  (declare (alpha\n            beta :int)\n           (count :int)\n           :result\n           \
         :int :inline true)\n  w)\n"
    );
    assert_eq!(laid("(fn f (x) (declare (y :int) :result :int) x)"), "(fn f (x) (declare (y :int) :result :int) x)\n");
}

#[test]
fn a_pair_is_parted_only_when_it_alone_passes_the_width() {
    let long = "\"a value long enough that the pair it stands in passes the width of a line, and then some more\"";
    assert_eq!(laid(&format!("{{name {long} age 3}}")), format!("{{name\n {long}\n age 3}}\n"));
    let shadowed =
        "(shadow (int8 int16 int32 int64 uint8 uint16 uint32 uint64 float32 float64 vector fill broadcast) :as base)";
    assert_eq!(
        laid(shadowed),
        "(shadow (int8 int16 int32 int64 uint8 uint16 uint32 uint64 float32 float64 vector fill broadcast)\n        :as base)\n"
    );
}

#[test]
fn if_gives_each_test_and_value_a_line_set_each_pair_after_its_first_and_let_each_binding() {
    assert_eq!(laid("(if a b\n c d e)"), "(if a\n    b\n    c\n    d\n    e)\n");
    assert_eq!(laid("(set a 1 b 2)"), "(set a 1\n     b 2)\n");
    assert_eq!(laid("(set a 1)"), "(set a 1)\n");
    assert_eq!(laid("(let ((a 1) (b 2)) a)"), "(let ((a 1)\n      (b 2))\n  a)\n");
    assert_eq!(laid("(list (let ((a 1)) a) 3)"), "(list (let ((a 1)) a) 3)\n");
}

#[test]
fn definitions_and_forms_with_bodies_put_each_body_form_two_columns_in() {
    assert_eq!(laid("(fn f\n (x) (g x))"), "(fn f (x)\n  (g x))\n");
    assert_eq!(laid("(let ((a 1)\n (b 2)) a)"), "(let ((a 1)\n      (b 2))\n  a)\n");
    assert_eq!(laid("(begin a\n b)"), "(begin\n  a\n  b)\n");
    assert_eq!(laid("(flet ((g (x)\n (h x))) (g 1))"), "(flet ((g (x)\n         (h x)))\n  (g 1))\n");
    assert_eq!(laid("(case x\n ((a b) 1) (c 2))"), "(case x\n  ((a b) 1)\n  (c 2))\n");
    assert_eq!(laid("(for (n xs) (set a 1 b 2))"), "(for (n xs)\n  (set a 1\n       b 2))\n");
}

#[test]
fn data_keeps_its_line_breaks_and_fills_a_line_only_past_the_width() {
    assert_eq!(laid("'(a b\n c)"), "'(a b\n    c)\n");
    assert_eq!(laid("[1 2\n 3]"), "[1 2\n 3]\n");
    assert_eq!(laid("(f #{a  b\n c}   #{})"), "(f #{a b\n     c}\n   #{})\n");
    let names: Vec<String> = (0..30).map(|at| format!("name{at}")).collect();
    let export = format!("(export {})", names.join(" "));
    let laid_out = laid(&export);
    assert!(laid_out.lines().all(|line| line.len() <= 100), "{laid_out}");
    assert!(laid_out.lines().skip(1).all(|line| line.starts_with("        name")), "{laid_out}");
}

#[test]
fn comments_keep_their_lines_and_closers_follow_a_comment_on_the_next() {
    assert_eq!(laid("(f a   ; why\n)"), "(f a   ; why\n   )\n");
    assert_eq!(laid("(fn f ()\n      ; first\n (g))"), "(fn f ()\n  ; first\n  (g))\n");
    assert_eq!(laid("(f ' ; c\n x)"), "(f\n ; c\n 'x)\n");
}

#[test]
fn a_text_whose_shape_does_not_read_is_refused_with_the_readers_error() {
    assert_eq!(laid("(f (g)"), "1:1: unclosed list");
    assert_eq!(laid("(f))"), "1:4: unmatched )");
    assert_eq!(laid("(f ')"), "1:4: nothing after '");
    assert_eq!(laid("\"abc"), "1:1: unclosed string");
    assert_eq!(laid("[1 2"), "1:1: unclosed vector");
    assert_eq!(laid("(f #{1 2"), "1:4: unclosed set");
    let error = interpreter().format("\n(", Some("dir/a.ash")).expect_err("the text is refused");
    assert_eq!(error.to_string(), "dir/a.ash:2:1: unclosed list");
    assert_eq!(laid(&format!("{}a", ",".repeat(20_000))), "1:1: comma outside a backquote");
    assert_eq!(laid("(f `(,,a))"), "1:7: comma outside a backquote");
    assert_eq!(laid("`(a ,b ,@c `(,,d))"), "`(a ,b ,@c `(,,d))\n");
    let nested = format!("{}{}a", "`".repeat(1_000), ",".repeat(1_000));
    assert_eq!(laid(&nested), format!("{nested}\n"));
}

fn indented(before: &str) -> Option<usize> {
    interpreter().indent(before)
}

#[test]
fn a_new_line_is_indented_as_an_element_starting_there() {
    for (before, column) in [
        ("(+ 1 2)", 0),
        ("(foo", 1),
        ("(foo a", 5),
        ("(foo  a", 6),
        ("(foo\n a", 1),
        ("(let", 4),
        ("(let ((x 1)", 6),
        ("(let ((x 1))", 2),
        ("(fn", 2),
        ("(fn f (x)", 2),
        ("(map (fn (x)", 7),
        ("[1 2", 1),
        ("(f #{a b", 5),
        ("'(a b", 4),
        ("{a 1", 1),
        ("(f x :key", 5),
        ("(foo ; (bar", 1),
        ("(if a\n    b", 4),
        ("(set x", 5),
        ("(set x 1\n     y", 5),
        ("(other :a", 7),
    ] {
        assert_eq!(indented(before), Some(column), "{before:?}");
    }
}

#[test]
fn a_new_line_inside_a_string_or_after_an_unmatched_closer_is_not_indented() {
    assert_eq!(indented("(print \"ab"), None);
    assert_eq!(indented("(foo))"), None);
}

#[test]
fn a_new_line_reads_the_parameters_of_what_earlier_entries_defined() {
    let mut interpreter = interpreter();
    interpreter.load_entry("(fn tag (kind more) kind)").expect("the function is defined");
    assert_eq!(interpreter.indent("(tag x :a"), Some(5));
    assert_eq!(interpreter.indent("(other x :a"), Some(9));
}

#[test]
fn every_line_laid_out_starts_where_a_new_line_after_the_text_above_is_indented() {
    let (mut checked, mut misses) = (0, Vec::new());
    for directory in ["src/ash", "src/private", "src/tests/files/layout"] {
        for entry in fs::read_dir(directory).expect("the directory is there") {
            let path = entry.expect("its entry is readable").path();
            let text = fs::read_to_string(&path).expect("the file is text");
            let mut interpreter = interpreter();
            let (mut end, mut form) = (0, 0);
            for line in text.split_inclusive('\n') {
                let above = &text[form..end];
                end += line.len();
                let element = line.trim_start_matches(' ');
                let spaces = line.len() - element.len();
                if spaces == 0 && !element.trim().is_empty() {
                    form = end - line.len();
                }
                let Some(column) = interpreter.indent(above.strip_suffix('\n').unwrap_or(above)) else { continue };
                if !element.trim().is_empty() && !above.is_empty() {
                    checked += 1;
                    if column != spaces {
                        misses.push(format!("{}: {}", path.display(), line.trim_end()));
                    }
                }
            }
        }
    }
    assert!(checked > 1000, "{checked}");
    assert_eq!(misses, Vec::<String>::new());
}
