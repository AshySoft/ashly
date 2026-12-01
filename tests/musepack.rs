use std::fs;
use std::process::Command;

const SCANNER: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/musepack");

#[test]
fn the_scanner_prints_each_sample_files_table_or_its_error_line() {
    let scanned = Command::new(env!("CARGO_BIN_EXE_ashly"))
        .current_dir(SCANNER)
        .args(["scan.ash", "--", "files"])
        .output()
        .expect("ashly runs");
    assert!(scanned.status.success(), "{}", String::from_utf8_lossy(&scanned.stderr));
    let expected = fs::read_to_string(format!("{SCANNER}/expected.txt")).expect("expected.txt is there");
    assert_eq!(String::from_utf8(scanned.stdout).expect("the scanner prints text"), expected);
}
