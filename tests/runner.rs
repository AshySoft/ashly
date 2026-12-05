use std::io::Write;
use std::process::{Command, Output, Stdio};

const ASHLY: &str = env!("CARGO_BIN_EXE_ashly");
const DEEP: &str = "(reduce (fn (inner i) (list inner)) 1000000 ())";

#[cfg(unix)]
fn shown_deep() -> Output {
    Command::new("sh").args(["-c", "ulimit -s 1024 && exec \"$0\" -e \"$1\"", ASHLY, DEEP]).output().expect("sh runs")
}

#[cfg(windows)]
fn shown_deep() -> Output {
    Command::new(ASHLY).args(["-e", DEEP]).output().expect("ashly runs")
}

#[test]
fn the_runner_shows_a_deep_list_on_its_own_stack_whatever_the_main_threads() {
    let shown = shown_deep();
    assert!(shown.status.success(), "{:?} {}", shown.status, String::from_utf8_lossy(&shown.stderr));
    let shown = String::from_utf8(shown.stdout).expect("ashly prints text");
    let depth = shown.find("...").expect("the list is shown shortened");
    assert!(shown == format!("{}...{}\n", "(".repeat(depth), ")".repeat(depth)), "not a shortened deep list");
}

fn framed(message: &str) -> String {
    format!("{:08x}{message}", message.len())
}

fn served(options: &[&str], requests: &[&str]) -> Output {
    let mut server = Command::new(ASHLY)
        .args(options)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("ashly runs");
    let mut input = server.stdin.take().expect("ashly reads its input");
    for request in requests {
        input.write_all(framed(request).as_bytes()).expect("ashly takes a request");
    }
    drop(input);
    server.wait_with_output().expect("ashly ends when its input does")
}

#[test]
fn the_server_talks_over_standard_input_and_output_and_nothing_else_reaches_its_output() {
    let served = served(&["--server"], &[r#"(:entry 1 "(print 'entered) (+ 1 2)")"#]);
    assert!(served.status.success(), "{:?}", served.status);
    let messages = ["(:output \"entered\n\")", r#"(:ok 1 ("3" 0))"#].map(framed).concat();
    assert_eq!(String::from_utf8(served.stdout).expect("messages are text"), messages);
    assert!(served.stderr.is_empty());
}

#[test]
fn a_disassembly_reaches_the_editor_as_printed_text() {
    let served = served(&["--disassemble", "--server"], &[r#"(:entry 1 "1")"#]);
    let output = String::from_utf8(served.stdout).expect("messages are text");
    assert!(output.starts_with("000") && output[8..].starts_with("(:output \""), "{output}");
}

#[test]
fn help_prints_on_standard_output_and_no_words_print_it_as_a_mistake() {
    let asked = Command::new(ASHLY).arg("--help").output().expect("ashly runs");
    assert!(asked.status.success(), "{:?}", asked.status);
    let help = String::from_utf8(asked.stdout).expect("ashly prints text");
    assert!(help.starts_with("ashly runs Ashly scripts") && help.contains("\nOptions:\n"), "{help}");
    let bare = Command::new(ASHLY).output().expect("ashly runs");
    assert_eq!(bare.status.code(), Some(1));
    assert_eq!(String::from_utf8(bare.stderr).expect("ashly prints text"), help);
}

#[test]
fn version_is_the_crates_and_past_a_release_the_built_commits_hash_after_it() {
    let shown = Command::new(ASHLY).arg("--version").output().expect("ashly runs");
    assert!(shown.status.success(), "{:?}", shown.status);
    let shown = String::from_utf8(shown.stdout).expect("ashly prints text");
    let after =
        shown.strip_prefix(concat!("ashly ", env!("CARGO_PKG_VERSION"))).and_then(|rest| rest.strip_suffix('\n'));
    let hashed = |rest: &str| {
        rest.strip_prefix("-git-").is_some_and(|hash| hash.len() >= 7 && hash.chars().all(|c| c.is_ascii_hexdigit()))
    };
    assert!(after.is_some_and(|rest| rest.is_empty() || hashed(rest)), "{shown}");
    let refused = Command::new(ASHLY).args(["--version", "-e", "1"]).output().expect("ashly runs");
    assert_eq!(refused.status.code(), Some(1));
}
