use super::{DEPTH_LIMIT, shown};
use crate::{Interpreter, Origin, Signatures, core_text};

fn rooted(entries: &[&str]) -> Interpreter {
    let mut interpreter = Interpreter::new("src/tests/files", DEPTH_LIMIT);
    interpreter.load_repl();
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
    let mut interpreter = rooted(&["(require user1/foo)"]);
    interpreter.load_at("user1/foo", 9, 1, "(record bar)").expect("the record is defined");
    assert_eq!(shown(interpreter.load_at("user1/foo", 10, 1, "(type-group group bar)")), "#user1/foo/group");
}

#[test]
fn a_records_type_and_maker_are_found_where_it_defines_them() {
    let mut interpreter = rooted(&["(require user1/foo)"]);
    interpreter.load_at("user1/foo", 9, 1, "(record (monster :maker spawn) name)").expect("the record is defined");
    assert_eq!(found(&mut interpreter, "user1/foo", "monster"), ["src/tests/files/user1/foo.ash:9:1"]);
    assert_eq!(found(&mut interpreter, "user1/foo", "spawn"), ["src/tests/files/user1/foo.ash:9:1"]);
    let Ok(Signatures::Defined(shapes)) = interpreter.signatures("user1/foo", "spawn") else {
        panic!("spawn has a shape")
    };
    assert_eq!(shapes, ["(spawn :name name)"]);
}

#[test]
fn a_form_loaded_at_a_place_is_placed_in_its_modules_file() {
    let mut interpreter = rooted(&["(require user1/foo)"]);
    assert_eq!(
        shown(interpreter.load_at("user1/foo", 7, 3, "(list (same 1 1)\n  (first ()))")),
        "src/tests/files/user1/foo.ash:8:3: first of ()"
    );
    assert_eq!(shown(interpreter.load_at("user1/foo", 9, 1, "(fn twice (x) (* x 2))")), "#user1/foo/twice");
    assert_eq!(found(&mut interpreter, "user1/foo", "twice"), ["src/tests/files/user1/foo.ash:9:1"]);
}

#[test]
fn completions_are_a_modules_own_names_and_every_loaded_modules_by_its_names() {
    let interpreter = rooted(&[
        "(require user1/foo :as foo)",
        "(in-module user1/foo)",
        "(require ./calls :as calls)",
        "(record dot) (export dot)",
    ]);
    let picked = |module: &str| -> Vec<String> {
        let names = interpreter.completions(module).unwrap_or_default();
        let picked =
            names.iter().filter(|(name, _)| name.ends_with("same") || name.ends_with("ready") || name.ends_with("dot"));
        picked.map(|(name, kind)| format!("{name} {kind}")).collect()
    };
    let foo = ["#calls/ready fn", "#dot record", "#same fn", "#user1/calls/ready fn", "#user1/foo/dot record"];
    assert_eq!(picked("user1/foo"), [&foo[..], &["#user1/foo/same fn", "dot record", "same fn"]].concat());
    assert_eq!(
        picked("user"),
        ["#foo/dot record", "#foo/same fn", "#user1/calls/ready fn", "#user1/foo/dot record", "#user1/foo/same fn"]
    );
    assert_eq!(
        interpreter.completions("user9/none").map_err(|error| error.message()).err().as_deref(),
        Some("not loaded: user9/none")
    );
}

#[test]
fn completions_hold_a_loaded_standard_modules_built_ins_by_its_names() {
    let interpreter = rooted(&["(require /math :as m)"]);
    let names = interpreter.completions("user").unwrap_or_default();
    let sines = names.iter().filter(|(name, _)| name.ends_with("/sin")).map(|(name, kind)| format!("{name} {kind}"));
    assert_eq!(sines.collect::<Vec<_>>(), ["#/math/sin fn", "#m/sin fn"]);
    assert!(names.contains(&("#m/pi".to_owned(), "constant")));
    assert!(rooted(&[]).completions("user").unwrap_or_default().iter().all(|(name, _)| !name.ends_with("/sin")));
}

#[test]
fn a_form_loaded_at_a_place_begins_its_module() {
    let mut interpreter = rooted(&[]);
    assert_eq!(shown(interpreter.load_at("scratch", 1, 1, "(require user1/foo :as foo) (#foo/same 1 1)")), "true");
    assert!(interpreter.switch_module("scratch").is_ok());
    assert_eq!(shown(interpreter.load_entry("(#foo/same 1 2)")), "false");
}

#[test]
fn definitions_are_found_as_the_module_reads_the_name() {
    let mut interpreter = rooted(&["(require user1/foo :as foo)", "(fn g () 1)"]);
    assert_eq!(found(&mut interpreter, "user1/foo", "same"), ["src/tests/files/user1/foo.ash:3:1"]);
    assert_eq!(found(&mut interpreter, "user1/foo", "hits"), ["src/tests/files/user1/foo.ash:2:1"]);
    assert_eq!(found(&mut interpreter, "user", "#foo/hit"), ["src/tests/files/user1/foo.ash:5:1"]);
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
    for name in ["first", "float64-max", "#/first"] {
        assert_eq!(found(&mut interpreter, "user", name), ["rust"], "{name}");
    }
    assert_eq!(found(&mut interpreter, "user1/foo", "same"), ["not loaded: user1/foo"]);
    interpreter.load_entry("(require /math)").expect("the entry loads");
    assert_eq!(found(&mut interpreter, "user", "#/math/sin"), ["rust"]);
    assert_eq!(found(&mut interpreter, "user", "#/math/pi"), ["rust"]);
}

#[test]
fn a_core_name_written_in_ashly_is_found_in_its_text() {
    let mut interpreter = rooted(&["(require /os)"]);
    let (map, and) = (line_of("/", "(fn map "), line_of("/", "(macro and "));
    assert_eq!(found(&mut interpreter, "user", "map"), [format!("core / {map}:1")]);
    assert_eq!(found(&mut interpreter, "/", "and"), [format!("core / {and}:1")]);
    assert_eq!(
        found(&mut interpreter, "user", "#/os/urandom"),
        [format!("core /os {}:1", line_of("/os", "(fn urandom "))]
    );
}

#[test]
fn every_method_of_a_function_is_a_definition() {
    let mut interpreter =
        rooted(&["(method hit ([:int x]) 1)\n(method hit ([:string x]) 2)", "(method hit ([:int x]) 3)"]);
    assert_eq!(found(&mut interpreter, "user", "hit"), ["prompt user 2:1", "prompt user 1:1"]);
    interpreter.load_entry("(fn hit (x) x)").expect("the entry loads");
    assert_eq!(found(&mut interpreter, "user", "hit"), ["prompt user 1:1"]);
}

#[test]
fn a_macro_call_is_told_as_the_module_reads_it() {
    let mut interpreter = rooted(&["(require user1/foo :as foo)"]);
    assert_eq!(interpreter.is_macro_call("user1/foo", "(hit)").ok(), Some(true));
    assert_eq!(interpreter.is_macro_call("user", "(#foo/hit)").ok(), Some(true));
    assert_eq!(interpreter.is_macro_call("user", "(and 1 2)").ok(), Some(true));
    assert_eq!(interpreter.is_macro_call("user", "(hit)").ok(), Some(false));
    assert_eq!(interpreter.is_macro_call("user", "(if 1 2 3)").ok(), Some(false));
}

#[test]
fn a_files_own_macro_of_a_forms_name_is_a_macro_call_and_reader_syntax_never_is() {
    let mut interpreter = rooted(&["(macro quote (x) 9)"]);
    assert_eq!(interpreter.is_macro_call("user", "(quote x)").ok(), Some(true));
    assert_eq!(interpreter.is_macro_call("user", "'x").ok(), Some(false));
}

fn expanded(interpreter: &mut Interpreter, module: &str, text: &str) -> String {
    interpreter.expand_in(module, text).unwrap_or_else(|error| error.to_string())
}

#[test]
fn an_expansion_writes_a_templates_operators_as_the_module_would_not_read_them() {
    let mut interpreter = rooted(&["(require user1/calls :as calls)", "(fn list (x) x)"]);
    assert_eq!(expanded(&mut interpreter, "user", "(and a b)"), "(if a b false)");
    assert_eq!(expanded(&mut interpreter, "user", "(#calls/use 1)"), "(#user1/calls/helper 1)");
    assert_eq!(expanded(&mut interpreter, "user", "(#calls/wrap 1)"), "(#/list 'wrapped 1)");
    assert_eq!(expanded(&mut interpreter, "user1/calls", "(use 1)"), "(helper 1)");
    assert_eq!(expanded(&mut interpreter, "user", "(same 1)"), "(same 1)");
    interpreter.load_entry("(fn if (a b c) a)").expect("the entry loads");
    assert_eq!(expanded(&mut interpreter, "user", "(and a b)"), "(#/if a b false)");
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
        "(method hit ([:int a] b) 1)\n(method hit ([:string a] b) 2)",
    ]);
    assert_eq!(shapes(&mut interpreter, "user", "build"), "(build parts :separator \" \")");
    assert_eq!(shapes(&mut interpreter, "user", "twice"), "(twice form)");
    assert_eq!(shapes(&mut interpreter, "user", "point"), "(point :x x :y 0 :z z)");
    assert_eq!(shapes(&mut interpreter, "user", "hit"), "(hit [:int a] b) | (hit [:string a] b)");
}

#[test]
fn a_signature_is_read_as_the_module_reads_the_name() {
    let mut interpreter =
        rooted(&["(require user1/foo :as foo)", "(fn list (x) x)", "(require /bits :as b) (require /math)"]);
    assert_eq!(shapes(&mut interpreter, "user", "#foo/same"), "(same x y)");
    assert_eq!(shapes(&mut interpreter, "user", "#b/and"), "core #/bits/and");
    assert_eq!(shapes(&mut interpreter, "user", "#/math/sin"), "core #/math/sin");
    assert_eq!(shapes(&mut interpreter, "user", "#/os/urandom"), "");
    assert_eq!(shapes(&mut interpreter, "user", "list"), "(list x)");
    assert_eq!(shapes(&mut interpreter, "user", "map"), "core");
    assert_eq!(shapes(&mut interpreter, "user", "if"), "core");
    assert_eq!(shapes(&mut interpreter, "user", "nope"), "");
}
