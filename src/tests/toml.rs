use std::fmt::Write as _;

use super::{interpreter, load, shown};

fn toml(text: &str) -> String {
    load(&format!("(require (ashly toml)) (require (ashly time))\n{text}"))
}

fn kind(call: &str) -> String {
    toml(&format!("(try {call} (fn (e kind) kind))"))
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
    toml(&format!("(toml:parse {})", literal(text)))
}

fn written(value: &str) -> String {
    let loaded = interpreter().load(&format!("(require (ashly toml)) (require (ashly time))\n(toml:string {value})"));
    match loaded {
        Ok(text) => text.as_str().expect("toml:string gives a string").to_owned(),
        failed => shown(failed),
    }
}

#[test]
fn parse_gives_tables_with_string_keys_in_the_order_written() {
    assert_eq!(parsed("b = 1\na = \"x\"\n"), "{\"b\" 1 \"a\" \"x\"}");
    assert_eq!(toml(&format!("(keys (toml:parse {}))", literal("z = 1\n[y]\n[x.w]\n"))), "(\"z\" \"y\" \"x\")");
    assert_eq!(parsed("a.b.c = 1\na.d = 2"), "{\"a\" {\"b\" {\"c\" 1} \"d\" 2}}");
    assert_eq!(parsed("\"Name\" = 1\n'name' = 2\n\"\" = 3"), "{\"Name\" 1 \"name\" 2 \"\" 3}");
    assert_eq!(parsed("[a.b]\nc = 1\n[a]\nd = 2"), "{\"a\" {\"b\" {\"c\" 1} \"d\" 2}}");
    assert_eq!(parsed(""), "{}");
    assert_eq!(toml("(toml:parse (encode \"é = 'ü'\"))"), "2:1: not valid TOML at line 1, column 1");
    assert_eq!(toml("(toml:parse (encode \"a = 'ü'\"))"), "{\"a\" \"ü\"}");
}

#[test]
fn arrays_read_as_vectors_and_arrays_of_tables_as_vectors_of_tables() {
    assert_eq!(parsed("a = [1, \"two\", [3.5], {x = 1},]"), "{\"a\" [1 \"two\" [3.5] {\"x\" 1}]}");
    assert_eq!(toml("(type (get (toml:parse \"a = [1, 2]\") \"a\"))"), "(vector :any)");
    assert_eq!(parsed("a = [\n  1, # one\n  2\n]"), "{\"a\" [1 2]}");
    assert_eq!(parsed("a = []"), "{\"a\" []}");
    assert_eq!(
        parsed("[[f]]\nn = 1\n[f.p]\nc = 2\n[[f]]\nn = 3\n[[f.v]]\nm = 4"),
        "{\"f\" [{\"n\" 1 \"p\" {\"c\" 2}} {\"n\" 3 \"v\" [{\"m\" 4}]}]}"
    );
    assert_eq!(parsed("t = {\n  a = 1, # TOML 1.1\n  b.c = 2,\n}"), "{\"t\" {\"a\" 1 \"b\" {\"c\" 2}}}");
}

#[test]
fn numbers_read_as_integers_of_any_size_and_floats() {
    assert_eq!(parsed("a = [1_000, +7, -0, 0xDEAD_beef, 0o755, 0b101]"), "{\"a\" [1_000 7 0 3_735_928_559 493 5]}");
    assert_eq!(
        parsed("a = 123_456_789_012_345_678_901_234_567_890"),
        "{\"a\" 123_456_789_012_345_678_901_234_567_890}"
    );
    assert_eq!(parsed("a = [1.5, -2e3, 6.25E-1, 1_0.0_1, -0.0, +0.0]"), "{\"a\" [1.5 -2_000.0 0.625 10.01 0.0 0.0]}");
    for text in ["inf", "+inf", "-nan", "1e999"] {
        assert_eq!(parsed(&format!("a = {text}")), format!("2:1: float out of range: {text}"), "{text}");
    }
    assert_eq!(kind("(toml:parse \"a = nan\")"), ":arithmetic");
    for text in ["01", "1__0", "_1", "1_", "+0x1", "0X1", "1.", ".5", "1e", "1.e2", "0b2"] {
        assert!(parsed(&format!("a = {text}")).starts_with("2:1: not valid TOML at line 1, column "), "{text}");
    }
}

#[test]
fn strings_read_with_every_escape_and_both_quotings() {
    assert_eq!(
        toml(&format!(
            "(= (get (toml:parse {}) \"a\") {})",
            literal("a = \"\\b\\t\\n\\f\\r\\e\\\"\\\\\\x41\\u00e9\\U0001F600\""),
            literal("\u{8}\t\n\u{c}\r\u{1b}\"\\Aé😀")
        )),
        "true"
    );
    assert_eq!(parsed("a = 'C:\\path'"), "{\"a\" \"C:\\\\path\"}");
    assert_eq!(parsed("a = \"\"\"\nline\\\n    two\"\"\"\"\"\n"), "{\"a\" \"linetwo\\\"\\\"\"}");
    assert_eq!(parsed("a = '''\r\nraw\\n\r\nx'''"), "{\"a\" \"raw\\\\n\nx\"}");
    for text in ["a = \"\\q\"", "a = \"\\ud800\"", "a = \"\\U00110000\"", "a = \"\"\"x\"\"\"\"\"\"", "a = 'x\ny'"] {
        assert!(parsed(text).starts_with("2:1: not valid TOML at line 1"), "{text:?}");
    }
}

#[test]
fn dates_and_times_read_as_the_records_of_ashly_time() {
    assert_eq!(parsed("a = 1979-05-27T07:32:00-08:00"), "{\"a\" #[time:instant :ns 296_667_120_000_000_000]}");
    assert_eq!(
        toml("(= (get (toml:parse \"a = 1979-05-27 15:32:00.5z\") \"a\") (time:parse \"1979-05-27T15:32:00.5Z\"))"),
        "true"
    );
    assert_eq!(
        parsed("a = 1979-05-27"),
        "{\"a\" #[time:civil :year 1_979 :month 5 :day 27 :hour () :minute () :second () :ns ()]}"
    );
    assert_eq!(
        parsed("a = 07:32"),
        "{\"a\" #[time:civil :year () :month () :day () :hour 7 :minute 32 :second 0 :ns 0]}"
    );
    assert_eq!(
        parsed("a = 1979-05-27T07:32:60.123456789999"),
        "{\"a\" #[time:civil :year 1_979 :month 5 :day 27 :hour 7 :minute 32 :second 59 :ns 123_456_789]}"
    );
    assert_eq!(parsed("a = [2000-02-29, 2024-02-29]").matches("civil").count(), 2);
    let alike = parsed("a = [1979-05-27, \"1979-05-27\"]\nb = { c = \"07:32\", d = 07:32 }");
    assert_eq!((alike.matches("civil").count(), alike.matches("\"1979-05-27\"").count()), (2, 1), "{alike}");
    assert!(alike.contains("\"c\" \"07:32\""), "{alike}");
    for text in ["1900-02-29", "2026-13-01", "2026-04-31", "24:00:00", "07:60", "1979-05-27T07:32+24:00", "07:32Z"] {
        assert!(parsed(&format!("a = {text}")).starts_with("2:1: not valid TOML at line 1"), "{text}");
    }
}

#[test]
fn parse_refuses_what_toml_forbids_naming_the_line_and_column() {
    for (text, line, column) in [
        ("a = 1\na = 2", 2, 1),
        ("[a]\n[a]", 2, 1),
        ("a = {}\n[a]", 2, 1),
        ("a = [1]\n[[a]]", 2, 1),
        ("[a]\nb.c = 1\n[a.b]", 3, 1),
        ("[a.b.c]\n[a]\nb.c.d = 1", 3, 1),
        ("a = {b = 1}\na.c = 2", 2, 1),
        ("a = 1 b = 2", 1, 7),
        ("a = \"x\u{0}\"", 1, 7),
        ("# x\u{7f}", 1, 4),
        ("\u{feff}a = 1", 1, 1),
        ("a = 1\rb = 2", 1, 6),
        ("[ [a]]", 1, 3),
        ("a =", 1, 4),
    ] {
        assert_eq!(parsed(text), format!("2:1: not valid TOML at line {line}, column {column}"), "{text:?}");
    }
    assert_eq!(toml("(toml:parse (vector :uint8 97 61 34 255 34))"), "2:1: not valid TOML at line 1, column 4");
    assert_eq!(kind("(toml:parse \"a = 1\\na = 2\")"), ":value");
    assert_eq!(toml("(toml:parse 3)"), "2:1: not of type :string or (vector :uint8): 3");
    assert_eq!(kind("(toml:parse 3)"), ":type");
}

#[test]
fn deep_nesting_reads_and_writes_without_running_out_of_stack() {
    let depth = 100_000;
    let arrays = format!("a = {}{}", "[".repeat(depth), "]".repeat(depth));
    let inline = format!("a = {}1{}", "{a=".repeat(depth), "}".repeat(depth));
    let dotted = format!("{}a = 1", "a.".repeat(depth));
    for text in [arrays, inline, dotted] {
        let shown = toml(&format!("(length (toml:string (toml:parse {})))", literal(&text)));
        assert!(shown.replace('_', "").parse::<u64>().is_ok(), "{shown}");
    }
}

#[test]
fn string_writes_plain_entries_then_sections() {
    assert_eq!(
        written(
            "{\"a\" 1 \"b\" {\"c\" \"x\" \"d\" {}} \"e\" [{\"f\" 1} {\"g\" {\"h\" 2}}] \"k\" (list 1 \"two\" [3.5]) \"q w\" true}"
        ),
        "a = 1\nk = [1, \"two\", [3.5]]\n\"q w\" = true\n\n[b]\nc = \"x\"\n\n[b.d]\n\n[[e]]\nf = 1\n\n[[e]]\n\n[e.g]\nh = 2\n"
    );
    assert_eq!(written("{a {b {c 1}}}"), "[a.b]\nc = 1\n");
    assert_eq!(written("{}"), "");
    assert_eq!(written("{a []}"), "a = []\n");
    assert_eq!(written("{a [{b 1} 2] c {}}"), "a = [{ b = 1 }, 2]\n\n[c]\n");
    assert_eq!(written("{a (list {b {c 1}})}"), "[[a]]\n\n[a.b]\nc = 1\n");
    assert_eq!(written("{a [{} {x {y #{1 2}}}]}"), "[[a]]\n\n[[a]]\n\n[a.x]\ny = [1, 2]\n");
    assert_eq!(
        written("{:name 'elf \"x-1_Y\" (vector :uint8 1 2) \"é\" 1.0f}"),
        "name = \"elf\"\nx-1_Y = [1, 2]\n\"é\" = 1.0\n"
    );
}

#[test]
fn string_escapes_quotes_backslashes_and_control_characters() {
    assert_eq!(
        written(&format!("{{\"a\" {}}}", literal("\"\\\u{8}\t\n\u{c}\r\u{1b}\u{7f}é"))),
        "a = \"\\\"\\\\\\b\\t\\n\\f\\r\\u001b\\u007fé\"\n"
    );
    assert_eq!(written(&format!("{{{} 1}}", literal("a.b"))), "\"a.b\" = 1\n");
}

#[test]
fn string_writes_instants_in_utc_and_civil_readings_as_they_are() {
    assert_eq!(written("{t (time:instant 1_500_000_000)}"), "t = 1970-01-01T00:00:01.5Z\n");
    assert_eq!(
        written("{d (time:civil :year 2026 :month 12 :day 7) h (time:civil :hour 7 :minute 3)}"),
        "d = 2026-12-07\nh = 07:03:00\n"
    );
    assert_eq!(
        written("{l (vector :any (time:civil :year 1 :month 1 :day 1 :hour 0 :minute 0))}"),
        "l = [0001-01-01T00:00:00]\n"
    );
    assert_eq!(
        written("{d (time:civil :year 10_000 :month 1 :day 1)}"),
        "2:1: not a TOML date: #[time:civil :year 10_000 :month 1 :day 1 :hour () :minute () :second () :ns ()]"
    );
    assert_eq!(kind("(toml:string {d (time:civil :year -1 :month 1 :day 1)})"), ":value");
}

#[test]
fn string_refuses_what_toml_cannot_hold() {
    assert_eq!(written("{a ()}"), "2:1: not a TOML value: ()");
    assert_eq!(written("{a (list 1 ())}"), "2:1: not a TOML value: ()");
    assert_eq!(written("{a 'car}"), "a = \"car\"\n");
    assert_eq!(written("{a (fn list)}"), "2:1: not a TOML value: #[function list]");
    assert_eq!(written("{1 2}"), "2:1: not a TOML key: 1");
    assert_eq!(written("{a 1 \"a\" 2}"), "2:1: a key given twice: \"a\"");
    assert_eq!(written("[1]"), "2:1: not of type :table: [1]");
    assert_eq!(kind("(toml:string {a ()})"), ":type");
    assert_eq!(kind("(toml:string {1 2})"), ":type");
    assert_eq!(kind("(toml:string 1)"), ":type");
    assert_eq!(kind("(toml:string {a 1 \"a\" 2})"), ":value");
}

#[test]
fn what_string_writes_parse_reads_back() {
    let value = "{\"title\" \"x\" \"n\" [1 -2 3.25] \"owner\" {\"dob\" (time:instant 296_667_120_000_000_000) \"day\" (time:civil :year 2026 :month 1 :day 2)} \"aot\" [{\"a\" {\"b\" [{\"c\" 1}]}} {}] \"in\" [{\"x\" [] \"y\" {}}] \"s\" \"a\\nb\\\"c\"}";
    assert_eq!(toml(&format!("(let ((v {value})) (= (toml:parse (toml:string v)) v))")), "true");
    assert_eq!(toml("(toml:parse (toml:string {a (list 1 2) b #{3} c 'd}))"), "{\"a\" [1 2] \"b\" [3] \"c\" \"d\"}");
}
