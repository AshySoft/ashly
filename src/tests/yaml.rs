use std::fmt::Write as _;

use super::{interpreter, load, shown};

fn yaml(text: &str) -> String {
    load(&format!("(require (ashly yaml))\n{text}"))
}

fn kind(call: &str) -> String {
    yaml(&format!("(try {call} (fn (e kind) kind))"))
}

fn literal(text: &str) -> String {
    let mut written = String::from("\"");
    for character in text.chars() {
        match character {
            '"' => written.push_str("\\\""),
            '\\' => written.push_str("\\\\"),
            '\n' => written.push_str("\\n"),
            '\0'..='\u{1f}' | '\u{7f}' => write!(written, "\\u{:04x}", u32::from(character)).unwrap(),
            _ => written.push(character),
        }
    }
    written.push('"');
    written
}

fn parsed(text: &str) -> String {
    yaml(&format!("(yaml:parse {})", literal(text)))
}

fn written(value: &str) -> String {
    match interpreter().load(&format!("(require (ashly yaml))\n(yaml:string {value})")) {
        Ok(text) => text.as_str().expect("yaml:string gives a string").to_owned(),
        failed => shown(failed),
    }
}

fn streamed(chunks: &[&str]) -> String {
    let chunks: Vec<String> = chunks.iter().map(|chunk| literal(chunk)).collect();
    yaml(&format!("(collect (yaml:stream (list {})))", chunks.join(" ")))
}

#[test]
fn mappings_read_as_tables_and_sequences_as_vectors() {
    assert_eq!(parsed("b: 1\na: [x, y]\n"), "{\"b\" 1 \"a\" [\"x\" \"y\"]}");
    assert_eq!(parsed("- a: 1\n  b: 2\n- - 3\n"), "[{\"a\" 1 \"b\" 2} [3]]");
    assert_eq!(yaml("(type (yaml:parse \"[1, 2]\"))"), "(vector :any)");
    assert_eq!(parsed("{a: {b: []}}"), "{\"a\" {\"b\" []}}");
    assert_eq!(yaml("(yaml:parse (encode \"a: é\"))"), "{\"a\" \"é\"}");
    assert_eq!(parsed(""), "()");
    assert_eq!(parsed("# only a comment\n"), "()");
    assert_eq!(parsed("---\n"), "()");
}

#[test]
fn plain_scalars_read_by_the_core_schema() {
    assert_eq!(
        parsed("[~, null, Null, NULL, true, True, FALSE, yes, no, on, off, NO, y]"),
        "[() () () () true true false \"yes\" \"no\" \"on\" \"off\" \"NO\" \"y\"]"
    );
    assert_eq!(parsed("[0, -7, +7, 012, 0o17, 0x1F, 1_000]"), "[0 -7 7 12 15 31 \"1_000\"]");
    assert_eq!(parsed("[1.5, .5, 1., -2e3, 6.25E-1, -0.0]"), "[1.5 0.5 1.0 -2_000.0 0.625 0.0]");
    assert_eq!(parsed("a: 123456789012345678901234567890"), "{\"a\" 123_456_789_012_345_678_901_234_567_890}");
    assert_eq!(parsed("- '1'\n- \"true\"\n- |\n  ~\n").replace('\n', "|"), "[\"1\" \"true\" \"~|\"]");
    assert_eq!(parsed("[a b, 0o8, 0x, 1e, .]"), "[\"a b\" \"0o8\" \"0x\" \"1e\" \".\"]");
    for text in [".inf", "-.Inf", "+.INF", ".nan", ".NaN", "1e999"] {
        assert_eq!(parsed(&format!("a: {text}")), format!("2:1: float out of range: {text}"), "{text}");
    }
    assert_eq!(kind("(yaml:parse \"a: .nan\")"), ":arithmetic");
}

#[test]
fn keys_read_as_any_node_and_never_twice() {
    assert_eq!(parsed("1: a\n~: b\ntrue: c\n1.5: d\n"), "{1 \"a\" () \"b\" true \"c\" 1.5 \"d\"}");
    assert_eq!(parsed("a: 1\na: 2"), "2:1: a key given twice: \"a\"");
    assert_eq!(parsed("1: a\n1.0: b"), "2:1: a key given twice: 1.0");
    assert_eq!(parsed("? [1, 2]\n: x"), "2:1: not a key: [1 2]");
    assert_eq!(kind("(yaml:parse \"a: 1\\na: 2\")"), ":value");
}

#[test]
fn an_alias_gives_the_value_its_anchor_names() {
    assert_eq!(
        parsed("a: &x {b: 1}\nc: *x\nd: [*x, *x]"),
        "{\"a\" {\"b\" 1} \"c\" {\"b\" 1} \"d\" [{\"b\" 1} {\"b\" 1}]}"
    );
    assert_eq!(parsed("a: &s text\nb: *s"), "{\"a\" \"text\" \"b\" \"text\"}");
    assert_eq!(parsed("a: *nothing"), "2:1: not valid YAML at line 1, column 4");
    assert_eq!(parsed("a: &x [1, *x]"), "2:1: not valid YAML at line 1, column 11");
    let mut laughs = String::new();
    for n in 1..30 {
        writeln!(laughs, "l{n}: &l{n} [*l{}, *l{}]", n - 1, n - 1).unwrap();
    }
    assert_eq!(yaml(&format!("(length (yaml:parse {}))", literal(&format!("l0: &l0 lol\n{laughs}")))), "30");
}

#[test]
fn merge_keys_merge_mappings_before_the_mappings_own_entries() {
    assert_eq!(
        parsed("base: &b {x: 1, y: 2}\nchild:\n  z: 0\n  <<: *b\n  y: 3\n"),
        "{\"base\" {\"x\" 1 \"y\" 2} \"child\" {\"x\" 1 \"y\" 3 \"z\" 0}}"
    );
    assert_eq!(parsed("a: {<<: [{x: 1}, {x: 2, y: 2}]}"), "{\"a\" {\"x\" 1 \"y\" 2}}");
    assert_eq!(parsed("a: {\"<<\": {x: 1}}"), "{\"a\" {\"<<\" {\"x\" 1}}}");
    assert_eq!(parsed("a: {<<: 1}"), "2:1: not valid YAML at line 1, column 5");
    assert_eq!(parsed("a: {<<: [1]}"), "2:1: not valid YAML at line 1, column 5");
    assert_eq!(parsed("a: {<<: {x: 1}, <<: {y: 1}}"), "2:1: a key given twice: \"<<\"");
}

#[test]
fn a_merge_of_one_mapping_named_many_times_takes_its_entries_once() {
    let keys = (0..12_000).fold(String::new(), |mut keys, at| {
        writeln!(keys, "  k{at}: {at}").unwrap();
        keys
    });
    let aliases = vec!["*b"; 12_000].join(", ");
    let text = format!("base: &b\n{keys}other: &o {{k1: x, extra: 1}}\nm:\n  <<: [*b, *o, {aliases}, *o]\n  k2: own\n");
    let read = format!(
        "(let ((m (get (yaml:parse {}) \"m\"))) (list (length m) (get m \"k1\") (get m \"k2\") (get m \"extra\")))",
        literal(&text)
    );
    assert_eq!(yaml(&read), "(12_001 1 \"own\" 1)");
}

#[test]
fn a_stream_of_many_documents_in_one_string_reads_each_once() {
    let many = "(join (take (repeat \"--- a\\n\") 100_000))";
    assert_eq!(yaml(&format!("(length (collect (yaml:stream (list {many}))))")), "100_000");
    let broken = format!("(collect (yaml:stream (list (string {many} \"--- [\\n\"))))");
    assert_eq!(yaml(&broken), "2:1: not valid YAML at line 100002, column 1");
}

#[test]
fn core_tags_choose_a_type_and_others_are_refused() {
    assert_eq!(
        parsed("[!!int \"12\", !!str 12, !!float 1, !!float -2.5, ! 12, !!null '', !!bool 'true', !!seq [], !!map {}]"),
        "[12 \"12\" 1.0 -2.5 \"12\" () true [] {}]"
    );
    assert_eq!(parsed("!<tag:yaml.org,2002:int> '7'"), "7");
    assert_eq!(parsed("a: !!int x"), "2:1: not valid YAML at line 1, column 4");
    assert_eq!(parsed("a: !!map [1]"), "2:1: not valid YAML at line 1, column 4");
    assert_eq!(parsed("a: !Ref Foo"), "2:1: unknown YAML tag: !Ref");
    assert_eq!(parsed("a: !!binary aGk="), "2:1: unknown YAML tag: !!binary");
    assert_eq!(kind("(yaml:parse \"!x 1\")"), ":value");
}

#[test]
fn parse_reads_one_document_and_refuses_what_yaml_does_not_allow() {
    assert_eq!(parsed("a: 1\n---\nb: 2"), "2:1: a second YAML document at line 2, column 1");
    assert_eq!(parsed("a: 1\n...\nb: 2"), "2:1: a second YAML document at line 3, column 1");
    assert_eq!(parsed("%YAML 1.2\n---\na: 1\n...\n"), "{\"a\" 1}");
    assert_eq!(parsed("\u{feff}a: 1"), "{\"a\" 1}");
    assert_eq!(parsed("a: [1, 2\nb: 3"), "2:1: not valid YAML at line 2, column 2");
    assert_eq!(parsed("a:\n\t- 1"), "2:1: not valid YAML at line 2, column 2");
    assert!(parsed(&format!("a: {}{}", "[".repeat(256), "]".repeat(256))).starts_with("2:1: not valid YAML at line 1"));
    assert_eq!(yaml("(yaml:parse (vector :uint8 97 58 32 255))"), "2:1: not valid YAML at line 1, column 4");
    assert_eq!(yaml("(yaml:parse 3)"), "2:1: not of type :string or (vector :uint8): 3");
    assert_eq!(kind("(yaml:parse 3)"), ":type");
    assert_eq!(kind("(yaml:parse \"a: [\")"), ":value");
}

#[test]
fn stream_gives_each_document_from_chunks() {
    assert_eq!(
        streamed(&["a: 1\n--", "-\nb: 2\n...\n%YAML 1.2\n---\nc: 3\n---\n", "- x\n"]),
        "({\"a\" 1} {\"b\" 2} {\"c\" 3} [\"x\"])"
    );
    assert_eq!(streamed(&["---\n", "---\n", "x\n"]), "(() \"x\")");
    assert_eq!(streamed(&["%YAML 1.2\n---\n---\nfoo\n"]), "(() \"foo\")");
    assert_eq!(streamed(&["%YAML 1.2\n--- a\n", "--- b\n"]), "(\"a\" \"b\")");
    assert_eq!(streamed(&["a\n...\nb\n"]), "(\"a\" \"b\")");
    assert_eq!(streamed(&["# nothing\n"]), "()");
    assert_eq!(streamed(&[]), "()");
    assert_eq!(streamed(&["text: |\n  ---not a marker\n  x\n"]), "({\"text\" \"---not a marker\nx\n\"})");
    assert_eq!(streamed(&["a: 1\n---\n", "b: [\n"]), "2:1: not valid YAML at line 4, column 1");
    assert_eq!(streamed(&["a: 1\n---\nb: ", "!x 1\n"]), "2:1: unknown YAML tag: !x");
    assert_eq!(yaml("(collect (yaml:stream (list (encode \"a: 1\\n---\\n\") \"b: 2\")))"), "({\"a\" 1} {\"b\" 2})");
    assert_eq!(yaml("(collect (yaml:stream (list 1)))"), "2:1: not of type :string or (vector :uint8): 1");
}

#[test]
fn string_writes_block_style() {
    assert_eq!(
        written("{\"name\" \"Elf\" \"songs\" [1 2.5] \"nested\" {\"a\" () \"b\" true} \"e\" {} \"v\" []}"),
        "name: Elf\nsongs:\n  - 1\n  - 2.5\nnested:\n  a: null\n  b: true\ne: {}\nv: []\n"
    );
    assert_eq!(
        written("(list {\"a\" 1 \"b\" (list 1 2)} (list 1 (list 2 3)))"),
        "- a: 1\n  b:\n    - 1\n    - 2\n- - 1\n  - - 2\n    - 3\n"
    );
    assert_eq!(written("42"), "42\n");
    assert_eq!(written("()"), "null\n");
    assert_eq!(written("#{:a b}"), "- a\n- b\n");
    assert_eq!(written("{1 :x () 2 true 3 1.5 4}"), "1: x\nnull: 2\ntrue: 3\n1.5: 4\n");
    assert_eq!(written("(vector :uint8 1 2)"), "- 1\n- 2\n");
}

#[test]
fn string_quotes_any_string_that_would_read_otherwise() {
    let strings = [
        "yes", "N", "Off", "1", "0x1f", ".5", "", "null", "~", " pad", "pad ", "a: b", "a #b", "#x", "-x", "...x",
        "@x", "a:", "<<",
    ];
    for text in strings {
        assert_eq!(written(&literal(text)), format!("{}\n", literal(text)), "{text:?}");
    }
    for text in ["Elf", "a b", "a#b", "a:b", ".bashrc", "x-1", "é"] {
        assert_eq!(written(&literal(text)), format!("{text}\n"), "{text:?}");
    }
    assert_eq!(
        written(&literal("a\nb\t\u{0}\u{7}\u{7f}\u{85}\u{2028}\u{feff}\"\\")),
        "\"a\\nb\\t\\0\\x07\\x7f\\x85\\u2028\\ufeff\\\"\\\\\"\n"
    );
}

#[test]
fn string_writes_a_long_key_after_a_question_mark() {
    let key = "k".repeat(1025);
    assert_eq!(written(&format!("{{{} 1}}", literal(&key))), format!("? {key}\n: 1\n"));
    assert_eq!(yaml(&format!("(let ((v {{{} [1]}})) (= (yaml:parse (yaml:string v)) v))", literal(&key))), "true");
}

#[test]
fn string_refuses_what_yaml_cannot_hold() {
    assert_eq!(written("{a (fn list)}"), "2:1: not a YAML value: #[function list]");
    assert_eq!(written("{a 1 \"a\" 2}"), "2:1: a key given twice: \"a\"");
    assert_eq!(kind("(yaml:string (fn list))"), ":type");
    assert_eq!(kind("(yaml:string {a 1 \"a\" 2})"), ":value");
}

#[test]
fn what_string_writes_parse_reads_back() {
    let value = "{\"s\" [\"yes\" \"\" \" x\" \"a\\nb\" \"#c\" \"1.0\"] 1 [() true -2 3.5 {}] () {\"deep\" [[[1]] {\"k\" []}]} \"é\" \"ü\"}";
    assert_eq!(yaml(&format!("(let ((v {value})) (= (yaml:parse (yaml:string v)) v))")), "true");
    assert_eq!(yaml("(yaml:parse (yaml:string {a (list 1 2) b #{3} c 'd}))"), "{\"a\" [1 2] \"b\" [3] \"c\" \"d\"}");
}
