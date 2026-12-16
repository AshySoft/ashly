use std::path::{Path, PathBuf};
use std::{env, fs, process};

use super::{DEPTH_LIMIT, shown};
use crate::{BUILTIN_MODULES, Grants, Interpreter, system};

const REQUIRED: &str = "(require (ashly file)) (require (ashly net)) (require (ashly process)) (require (ashly os))";

pub(super) struct Scratch(PathBuf);

impl Scratch {
    pub(super) fn new(name: &str) -> Self {
        let path = env::temp_dir().join(format!("ashly-grants-{name}-{}", process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    pub(super) fn at(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    fn shown(&self) -> String {
        self.0.to_string_lossy().replace('\\', "/")
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn confined(grants: &Grants) -> Interpreter {
    let mut interpreter = Interpreter::new(DEPTH_LIMIT);
    interpreter.allow_modules(&BUILTIN_MODULES).expect("every builtin module is one");
    interpreter.set_grants(grants);
    interpreter.load(REQUIRED).expect("the modules load");
    interpreter
}

fn each(interpreter: &mut Interpreter, scratch: &Scratch, texts: &[(&str, &str)]) {
    for (text, wanted) in texts {
        let text = text.replace("{d}", &scratch.shown());
        let wanted = wanted.replace("{d}", &scratch.shown());
        assert_eq!(shown(interpreter.load(&text)), wanted, "{text}");
    }
}

#[test]
fn an_interpreter_is_granted_nothing_until_its_host_grants_it() {
    let mut interpreter = Interpreter::new(DEPTH_LIMIT);
    interpreter.allow_modules(&BUILTIN_MODULES).unwrap();
    let text = format!(
        "{REQUIRED} (list (file:granted? \"Cargo.toml\") (net:granted? \"localhost\" 80) (process:granted?) process:environment)"
    );
    assert_eq!(shown(interpreter.load(&text)), "(false false false {})");
    assert_eq!(shown(interpreter.load("(file:size \"Cargo.toml\")")), "1:1: cannot read Cargo.toml: not granted");
}

#[test]
fn everything_granted_reaches_every_file_host_and_program() {
    let mut interpreter = confined(&Grants::everything());
    let text = "(list (file:granted? \"/\" :write true) (net:granted? \"example.com\" 1) (process:granted?) (empty? process:environment))";
    assert_eq!(shown(interpreter.load(text)), "(true true true false)");
}

#[test]
fn a_read_grant_reaches_below_its_path_and_a_write_grant_changes_it() {
    let scratch = Scratch::new("reach");
    fs::create_dir_all(scratch.at("data")).unwrap();
    fs::create_dir_all(scratch.at("out")).unwrap();
    fs::write(scratch.at("data/a.txt"), "a").unwrap();
    fs::write(scratch.at("secret.txt"), "s").unwrap();
    let grants = Grants::nothing().read(scratch.at("data")).write(scratch.at("out")).read(scratch.at("one.txt"));
    let mut interpreter = confined(&grants);
    let missing = format!("1:1: cannot read {{d}}/one.txt: {}", system::not_found());
    each(
        &mut interpreter,
        &scratch,
        &[
            ("(file:size \"{d}/data/a.txt\")", "1"),
            ("(file:list \"{d}/data\")", "(\"{d}/data/a.txt\")"),
            ("(file:write \"bc\" \"{d}/out/b.txt\" 0) (file:size \"{d}/out/b.txt\")", "2"),
            ("(file:make-directory \"{d}/out/sub/deeper\") (file:directory? \"{d}/out/sub\")", "true"),
            (
                "(file:rename \"{d}/out/b.txt\" \"{d}/out/sub/b.txt\") (file:list \"{d}/out/sub\")",
                "(\"{d}/out/sub/b.txt\" \"{d}/out/sub/deeper\")",
            ),
            (
                "(file:copy \"{d}/data/a.txt\" \"{d}/out/a.txt\") (file:remove \"{d}/out/sub\") (file:list \"{d}/out\")",
                "(\"{d}/out/a.txt\")",
            ),
            (
                "(list (file:granted? \"{d}/data/a.txt\") (file:granted? \"{d}/data/a.txt\" :write true) (file:granted? \"{d}/out/new\" :write true) (file:granted? \"{d}\"))",
                "(true false true false)",
            ),
            ("(file:size \"{d}/one.txt\")", &missing),
            ("(file:write \"x\" \"{d}/data/x.txt\" 0)", "1:1: cannot write {d}/data/x.txt: not granted"),
            ("(file:size \"{d}/secret.txt\")", "1:1: cannot read {d}/secret.txt: not granted"),
            ("(file:size \"{d}/data/../secret.txt\")", "1:1: cannot read {d}/data/../secret.txt: not granted"),
            ("(file:directory? \"{d}\")", "1:1: cannot read {d}: not granted"),
            ("(file:list \"{d}\")", "1:1: cannot list {d}: not granted"),
            (
                "(file:copy \"{d}/data/a.txt\" \"{d}/copy.txt\")",
                "1:1: cannot copy {d}/data/a.txt to {d}/copy.txt: not granted",
            ),
            (
                "(file:rename \"{d}/out/a.txt\" \"{d}/a.txt\")",
                "1:1: cannot rename {d}/out/a.txt to {d}/a.txt: not granted",
            ),
            ("(file:remove \"{d}/data/a.txt\")", "1:1: cannot remove {d}/data/a.txt: not granted"),
            ("(file:info \"{d}/secret.txt\")", "1:1: cannot read {d}/secret.txt: not granted"),
            ("(begin (file:lines \"{d}/secret.txt\") 1)", "1"),
            ("(collect (file:lines \"{d}/secret.txt\"))", "1:1: cannot read {d}/secret.txt: not granted"),
        ],
    );
    assert!(!scratch.at("copy.txt").exists() && scratch.at("data/a.txt").exists());
}

#[test]
fn a_directory_not_yet_made_may_be_granted_and_making_one_makes_no_parent_outside_a_grant() {
    let scratch = Scratch::new("making");
    let mut interpreter = confined(&Grants::nothing().write(scratch.at("new/inner")));
    each(
        &mut interpreter,
        &scratch,
        &[
            ("(file:make-directory \"{d}/new/inner\")", "1:1: cannot make {d}/new/inner: not granted"),
            ("(file:granted? \"{d}/new/inner/a.txt\" :write true)", "true"),
        ],
    );
    assert!(!scratch.at("new").exists());
    fs::create_dir(scratch.at("new")).unwrap();
    each(
        &mut interpreter,
        &scratch,
        &[
            ("(file:make-directory \"{d}/new/inner/x\") (file:write \"a\" \"{d}/new/inner/x/a.txt\" 0)", "\"a\""),
            ("(file:make-directory \"{d}/new\")", "1:1: cannot make {d}/new: not granted"),
        ],
    );
}

#[test]
fn a_scripts_temporaries_are_its_own_whatever_its_grants() {
    let mut interpreter = confined(&Grants::nothing());
    let text = "(let ((d (file:temporary-directory)) (f (file:join d \"a.txt\")))
                  (file:write \"hi\" f 0)
                  (list (file:size f) (file:granted? d :write true) (file:granted? os:temp-dir) (length (file:list d))))";
    assert_eq!(shown(interpreter.load(text)), "(2 true false 1)");
}

#[test]
fn the_host_sets_its_grants_again_between_loads() {
    let mut interpreter = confined(&Grants::everything());
    assert!(interpreter.load("(file:size \"Cargo.toml\")").is_ok());
    interpreter.set_grants(&Grants::nothing());
    assert_eq!(shown(interpreter.load("(file:size \"Cargo.toml\")")), "1:1: cannot read Cargo.toml: not granted");
    interpreter.set_grants(&Grants::nothing().read("."));
    assert!(interpreter.load("(file:size \"Cargo.toml\")").is_ok());
    interpreter.set_grants(&Grants::nothing().read(""));
    assert_eq!(shown(interpreter.load("(file:granted? \"Cargo.toml\")")), "false");
}

#[cfg(unix)]
#[test]
fn a_link_reaches_only_where_a_grant_does_and_info_remove_and_rename_act_on_the_link() {
    use std::os::unix::fs::symlink;
    let scratch = Scratch::new("links");
    for directory in ["out", "data", "elsewhere"] {
        fs::create_dir_all(scratch.at(directory)).unwrap();
    }
    fs::write(scratch.at("secret.txt"), "s").unwrap();
    fs::write(scratch.at("data/a.txt"), "a").unwrap();
    symlink(scratch.at("secret.txt"), scratch.at("out/leak")).unwrap();
    symlink(scratch.at("elsewhere/new.txt"), scratch.at("out/dangling")).unwrap();
    symlink("../data/a.txt", scratch.at("out/inside")).unwrap();
    symlink(scratch.at("data"), scratch.at("via")).unwrap();
    let mut interpreter = confined(&Grants::nothing().write(scratch.at("out")).read(scratch.at("via")));
    each(
        &mut interpreter,
        &scratch,
        &[
            ("(file:size \"{d}/out/leak\")", "1:1: cannot read {d}/out/leak: not granted"),
            ("(file:write \"x\" \"{d}/out/dangling\" 0)", "1:1: cannot write {d}/out/dangling: not granted"),
            ("(file:size \"{d}/out/inside\")", "1"),
            ("(file:size \"{d}/data/a.txt\")", "1"),
            ("(get (file:info \"{d}/out/leak\") :kind)", ":link"),
            ("(file:rename \"{d}/out/leak\" \"{d}/out/moved\") (file:remove \"{d}/out/moved\")", "\"{d}/out/moved\""),
        ],
    );
    assert!(scratch.at("secret.txt").exists() && !scratch.at("elsewhere/new.txt").exists());
}

#[test]
fn a_network_grant_names_a_host_as_written_with_one_port_or_any() {
    let grants = Grants::nothing().host("LocalHost", Some(80)).host("::1", None).host("127.0.0.1", None);
    let mut interpreter = confined(&grants);
    interpreter.load("(require (ashly websocket)) (require (ashly http))").unwrap();
    let scratch = Scratch::new("hosts");
    each(
        &mut interpreter,
        &scratch,
        &[
            (
                "(list (net:granted? \"localhost\" 80) (net:granted? \"localhost\" 81) (net:granted? \"0:0:0:0:0:0:0:1\" 9) (net:granted? \"127.0.0.1\" 5) (net:granted? \"localhost\" 0))",
                "(true false true true false)",
            ),
            ("(net:close (net:listen \"127.0.0.1\" 0))", "()"),
            ("(net:connect \"example.com\" 443)", "1:1: cannot connect to example.com:443: not granted"),
            ("(net:listen \"0.0.0.0\" 8080)", "1:1: cannot listen on 0.0.0.0:8080: not granted"),
            ("(net:lookup \"example.com\")", "1:1: cannot look up example.com: not granted"),
            ("(net:udp \"0.0.0.0\" 0)", "1:1: cannot bind 0.0.0.0:0: not granted"),
            (
                "(net:send (net:udp \"127.0.0.1\" 0) \"x\" \"example.com\" 53)",
                "1:1: cannot send to example.com:53: not granted",
            ),
            ("(websocket:connect \"ws://example.com/\")", "1:1: cannot connect to example.com:80: not granted"),
            ("(http:request \"https://example.com/\")", "1:1: cannot connect to example.com:443: not granted"),
        ],
    );
}

#[test]
fn running_programs_and_the_environment_need_the_program_grant() {
    let mut interpreter = confined(&Grants::nothing());
    let refused = shown(interpreter.load("(process:run '(\"true\"))"));
    assert_eq!(refused, "1:1: cannot run true: not granted");
    assert_eq!(shown(interpreter.load("(process:start '(\"true\"))")), refused);
    let mut interpreter = confined(&Grants::nothing().programs());
    assert_eq!(shown(interpreter.load("(list (process:granted?) (empty? process:environment))")), "(true false)");
}

#[test]
fn ashly_time_reads_the_systems_zones_whatever_the_grants() {
    let text = "(require (ashly time))
                (let ((now (time:now)))
                  (list (time:local-zone) (get (time:civil-of now :zone \"Europe/Paris\") :hour)
                        (get (time:civil-of now) :hour)))";
    let local = |grants: &Grants| shown(confined(grants).load(text));
    assert_eq!(local(&Grants::nothing()), local(&Grants::everything()));
}

#[test]
fn a_granted_path_is_checked_where_it_leads_from_the_working_directory() {
    let mut interpreter = confined(&Grants::nothing().read("src"));
    let here = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/lib.rs");
    let text = format!(
        "(list (file:granted? \"src/lib.rs\") (file:granted? {:?}) (file:granted? \"src/../Cargo.toml\"))",
        here
    );
    assert_eq!(shown(interpreter.load(&text)), "(true true false)");
}
