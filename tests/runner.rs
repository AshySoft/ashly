use std::io::{self, BufRead, BufReader, Write};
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

#[cfg(target_os = "linux")]
fn written_within_300_megabytes(writer: &str) -> Output {
    let mut nested = vec!["a0: &a0 [x,x,x,x,x,x,x,x,x]".to_owned()];
    nested.extend((1..10).map(|at| format!("a{at}: &a{at} [{}]", vec![format!("*a{}", at - 1); 9].join(","))));
    let text = format!(
        "(require (ashly yaml)) (require (ashly json)) (length ({writer} (yaml:parse {:?})))",
        nested.join("\n")
    );
    Command::new("sh")
        .args(["-c", "ulimit -v 300000 && exec \"$0\" -e \"$1\"", ASHLY, &text])
        .output()
        .expect("sh runs")
}

#[cfg(target_os = "linux")]
fn too_long(writer: &str) {
    let written = written_within_300_megabytes(writer);
    assert_eq!(written.status.code(), Some(1), "{writer} {:?}", written.status);
    assert!(String::from_utf8_lossy(&written.stderr).ends_with(": string too long\n"), "{writer}");
}

#[cfg(target_os = "linux")]
#[test]
fn json_string_of_a_value_whose_text_outgrows_memory_is_a_string_too_long() {
    too_long("json:string");
}

#[cfg(target_os = "linux")]
#[test]
fn yaml_string_of_a_value_whose_text_outgrows_memory_is_a_string_too_long() {
    too_long("yaml:string");
}

#[cfg(target_os = "linux")]
#[test]
fn string_of_a_value_whose_text_outgrows_memory_is_a_string_too_long() {
    too_long("string");
}

#[cfg(target_os = "linux")]
#[test]
fn fmt_lays_out_a_file_nested_forty_deep_within_300_megabytes() {
    let nested = (0..40).fold("1".to_owned(), |inner, _| format!("(fn f (x) (let ((y [1 2 {{a {inner}}}])) y))"));
    let mut fmt = Command::new("sh")
        .args(["-c", "ulimit -v 300000 && exec \"$0\" fmt", ASHLY])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("sh runs");
    fmt.stdin.take().expect("fmt reads its input").write_all(nested.as_bytes()).expect("fmt takes the text");
    let laid = fmt.wait_with_output().expect("fmt ends");
    assert!(laid.status.success(), "{:?} {}", laid.status, String::from_utf8_lossy(&laid.stderr));
    let text = String::from_utf8(laid.stdout).expect("fmt writes text");
    assert!(text.starts_with("(fn f (x)\n  (let ((y [1 2 {a (fn f (x) (let ((y [1 2 {a (fn f (x)"), "{text}");
    assert_eq!(text.lines().count(), 330);
}

#[cfg(target_os = "macos")]
#[test]
fn a_relative_temporary_directory_the_environment_names_is_passed_over() {
    let shown = Command::new(ASHLY).env("TMPDIR", "here").args(["-e", "(require (ashly os)) os:temp-dir"]).output();
    assert_eq!(String::from_utf8_lossy(&shown.expect("ashly runs").stdout), "\"/tmp\"\n");
}

#[cfg(target_os = "linux")]
#[test]
fn fmt_leaves_a_file_whole_when_its_write_fails() {
    let directory = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("fmt-write-fails");
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir_all(&directory).expect("the directory is made");
    let file = directory.join("big.ash");
    let source = "(fn  f  (x)  x)\n".repeat(1_000);
    std::fs::write(&file, &source).expect("the file is written");
    let laid = Command::new("sh")
        .args(["-c", "trap '' XFSZ && ulimit -f 8 && exec \"$0\" fmt \"$1\"", ASHLY])
        .arg(&file)
        .output()
        .expect("sh runs");
    assert_eq!(laid.status.code(), Some(1), "{:?}", laid.status);
    assert!(String::from_utf8_lossy(&laid.stderr).ends_with("big.ash: File too large (os error 27)\n"));
    assert_eq!(std::fs::read_to_string(&file).expect("the file is there"), source);
    assert_eq!(std::fs::read_dir(&directory).expect("the directory reads").count(), 1);
    let laid = Command::new(ASHLY).arg("fmt").arg(&file).output().expect("ashly runs");
    assert!(laid.status.success());
    assert_eq!(std::fs::read_to_string(&file).expect("the file is there"), "(fn f (x) x)\n".repeat(1_000));
}

#[cfg(unix)]
#[test]
fn a_file_name_ashly_repeats_has_its_control_characters_escaped() {
    let directory = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("escaped-names");
    let _ = std::fs::remove_dir_all(&directory);
    let lined = directory.join("d\nfake:1:1: x");
    std::fs::create_dir_all(&lined).expect("the directories are made");
    std::fs::write(directory.join("a\u{1b}]0;OWNED\u{7}b.ash"), "(fn  f  ()  1)\n").expect("the file is written");
    std::fs::write(lined.join("m.ash"), "(+ 1 (first 5))\n").expect("the file is written");
    let listed = Command::new(ASHLY).args(["fmt", "--check"]).arg(&directory).output().expect("ashly runs");
    let shown = directory.display();
    assert_eq!(String::from_utf8_lossy(&listed.stdout), format!("{shown}/a\\u001b]0;OWNED\\u0007b.ash\n"));
    let failed = Command::new(ASHLY).arg(lined.join("m.ash")).output().expect("ashly runs");
    assert_eq!(
        String::from_utf8_lossy(&failed.stderr),
        format!("{shown}/d\\nfake:1:1: x/m.ash:1:6: not of type :list: 5\n")
    );
    let missing = Command::new(ASHLY).arg(directory.join("no\u{1b}[2J.ash")).output().expect("ashly runs");
    assert!(String::from_utf8_lossy(&missing.stderr).starts_with(&format!("{shown}/no\\u001b[2J.ash: ")));
}

#[test]
fn ashly_ends_quietly_with_status_1_when_what_it_writes_cannot_be_written() {
    let directory = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("unwritten");
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir_all(&directory).expect("the directory is made");
    for at in 0..2_000 {
        std::fs::write(directory.join(format!("f{at}.ash")), "(+ 1").expect("the file is written");
    }
    let dir = directory.to_str().expect("the path is text");
    for words in [&["-e", "(sleep 0.3) 1"][..], &["fmt", dir], &["fmt", "--check", dir], &["test", dir], &["--help"]] {
        let (reader, writer) = io::pipe().expect("a pipe is made");
        drop(reader);
        let ran = Command::new(ASHLY)
            .args(words)
            .stdin(Stdio::null())
            .stdout(writer.try_clone().expect("the pipe's end is shared"))
            .stderr(writer)
            .status()
            .expect("ashly runs");
        assert_eq!(ran.code(), Some(1), "{words:?}");
    }
}

#[cfg(unix)]
#[test]
fn ctrl_c_ends_a_script_waiting_on_standard_input_at_once_and_runs_its_cleanup() {
    let started = std::time::Instant::now();
    let mut waiting = Command::new(ASHLY)
        .args(["-e", "(require (ashly os)) (fn f () (defer (print 'cleaned)) (os:input-bytes)) (f)"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("ashly runs");
    let held = waiting.stdin.take();
    std::thread::sleep(std::time::Duration::from_millis(300));
    let interrupted = Command::new("kill").args(["-INT", &waiting.id().to_string()]).status().expect("kill runs");
    assert!(interrupted.success());
    let ended = waiting.wait_with_output().expect("ashly ends");
    drop(held);
    assert!(started.elapsed() < std::time::Duration::from_secs(2), "{:?}", started.elapsed());
    assert_eq!(String::from_utf8_lossy(&ended.stdout), "cleaned\n");
    assert!(String::from_utf8_lossy(&ended.stderr).starts_with("1:56: stopped\n"), "{ended:?}");
}

#[test]
fn a_piped_repl_entry_reads_the_lines_after_it_and_leaves_the_rest_for_the_next_entry() {
    let mut repl = Command::new(ASHLY)
        .arg("--repl")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("ashly runs");
    let text = "(require (ashly os))\n(call (os:input-lines) false)\nline one\n(+ 1 2)\n";
    repl.stdin.take().expect("the REPL reads its input").write_all(text.as_bytes()).expect("the REPL takes it");
    let ended = repl.wait_with_output().expect("the REPL ends");
    assert_eq!(String::from_utf8_lossy(&ended.stdout), "true\n\"line one\"\n3\n");
}

#[test]
fn lint_runs_definitions_with_nothing_granted_but_what_its_grant_options_name() {
    let directory = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("lint-grants");
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir_all(&directory).expect("the directory is made");
    let written = directory.join("from-const.txt");
    let file = directory.join("evil.ash");
    let text =
        format!("(require (ashly file))\n(const a (file:write \"ran\" {:?} 0))\n", written.to_str().expect("text"));
    std::fs::write(&file, text).expect("the file is written");
    let refused = Command::new(ASHLY).arg("lint").arg(&file).output().expect("ashly runs");
    assert_eq!(refused.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&refused.stderr).contains(": not granted"), "{refused:?}");
    assert!(!written.exists());
    let granted =
        Command::new(ASHLY).arg("--grant-write").arg(&directory).arg("lint").arg(&file).output().expect("ashly runs");
    assert!(granted.status.success(), "{granted:?}");
    assert_eq!(std::fs::read_to_string(&written).expect("the definition ran"), "ran");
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
fn the_server_stops_what_still_runs_a_second_after_its_input_closes_and_ends() {
    let started = std::time::Instant::now();
    let requests = [r#"(:entry 1 "(+ 1 2)")"#, r#"(:entry 2 "(while true 1)")"#, r#"(:entry 3 "(+ 3 4)")"#];
    let served = served(&["--server"], &requests);
    assert!(served.status.success(), "{:?}", served.status);
    assert!(started.elapsed() < std::time::Duration::from_secs(5), "{:?}", started.elapsed());
    let messages = String::from_utf8(served.stdout).expect("messages are text");
    assert!(messages.starts_with(&framed(r#"(:ok 1 ("3" 0))"#)), "{messages}");
    assert!(messages.contains(&framed(r#"(:error 3 "1:1: stopped")"#)), "{messages}");
    assert!(messages.ends_with(&framed(r#"(:error 2 "1:1: stopped")"#)), "{messages}");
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

fn ran(arguments: &[&str], input: &str) -> Output {
    let mut ashly = Command::new(ASHLY)
        .args(arguments)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("ashly runs");
    ashly.stdin.take().expect("ashly reads its input").write_all(input.as_bytes()).expect("ashly takes its input");
    ashly.wait_with_output().expect("ashly ends")
}

fn written(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes).expect("ashly writes text")
}

#[test]
fn a_script_reads_standard_input_and_writes_standard_error_apart_from_its_output() {
    let text = "(require (ashly os)) (for (line (os:input-lines)) (print line) (os:print-error (length line))) 'done";
    let piped = ran(&["-e", text], "one\nthree\n");
    assert!(piped.status.success());
    assert_eq!((written(piped.stdout), written(piped.stderr)), ("one\nthree\ndone\n".to_owned(), "3\n5\n".to_owned()));
}

#[test]
fn prints_and_errors_sent_to_one_file_stand_in_the_order_they_were_made() {
    let path = std::env::temp_dir().join(format!("ashly-order-{}", std::process::id()));
    let file = std::fs::File::create(&path).expect("a file is made");
    let text = "(require (ashly os)) (print 1) (print 2) (os:print-error 3) (print 4) (print 5) (first 6)";
    let status = Command::new(ASHLY)
        .args(["-e", text])
        .stdout(file.try_clone().expect("the file is shared"))
        .stderr(file)
        .status()
        .expect("ashly runs");
    let written = std::fs::read_to_string(&path).expect("ashly wrote text");
    std::fs::remove_file(&path).expect("the file goes");
    assert_eq!(status.code(), Some(1));
    assert!(written.starts_with("1\n2\n3\n4\n5\n1:"), "{written}");
}

#[test]
fn what_is_printed_reaches_a_pipe_while_the_script_runs_on() {
    let started = std::time::Instant::now();
    let mut running = Command::new(ASHLY)
        .args(["-e", "(print 1) (print 2) (print 3) (while true ())"])
        .stdout(Stdio::piped())
        .spawn()
        .expect("ashly runs");
    let output = BufReader::new(running.stdout.take().expect("its output is piped"));
    let lines: Vec<String> = output.lines().take(3).collect::<Result<_, _>>().expect("ashly prints text");
    let took = started.elapsed();
    running.kill().expect("ashly is ended");
    running.wait().expect("ashly ends");
    assert_eq!(lines, ["1", "2", "3"]);
    assert!(took < std::time::Duration::from_secs(5), "{took:?}");
}

#[cfg(all(unix, not(target_os = "freebsd")))]
#[test]
fn prints_to_anything_but_a_terminal_are_written_in_blocks() {
    use std::os::fd::OwnedFd;
    use std::os::unix::net::UnixDatagram;
    use std::time::Duration;
    let (read, write) = UnixDatagram::pair().expect("a pair of sockets");
    read.set_read_timeout(Some(Duration::from_millis(50))).expect("a timeout is set");
    rustix::net::sockopt::set_socket_send_buffer_size(&write, 1 << 16).expect("a block fits a datagram");
    rustix::net::sockopt::set_socket_recv_buffer_size(&read, 1 << 16).expect("a block fits the receiving buffer");
    let mut running = Command::new(ASHLY)
        .args(["-e", "(for (i 5000) (print i))"])
        .stdout(OwnedFd::from(write))
        .spawn()
        .expect("ashly runs");
    let (mut writes, mut written, mut block) = (0, 0, vec![0; 65_536]);
    loop {
        match read.recv(&mut block) {
            Ok(length) => (writes, written) = (writes + 1, written + length),
            Err(_) if running.try_wait().expect("ashly is waited for").is_some() => break,
            Err(_) => {}
        }
    }
    assert_eq!(written, "()\n".len() + (0..5000).map(|i: u32| i.to_string().len() + 1).sum::<usize>());
    assert!(writes < 50, "{writes}");
}

#[test]
fn an_exit_ends_the_run_with_its_status_showing_nothing_and_loading_nothing_after_it() {
    let exits = ran(&["-e", "(require (ashly os)) (print 'before) (os:exit 3)", "-e", "(print 'after)"], "");
    assert_eq!(exits.status.code(), Some(3));
    assert_eq!((written(exits.stdout), written(exits.stderr)), ("before\n".to_owned(), String::new()));
    let repl = ran(&["--repl"], "(require (ashly os))\n(+ 1 2)\n(os:exit 4)\n(print 'after)\n");
    assert_eq!(repl.status.code(), Some(4));
    assert_eq!(written(repl.stdout), "true\n3\n");
    let before = ran(&["-e", "(require (ashly os)) (os:exit 5)", "--repl"], "(print 'entered)\n");
    assert_eq!((before.status.code(), written(before.stdout)), (Some(5), String::new()));
}

#[test]
fn a_repl_entry_reading_standard_input_takes_the_lines_typed_after_it() {
    let repl = ran(&["--repl"], "(require (ashly os))\n(next (os:input-lines))\nread me\n(+ 1 2)\n");
    assert_eq!(written(repl.stdout), "true\n\"read me\"\n3\n");
}

#[test]
fn script_runs_a_file_of_any_name_passing_it_every_word_after_it_and_shows_no_last_value() {
    let script = "src/tests/files/paths/script";
    let words = ran(&["--script", script, "a", "--", "-e"], "");
    assert!(words.status.success(), "{}", written(words.stderr));
    assert_eq!(written(words.stdout), "(\"a\" \"--\" \"-e\")\n");
    let none = ran(&["-e", "(+ 1 2)", "--script", script], "");
    assert_eq!(written(none.stdout), "()\n");
}

#[test]
fn the_server_gives_no_input_sends_standard_error_as_output_and_serves_on_after_an_exit() {
    let served = served(
        &["--server"],
        &[
            r#"(:entry 1 "(require (ashly os))")"#,
            r#"(:entry 2 "(os:print-error 'oops) (os:exit 3)")"#,
            r#"(:entry 3 "(os:input-bytes)")"#,
            "(:debug-restart 5 1 0)",
            r#"(:entry 4 "(os:terminal? :error)")"#,
        ],
    );
    assert!(served.status.success(), "{:?}", served.status);
    let messages = [
        r#"(:ok 1 ("true" 0))"#,
        "(:output \"oops\n\")",
        r#"(:error 2 "1:24: exited with status 3")"#,
        r#"(:debug 1 "1:1: no standard input" (("abort" "Return to the top level")) ((0 "top level")) 0)"#,
        "(:ok 5 ())",
        "(:debug-end 1)",
        r#"(:error 3 "1:1: no standard input")"#,
        r#"(:ok 4 ("false" 1))"#,
    ];
    assert_eq!(written(served.stdout), messages.map(framed).concat());
}

fn tested(directory: &str, arguments: &[&str]) -> Output {
    Command::new(ASHLY).current_dir(directory).arg("test").args(arguments).output().expect("ashly runs")
}

#[test]
fn test_loads_the_files_below_a_directory_and_runs_their_tests_showing_each_failure() {
    let ran = tested(".", &["src/tests/files/testing"]);
    assert_eq!(ran.status.code(), Some(1));
    assert_eq!(written(ran.stdout), "main ran\n2 passed, 2 failed, 1 file not loaded\n");
    let at = "src/tests/files/testing";
    let failures = format!(
        "{at}/sub/broken.ash:4:1: first of ()\n\n\
         roll-stays-in-range failed\n\
         {at}/dice.ash:10:3: assertion failed: (<= 1 (roll 6) 6), as (<= 1 7 6)\n  \
         in roll-stays-in-range at {at}/dice.ash:10:3\n\n\
         checks-by-a-helper failed\n\
         {at}/dice.ash:16:3: assertion failed: (= n 2), as (= 7 2)\n  \
         in checked at {at}/dice.ash:16:3, reached by tail calls, the last at {at}/dice.ash:19:3\n\n"
    );
    assert_eq!(written(ran.stderr), failures);
}

#[test]
fn test_without_a_path_walks_the_working_directory_and_n_runs_the_tests_whose_names_hold_a_text() {
    let ran = tested("src/tests/files/testing", &["-n", "CLAMP", "-n", "from-main"]);
    assert_eq!(
        (ran.status.code(), written(ran.stdout)),
        (Some(1), "main ran\n2 passed, 1 file not loaded\n".to_owned())
    );
    let one = tested("src/tests/files/testing", &["-n", "clamp", "dice.ash"]);
    assert_eq!(
        (one.status.code(), written(one.stdout), written(one.stderr)),
        (Some(0), "1 passed\n".to_owned(), String::new())
    );
    let none = tested("src/tests/files/testing", &["-n", "nothing", "dice.ash", "main.ash", "dice.ash"]);
    assert_eq!((none.status.code(), written(none.stdout)), (Some(0), "main ran\nno tests\n".to_owned()));
}

#[test]
fn test_refuses_a_path_naming_nothing_or_no_ash_file_before_anything_loads() {
    let missing = tested("src/tests/files/testing", &["dice.ash", "nope.ash"]);
    assert_eq!((missing.status.code(), written(missing.stdout)), (Some(1), String::new()));
    assert!(written(missing.stderr).starts_with("nope.ash: "));
    let text = tested("src/tests/files/testing", &["dice.ash", "notes.txt"]);
    assert_eq!((text.status.code(), written(text.stderr)), (Some(1), "notes.txt: not an .ash file\n".to_owned()));
}

#[test]
fn an_exit_in_a_test_ends_the_run_with_its_status_and_no_counts() {
    let exits = ran(&["test", "src/tests/files/exits.ash"], "");
    assert_eq!(
        (exits.status.code(), written(exits.stdout), written(exits.stderr)),
        (Some(4), String::new(), String::new())
    );
}

fn laid_out(directory: &std::path::Path, arguments: &[&str]) -> Output {
    Command::new(ASHLY).current_dir(directory).arg("fmt").args(arguments).output().expect("ashly runs")
}

#[test]
fn fmt_lays_out_files_in_place_and_check_lists_those_it_would_change() {
    let directory = std::env::temp_dir().join(format!("ashly-fmt-{}", std::process::id()));
    std::fs::create_dir_all(directory.join("sub")).expect("the directory is made");
    let file = |name: &str, text: &str| std::fs::write(directory.join(name), text).expect("the file is written");
    file("laid.ash", "(f a)\n");
    file("sub/loose.ash", "( f  a )");
    file("sub/broken.ash", "(f");
    file("notes.txt", "( f )");
    let checked = laid_out(&directory, &["--check", "laid.ash", "sub"]);
    assert_eq!(
        (checked.status.code(), written(checked.stdout), written(checked.stderr)),
        (Some(1), "sub/loose.ash\n".to_owned(), "sub/broken.ash:1:1: unclosed list\n".to_owned())
    );
    assert_eq!(std::fs::read_to_string(directory.join("sub/loose.ash")).expect("the file is there"), "( f  a )");
    let refused = laid_out(&directory, &["laid.ash", "notes.txt"]);
    assert_eq!((refused.status.code(), written(refused.stderr)), (Some(1), "notes.txt: not an .ash file\n".to_owned()));
    let laid = laid_out(&directory, &["laid.ash", "sub"]);
    assert_eq!((laid.status.code(), written(laid.stdout)), (Some(1), String::new()));
    assert_eq!(std::fs::read_to_string(directory.join("sub/loose.ash")).expect("the file is there"), "(f a)\n");
    assert_eq!(std::fs::read_to_string(directory.join("sub/broken.ash")).expect("the file is there"), "(f");
    std::fs::remove_file(directory.join("sub/broken.ash")).expect("the file is removed");
    let clean = laid_out(&directory, &["--check", "laid.ash", "sub"]);
    assert_eq!((clean.status.code(), written(clean.stdout)), (Some(0), String::new()));
    std::fs::remove_dir_all(&directory).expect("the directory is removed");
}

#[test]
fn fmt_without_a_path_lays_out_standard_input_on_standard_output() {
    let laid = ran(&["fmt"], "( f\n a )");
    assert_eq!((laid.status.code(), written(laid.stdout)), (Some(0), "(f a)\n".to_owned()));
    let checked = ran(&["fmt", "--check"], "( f a )");
    assert_eq!((checked.status.code(), written(checked.stdout)), (Some(1), String::new()));
    assert_eq!(ran(&["fmt", "--check"], "(f a)\n").status.code(), Some(0));
    let refused = ran(&["fmt"], "\n(f");
    assert_eq!((refused.status.code(), written(refused.stderr)), (Some(1), "2:1: unclosed list\n".to_owned()));
}

#[test]
fn lint_loads_files_running_only_their_definitions_and_prints_each_warning_with_its_place() {
    let linted = ran(&["lint", "src/tests/files/linting"], "");
    let at = "src/tests/files/linting";
    assert_eq!(
        (linted.status.code(), written(linted.stdout), written(linted.stderr)),
        (
            Some(1),
            format!(
                "{at}/helper.ash:4:9: unused local: unused\n\
                 {at}/main.ash:1:1: unused require: os\n\
                 {at}/main.ash:4:11: unused local: punctuation\n\
                 {at}/main.ash:7:15: wrong number of arguments: greet\n"
            ),
            format!("{at}/broken.ash:1:7: unclosed list\n\n")
        )
    );
    let main = Command::new(ASHLY).current_dir(at).args(["lint", "main.ash"]).output().expect("ashly runs");
    assert_eq!(written(main.stdout).lines().next(), Some("main.ash:1:1: unused require: os"));
    let clean = ran(&["lint", "src/tests/files/testing/dice.ash"], "");
    assert_eq!(
        (clean.status.code(), written(clean.stdout), written(clean.stderr)),
        (Some(0), String::new(), String::new())
    );
}

#[test]
fn profile_reports_on_standard_error_once_the_runner_ends_and_flame_writes_its_file() {
    let directory = std::env::temp_dir().join(format!("ashly-flame-{}", std::process::id()));
    std::fs::create_dir_all(&directory).expect("a directory for the flame graph");
    let flame = directory.join("run.folded");
    let flame = flame.to_str().expect("a UTF-8 path");
    let text = "(fn nap () (sleep 0.3) (list 1)) (nap)";
    let profiled = ran(&["--profile", "--flame", flame, "-e", text], "");
    assert!(profiled.status.success());
    assert_eq!(written(profiled.stdout), "(1)\n");
    let report = written(profiled.stderr);
    let mut lines = report.lines();
    assert!(lines.next().is_some_and(|line| line.ends_with(" ms profiled")), "{report}");
    let header = lines.next().map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "));
    assert_eq!(header.as_deref(), Some("own ms own % total ms total % function place"));
    let lines: Vec<String> = report.lines().map(|line| line.split_whitespace().collect::<Vec<_>>().join(" ")).collect();
    assert!(lines.iter().any(|line| line.contains(" sleep ashly:")), "{report}");
    let made = lines.iter().position(String::is_empty).map(|blank| &lines[blank + 1..]);
    assert_eq!(
        made,
        Some(&["count kind function place", "1 list list written in Rust", "1 fn top level 1:1"].map(String::from)[..])
    );
    let folded = std::fs::read_to_string(flame).expect("the flame graph is written");
    assert!(folded.lines().any(|line| line.starts_with("top level 1:")), "{folded}");
    std::fs::remove_dir_all(&directory).expect("the directory is removed");
    let failed = ran(&["--flame", "no/such/directory/run.folded", "-e", "(+ 1 2)"], "");
    assert_eq!((failed.status.code(), written(failed.stdout)), (Some(1), "3\n".to_owned()));
    assert!(written(failed.stderr).starts_with("ashly: no/such/directory/run.folded: "));
    let erred = ran(&["--profile", "-e", "(first 1)"], "");
    assert_eq!(erred.status.code(), Some(1));
    assert!(written(erred.stderr).contains(" ms profiled\n"));
}
