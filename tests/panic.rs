#![cfg(feature = "runner")]

use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};

const ASHLY: &str = env!("CARGO_BIN_EXE_ashly");

#[test]
fn a_panic_removes_the_scripts_temporaries_and_ends_with_the_status_of_a_panic() {
    let held = "(require (ashly file)) (require (ashly os)) (require (ashly regex))
                (os:print-error (file:temporary-directory)) (os:print-error \"\n\") (next (os:input-lines))
                (regex:find \"ab\" \"(a)(?(6)b|c)\")";
    let mut running = Command::new(ASHLY)
        .args(["-e", held])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("ashly runs");
    let mut errors = BufReader::new(running.stderr.take().expect("ashly writes errors"));
    let mut made = String::new();
    errors.read_line(&mut made).expect("ashly names its temporary");
    assert!(Path::new(made.trim_end()).is_dir(), "{made}");
    running.stdin.take().expect("ashly reads its input").write_all(b"\n").expect("ashly takes a line");
    let mut shown = String::new();
    errors.read_to_string(&mut shown).expect("ashly prints text");
    assert!(shown.contains("panicked at"), "{shown}");
    assert_eq!(running.wait().expect("ashly ends").code(), Some(101));
    assert!(!Path::new(made.trim_end()).exists(), "{made}");
}
