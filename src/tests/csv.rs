use std::fmt::Write as _;
use std::fs;

use super::{interpreter, load, shown};

fn csv(text: &str) -> String {
    load(&format!("(require (ashly csv))\n{text}"))
}

fn kind(call: &str) -> String {
    csv(&format!("(try {call} (fn (e kind) kind))"))
}

fn literal(text: &str) -> String {
    let mut written = String::from("\"");
    for character in text.chars() {
        match character {
            '"' => written.push_str("\\\""),
            '\\' => written.push_str("\\\\"),
            '\n' => written.push_str("\\n"),
            '\0'..='\u{1f}' => write!(written, "\\u{:04x}", u32::from(character)).unwrap(),
            _ => written.push(character),
        }
    }
    written.push('"');
    written
}

fn parsed(text: &str) -> String {
    csv(&format!("(csv:parse {})", literal(text)))
}

fn headed(text: &str) -> String {
    csv(&format!("(csv:parse {} :header true)", literal(text)))
}

fn written(rows: &str) -> String {
    let loaded = interpreter().load(&format!("(require (ashly csv))\n(csv:string {rows})"));
    match loaded {
        Ok(text) => text.as_str().expect("csv:string gives a string").to_owned(),
        failed => shown(failed),
    }
}

fn streamed(chunks: &[&str], header: bool) -> String {
    let chunks: Vec<String> = chunks.iter().map(|chunk| literal(chunk)).collect();
    csv(&format!("(collect (csv:stream (list {}) :header {header}))", chunks.join(" ")))
}

#[test]
fn parse_gives_rows_of_strings() {
    assert_eq!(parsed("a,b,c\r\n1,2,3\r\n"), "((\"a\" \"b\" \"c\") (\"1\" \"2\" \"3\"))");
    assert_eq!(parsed("a,b\n1,2\n"), "((\"a\" \"b\") (\"1\" \"2\"))");
    assert_eq!(parsed("a,b\r\n1,2\n3,4"), "((\"a\" \"b\") (\"1\" \"2\") (\"3\" \"4\"))");
    assert_eq!(parsed("a,"), "((\"a\" \"\"))");
    assert_eq!(parsed(",,"), "((\"\" \"\" \"\"))");
    assert_eq!(csv("(csv:parse (encode \"é,b\"))"), "((\"é\" \"b\"))");
}

#[test]
fn a_last_line_break_makes_no_empty_row() {
    for text in ["a\r\nb", "a\r\nb\r\n", "a\nb", "a\nb\n"] {
        assert_eq!(parsed(text), "((\"a\") (\"b\"))", "{text:?}");
    }
    assert_eq!(parsed(""), "()");
    assert_eq!(parsed("\n"), "((\"\"))");
    assert_eq!(parsed("\r\n"), "((\"\"))");
    assert_eq!(parsed("a\n\n"), "((\"a\") (\"\"))");
}

#[test]
fn a_quoted_field_holds_commas_quotes_and_line_breaks() {
    assert_eq!(parsed("\"a,b\",\"say \"\"hi\"\"\",\"\""), "((\"a,b\" \"say \\\"hi\\\"\" \"\"))");
    assert_eq!(
        csv(&format!("(= (first (first (csv:parse {}))) {})", literal("\"1\r\n2\n3\"\r\n"), literal("1\r\n2\n3"))),
        "true"
    );
    assert_eq!(parsed("\"a\nb\",c\nd,e"), "((\"a\nb\" \"c\") (\"d\" \"e\"))");
}

#[test]
fn fields_are_kept_exactly() {
    for field in [" padded ", "1\u{a0}000", "zero\u{200b}width", "join\u{200d}ed", "\t", "NULL", "\\N", "NA"] {
        let row = format!("{field},x");
        assert_eq!(
            csv(&format!("(= (csv:parse {}) (list (list {} \"x\")))", literal(&row), literal(field))),
            "true",
            "{field:?}"
        );
    }
    assert_eq!(csv("(map 'length (first (csv:parse \"1\u{a0}000,a\u{200b}b\")))"), "(5 3)");
}

#[test]
fn every_row_has_as_many_fields_as_the_first() {
    assert_eq!(parsed("a,b\n1,2,3\n"), "2:1: wrong number of fields at line 2: 3, not 2");
    assert_eq!(parsed("a,b\n\"1\n2\",3\n4\n"), "2:1: wrong number of fields at line 4: 1, not 2");
    assert_eq!(parsed("a,b\n\n"), "2:1: wrong number of fields at line 2: 1, not 2");
    assert_eq!(kind("(csv:parse \"a,b\\n1\")"), ":value");
}

#[test]
fn parse_refuses_what_rfc_4180_refuses_naming_the_line_and_column() {
    for (text, line, column) in [
        ("a\"b", 1, 2),
        ("\"a\"b", 1, 4),
        ("\"a\" ,b", 1, 4),
        ("x\n\"abc", 2, 1),
        ("a\rb", 1, 2),
        ("a\r", 1, 2),
        ("\u{feff}a,b", 1, 1),
        ("a\0b", 1, 2),
        ("\"a\0\"", 1, 3),
        ("é,\"x\n\"y", 2, 2),
    ] {
        assert_eq!(parsed(text), format!("2:1: not valid CSV at line {line}, column {column}"), "{text:?}");
    }
    assert_eq!(csv("(csv:parse (vector :uint8 97 44 255))"), "2:1: not valid CSV at line 1, column 3");
    assert_eq!(csv("(csv:parse (vector :uint8 34 255 34))"), "2:1: not valid CSV at line 1, column 2");
    assert_eq!(kind("(csv:parse \"a\\\"b\")"), ":value");
}

#[test]
fn parse_takes_a_string_or_bytes_and_a_boolean_header() {
    assert_eq!(csv("(csv:parse 3)"), "2:1: not of type :string or (vector :uint8): 3");
    assert_eq!(csv("(csv:parse \"a\" :header 1)"), "2:1: not of type :boolean: 1");
    assert_eq!(kind("(csv:parse 3)"), ":type");
}

#[test]
fn header_gives_each_row_as_a_table_of_its_fields() {
    assert_eq!(
        headed("id,name\r\n1,Elf\r\n2,King\r\n"),
        "({\"id\" \"1\" \"name\" \"Elf\"} {\"id\" \"2\" \"name\" \"King\"})"
    );
    assert_eq!(csv("(keys (first (csv:parse \"b,a\\n1,2\" :header true)))"), "(\"b\" \"a\")");
    assert_eq!(headed("id,name\n"), "()");
    assert_eq!(headed(""), "()");
    assert_eq!(headed("id,name,id\n1,2,3"), "2:1: a column named twice: \"id\"");
    assert_eq!(headed("id,name\n1\n"), "2:1: wrong number of fields at line 2: 1, not 2");
    assert_eq!(kind("(csv:parse \"a,a\" :header true)"), ":value");
}

#[test]
fn string_writes_each_row_ending_in_crlf() {
    assert_eq!(written("(list (list \"a\" \"b\") (list \"1\" \"2\"))"), "a,b\r\n1,2\r\n");
    assert_eq!(
        written("(list (list 1 -2.5 (pow 10 20) 1.5f) (list 'sym :key \"\" \" s \"))"),
        "1,-2.5,100000000000000000000,1.5\r\nsym,key,, s \r\n"
    );
    assert_eq!(written("(list [\"a\" \"b\"] [1 2])"), "a,b\r\n1,2\r\n");
    assert_eq!(written("[[\"a\"]]"), "a\r\n");
    assert_eq!(written("(list (list \"\") (list \"a\"))"), "\"\"\r\na\r\n");
    assert_eq!(written("(list (list \"\" \"\"))"), ",\r\n");
    assert_eq!(csv("(csv:parse (csv:string (list (list \"\") (list \"\"))))"), "((\"\") (\"\"))");
    assert_eq!(written("(list)"), "");
    assert_eq!(written("(stream (list (list \"a\")))"), "a\r\n");
}

#[test]
fn string_quotes_a_field_holding_a_comma_a_quote_or_a_line_break() {
    assert_eq!(
        written(&format!("(list (list \"a,b\" \"say \\\"hi\\\"\" \"x\\ny\" {} \"plain\"))", literal("c\rd"))),
        "\"a,b\",\"say \"\"hi\"\"\",\"x\ny\",\"c\rd\",plain\r\n"
    );
}

#[test]
fn string_refuses_what_csv_cannot_hold() {
    for (rows, wanted) in [
        ("(list (list ()))", "not a CSV field: ()"),
        ("(list (list true))", "not a CSV field: true"),
        ("(list (list (list 1)))", "not a CSV field: (1)"),
        ("(list (list \"a\\u0000b\"))", "holds a NUL: \"a\\u0000b\""),
        ("(list (list))", "a row with no fields: ()"),
        ("(list (list \"a\") (list \"a\" \"b\"))", "wrong number of fields in row 2: 2, not 1"),
        ("(list \"ab\")", "not of type :list or :vector: \"ab\""),
    ] {
        assert_eq!(csv(&format!("(csv:string {rows})")), format!("2:1: {wanted}"), "{rows}");
    }
    assert_eq!(kind("(csv:string (list (list true)))"), ":type");
    assert_eq!(kind("(csv:string (list (list)))"), ":value");
    assert_eq!(kind("(csv:string (list (list \"a\") (list \"a\" \"b\")))"), ":value");
}

#[test]
fn what_string_writes_parse_reads_back() {
    let rows = format!(
        "(list (list \"\u{feff}a\" \"a,b\" \"say \\\"hi\\\"\" \"x\\ny\" {} \"\" \" s \" \"1\u{a0}000\") (list \"1\" \"2\" \"3\" \"4\" \"5\" \"6\" \"7\" \"8\"))",
        literal("c\r\nd")
    );
    assert_eq!(csv(&format!("(= (csv:parse (csv:string {rows})) {rows})")), "true");
}

#[test]
fn stream_gives_the_rows_parse_gives() {
    let text = "id,name\r\n1,\"El\"\"f\"\r\n2,\"Ki\r\nng\"\r\n3,é\n";
    let whole = parsed(text);
    for size in 1..=5 {
        let bytes = text.as_bytes();
        let chunks = bytes
            .chunks(size)
            .map(|chunk| format!("(vector :uint8 {})", chunk.iter().map(u8::to_string).collect::<Vec<_>>().join(" ")));
        let given = csv(&format!("(collect (csv:stream (list {})))", chunks.collect::<Vec<_>>().join(" ")));
        assert_eq!(given, whole, "{size}");
    }
    assert_eq!(
        streamed(&["id,name\r", "\n1,Elf\n2,", "King"], true),
        "({\"id\" \"1\" \"name\" \"Elf\"} {\"id\" \"2\" \"name\" \"King\"})"
    );
    assert_eq!(streamed(&["", "a", "\n"], false), "((\"a\"))");
    assert_eq!(csv("(collect (csv:stream (list)))"), "()");
}

#[test]
fn stream_refuses_as_parse_refuses_counting_from_the_start() {
    assert_eq!(streamed(&["a,b\n1,2\n", "3,4\n5"], false), "2:1: wrong number of fields at line 4: 1, not 2");
    assert_eq!(streamed(&["a\n\"b", "c"], false), "2:1: not valid CSV at line 2, column 1");
    assert_eq!(streamed(&["a\n", "b\r", "c"], false), "2:1: not valid CSV at line 2, column 2");
    assert_eq!(
        csv("(collect (csv:stream (list (vector :uint8 239 187) (vector :uint8 191 97))))"),
        "2:1: not valid CSV at line 1, column 1"
    );
    assert_eq!(csv("(collect (csv:stream (list (vector :uint8 239 187))))"), "2:1: not valid CSV at line 1, column 1");
    assert_eq!(csv("(collect (csv:stream (list 3)))"), "2:1: not of type :string or (vector :uint8): 3");
    assert_eq!(csv("(csv:stream (list) :header 1)"), "2:1: not of type :boolean: 1");
}

#[test]
fn stream_takes_a_chunk_only_when_the_next_row_needs_it() {
    let text = "(let ((taken 0) (chunks (list \"a\\n\" \"b\\n\" \"c\\n\")) (rows (csv:stream (stream (fn (end) (if (empty? chunks) end (begin (inc taken) (let ((chunk (first chunks))) (set chunks (rest chunks)) chunk)))))))) (list (next rows) taken (next rows) taken))";
    assert_eq!(csv(text), "((\"a\") 1 (\"b\") 2)");
}

#[test]
fn stream_reads_a_file_by_its_chunks() {
    let directory = "target/tests/csv/file";
    let _ = fs::remove_dir_all(directory);
    fs::create_dir_all(directory).unwrap();
    let mut text = String::from("n,square\r\n");
    for n in 0..20_000 {
        writeln!(text, "{n},{}\r", n * n).unwrap();
    }
    fs::write(format!("{directory}/squares.csv"), text).unwrap();
    let read = format!("(csv:stream (file:chunks \"{directory}/squares.csv\") :header true)");
    assert_eq!(
        load(&format!(
            "(require (ashly csv))\n(require (ashly file))\n(let ((last ())) (for (row {read}) (set last row)) last)"
        )),
        "{\"n\" \"19999\" \"square\" \"399960001\"}"
    );
}
