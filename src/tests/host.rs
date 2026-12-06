use super::{packages, shown};
use crate::{Interpreter, Origin, Signatures, core_text};

const FOO: &str = "pkg/user1/foo";

fn rooted(entries: &[&str]) -> Interpreter {
    let mut interpreter = packages();
    for entry in entries {
        interpreter.load_entry(entry).expect("the entry loads");
    }
    interpreter
}

fn found(interpreter: &mut Interpreter, module: &str, name: &str) -> Vec<String> {
    let origins = interpreter.definitions(module, name).map_err(|error| error.message());
    let shown = |origin: &Origin| match origin {
        Origin::File { path, line, column } => format!("{path}:{line}:{column}"),
        Origin::Prompt { module, line, column } => format!("prompt {module} {line}:{column}"),
        Origin::Core { module, line, column } => format!("core {module} {line}:{column}"),
        Origin::Rust => "rust".to_owned(),
    };
    origins.map_or_else(|error| vec![error], |origins| origins.iter().map(shown).collect())
}

#[test]
fn a_type_an_earlier_form_defined_is_known_to_a_form_loaded_at_a_place() {
    let mut interpreter = rooted(&["(require (pkg user1/foo))"]);
    interpreter.load_at(FOO, 9, 1, "(record bar)").expect("the record is defined");
    assert_eq!(shown(interpreter.load_at(FOO, 10, 1, "(type-group group bar)")), "group");
}

#[test]
fn a_records_type_and_maker_are_found_where_it_defines_them() {
    let mut interpreter = rooted(&["(require (pkg user1/foo))"]);
    interpreter.load_at(FOO, 9, 1, "(record (monster :maker spawn) name)").expect("the record is defined");
    assert_eq!(found(&mut interpreter, FOO, "monster"), ["src/tests/files/user1/foo.ash:9:1"]);
    assert_eq!(found(&mut interpreter, FOO, "spawn"), ["src/tests/files/user1/foo.ash:9:1"]);
    let Ok(Signatures::Defined(shapes)) = interpreter.signatures(FOO, "spawn") else { panic!("spawn has a shape") };
    assert_eq!(shapes, ["(spawn :name name)"]);
}

#[test]
fn a_form_loaded_at_a_place_is_placed_in_its_modules_file() {
    let mut interpreter = rooted(&["(require (pkg user1/foo))"]);
    assert_eq!(
        shown(interpreter.load_at(FOO, 7, 3, "(list (same 1 1)\n  (first ()))")),
        "src/tests/files/user1/foo.ash:8:3: first of ()"
    );
    assert_eq!(shown(interpreter.load_at(FOO, 9, 1, "(fn twice (x) (* x 2))")), "twice");
    assert_eq!(found(&mut interpreter, FOO, "twice"), ["src/tests/files/user1/foo.ash:9:1"]);
}

#[test]
fn completions_are_a_modules_own_names_and_others_by_the_names_its_requires_gave() {
    let interpreter = rooted(&[
        "(require (pkg user1/foo) :as foo)",
        "(in-module 'foo)",
        "(require calls)",
        "(record dot) (export dot)",
    ]);
    let picked = |module: &str| -> Vec<String> {
        let names = interpreter.completions(module).unwrap_or_default();
        let picked =
            names.iter().filter(|(name, _)| name.ends_with("same") || name.ends_with("ready") || name.ends_with("dot"));
        picked.map(|(name, kind)| format!("{name} {kind}")).collect()
    };
    assert_eq!(picked(FOO), ["calls:ready fn", "dot record", "same fn"]);
    assert_eq!(picked("user"), ["foo:dot record", "foo:same fn"]);
    assert_eq!(
        interpreter.completions("pkg/user9/none").map_err(|error| error.message()).err().as_deref(),
        Some("not loaded: pkg/user9/none")
    );
}

#[test]
fn completions_hold_a_required_builtin_modules_built_ins_by_its_names() {
    let interpreter = rooted(&["(require (ashly math) :as m)"]);
    let names = interpreter.completions("user").unwrap_or_default();
    let sines = names.iter().filter(|(name, _)| name.ends_with(":sin")).map(|(name, kind)| format!("{name} {kind}"));
    assert_eq!(sines.collect::<Vec<_>>(), ["m:sin fn"]);
    assert!(names.contains(&("m:pi".to_owned(), "constant")));
    assert!(rooted(&[]).completions("user").unwrap_or_default().iter().all(|(name, _)| !name.ends_with(":sin")));
}

#[test]
fn a_form_loaded_at_a_place_begins_its_module() {
    let mut interpreter = rooted(&[]);
    let scratch = interpreter.module_of("src/tests/files/scratch.ash");
    let loaded = interpreter.load_at(&scratch, 1, 1, "(require user1/foo :as foo) (foo:same 1 1)");
    assert_eq!(shown(loaded), "true");
    assert!(interpreter.switch_module(&scratch).is_ok());
    assert_eq!(shown(interpreter.load_entry("(foo:same 1 2)")), "false");
}

#[test]
fn definitions_are_found_as_the_module_reads_the_name() {
    let mut interpreter = rooted(&["(require (pkg user1/foo) :as foo)", "(fn g () 1)"]);
    assert_eq!(found(&mut interpreter, FOO, "same"), ["src/tests/files/user1/foo.ash:3:1"]);
    assert_eq!(found(&mut interpreter, FOO, "hits"), ["src/tests/files/user1/foo.ash:2:1"]);
    assert_eq!(found(&mut interpreter, "user", "foo:hit"), ["src/tests/files/user1/foo.ash:5:1"]);
    assert_eq!(found(&mut interpreter, "user", "g"), ["prompt user 1:1"]);
    assert_eq!(found(&mut interpreter, "user", "nope"), Vec::<String>::new());
}

fn line_of(module: &str, start: &str) -> usize {
    let text = core_text(module).expect("the module is core's");
    text.lines().position(|line| line.starts_with(start)).expect("the definition is in the text") + 1
}

#[test]
fn a_core_name_written_in_rust_is_found_as_rust() {
    let mut interpreter = rooted(&[]);
    for name in ["first", "float64-max", "+"] {
        assert_eq!(found(&mut interpreter, "user", name), ["rust"], "{name}");
    }
    assert_eq!(found(&mut interpreter, FOO, "same"), ["not loaded: pkg/user1/foo"]);
    interpreter.load_entry("(require (ashly math))").expect("the entry loads");
    assert_eq!(found(&mut interpreter, "user", "math:sin"), ["rust"]);
    assert_eq!(found(&mut interpreter, "user", "math:pi"), ["rust"]);
}

#[test]
fn a_core_name_written_in_ashly_is_found_in_its_text() {
    let mut interpreter = rooted(&["(require (ashly os))"]);
    let (map, and) = (line_of("ashly", "(fn map "), line_of("ashly", "(macro and "));
    assert_eq!(found(&mut interpreter, "user", "map"), [format!("core ashly {map}:1")]);
    assert_eq!(found(&mut interpreter, "ashly", "and"), [format!("core ashly {and}:1")]);
    assert_eq!(
        found(&mut interpreter, "user", "os:urandom"),
        [format!("core ashly/os {}:1", line_of("ashly/os", "(fn urandom "))]
    );
}

#[test]
fn every_method_of_a_function_is_a_definition() {
    let mut interpreter =
        rooted(&["(method hit ([x :int]) 1)\n(method hit ([x :string]) 2)", "(method hit ([x :int]) 3)"]);
    assert_eq!(found(&mut interpreter, "user", "hit"), ["prompt user 2:1", "prompt user 1:1"]);
    interpreter.load_entry("(fn hit (x) x)").expect("the entry loads");
    assert_eq!(found(&mut interpreter, "user", "hit"), ["prompt user 1:1"]);
}

#[test]
fn a_macro_call_is_told_as_the_module_reads_it() {
    let mut interpreter = rooted(&["(require (pkg user1/foo) :as foo)"]);
    assert_eq!(interpreter.is_macro_call(FOO, "(hit)").ok(), Some(true));
    assert_eq!(interpreter.is_macro_call("user", "(foo:hit)").ok(), Some(true));
    assert_eq!(interpreter.is_macro_call("user", "(and 1 2)").ok(), Some(true));
    assert_eq!(interpreter.is_macro_call("user", "(hit)").ok(), Some(false));
    assert_eq!(interpreter.is_macro_call("user", "(if 1 2 3)").ok(), Some(false));
}

#[test]
fn a_modules_own_macro_of_a_forms_name_is_a_macro_call_and_reader_syntax_never_is() {
    let mut interpreter = rooted(&["(shadow (quote) :as base) (macro quote (x) 9)"]);
    assert_eq!(interpreter.is_macro_call("user", "(quote x)").ok(), Some(true));
    assert_eq!(interpreter.is_macro_call("user", "'x").ok(), Some(false));
}

fn expanded(interpreter: &mut Interpreter, module: &str, text: &str) -> String {
    interpreter.expand_in(module, text).unwrap_or_else(|error| error.to_string())
}

#[test]
fn an_expansion_prints_its_symbols_as_the_module_names_them() {
    let mut interpreter = rooted(&["(require (pkg user1/calls))"]);
    assert_eq!(expanded(&mut interpreter, "user", "(and a b)"), "(if a b false)");
    assert_eq!(expanded(&mut interpreter, "user", "(calls:use 1)"), "(calls:helper 1)");
    assert_eq!(expanded(&mut interpreter, "user", "(calls:wrap 1)"), "(list 'calls:wrapped 1)");
    assert_eq!(expanded(&mut interpreter, "pkg/user1/calls", "(use 1)"), "(helper 1)");
    assert_eq!(expanded(&mut interpreter, "user", "(same 1)"), "(same 1)");
    interpreter.load_entry("(shadow (if) :as base) (fn if (a b c) a)").expect("the entry loads");
    assert_eq!(expanded(&mut interpreter, "user", "(and a b)"), "(base:if a b false)");
}

fn shapes(interpreter: &mut Interpreter, module: &str, name: &str) -> String {
    match interpreter.signatures(module, name) {
        Ok(Signatures::Defined(shapes)) => shapes.join(" | "),
        Ok(Signatures::Core) => "core".to_owned(),
        Ok(Signatures::Standard(name)) => format!("core {name}"),
        Err(error) => error.message(),
    }
}

#[test]
fn a_signature_is_the_name_and_parameters_as_written() {
    let mut interpreter = rooted(&[
        "(fn build (parts :separator \" \") parts)\n(macro twice (form) form)",
        "(record point x (y :default 0) (z :uint8))",
        "(method hit ([a :int] b) 1)\n(method hit ([a :string] b) 2)",
    ]);
    assert_eq!(shapes(&mut interpreter, "user", "build"), "(build parts :separator \" \")");
    assert_eq!(shapes(&mut interpreter, "user", "twice"), "(twice form)");
    assert_eq!(shapes(&mut interpreter, "user", "point"), "(point :x x :y 0 :z z)");
    assert_eq!(shapes(&mut interpreter, "user", "hit"), "(hit [a :int] b) | (hit [a :string] b)");
}

#[test]
fn a_signature_is_read_as_the_module_reads_the_name() {
    let mut interpreter = rooted(&[
        "(require (pkg user1/foo) :as foo)",
        "(shadow (list) :as base) (fn list (x) x)",
        "(require (ashly bits) :as b) (require (ashly math))",
    ]);
    assert_eq!(shapes(&mut interpreter, "user", "foo:same"), "(same x y)");
    assert_eq!(shapes(&mut interpreter, "user", "b:and"), "core ashly/bits:and");
    assert_eq!(shapes(&mut interpreter, "user", "math:sin"), "core ashly/math:sin");
    assert_eq!(shapes(&mut interpreter, "user", "os:urandom"), "no module os: os:urandom");
    assert_eq!(shapes(&mut interpreter, "user", "list"), "(list x)");
    assert_eq!(shapes(&mut interpreter, "user", "map"), "core");
    assert_eq!(shapes(&mut interpreter, "user", "if"), "core");
    assert_eq!(shapes(&mut interpreter, "user", "nope"), "");
}

#[test]
fn a_form_loaded_at_the_last_place_stays_there() {
    let mut interpreter = packages();
    let last = u32::MAX;
    assert_eq!(
        shown(interpreter.load_at(FOO, 1, last, "(first ())")),
        format!("src/tests/files/user1/foo.ash:1:{last}: first of ()")
    );
    assert_eq!(
        shown(interpreter.load_at(FOO, last, 1, "\n\n(first ())")),
        format!("src/tests/files/user1/foo.ash:{last}:1: first of ()")
    );
}

#[test]
fn core_names_are_those_core_exports_and_its_forms_less_what_the_module_shadows() {
    let mut interpreter = rooted(&["(require (pkg user1/foo))"]);
    let names = interpreter.core_names("user").expect("user is entered");
    for name in ["if", "fn", "map", "assert", "int8-max", "in-module", "+"] {
        assert!(names.iter().any(|named| named == name), "{name}");
    }
    let hidden =
        |named: &String| named.starts_with('%') || named.contains(':') || ["_", "..."].contains(&named.as_str());
    assert!(!names.iter().any(hidden), "{names:?}");
    interpreter.load_entry("(shadow (length) :as base)").expect("user shadows length");
    let names = interpreter.core_names("user").expect("user is entered");
    assert!(!names.iter().any(|named| named == "length") && names.iter().any(|named| named == "first"));
}

fn recorded(interpreter: &mut Interpreter, text: &str) -> Vec<String> {
    interpreter.load_entry(text).ok();
    let entered = interpreter.take_entered();
    let shown = |entered: &crate::Entered| {
        let ((line, column), (last, end)) = (entered.start, entered.end);
        let place = format!("{line}:{column}-{last}:{end}");
        format!("{place} {} {}", entered.module, entered.defined.join(", "))
    };
    entered.iter().map(shown).collect()
}

#[test]
fn each_top_level_form_of_an_entry_is_recorded_with_its_place_its_module_and_what_it_defined() {
    let mut interpreter = rooted(&[]);
    interpreter.record_entries();
    for (text, wanted) in [
        ("(fn f () 1) (+ 1 2)\n(const a 1)", &["1:1-1:12 user fn f", "1:13-1:20 user ", "2:1-2:12 user const a"][..]),
        ("(begin (fn g () 1)\n (macro m () 1))", &["1:1-2:17 user fn g, fn m"]),
        ("(fn h () 1) (first ()) (fn i () 2)", &["1:1-1:12 user fn h"]),
        ("(require (pkg user1/foo) :as foo)", &["1:1-1:34 user require foo"]),
        ("(in-module 'foo) (fn k () 1)", &["1:1-1:17 user ", "1:18-1:29 pkg/user1/foo fn k"]),
        ("(in-module)", &["1:1-1:12 pkg/user1/foo "]),
        (
            "(method area ([s :int]) s) (method area ([s :float64]) s)",
            &["1:1-1:27 user method area int", "1:28-1:58 user method area float64"],
        ),
        (
            "(record point x y) (type-group shape point) (test t 1)",
            &["1:1-1:19 user fn point", "1:20-1:44 user group shape", "1:45-1:55 user fn t"],
        ),
        ("(let ((n 0)) (fn counter () n)) 'x", &["1:1-1:32 user fn counter", "1:33-1:35 user "]),
        ("(shadow (length) :as base)", &["1:1-1:27 user shadow base"]),
    ] {
        assert_eq!(recorded(&mut interpreter, text), wanted, "{text}");
    }
    interpreter.load_at("user", 4, 3, "(fn late () 1)").expect("the form loads");
    let entered = interpreter.take_entered();
    assert_eq!((entered[0].start, entered[0].defined.clone()), ((4, 3), vec!["fn late".to_owned()]));
}
