use std::collections::HashMap;
use std::env;
use std::ffi::OsString;
use std::os::unix::ffi::OsStringExt;
use std::path::PathBuf;

use super::{DEPTH_LIMIT, shown};
use crate::outside::path_value;
use crate::places::{place, trimmed};
use crate::{ErrorKind, Interpreter};

const USER: &str = "src/tests/files/paths/user";
const SHARED: &str = "src/tests/files/paths/shared";

fn sharing() -> Interpreter {
    let mut interpreter = Interpreter::new(USER, DEPTH_LIMIT);
    interpreter.share_modules(SHARED);
    interpreter
}

fn shared(text: &str) -> String {
    shown(sharing().load(text)).replace("src/tests/files/paths/", "")
}

fn unshared(text: &str) -> String {
    shown(Interpreter::new(USER, DEPTH_LIMIT).load(text))
}

#[test]
fn a_shared_module_is_reached_by_its_full_name_or_a_nickname() {
    assert_eq!(shared(r#"(require @json) (#@json/parse "x")"#), r#"(parsed "x")"#);
    assert_eq!(
        shared(r#"(require @json :as json) (list (#json/parse "x") #json/where)"#),
        r#"((parsed "x") "shared json")"#
    );
    assert_eq!(shared("(require @JSON) '#@json/parse"), "#@json/parse");
    let mut interpreter = sharing();
    interpreter.load_entry("(require @json)").unwrap();
    assert_eq!(shown(interpreter.load_entry("(require @json :reload true)")), "true");
}

#[test]
fn a_shared_module_and_a_file_of_one_name_are_two_modules() {
    assert_eq!(shared("(require foo) (require @foo) (list #foo/where #@foo/where)"), r#"("user foo" "shared foo")"#);
}

#[test]
fn a_shared_module_reaches_shared_modules_by_at_and_its_own_files_by_relative_names() {
    assert_eq!(shared("(require @uses :as u) (#u/twice 1)"), "((parsed 1) (parsed 1))");
    assert_eq!(shared("(require @sibling :as s) (#s/p)"), "(parsed 1)");
    assert_eq!(shared("(require @author/random :as r) (#r/roll)"), "(4 2)");
    assert_eq!(
        shared("(require @above)"),
        "shared/above.ash:1:10: above the shared directory: ../outside\n  called from 1:1"
    );
}

#[test]
fn a_shared_module_names_no_plain_module_even_one_loaded() {
    let plain = "shared/plain.ash:1:1: a shared module names no plain module: foo\n  called from 1:1";
    assert_eq!(shared("(require @plain)"), plain);
    let named = "shared/named.ash:2:1: a shared module names no plain module: foo\n  called from 1:15";
    assert_eq!(shared("(require foo) (require @named)"), named);
    let error = sharing().load("(require @plain)").unwrap_err();
    assert_eq!(error.kind(), ErrorKind::Module);
}

#[test]
fn a_shared_module_calls_back_a_function_or_name_it_is_given() {
    let text = "(require @callback :as c) (export double) (fn double (x) (* 2 x)) (#c/apply '#double 21)";
    assert_eq!(shared(text), "42");
    assert_eq!(shared("(require @callback :as c) (#c/apply (fn (x) (list x)) 1)"), "(1)");
}

#[test]
fn at_marks_a_shared_module_only_before_a_module_name_a_slash_and_a_name() {
    let text = "(require @math) (fn @math () 43) (fn @ () 42) (fn / () 41)
                (list (@) (call '#@) (@math) (call '#@math) (/) (#// 10 2)
                      (#@math// 10 2) (call '#@math// 10 2) (#@math/sin 1))";
    assert_eq!(shared(text), "(42 42 43 43 41 5 (shared-div 10 2) (shared-div 10 2) (shared-sin 1))");
    assert_eq!(shared("(require @math) (#@math/ 10 2)"), "1:17: undefined function: @math/");
    assert_eq!(shared("(require @math) (call '#@math/ 10 2)"), "1:17: undefined function: @math/");
    assert_eq!(shared("(fn @/ () 1) (fn @1/x () 2) (list (@/) (@1/x) (call '#@/) (call '#@1/x))"), "(1 2 1 2)");
}

#[test]
fn a_name_shaped_as_a_shared_modules_is_no_plain_name() {
    assert_eq!(shared("(fn @json/parse () 1)"), "1:1: another module's name needs its #: #@json/parse");
    assert_eq!(shared("(let ((x 1)) @json/parse)"), "1:1: another module's name needs its #: #@json/parse");
    assert_eq!(shared("(fn f () (#@nope/x))"), "1:10: no module @nope: #@nope/x");
}

#[test]
fn without_a_shared_directory_no_at_module_is_reached() {
    assert_eq!(unshared("(require @json)"), "1:1: no shared modules here: @json");
    assert_eq!(unshared("(fn f () (#@json/parse 1))"), "1:10: no shared modules here: @json");
    assert_eq!(unshared("'#@json/parse"), "#@json/parse");
    assert_eq!(unshared("(require foo) #foo/where"), r#""user foo""#);
}

#[test]
fn a_standard_module_names_standard_modules_alone() {
    let interpreter = sharing();
    let named = |writer: &str, module: &str| interpreter.may_name(writer, module).map_err(|fault| fault.to_string());
    assert_eq!(named("/random", "/bits"), Ok(()));
    assert_eq!(named("/random", "foo"), Err("a standard module names standard modules alone: foo".to_owned()));
    assert_eq!(named("/random", "@json"), Err("a standard module names standard modules alone: @json".to_owned()));
    assert_eq!(named("@json", "/os"), Ok(()));
    assert_eq!(named("@json", "@foo"), Ok(()));
    assert_eq!(named("user", "@json"), Ok(()));
    assert_eq!(named("game/main", "util/strings"), Ok(()));
}

#[test]
fn the_runner_and_module_paths_are_absolute() {
    let text = "(require /os) (list #/os/runner-dir #/os/runner-file #/os/module-path)";
    let working = env::current_dir().unwrap().display().to_string();
    let program = env::current_exe().unwrap().display().to_string();
    assert_eq!(shared(text).replace(&program, "P").replace(&working, "W"), r#"("W" "P" "W/user")"#);
    let rooted = Interpreter::new(format!("{USER}/game/../"), DEPTH_LIMIT).load("(require /os) #/os/module-path");
    assert_eq!(shown(rooted), format!(r#""{working}/{USER}""#));
}

#[test]
fn the_xdg_directories_come_from_absolute_variables_else_the_home_directory() {
    let home = Some(PathBuf::from("/home/elf"));
    let set = HashMap::from([
        ("XDG_CONFIG_HOME", "/etc/elf/"),
        ("XDG_DATA_HOME", "relative"),
        ("XDG_CACHE_HOME", ""),
        ("TMPDIR", "/run/elf"),
    ]);
    let variable = |name: &str| set.get(name).map(OsString::from);
    let places = ["home", "config", "data", "cache", "temp"].map(|which| place(which, variable, home.as_deref()));
    let expected = ["/home/elf", "/etc/elf/", "/home/elf/.local/share", "/home/elf/.cache", "/run/elf"];
    assert_eq!(places, expected.map(|path| Some(PathBuf::from(path))));
    let nothing = |_: &str| None;
    let homeless = ["home", "config", "data", "cache", "temp"].map(|which| place(which, nothing, None));
    assert_eq!(homeless, [None, None, None, None, Some(PathBuf::from("/tmp"))]);
    assert_eq!(place("temp", |_| Some(OsString::from("tmp")), None), Some(PathBuf::from("/tmp")));
}

#[test]
fn a_place_has_no_trailing_slash_and_one_not_utf8_is_its_bytes() {
    assert_eq!(trimmed(&PathBuf::from("/etc/elf//")), PathBuf::from("/etc/elf"));
    assert_eq!(trimmed(&PathBuf::from("/")), PathBuf::from("/"));
    assert_eq!(path_value(Some(PathBuf::from("/etc/elf/"))).to_string(), r#""/etc/elf""#);
    assert_eq!(path_value(None).to_string(), "false");
    let bytes = PathBuf::from(OsString::from_vec(b"/caf\xe9".to_vec()));
    assert_eq!(path_value(Some(bytes)).to_string(), "[:uint8 47 99 97 102 233]");
}
