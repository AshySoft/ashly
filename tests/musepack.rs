#[cfg(not(target_os = "macos"))]
use std::ffi::OsString;
use std::fs;
use std::path::Path;
use std::process::Command;

const SCANNER: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/musepack");
const SCANNED: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/target/tests/musepack");

#[cfg(all(unix, not(target_os = "macos")))]
fn latin1_name() -> OsString {
    std::os::unix::ffi::OsStringExt::from_vec(b"Caf\xe9.mpc".to_vec())
}

#[cfg(windows)]
fn latin1_name() -> OsString {
    let units: Vec<u16> = "Caf".encode_utf16().chain([0xD800]).chain(".mpc".encode_utf16()).collect();
    std::os::windows::ffi::OsStringExt::from_wide(&units)
}

#[cfg(not(target_os = "macos"))]
fn with_latin1_name(more: &Path, expected: &str) -> String {
    fs::copy(format!("{SCANNER}/caf-latin1.mpc"), more.join(latin1_name())).expect("the Latin-1 name is written");
    expected.to_owned()
}

#[cfg(target_os = "macos")]
fn with_latin1_name(_: &Path, expected: &str) -> String {
    let lines: Vec<&str> = expected.lines().filter(|line| !line.contains("files/more/")).collect();
    let count = lines.len() - 1;
    format!("{}\n{count}\n", lines[..count].join("\n"))
}

fn copied(from: &Path, to: &Path) {
    fs::create_dir_all(to).expect("the copy's directory is made");
    for entry in fs::read_dir(from).expect("the samples are there") {
        let entry = entry.expect("a sample is listed");
        let into = to.join(entry.file_name());
        if entry.file_type().expect("a sample has a type").is_dir() {
            copied(&entry.path(), &into);
        } else {
            fs::copy(entry.path(), into).expect("a sample is copied");
        }
    }
}

#[test]
fn the_scanner_prints_each_sample_files_table_or_its_error_line() {
    let _ = fs::remove_dir_all(SCANNED);
    let files = Path::new(SCANNED).join("files");
    copied(&Path::new(SCANNER).join("files"), &files);
    fs::create_dir_all(files.join("more")).expect("a directory for the Latin-1 name");
    let expected = fs::read_to_string(format!("{SCANNER}/expected.txt")).expect("expected.txt is there");
    let expected = with_latin1_name(&files.join("more"), &expected.replace("\r\n", "\n"));
    let scanned = Command::new(env!("CARGO_BIN_EXE_ashly"))
        .current_dir(SCANNED)
        .args([&format!("{SCANNER}/scan.ash"), "--", "files"])
        .output()
        .expect("ashly runs");
    assert!(scanned.status.success(), "{}", String::from_utf8_lossy(&scanned.stderr));
    assert_eq!(String::from_utf8(scanned.stdout).expect("the scanner prints text"), expected);
}
