use std::collections::HashMap;
use std::env;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use super::{DEPTH_LIMIT, in_files, shown};
use crate::outside::path_value;
use crate::places::{module_path, place, trimmed};
use crate::{ErrorKind, Interpreter};

const MODULES: &str = "src/tests/files/paths/modules";
const DOWNLOADS: &str = "src/tests/files/paths/downloads";

fn at(module_path: Option<&str>) -> Interpreter {
    let mut interpreter = Interpreter::new(DEPTH_LIMIT);
    interpreter.set_module_path(module_path.map(PathBuf::from));
    interpreter
}

fn loaded(text: &str) -> String {
    in_files(&shown(at(Some(MODULES)).load(text)))
}

#[test]
fn pkg_loads_a_packages_main_file_in_the_module_path() {
    assert_eq!(loaded("(require (pkg random)) (list random:where random:foo)"), r#"("random main" "random foo")"#);
    let mut interpreter = at(Some(MODULES));
    assert_eq!(interpreter.require("(pkg random)").ok().as_deref(), Some("pkg/random/main"));
    assert_eq!(interpreter.require("(pkg random/foo)").ok().as_deref(), Some("pkg/random/foo"));
    assert_eq!(loaded("(require (pkg loose))"), "1:1: no module pkg/loose");
    assert_eq!(loaded("(require (pkg nope/foo))"), "1:1: no module pkg/nope/foo");
}

#[test]
fn a_directorys_main_comes_before_a_file_of_its_name_at_any_depth() {
    assert_eq!(loaded("(require (pkg random/generators/xoshiro)) xoshiro:where"), r#""xoshiro main""#);
    let required = at(Some(MODULES)).require("(pkg random/generators/xoshiro)");
    assert_eq!(required.ok().as_deref(), Some("pkg/random/generators/xoshiro/main"));
}

#[test]
fn a_file_in_the_module_path_is_a_packages_module_however_it_is_reached() {
    let mut interpreter = at(Some(MODULES));
    let relative = interpreter.load_file(format!("{MODULES}/random/other.ash"), "(require foo) 'foo:where");
    assert_eq!(shown(relative), "foo:where");
    assert_eq!(interpreter.require("(pkg random/foo)").ok().as_deref(), Some("pkg/random/foo"));
    let loose = interpreter.load_file(format!("{MODULES}/loose.ash"), "'where");
    assert_eq!(in_files(&shown(loose)), "where");
    assert_eq!(in_files(&interpreter.module_of(format!("{MODULES}/loose.ash"))), "{paths/modules/loose}");
    assert_eq!(interpreter.module_of(format!("{MODULES}/random/main.ash")), "pkg/random/main");
}

#[test]
fn pkg_with_no_module_path_is_an_error() {
    assert_eq!(shown(at(None).load("(require (pkg random))")), "1:1: no module path: pkg/random");
    assert_eq!(at(None).load("(require (pkg random))").unwrap_err().kind(), ErrorKind::Module);
}

#[test]
fn a_file_anywhere_reaches_the_files_below_it_and_the_module_path() {
    let mut interpreter = at(Some(MODULES));
    let tool = fs::read_to_string(format!("{DOWNLOADS}/tool.ash")).unwrap();
    let ran = interpreter.load_file(format!("{DOWNLOADS}/tool.ash"), &tool);
    assert_eq!(shown(ran), r#"("downloads foo" "downloads subdir/bar" "random main")"#);
}

#[test]
fn an_errors_place_writes_a_packages_file_joined_to_the_module_path_as_given() {
    let root = "target/tests/module_paths/places";
    let _ = fs::remove_dir_all(root);
    fs::create_dir_all(format!("{root}/game/util")).unwrap();
    fs::write(format!("{root}/game/main.ash"), "(require util/fails)\n(export run)\n(fn run () (fails:fail))").unwrap();
    fs::write(format!("{root}/game/util/fails.ash"), "(export fail)\n(fn fail () (first ()))").unwrap();
    let error = shown(at(Some(&format!("{root}/./"))).load("(require (pkg game))\n(game:run)"));
    let expected = format!(
        "{root}/./game/util/fails.ash:2:13: first of ()\n  called from {root}/./game/main.ash:3:12\n  called from 2:1"
    );
    assert_eq!(error, expected);
}

#[test]
fn a_modules_file_is_found_only_where_its_path_writes_the_name_exactly() {
    let root = "target/tests/module_paths/case";
    let _ = fs::remove_dir_all(root);
    for directory in ["Game", "tools", "Sub"] {
        fs::create_dir_all(format!("{root}/{directory}")).unwrap();
    }
    for file in ["Dice.ash", "Game/main.ash", "tools/Sort.ash", "tools/sort-fast.ash", "Sub/x.ash"] {
        fs::write(format!("{root}/{file}"), "(fn f () 2) (export f)").unwrap();
    }
    let load = |text: &str| at(Some(root)).load(text);
    for (path, module) in [("game", "pkg/game"), ("tools/sort", "pkg/tools/sort")] {
        let error = load(&format!("(require (pkg {path}))")).expect_err(path);
        assert_eq!((error.kind(), error.message()), (ErrorKind::Module, format!("no module {module}")));
    }
    assert_eq!(shown(load("(require (pkg tools/sort-fast)) (sort-fast:f)")), "2");
    let from = |text: &str| at(Some(root)).load_file(format!("{root}/main.ash"), text).map_err(|error| error.message());
    assert!(from("(require dice)").is_err_and(|error| error.starts_with("no module ")));
    assert!(from("(require sub/x)").is_err_and(|error| error.starts_with("no module ")));
}

#[test]
fn a_windows_device_names_no_module_on_any_system() {
    for path in ["con", "game/nul", "aux/x", "com1", "lpt9"] {
        assert_eq!(loaded(&format!("(require {path})")), format!("1:1: reserved name: {path}"));
        assert_eq!(loaded(&format!("(require (pkg {path}))")), format!("1:1: reserved name: {path}"));
    }
    for path in ["console", "com0", "lpt10", "nul-x", "comx"] {
        assert_eq!(loaded(&format!("(require (pkg {path}))")), format!("1:1: no module pkg/{path}"));
    }
}

#[test]
fn a_relative_variable_refuses_every_pkg_path_until_the_host_names_a_module_path() {
    let mut interpreter = at(None);
    interpreter.default_module_path(module_path(Some(OsString::from("code/ashly"))));
    let error = interpreter.load("(require (pkg random))").unwrap_err();
    let refused = "ASHLY_MODULE_PATH is not an absolute path: code/ashly".to_owned();
    assert_eq!((error.kind(), error.message()), (ErrorKind::Module, refused));
    assert_eq!(shown(interpreter.load("(require (ashly os)) os:module-path")), "false");
    interpreter.register("host", "(export n) (const n 1)").unwrap();
    assert_eq!(shown(interpreter.load("(require (pkg host)) host:n")), "1");
    interpreter.set_module_path(Some(PathBuf::from(MODULES)));
    assert_eq!(shown(interpreter.load("(require (pkg random)) random:where")), r#""random main""#);
    interpreter.set_module_path(None);
    assert_eq!(shown(interpreter.load("(require (pkg loose))")), "1:1: no module path: pkg/loose");
}

#[test]
fn the_runner_and_module_paths_are_absolute() {
    let text = "(require (ashly os)) (list os:runner-dir os:runner-file os:module-path)";
    let working = slashed(&env::current_dir().unwrap());
    let program = slashed(&env::current_exe().unwrap());
    let ran = shown(at(Some(MODULES)).load(text)).replace(&program, "P").replace(&working, "W");
    assert_eq!(ran, format!(r#"("W" "P" "W/{MODULES}")"#));
    let rooted = at(Some(&format!("{MODULES}/random/../"))).load("(require (ashly os)) os:module-path");
    assert_eq!(shown(rooted), format!(r#""{working}/{MODULES}""#));
    assert_eq!(shown(at(None).load("(require (ashly os)) os:module-path")), "false");
}

#[test]
fn the_module_path_is_the_variables_else_the_data_directorys() {
    let data = crate::data_dir().map(|data| data.join("ashly/modules"));
    assert_eq!(module_path(None), Ok(data.clone()));
    assert_eq!(module_path(Some(OsString::new())), Ok(data));
    let absolute = env::current_dir().unwrap().join("elsewhere");
    assert_eq!(module_path(Some(absolute.clone().into_os_string())), Ok(Some(absolute)));
    let refused = "ASHLY_MODULE_PATH is not an absolute path: relative".to_owned();
    assert_eq!(module_path(Some(OsString::from("relative"))), Err(refused));
}

fn slashed(path: &Path) -> String {
    let shown = path.display().to_string();
    if cfg!(windows) { shown.replace('\\', "/") } else { shown }
}

const PLACES: [&str; 5] = ["home", "config", "data", "cache", "temp"];

#[test]
#[cfg(not(any(target_os = "macos", windows)))]
fn the_directories_come_from_absolute_xdg_variables_else_the_home_directory() {
    let home = Some(PathBuf::from("/home/elf"));
    let set = HashMap::from([
        ("XDG_CONFIG_HOME", "/etc/elf/"),
        ("XDG_DATA_HOME", "relative"),
        ("XDG_CACHE_HOME", ""),
        ("TMPDIR", "/run/elf"),
    ]);
    let variable = |name: &str| set.get(name).map(OsString::from);
    let places = PLACES.map(|which| place(which, variable, home.as_deref()));
    let expected = ["/home/elf", "/etc/elf/", "/home/elf/.local/share", "/home/elf/.cache", "/run/elf"];
    assert_eq!(places, expected.map(|path| Some(PathBuf::from(path))));
    let homeless = PLACES.map(|which| place(which, |_| None, None));
    assert_eq!(homeless, [None, None, None, None, Some(PathBuf::from("/tmp"))]);
    assert_eq!(place("temp", |_| Some(OsString::from("tmp")), None), Some(PathBuf::from("/tmp")));
}

#[test]
#[cfg(target_os = "macos")]
fn the_directories_come_from_absolute_xdg_variables_else_the_home_directorys_library() {
    let home = Some(PathBuf::from("/Users/elf"));
    let set = HashMap::from([
        ("XDG_CONFIG_HOME", "/etc/elf/"),
        ("XDG_DATA_HOME", "relative"),
        ("XDG_CACHE_HOME", ""),
        ("TMPDIR", "/run/elf"),
    ]);
    let variable = |name: &str| set.get(name).map(OsString::from);
    let places = PLACES.map(|which| place(which, variable, home.as_deref()));
    let expected =
        ["/Users/elf", "/etc/elf/", "/Users/elf/Library/Application Support", "/Users/elf/Library/Caches", "/run/elf"];
    assert_eq!(places, expected.map(|path| Some(PathBuf::from(path))));
    let homeless = PLACES.map(|which| place(which, |_| None, None));
    assert_eq!(homeless, [None, None, None, None, Some(env::temp_dir())]);
}

#[test]
#[cfg(windows)]
fn the_directories_come_from_absolute_xdg_variables_else_app_data() {
    let home = Some(PathBuf::from(r"C:\Users\elf"));
    let set = HashMap::from([
        ("XDG_CONFIG_HOME", r"C:\etc\elf\"),
        ("XDG_DATA_HOME", "relative"),
        ("XDG_CACHE_HOME", ""),
        ("APPDATA", r"D:\Roaming"),
        ("LOCALAPPDATA", "relative"),
    ]);
    let variable = |name: &str| set.get(name).map(OsString::from);
    let places = PLACES.map(|which| place(which, variable, home.as_deref()));
    let expected = [r"C:\Users\elf", r"C:\etc\elf", r"D:\Roaming", r"C:\Users\elf\AppData\Local"].map(PathBuf::from);
    assert_eq!(places, [expected.map(Some).as_slice(), &[Some(env::temp_dir())]].concat()[..]);
    let homeless = PLACES.map(|which| place(which, |_| None, None));
    assert_eq!(homeless, [None, None, None, None, Some(env::temp_dir())]);
}

#[test]
fn a_place_has_no_trailing_slash_and_one_not_text_is_its_units() {
    assert_eq!(trimmed(&PathBuf::from("/etc/elf//")), PathBuf::from("/etc/elf"));
    assert_eq!(trimmed(&PathBuf::from("/")), PathBuf::from("/"));
    assert_eq!(path_value(Some(PathBuf::from("/etc/elf/"))).to_string(), r#""/etc/elf""#);
    assert_eq!(path_value(None).to_string(), "false");
    let (path, units) = not_text();
    assert_eq!(path_value(Some(path)).to_string(), units);
}

#[cfg(unix)]
fn not_text() -> (PathBuf, &'static str) {
    let path: OsString = std::os::unix::ffi::OsStringExt::from_vec(b"/caf\xe9".to_vec());
    (PathBuf::from(path), "[:uint8 47 99 97 102 233]")
}

#[cfg(windows)]
fn not_text() -> (PathBuf, &'static str) {
    let path: OsString = std::os::windows::ffi::OsStringExt::from_wide(&[0x2F, 0x63, 0x61, 0x66, 0xD800]);
    (PathBuf::from(path), "[:uint16 47 99 97 102 55_296]")
}

#[test]
#[cfg(windows)]
fn a_place_is_written_with_slashes_and_no_verbatim_prefix_before_a_drive() {
    for (path, written) in
        [(r"\\?\C:\Users\elf\", "C:/Users/elf"), (r"C:\", "C:/"), (r"\\server\share\elf", "//server/share/elf")]
    {
        assert_eq!(path_value(Some(PathBuf::from(path))).to_string(), format!("{written:?}"));
    }
}
