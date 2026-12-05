use super::{LONG, interpreter, load, read};

#[test]
fn true_false_and_the_empty_list_print_as_written() {
    assert_eq!(read("true false ()"), "true false ()");
}

#[test]
fn an_integral_float_prints_with_a_point() {
    assert_eq!(read("3.0 100_000_000_000_000_000_000.0"), "3.0 100_000_000_000_000_000_000.0");
}

#[test]
fn a_string_prints_its_newlines_as_themselves() {
    assert_eq!(read(r#""a\nb" "\\n""#), "\"a\nb\" \"\\\\n\"");
}

#[test]
fn a_string_prints_quoted_with_its_quotes_and_backslashes_escaped() {
    assert_eq!(read(r#""say \"hi\" \\ now""#), r#""say \"hi\" \\ now""#);
}

#[test]
fn a_string_prints_each_control_character_but_newline_and_tab_as_its_code_point() {
    let made =
        "(list (string \"a\" (character 27) \"[2J\" (character 9) (character 13)) (character 155) (character 127))";
    assert_eq!(load(made), "(\"a\\u001b[2J\t\\u000d\" \"\\u009b\" \"\\u007f\")");
    assert_eq!(load(r#"(= "\u001b" (character 27))"#), "true");
    assert_eq!(load(r#"(first (list (string "x" (character 0))))"#), r#""x\u0000""#);
    assert_eq!(load(r#"(first "\u001b")"#), r#"1:1: not of type :list: "\u001b""#);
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
fn three_dots_print_against_what_they_follow() {
    for text in [
        "(a...)",
        "(a b... c)",
        "(1... 1.5... :k... \"s\"... (b)... {c 1}... ()... 'x... `(,y...))",
        "(... a)",
        "(a... ...)",
        "(... ...)",
        "'...",
    ] {
        assert_eq!(read(text), text);
    }
    assert_eq!(read("(a ... b)"), "(a... b)");
}

#[test]
fn only_a_whole_quote_or_backquote_form_prints_short() {
    assert_eq!(read("(a quote x) (a backquote x) (a (quote x))"), "(a quote x) (a backquote x) (a 'x)");
}

#[test]
fn a_quote_list_of_another_shape_prints_in_full() {
    assert_eq!(read("(quote) (quote x y)"), "(quote) (quote x y)");
}

#[test]
fn a_comma_before_a_symbol_starting_with_an_at_sign_prints_apart_from_a_comma_at() {
    assert_eq!(read("`(, @x ,@x)"), "`(, @x ,@x)");
}

#[test]
fn a_function_prints_with_its_name_when_it_has_one() {
    let mut interpreter = interpreter();
    let greet = interpreter.load("(fn greet () 1) #'greet").unwrap().into_value();
    assert_eq!(format!("{greet} {}", load("(fn () 1)")), "#[function user:greet] #[function]");
}

#[test]
fn a_function_without_a_name_prints_the_named_function_it_is_written_in() {
    let made = "(fn outer () (fn () (fn (x) x))) (fn local () (flet ((step (x) (fn (y) y))) (step 1)))";
    assert_eq!(
        load(&format!("{made} (list (fn (x) x) (call (outer)) (local) (map 'abs (stream 1)))")),
        "(#[function] #[function in outer] #[function in step] #[stream in map])"
    );
}

#[test]
fn a_closure_a_local_function_makes_prints_its_name() {
    assert_eq!(load("(flet ((foo () (let ((a 42)) (fn () a)))) (foo))"), "#[function in foo]");
    let local = "(macro m () (let ((f (gensym :prefix 'f))) `(flet ((,f () (fn () 2))) (,f)))) (m)";
    assert_eq!(load(local), "#[function in #:f1]");
}

#[test]
fn a_stream_core_makes_in_a_local_function_prints_the_core_function() {
    assert_eq!(load("(separate 'even? (stream 3))"), "(#[stream in separate] #[stream in separate])");
}

#[test]
fn a_stream_prints_as_the_function_it_calls() {
    let made = "(fn counter () (stream (fn (end) end)))";
    assert_eq!(load(&format!("{made} (list (stream (fn (end) end)) (counter))")), "(#[stream] #[stream in counter])");
}

#[test]
fn a_list_nested_past_the_stacks_reach_prints() {
    let text = format!("(fn wrap (r...) r) (let ((a 1)) {}a)", "(set a (wrap a)) ".repeat(LONG));
    assert_eq!(load(&text), format!("{}1{}", "(".repeat(LONG), ")".repeat(LONG)));
}

#[test]
fn digits_are_shown_grouped_by_thousands() {
    for (form, shown) in [
        (
            "(list 0 999 -999 1000 -1000 123456 1234567 -12345678)",
            "(0 999 -999 1_000 -1_000 123_456 1_234_567 -12_345_678)",
        ),
        ("(list 999.5 -1000.0 1234.56789 -123456.25)", "(999.5 -1_000.0 1_234.56789 -123_456.25)"),
        (
            "(list (pow 10 20) (- (pow 10 21)) (float64 (pow 10 20)))",
            "(100_000_000_000_000_000_000 -1_000_000_000_000_000_000_000 100_000_000_000_000_000_000.0)",
        ),
        (
            "(list [1000 2] [:uint16 65535] [1000.5] {1000 2000} '(quote 1000) \"1000\" 'a1000)",
            "([1_000 2] [:uint16 65_535] [1_000.5] {1_000 2_000} '1_000 \"1000\" a1000)",
        ),
        ("(nth () 4096)", "1:1: no such element: 4_096"),
        ("(let ((n 1234567)) (= n (+ 1 1_234_566)))", "true"),
    ] {
        assert_eq!(load(form), shown, "{form}");
    }
}

#[test]
fn digits_are_ungrouped_in_text() {
    for (form, text) in [
        ("(string 1_500)", "1500"),
        ("(string 1000.5 -2000 (pow 10 20))", "1000.5-2000100000000000000000000"),
        ("(string '(1500 (2000.5) {a 3000} [4000]))", "(1500 (2000.5) {a 3000} [4000])"),
        ("(join '(1500 (2000)) :separator \" \")", "1500 (2000)"),
        ("(pad 1500 :start 6)", "  1500"),
        ("(decimals 1500.25 1)", "1500.2"),
        ("(require (ashly bits)) (bits:string 0xff00)", "1111111100000000"),
    ] {
        assert_eq!(load(form), format!("\"{text}\""), "{form}");
    }
}

#[test]
fn a_stream_core_gives_prints_the_function_called() {
    let forms = "(map 'abs g) (filter 'odd? g) (remove 'odd? g) (take g 1) (take g -1) (drop g 1) (drop g -1) (slice g :to 1) (partition g 2) (chain (list g)) (flatten g) (sort g) (zip g '(a)) (interleave g 'x) (take-while 'odd? g) (drop-while 'odd? g) (take-until 'odd? g) (drop-until 'odd? g) (replace g '(1) '(x)) (stream '(1)) (cut g :at 1)... (separate 'odd? g)...";
    let expected = "(#[stream in map] #[stream in filter] #[stream in remove] #[stream in take] #[stream in take] #[stream in drop] #[stream in drop] #[stream in slice] #[stream in partition] #[stream in chain] #[stream in flatten] #[stream in sort] #[stream in zip] #[stream in interleave] #[stream in take-while] #[stream in drop-while] #[stream in take-until] #[stream in drop-until] #[stream in replace] #[stream in stream] #[stream in cut] #[stream in cut] #[stream in separate] #[stream in separate])";
    assert_eq!(load(&format!("(let ((g (stream 3))) (list {forms}))")), expected);
}
