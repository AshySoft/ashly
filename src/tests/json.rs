use std::fs;

use super::{interpreter, load, shown};

fn json(text: &str) -> String {
    load(&format!("(require (ashly json))\n{text}"))
}

fn kind(call: &str) -> String {
    json(&format!("(try {call} (fn (e kind) kind))"))
}

fn parsed(text: &str) -> String {
    json(&format!("(json:parse {text:?})"))
}

fn written(value: &str) -> String {
    let loaded = interpreter().load(&format!("(require (ashly json))\n(json:string {value})"));
    match loaded {
        Ok(text) => text.as_str().expect("json:string gives a string").to_owned(),
        failed => shown(failed),
    }
}

fn streamed(chunks: &[&str], at: &str) -> String {
    let chunks: Vec<String> = chunks.iter().map(|chunk| format!("{chunk:?}")).collect();
    json(&format!("(collect (json:stream (list {}) :at {at}))", chunks.join(" ")))
}

#[test]
fn parse_reads_objects_as_tables_and_arrays_as_vectors() {
    assert_eq!(
        parsed(r#" {"a": [1, -2, 2.5, -0, 1e2, 1E-2, true, false, null], "b": {}, "c": [], "Name": "x"} "#),
        "{\"a\" [1 -2 2.5 0 100.0 0.01 true false ()] \"b\" {} \"c\" [] \"Name\" \"x\"}"
    );
    assert_eq!(json("(type (json:parse \"[1, 2]\"))"), "(vector :any)");
    assert_eq!(
        json("(get (json:parse \"{\\\"items\\\": [{\\\"name\\\": \\\"a\\\"}]}\") \"items\" 0 \"name\")"),
        "\"a\""
    );
    assert_eq!(parsed(r#"{"a": 1, "b": 2, "a": 3}"#), "{\"a\" 3 \"b\" 2}");
    assert_eq!(json("(keys (json:parse \"{\\\"a\\\": 1, \\\"b\\\": 2, \\\"a\\\": 3}\"))"), "(\"a\" \"b\")");
    assert_eq!(parsed("123456789012345678901234567890"), "123_456_789_012_345_678_901_234_567_890");
    assert_eq!(parsed("-9223372036854775808"), "-9_223_372_036_854_775_808");
    assert_eq!(json("(int? (json:parse \"1.0\"))"), "false");
}

#[test]
fn parse_reads_every_escape_and_a_surrogate_pair_as_one_character() {
    assert_eq!(
        json(
            r#"(= (json:parse "\"\\\"\\\\\\/\\b\\f\\n\\r\\t\\u00e9\\ud83d\\ude00\"") (string "\"\\/" (character 8) (character 12) "\n" (character 13) (character 9) "é😀"))"#
        ),
        "true"
    );
    assert_eq!(json(r#"(length (json:parse "\"\\ud83d\\ude00\""))"#), "1");
    assert_eq!(json("(json:parse (encode \"[\\\"é\\\"]\"))"), "[\"é\"]");
}

#[test]
fn parse_refuses_what_rfc_8259_refuses_naming_the_line_and_column() {
    for (text, line, column) in [
        ("[1,]", 1, 4),
        ("{\"a\": 1,}", 1, 9),
        ("// note\n1", 1, 1),
        ("NaN", 1, 1),
        ("\"\\ud800\"", 1, 2),
        ("\"\\udc00\"", 1, 2),
        ("\"\\ud800\\u0041\"", 1, 2),
        ("\"a\nb\"", 1, 3),
        ("\"\\x\"", 1, 3),
        ("1 2", 1, 3),
        ("01", 1, 2),
        ("-", 1, 2),
        ("1.", 1, 3),
        ("1e", 1, 3),
        ("tru", 1, 4),
        ("trux", 1, 4),
        ("\"abc", 1, 5),
        ("", 1, 1),
        (" \n ", 2, 2),
        ("{\"é\": 1}\n  x", 2, 3),
        ("{1: 2}", 1, 2),
        ("{\"a\" 1}", 1, 6),
        ("[1 2]", 1, 4),
    ] {
        assert_eq!(parsed(text), format!("2:1: not valid JSON at line {line}, column {column}"), "{text:?}");
    }
    assert_eq!(json("(json:parse (vector :uint8 91 255 93))"), "2:1: not valid JSON at line 1, column 2");
    assert_eq!(json("(json:parse (string (character 65279) \"1\"))"), "2:1: not valid JSON at line 1, column 1");
    assert_eq!(kind("(json:parse \"[1,]\")"), ":value");
}

#[test]
fn a_number_past_what_ashly_holds_is_an_arithmetic_error() {
    assert_eq!(parsed("1e400"), "2:1: float out of range: 1e400");
    assert_eq!(kind("(json:parse \"1e400\")"), ":arithmetic");
    assert_eq!(parsed("1e-400"), "0.0");
    let huge = "9".repeat(400_000);
    assert!(parsed(&huge).starts_with("2:1: integer too large: "));
}

#[test]
fn parse_takes_a_string_or_bytes() {
    assert_eq!(json("(json:parse 3)"), "2:1: not of type :string or (vector :uint8): 3");
    assert_eq!(json("(json:parse [91 93])"), "2:1: not of type :string or (vector :uint8): [91 93]");
    assert_eq!(kind("(json:parse 3)"), ":type");
}

#[test]
fn parse_reads_nesting_as_deep_as_memory_allows() {
    let deep = format!("{}{}", "[".repeat(100_000), "]".repeat(100_000));
    assert_eq!(json(&format!("(length (json:string (json:parse {deep:?})))")), "200_000");
}

#[test]
fn string_writes_json_without_white_space() {
    assert_eq!(
        written("{\"a\" [1 -2.5 () true false] b {:c \"q\"} d (list 1 2) e #{1} f 1.5f g (pow 10 30) h :k}"),
        "{\"a\":[1,-2.5,null,true,false],\"b\":{\"c\":\"q\"},\"d\":[1,2],\"e\":[1],\"f\":1.5,\"g\":1000000000000000000000000000000,\"h\":\"k\"}"
    );
    assert_eq!(written("()"), "null");
    assert_eq!(written("(list)"), "null");
    assert_eq!(written("[]"), "[]");
    assert_eq!(written("{}"), "{}");
    assert_eq!(written("(vector :uint8 1 2)"), "[1,2]");
    assert_eq!(written("(* 1.0 (pow 10 20))"), "100000000000000000000.0");
}

#[test]
fn string_escapes_quotes_backslashes_and_control_characters() {
    assert_eq!(
        written(
            "(string \"a\\\"b\\\\c\" (character 10) (character 13) (character 9) (character 8) (character 12) (character 1) (character 127) \"/é😀\")"
        ),
        "\"a\\\"b\\\\c\\n\\r\\t\\b\\f\\u0001\u{7f}/é😀\""
    );
}

#[test]
fn string_lays_out_lines_with_an_indent() {
    assert_eq!(
        written("{\"a\" [1 [2] {} []] b {:c 1}} :indent 2"),
        "{\n  \"a\": [\n    1,\n    [\n      2\n    ],\n    {},\n    []\n  ],\n  \"b\": {\n    \"c\": 1\n  }\n}"
    );
    assert_eq!(written("[1 2] :indent 0"), "[1,2]");
    assert_eq!(json("(json:string [1] :indent -1)"), "2:1: indent below 0: -1");
    assert_eq!(kind("(json:string [1] :indent -1)"), ":value");
    assert_eq!(json("(json:string [1] :indent 1.5)"), "2:1: not of type :int: 1.5");
}

#[test]
fn string_writes_records_as_objects_of_their_fields() {
    assert_eq!(
        load("(require (ashly json))\n(record point x (y :int32))\n(json:string (vector :any (point :x \"a\" :y 2)))"),
        "\"[{\\\"x\\\":\\\"a\\\",\\\"y\\\":2}]\""
    );
    assert_eq!(
        load("(require (ashly json))\n(record rgb (r :uint8) (g :uint8))\n(json:string (vector 'rgb (rgb :r 1)))"),
        "\"[{\\\"r\\\":1,\\\"g\\\":0}]\""
    );
}

#[test]
fn string_refuses_what_json_cannot_hold() {
    for (value, wanted) in [
        ("{1 2}", "not a JSON key: 1"),
        ("{true 2}", "not a JSON key: true"),
        ("{a 1 :a 2}", "a key given twice: \"a\""),
        ("{\"a\" 1 a 2}", "a key given twice: \"a\""),
        ("(fn (x) x)", "not a JSON value: #[function]"),
        ("(list (stream (list 1)))", "not a JSON value: #[stream in stream]"),
    ] {
        assert_eq!(json(&format!("(json:string {value})")), format!("2:1: {wanted}"), "{value}");
    }
    assert_eq!(kind("(json:string {1 2})"), ":type");
    assert_eq!(kind("(json:string {a 1 :a 2})"), ":value");
    assert_eq!(kind("(json:string (fn (x) x))"), ":type");
}

#[test]
fn what_string_writes_parse_reads_back() {
    let value = "{\"a\" [1 -2.5 {\"b\" ()} \"é\\n\"] \"c\" true \"d\" []}";
    assert_eq!(json(&format!("(= (json:parse (json:string {value})) {value})")), "true");
    assert_eq!(json(&format!("(= (json:parse (json:string {value} :indent 4)) {value})")), "true");
}

#[test]
fn stream_gives_each_value_of_the_chunks_run_together() {
    assert_eq!(
        streamed(&["{\"a\":1}\n{\"a\"", ":2} 3 4", " [5]  \"x\""], "false"),
        "({\"a\" 1} {\"a\" 2} 3 4 [5] \"x\")"
    );
    assert_eq!(streamed(&["1", "2 3"], "false"), "(12 3)");
    assert_eq!(streamed(&["tr", "ue"], "false"), "(true)");
    assert_eq!(streamed(&["{}{}[]\"a\"\"b\""], "false"), "({} {} [] \"a\" \"b\")");
    assert_eq!(streamed(&["  \n "], "false"), "()");
    assert_eq!(json("(collect (json:stream (list)))"), "()");
    assert_eq!(json("(collect (json:stream (list (vector :uint8 91 34 195) (vector :uint8 169 34 93))))"), "([\"é\"])");
}

#[test]
fn stream_with_at_gives_the_elements_of_the_array_its_path_reaches() {
    assert_eq!(
        streamed(
            &["{\"meta\": {\"data\": [0]}, \"data\": [{\"n\":1}, {\"n\"", ":2}, 3], \"z\": [9]} {\"data\": []}"],
            "[\"data\"]"
        ),
        "({\"n\" 1} {\"n\" 2} 3)"
    );
    assert_eq!(streamed(&["[1,2", ",3] [4] []"], "[]"), "(1 2 3 4)");
    assert_eq!(streamed(&["[1,2,3]"], "()"), "(1 2 3)");
    assert_eq!(streamed(&["{\"a\": {\"b\": [1, [2]]}}"], "(list \"a\" \"b\")"), "(1 [2])");
    assert_eq!(json("(collect (take (json:stream (list \"[1, 2, 3, oops\") :at []) 2))"), "(1 2)");
}

#[test]
fn stream_with_at_refuses_a_value_without_the_path() {
    for (text, at, wanted) in [
        ("{\"x\": [1]}", "[\"data\"]", "no JSON array at [\"data\"]"),
        ("{\"data\": 1}", "[\"data\"]", "no JSON array at [\"data\"]"),
        ("[1]", "[\"data\"]", "no JSON array at [\"data\"]"),
        ("{\"a\": 1}", "[]", "no JSON array at []"),
        ("{\"data\": [1], \"data\": [2]}", "[\"data\"]", "a key given twice: \"data\""),
        ("{\"x\": [1,], \"data\": [1]}", "[\"data\"]", "not valid JSON at line 1, column 10"),
        ("{\"data\": [1 2]}", "[\"data\"]", "not valid JSON at line 1, column 13"),
        ("{\"data\": [1,]}", "[\"data\"]", "not valid JSON at line 1, column 13"),
        ("{\"data\": [1]", "[\"data\"]", "not valid JSON at line 1, column 13"),
    ] {
        assert_eq!(streamed(&[text], at), format!("2:1: {wanted}"), "{text} {at}");
    }
    assert_eq!(kind("(collect (json:stream (list \"{}\") :at [\"data\"]))"), ":value");
}

#[test]
fn stream_counts_lines_and_columns_from_the_start_of_the_series() {
    assert_eq!(streamed(&["1\n2\n", "3 é\n", "4 x"], "false"), "2:1: not valid JSON at line 3, column 3");
    assert_eq!(streamed(&["[1, \n", "2", "\n\n  ]"], "[]"), "(1 2)");
    let many: Vec<String> = (0..2000).map(|at| format!("{at}\n")).collect();
    let mut chunks: Vec<&str> = many.iter().map(String::as_str).collect();
    chunks.push("x");
    assert_eq!(streamed(&chunks, "false"), "2:1: not valid JSON at line 2001, column 1");
}

#[test]
fn stream_refuses_chunks_and_paths_of_other_kinds() {
    assert_eq!(json("(collect (json:stream (list 3)))"), "2:1: not of type :string or (vector :uint8): 3");
    assert_eq!(json("(json:stream (list) :at 3)"), "2:1: not of type false, :list or :vector: 3");
    assert_eq!(json("(json:stream (list) :at (list 3))"), "2:1: not of type :string: 3");
    assert_eq!(kind("(json:stream (list) :at (list 3))"), ":type");
}

#[test]
fn stream_takes_a_chunk_only_when_the_next_value_needs_it() {
    let text = "(let ((taken 0) (chunks (list \"1 \" \"2 \" \"3 \" \"4\")) (values (json:stream (stream (fn (end) (if (empty? chunks) end (begin (inc taken) (let ((chunk (first chunks))) (set chunks (rest chunks)) chunk)))))))) (list (next values) taken (next values) taken))";
    assert_eq!(json(text), "(1 1 2 2)");
}

#[test]
fn stream_reads_a_value_split_over_many_chunks() {
    let row = format!("[{}]", (0..20_000).map(|at| at.to_string()).collect::<Vec<_>>().join(","));
    let chunks: Vec<&str> = row.as_bytes().chunks(7).map(|chunk| str::from_utf8(chunk).unwrap()).collect();
    assert_eq!(
        json(&format!(
            "(length (first (collect (json:stream (list {})))))",
            chunks.iter().map(|chunk| format!("{chunk:?}")).collect::<Vec<_>>().join(" ")
        )),
        "20_000"
    );
}

#[test]
fn json_lines_read_from_a_stream_of_lines() {
    let directory = "target/tests/json/lines";
    let _ = fs::remove_dir_all(directory);
    fs::create_dir_all(directory).unwrap();
    fs::write(format!("{directory}/rows.jsonl"), "{\"n\": 1}\n{\"n\": 2}\n").unwrap();
    assert_eq!(
        load(&format!(
            "(require (ashly json))\n(require (ashly file))\n(collect (map 'json:parse (file:lines \"{directory}/rows.jsonl\")))"
        )),
        "({\"n\" 1} {\"n\" 2})"
    );
    assert_eq!(
        load(&format!(
            "(require (ashly json))\n(require (ashly file))\n(collect (json:stream (file:chunks \"{directory}/rows.jsonl\")))"
        )),
        "({\"n\" 1} {\"n\" 2})"
    );
}

#[test]
fn an_indent_too_wide_to_hold_is_a_string_too_long() {
    assert_eq!(json("(json:string [[1]] :indent int64-max)"), "2:1: string too long");
}
