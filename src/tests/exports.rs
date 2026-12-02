use super::{interpreter, shown};
use crate::{ErrorKind, HostValue, Interpreter, Signatures};

const DICE: &str = "(export roll public twice limit die shapes)
(const limit 20)
(const secret 7)
(record die (sides))
(type-group shapes die)
(fn helper (x) (+ x 1))
(fn roll (sides) (helper sides))
(macro twice (form) `(list (helper ,form) #secret))
(macro public () `(fn () (#helper 1)))
(macro hush () 0)
(fn names () (map '#helper '(1 2)))";

fn dice() -> Interpreter {
    let mut interpreter = interpreter();
    interpreter.load_module("lib/dice", DICE).expect("the module loads");
    interpreter
}

fn loaded(interpreter: &mut Interpreter, text: &str) -> String {
    shown(interpreter.load_module("main", text))
}

#[test]
fn another_module_reaches_what_a_module_exports_and_nothing_else() {
    let mut interpreter = dice();
    let reached = "(list (#lib/dice/roll 1) #lib/dice/limit (#lib/dice/die :sides 6) (type? (#lib/dice/die :sides 1) '#lib/dice/shapes))";
    assert_eq!(loaded(&mut interpreter, reached), "(2 20 #[lib/dice/die :sides 6] true)");
    assert_eq!(loaded(&mut interpreter, "(#lib/dice/helper 1)"), "main.ash:1:1: private: #lib/dice/helper");
    assert_eq!(loaded(&mut interpreter, "#lib/dice/secret"), "main.ash:1:1: private: #lib/dice/secret");
    assert_eq!(loaded(&mut interpreter, "(#lib/dice/names)"), "main.ash:1:1: private: #lib/dice/names");
    assert_eq!(loaded(&mut interpreter, "(#lib/dice/nothing)"), "main.ash:1:1: undefined function: #lib/dice/nothing");
    assert_eq!(shown(interpreter.load_module("lib/none", "(fn f () 1)")), "#lib/none/f");
    assert_eq!(loaded(&mut interpreter, "(#lib/none/f)"), "main.ash:1:1: private: #lib/none/f");
}

#[test]
fn a_record_type_is_exported_without_a_maker_named_apart() {
    let mut interpreter = interpreter();
    let monsters = "(export monster hire) (record (monster :maker spawn) name) (fn hire (name) (spawn :name name))";
    interpreter.load_module("lib/mon", monsters).unwrap();
    let typed =
        "(let ((m (#lib/mon/hire 'orc))) (list (type? m '#lib/mon/monster) (typecase m (#lib/mon/monster 'foe))))";
    assert_eq!(loaded(&mut interpreter, typed), "(true foe)");
    assert_eq!(loaded(&mut interpreter, "(#lib/mon/spawn :name 1)"), "main.ash:1:1: private: #lib/mon/spawn");
    assert_eq!(
        loaded(&mut interpreter, "(#lib/mon/monster :name 1)"),
        "main.ash:1:1: undefined function: #lib/mon/monster"
    );
}

#[test]
fn export_stands_at_top_level_naming_what_its_module_defines_once() {
    let mut interpreter = interpreter();
    for (text, error) in [
        ("(fn f () 1)\n(export f g)", "lib.ash:2:1: exported but not defined: g"),
        ("(fn f () 1) (export f) (export f)", "lib.ash:1:24: exported twice: f"),
        ("(export)", "lib.ash:1:1: malformed export"),
        ("(fn f () 1) (let () (export f))", "lib.ash:1:21: misplaced export"),
        ("(fn f () 1) (export #other/f)", "lib.ash:1:13: another module's name: #other/f"),
        ("(fn f () 1) (export 1)", "lib.ash:1:13: not a name: 1"),
    ] {
        assert_eq!(shown(interpreter.load_module("lib", text)), error, "{text}");
    }
    assert_eq!(shown(interpreter.load_module("lib", "(begin (export #f)) (fn f () 1)")), "#lib/f");
}

#[test]
fn a_private_name_written_in_another_modules_text_is_refused_quoted_or_not() {
    let mut interpreter = dice();
    for (text, error) in [
        ("'#lib/dice/helper", "main.ash:1:1: private: #lib/dice/helper"),
        ("`(a ,b #lib/dice/helper)", "main.ash:1:2: private: #lib/dice/helper"),
        ("{#lib/dice/helper 1}", "main.ash:1:1: private: #lib/dice/helper"),
        ("(case 1 (#lib/dice/secret 1) (1 2))", "main.ash:1:9: private: #lib/dice/secret"),
        ("(fn f ()\n  '(1 (2 #lib/dice/helper)))", "main.ash:2:7: private: #lib/dice/helper"),
    ] {
        assert_eq!(loaded(&mut interpreter, text), error, "{text}");
    }
}

#[test]
fn symbol_refuses_to_make_another_modules_private_name() {
    let mut interpreter = dice();
    let made = "(symbol \"#lib/dice/helper\")";
    assert_eq!(loaded(&mut interpreter, made), "main.ash:1:1: private: #lib/dice/helper");
    assert_eq!(
        loaded(&mut interpreter, "(call 'symbol \"#lib/dice/helper\")"),
        "main.ash:1:1: private: #lib/dice/helper"
    );
    assert_eq!(loaded(&mut interpreter, "(symbol \"#lib/dice/roll\")"), "#lib/dice/roll");
    assert_eq!(shown(interpreter.load_module("lib/dice", &format!("{DICE}\n(fn own () {made})"))), "#lib/dice/own");
}

#[test]
fn a_public_macros_expansion_uses_its_modules_private_names_where_it_is_used() {
    let mut interpreter = dice();
    assert_eq!(loaded(&mut interpreter, "(list (#lib/dice/twice 5) (call (#lib/dice/public)))"), "((6 7) 2)");
}

#[test]
fn a_private_name_taken_from_an_expansion_reaches_nothing() {
    let mut interpreter = dice();
    let taken = "(first (nth (expand '(#lib/dice/public)) 2))";
    assert_eq!(loaded(&mut interpreter, &format!("(list {taken} (= {taken} {taken}))")), "(#lib/dice/helper true)");
    assert_eq!(loaded(&mut interpreter, &format!("(call {taken} 1)")), "main.ash:1:1: private: #lib/dice/helper");
    assert_eq!(loaded(&mut interpreter, &format!("(map {taken} '(1))")), "main.ash:1:1: private: #lib/dice/helper");
    let spliced = format!("(macro steal () (list {taken} 1))\n(steal)");
    assert_eq!(loaded(&mut interpreter, &spliced), "main.ash:2:1: private: #lib/dice/helper");
}

#[test]
fn a_module_calls_its_own_private_names_by_symbol() {
    let mut interpreter = dice();
    let names = "(export names) (fn names () (map '#helper '(1 2)))";
    interpreter.load_module("lib/other", &format!("{names} (fn helper (x) (* x 10))")).unwrap();
    assert_eq!(loaded(&mut interpreter, "(#lib/other/names)"), "(10 20)");
}

#[test]
fn a_library_macro_expands_forms_its_user_wrote_with_the_users_private_macros() {
    let mut interpreter = interpreter();
    interpreter.load_module("lib/walk", "(export single) (macro single (form) `',(expand form))").unwrap();
    let text = "(macro tag (x) `(list 'main ,x))\n(#lib/walk/single (tag 1))";
    assert_eq!(loaded(&mut interpreter, text), "(list 'main 1)");
}

#[test]
fn a_name_of_a_module_still_loading_is_checked_when_it_finishes() {
    let mut interpreter = Interpreter::new("src/tests/files", 100);
    let both = interpreter.load_module("main", "(require ping) (list (#ping/ping 3) (#pong/pong 3))");
    assert_eq!(shown(both), "(pong ping)");
    let early = interpreter.load_module("early", "(fn uses ()\n  (#hidden/hidden))\n(require hidden)");
    assert_eq!(shown(early), "src/tests/files/early.ash:2:3: private: #hidden/hidden");
}

#[test]
fn a_load_decides_its_modules_exports_when_it_finishes() {
    let mut interpreter = dice();
    interpreter.load_module("main", "(fn rolled () (#lib/dice/roll 1)) (export rolled)").unwrap();
    assert_eq!(
        shown(interpreter.load_module("lib/dice", "(export roll) (fn roll (x) x) (first ())")),
        "lib/dice.ash:1:31: first of ()"
    );
    assert_eq!(shown(interpreter.load("#lib/dice/limit")), "20");
    interpreter.load_module("lib/dice", "(fn roll (x) x)").unwrap();
    assert_eq!(shown(interpreter.load("(#lib/dice/roll 1)")), "1:1: private: #lib/dice/roll");
    assert_eq!(shown(interpreter.load("(#main/rolled)")), "1");
}

#[test]
fn the_prompt_inside_a_module_writes_as_that_module() {
    let mut interpreter = dice();
    interpreter.load_repl();
    interpreter.switch_module("lib/dice").unwrap();
    assert_eq!(shown(interpreter.load_entry("(list (helper 1) secret (#lib/dice/helper 2))")), "(2 7 3)");
    assert_eq!(shown(interpreter.load_entry("(export helper)")), "true");
    interpreter.switch_module("user").unwrap();
    assert_eq!(shown(interpreter.load_entry("(#lib/dice/helper 1)")), "2");
}

#[test]
fn a_host_reaches_exported_names_alone() {
    let mut interpreter = dice();
    assert_eq!(shown(interpreter.call("#lib/dice/roll", &[HostValue::from(1)])), "2");
    let error = interpreter.call("#lib/dice/helper", &[HostValue::from(1)]).unwrap_err();
    assert_eq!((error.kind(), error.message()), (ErrorKind::Undefined, "private: #lib/dice/helper".to_owned()));
}

#[test]
fn the_editor_reads_a_files_text_as_its_module_writes_it() {
    let mut interpreter = dice();
    interpreter.load_module("main", "1").unwrap();
    let private = |result: Result<String, crate::Error>| result.map_err(|error| error.message());
    let signatures = |interpreter: &mut Interpreter, module: &str, name: &str| {
        private(interpreter.signatures(module, name).map(|signatures| match signatures {
            Signatures::Defined(shapes) => shapes.join(" "),
            other => format!("{other:?}"),
        }))
    };
    let refused = Err("private: #lib/dice/helper".to_owned());
    assert_eq!(signatures(&mut interpreter, "main", "#lib/dice/helper"), refused);
    assert_eq!(signatures(&mut interpreter, "main", "#lib/dice/roll"), Ok("(roll sides)".to_owned()));
    assert_eq!(signatures(&mut interpreter, "lib/dice", "helper"), Ok("(helper x)".to_owned()));
    let found = interpreter.definitions("main", "#lib/dice/helper").map(|found| format!("{found:?}"));
    assert_eq!(private(found), refused);
    let hushed = Err("private: #lib/dice/hush".to_owned());
    assert_eq!(private(interpreter.is_macro_call("main", "(#lib/dice/hush)").map(|called| called.to_string())), hushed);
    assert_eq!(private(interpreter.expand_in("main", "(#lib/dice/hush)")), hushed);
    assert_eq!(private(interpreter.expand_in("lib/dice", "(hush)")), Ok("0".to_owned()));
}

#[test]
fn completion_offers_another_modules_exported_names_alone() {
    let interpreter = dice();
    let names = interpreter.completions("user").unwrap();
    let offered = |name: &str| names.iter().any(|(offered, _)| offered == name);
    assert!(offered("#lib/dice/roll") && offered("#lib/dice/limit"));
    assert!(!offered("#lib/dice/helper") && !offered("#lib/dice/secret"));
    let own = interpreter.completions("lib/dice").unwrap();
    assert!(own.iter().any(|(name, _)| name == "helper"));
}

#[test]
fn cores_text_exports_every_operator_it_defines() {
    let interpreter = interpreter();
    let core = interpreter.modules.iter().find(|known| &*known.name == "/").expect("core is a module");
    assert!(!core.operators.is_empty());
    for name in &core.operators {
        assert!(core.exports.contains(name), "core defines {} without exporting it", name.name());
    }
}

#[test]
fn a_standard_modules_text_keeps_what_it_does_not_export() {
    assert_eq!(
        shown(interpreter().load("(require /random) (#/random/make-state 1)")),
        "1:19: private: #/random/make-state"
    );
    assert_eq!(shown(interpreter().load("(require /os) (int? (#/os/time))")), "true");
}
