use super::{in_files, interpreter, module, shown};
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
    module(&mut interpreter, "lib/dice", DICE).expect("the module loads");
    interpreter
}

fn loaded(interpreter: &mut Interpreter, text: &str) -> String {
    loaded_after(interpreter, "lib/dice", text)
}

fn loaded_after(interpreter: &mut Interpreter, required: &str, text: &str) -> String {
    in_files(&shown(module(interpreter, "main", &format!("(require {required})\n{text}"))))
}

fn load_module(interpreter: &mut Interpreter, name: &str, text: &str) -> String {
    in_files(&shown(module(interpreter, name, text)))
}

#[test]
fn another_module_reaches_what_a_module_exports_and_nothing_else() {
    let mut interpreter = dice();
    let reached = "(list (#dice/roll 1) #dice/limit (#dice/die :sides 6) (type? (#dice/die :sides 1) '#dice/shapes))";
    assert_eq!(loaded(&mut interpreter, reached), "(2 20 #[{lib/dice}/die :sides 6] true)");
    assert_eq!(loaded(&mut interpreter, "(#dice/helper 1)"), "main.ash:2:1: private: #{lib/dice}/helper");
    assert_eq!(loaded(&mut interpreter, "#dice/secret"), "main.ash:2:1: private: #{lib/dice}/secret");
    assert_eq!(loaded(&mut interpreter, "(#dice/names)"), "main.ash:2:1: private: #{lib/dice}/names");
    assert_eq!(loaded(&mut interpreter, "(#dice/nothing)"), "main.ash:2:1: undefined function: #{lib/dice}/nothing");
    assert_eq!(load_module(&mut interpreter, "lib/none", "(fn f () 1)"), "#{lib/none}/f");
    assert_eq!(loaded_after(&mut interpreter, "lib/none", "(#none/f)"), "main.ash:2:1: private: #{lib/none}/f");
}

#[test]
fn a_record_type_is_exported_without_a_maker_named_apart() {
    let mut interpreter = interpreter();
    let monsters = "(export monster hire) (record (monster :maker spawn) name) (fn hire (name) (spawn :name name))";
    module(&mut interpreter, "lib/mon", monsters).unwrap();
    let typed = "(let ((m (#mon/hire 'orc))) (list (type? m '#mon/monster) (typecase m (#mon/monster 'foe))))";
    assert_eq!(loaded_after(&mut interpreter, "lib/mon", typed), "(true foe)");
    assert_eq!(
        loaded_after(&mut interpreter, "lib/mon", "(#mon/spawn :name 1)"),
        "main.ash:2:1: private: #{lib/mon}/spawn"
    );
    assert_eq!(
        loaded_after(&mut interpreter, "lib/mon", "(#mon/monster :name 1)"),
        "main.ash:2:1: undefined function: #{lib/mon}/monster"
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
        assert_eq!(load_module(&mut interpreter, "lib", text), error, "{text}");
    }
    assert_eq!(load_module(&mut interpreter, "lib", "(begin (export #f)) (fn f () 1)"), "#{lib}/f");
}

#[test]
fn a_private_name_written_in_another_modules_text_is_refused_quoted_or_not() {
    let mut interpreter = dice();
    for (text, error) in [
        ("'#dice/helper", "main.ash:2:1: private: #{lib/dice}/helper"),
        ("`(a ,b #dice/helper)", "main.ash:2:2: private: #{lib/dice}/helper"),
        ("{#dice/helper 1}", "main.ash:2:1: private: #{lib/dice}/helper"),
        ("(case 1 (#dice/secret 1) (1 2))", "main.ash:2:9: private: #{lib/dice}/secret"),
        ("(fn f ()\n  '(1 (2 #dice/helper)))", "main.ash:3:7: private: #{lib/dice}/helper"),
    ] {
        assert_eq!(loaded(&mut interpreter, text), error, "{text}");
    }
}

#[test]
fn symbol_refuses_to_make_another_modules_private_name() {
    let mut interpreter = interpreter();
    interpreter.register("lib/dice", DICE).unwrap();
    let made = "(symbol \"#pkg/lib/dice/helper\")";
    assert_eq!(loaded_after(&mut interpreter, "(pkg lib/dice)", made), "main.ash:2:1: private: #pkg/lib/dice/helper");
    assert_eq!(
        loaded_after(&mut interpreter, "(pkg lib/dice)", "(call 'symbol \"#pkg/lib/dice/helper\")"),
        "main.ash:2:1: private: #pkg/lib/dice/helper"
    );
    assert_eq!(
        loaded_after(&mut interpreter, "(pkg lib/dice)", "(symbol \"#pkg/lib/dice/roll\")"),
        "#pkg/lib/dice/roll"
    );
    interpreter.register("lib/dice", &format!("{DICE}\n(fn own () {made})")).unwrap();
    assert_eq!(
        load_module(&mut interpreter, "other", &format!("(require (pkg lib/dice)) {made}")),
        "other.ash:1:26: private: #pkg/lib/dice/helper"
    );
}

#[test]
fn a_public_macros_expansion_uses_its_modules_private_names_where_it_is_used() {
    let mut interpreter = dice();
    assert_eq!(loaded(&mut interpreter, "(list (#dice/twice 5) (call (#dice/public)))"), "((6 7) 2)");
}

#[test]
fn a_private_name_taken_from_an_expansion_reaches_nothing() {
    let mut interpreter = dice();
    let taken = "(first (nth (expand '(#dice/public)) 2))";
    assert_eq!(loaded(&mut interpreter, &format!("(list {taken} (= {taken} {taken}))")), "(#{lib/dice}/helper true)");
    assert_eq!(loaded(&mut interpreter, &format!("(call {taken} 1)")), "main.ash:2:1: private: #{lib/dice}/helper");
    assert_eq!(loaded(&mut interpreter, &format!("(map {taken} '(1))")), "main.ash:2:1: private: #{lib/dice}/helper");
    let spliced = format!("(macro steal () (list {taken} 1))\n(steal)");
    assert_eq!(loaded(&mut interpreter, &spliced), "main.ash:3:1: private: #{lib/dice}/helper");
}

#[test]
fn a_module_calls_its_own_private_names_by_symbol() {
    let mut interpreter = dice();
    let names = "(export names) (fn names () (map '#helper '(1 2)))";
    module(&mut interpreter, "lib/other", &format!("{names} (fn helper (x) (* x 10))")).unwrap();
    assert_eq!(loaded_after(&mut interpreter, "lib/other", "(#other/names)"), "(10 20)");
}

#[test]
fn a_library_macro_expands_forms_its_user_wrote_with_the_users_private_macros() {
    let mut interpreter = interpreter();
    module(&mut interpreter, "lib/walk", "(export single) (macro single (form) `',(expand form))").unwrap();
    let text = "(macro tag (x) `(list 'main ,x))\n(#walk/single (tag 1))";
    assert_eq!(loaded_after(&mut interpreter, "lib/walk", text), "(list 'main 1)");
}

#[test]
fn a_private_name_is_refused_where_a_file_writes_it() {
    let mut interpreter = interpreter();
    let early = load_module(&mut interpreter, "early", "(require hidden)\n(fn uses ()\n  (#hidden/hidden))");
    assert_eq!(early, "early.ash:3:3: private: #{hidden}/hidden");
}

#[test]
fn a_load_decides_its_modules_exports_when_it_finishes() {
    let mut interpreter = dice();
    let main = "(require lib/dice) (fn rolled () (#dice/roll 1)) (fn limit () #dice/limit) (export rolled limit)";
    module(&mut interpreter, "keeper", main).unwrap();
    assert_eq!(
        load_module(&mut interpreter, "lib/dice", "(export roll) (fn roll (x) x) (first ())"),
        "lib/dice.ash:1:31: first of ()"
    );
    assert_eq!(load_module(&mut interpreter, "other", "(require keeper) (#keeper/limit)"), "20");
    module(&mut interpreter, "lib/dice", "(fn roll (x) x)").unwrap();
    assert_eq!(loaded_after(&mut interpreter, "lib/dice", "(#dice/roll 1)"), "main.ash:2:1: private: #{lib/dice}/roll");
    assert_eq!(load_module(&mut interpreter, "other", "(require keeper) (#keeper/rolled)"), "1");
}

#[test]
fn the_prompt_inside_a_module_writes_as_that_module() {
    let mut interpreter = dice();
    let dice = interpreter.module_of("src/tests/files/lib/dice.ash");
    interpreter.switch_module(&dice).unwrap();
    let helped = shown(interpreter.load_entry("(list (helper 1) secret (#helper 2))"));
    assert_eq!(helped, "(2 7 3)");
    assert_eq!(shown(interpreter.load_entry("(export helper)")), "true");
    interpreter.switch_module("user").unwrap();
    assert_eq!(loaded(&mut interpreter, "(#dice/helper 1)"), "2");
}

#[test]
fn a_host_reaches_exported_names_alone() {
    let mut interpreter = dice();
    let dice = interpreter.module_of("src/tests/files/lib/dice.ash");
    assert_eq!(shown(interpreter.call(Some(&dice), "roll", &[HostValue::from(1)])), "2");
    let error = interpreter.call(Some(&dice), "helper", &[HostValue::from(1)]).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::Undefined);
    assert_eq!(in_files(&error.message()), "private: #{lib/dice}/helper");
}

#[test]
fn the_editor_reads_a_files_text_as_its_module_writes_it() {
    let mut interpreter = dice();
    module(&mut interpreter, "main", "(require lib/dice) 1").unwrap();
    let main = interpreter.module_of("src/tests/files/main.ash");
    let dice = interpreter.module_of("src/tests/files/lib/dice.ash");
    let private = |result: Result<String, crate::Error>| result.map_err(|error| in_files(&error.message()));
    let signatures = |interpreter: &mut Interpreter, module: &str, name: &str| {
        private(interpreter.signatures(module, name).map(|signatures| match signatures {
            Signatures::Defined(shapes) => shapes.join(" "),
            other => format!("{other:?}"),
        }))
    };
    let refused = Err("private: #{lib/dice}/helper".to_owned());
    assert_eq!(signatures(&mut interpreter, &main, "#dice/helper"), refused);
    assert_eq!(signatures(&mut interpreter, &main, "#dice/roll"), Ok("(roll sides)".to_owned()));
    assert_eq!(signatures(&mut interpreter, &dice, "helper"), Ok("(helper x)".to_owned()));
    let found = interpreter.definitions(&main, "#dice/helper").map(|found| format!("{found:?}"));
    assert_eq!(private(found), refused);
    let hushed = Err("private: #{lib/dice}/hush".to_owned());
    assert_eq!(private(interpreter.is_macro_call(&main, "(#dice/hush)").map(|called| called.to_string())), hushed);
    assert_eq!(private(interpreter.expand_in(&main, "(#dice/hush)")), hushed);
    assert_eq!(private(interpreter.expand_in(&dice, "(hush)")), Ok("0".to_owned()));
}

#[test]
fn completion_offers_another_modules_exported_names_by_the_name_a_require_gave() {
    let mut interpreter = dice();
    module(&mut interpreter, "main", "(require lib/dice :as d)").unwrap();
    let names = interpreter.completions(&interpreter.module_of("src/tests/files/main.ash")).unwrap();
    let offered = |name: &str| names.iter().any(|(offered, _)| offered == name);
    assert!(offered("#d/roll") && offered("#d/limit"));
    assert!(!offered("#d/helper") && !offered("#d/secret") && !names.iter().any(|(name, _)| name.contains("dice")));
    let own = interpreter.completions(&interpreter.module_of("src/tests/files/lib/dice.ash")).unwrap();
    assert!(own.iter().any(|(name, _)| name == "helper"));
}

#[test]
fn cores_text_exports_every_operator_it_defines() {
    let interpreter = interpreter();
    let core = interpreter.modules.iter().find(|known| &*known.name == "ashly").expect("core is a module");
    assert!(!core.operators.is_empty());
    for name in &core.operators {
        assert!(core.exports.contains(name), "core defines {} without exporting it", name.name());
    }
}

#[test]
fn a_builtin_modules_text_keeps_what_it_does_not_export() {
    assert_eq!(
        shown(interpreter().load("(require (ashly random)) (#random/make-state 1)")),
        "1:26: private: #ashly/random/make-state"
    );
    assert_eq!(shown(interpreter().load("(require (ashly os)) (int? (#os/time))")), "true");
}
