#![cfg(feature = "runner")]

use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};

const ASHLY: &str = env!("CARGO_BIN_EXE_ashly");

#[test]
fn every_program_the_release_build_trains_on_runs() {
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("training");
    let programs: Vec<_> = fs::read_dir(folder)
        .expect("the training programs are there")
        .map(|entry| entry.expect("a program is listed").path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "ash"))
        .map(|path| {
            let run = Command::new(ASHLY).arg(&path).stdout(Stdio::null()).stderr(Stdio::piped()).spawn();
            (path, run.expect("ashly runs"))
        })
        .collect();
    assert!(!programs.is_empty());
    for (path, run) in programs {
        let ended = run.wait_with_output().expect("ashly ends");
        assert!(ended.status.success(), "{}: {}", path.display(), String::from_utf8_lossy(&ended.stderr));
    }
}
