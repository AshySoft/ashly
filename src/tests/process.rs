#[cfg(unix)]
use std::cell::RefCell;
#[cfg(unix)]
use std::fs;
#[cfg(unix)]
use std::rc::Rc;
#[cfg(unix)]
use std::sync::atomic::Ordering;
use std::sync::{Mutex, MutexGuard, PoisonError};
#[cfg(unix)]
use std::thread;
#[cfg(unix)]
use std::time::{Duration, Instant};

#[cfg(target_os = "linux")]
use super::{alone, passed};
use super::{interpreter, shown};
use crate::system::ELEMENT;

static SPAWNING: Mutex<()> = Mutex::new(());

fn one_at_a_time() -> MutexGuard<'static, ()> {
    SPAWNING.lock().unwrap_or_else(PoisonError::into_inner)
}

fn process(text: &str) -> String {
    let _turn = one_at_a_time();
    shown(interpreter().load(&format!("(require (ashly process))\n{text}")))
}

#[cfg(unix)]
fn complaining(text: &str) -> (String, String) {
    let _turn = one_at_a_time();
    let mut interpreter = interpreter();
    let errors = Rc::new(RefCell::new(String::new()));
    let into = Rc::clone(&errors);
    interpreter.print_errors(move |piece| into.borrow_mut().push_str(piece));
    let value = shown(interpreter.load(&format!("(require (ashly process))\n{text}")));
    (value, errors.take())
}

fn not_a_path() -> String {
    format!("2:1: not of type :string or (vector :{}): 3", ELEMENT.name())
}

fn kind(text: &str) -> String {
    process(&format!("(try {text} (fn (e kind) kind))"))
}

#[test]
fn a_command_is_a_list_of_words_naming_a_program() {
    assert_eq!(process("(process:run ())"), "2:1: no program");
    assert_eq!(kind("(process:run ())"), ":value");
    assert_eq!(process("(process:run \"ls\")"), "2:1: not of type :list: \"ls\"");
    assert_eq!(process("(process:run (list \"ls\" 3))"), not_a_path());
    assert_eq!(kind("(process:run (list \"ls\" 3))"), ":type");
    assert_eq!(process("(process:run (list (string \"a\" (character 0) \"b\")))"), "2:1: holds a NUL: \"a\\u0000b\"");
}

#[test]
fn a_program_that_cannot_start_is_a_system_error_naming_it() {
    let shown = process("(process:run (list \"ashly-no-such-program\"))");
    assert!(shown.starts_with("2:1: cannot run ashly-no-such-program: "), "{shown}");
    assert_eq!(kind("(process:run (list \"ashly-no-such-program\"))"), ":system");
}

#[test]
fn options_refuse_values_of_other_types() {
    assert_eq!(
        process("(process:run (list \"ls\") :input 3)"),
        "2:1: not of type :string, (vector :uint8) or :process: 3"
    );
    assert_eq!(process("(process:run (list \"ls\") :directory 3)"), not_a_path());
    assert_eq!(process("(process:run (list \"ls\") :environment (list 1))"), "2:1: not of type :table: (1)");
}

#[test]
fn an_environment_names_variables_without_an_equals_sign_or_a_nul() {
    for name in ["\"\"", "\"A=B\"", "\"A=\""] {
        let text = format!("(process:run (list \"ls\") :environment {{{name} \"1\"}})");
        assert_eq!(process(&text), format!("2:1: not a variable name: {name}"));
        assert_eq!(kind(&text), ":value");
    }
    let nul = "(process:run (list \"ls\") :environment {\"A\" (string \"1\" (character 0))})";
    assert_eq!(process(nul), "2:1: holds a NUL: \"1\\u0000\"");
    assert_eq!(process("(process:run (list \"ls\") :environment {:a \"1\"})"), "2:1: not of type :string: :a");
}

#[test]
fn the_environment_is_a_table_of_strings_read_when_the_module_loads() {
    let text = "(list (type process:environment) (string? (get process:environment \"PATH\"))
                      (has-key? process:environment \"ASHLY-NO-SUCH-VARIABLE\")
                      (every? 'string? (keys process:environment)))";
    assert_eq!(process(text), "(:table true false true)");
    assert!(process("(get process:environment \"ASHLY-NO-SUCH-VARIABLE\")").starts_with("2:1: "));
}

#[cfg(unix)]
#[test]
fn run_gives_a_programs_output_and_feeds_it_input() {
    assert_eq!(process("(process:run (list \"echo\" \"hello world\"))"), "\"hello world\n\"");
    assert_eq!(process("(process:run (list \"sort\") :input \"b\na\n\")"), "\"a\nb\n\"");
    assert_eq!(process("(process:run (list \"cat\") :input (vector :uint8 104 105))"), "\"hi\"");
    assert_eq!(process("(process:run (list \"cat\"))"), "\"\"");
    assert_eq!(process("(length (process:run (list \"seq\" \"1\" \"100000\")))"), "588_895");
}

#[cfg(unix)]
#[test]
fn run_raises_for_a_status_other_than_zero_and_wait_never_does() {
    assert_eq!(process("(process:run (list \"sh\" \"-c\" \"exit 3\"))"), "2:1: sh exited with status 3");
    assert_eq!(kind("(process:run (list \"sh\" \"-c\" \"exit 3\"))"), ":system");
    let data = "(try (process:run (list \"sh\" \"-c\" \"exit 3\")) (fn (e k) (get e :data)))";
    assert_eq!(process(data), "{:status 3}");
    let missing = "(try (process:run (list \"no-such-program-here\")) (fn (e k) (has-key? e :data)))";
    assert_eq!(process(missing), "false");
    let waited = "(process:wait (process:start (list \"sh\" \"-c\" \"echo out; exit 3\")))";
    assert_eq!(process(waited), "{:status 3 :output \"out\n\"}");
    let killed = "(get (process:wait (process:start (list \"sh\" \"-c\" \"kill -9 $$\"))) :status)";
    assert_eq!(process(killed), "137");
}

#[cfg(unix)]
#[test]
fn output_that_is_not_valid_utf8_is_an_error_naming_its_bytes() {
    let text = "(process:run (list \"cat\") :input (vector :uint8 104 255))";
    assert_eq!(process(text), "2:1: not valid UTF-8: [104 255]");
    assert_eq!(kind(text), ":value");
    let line = "(next (process:lines (process:start (list \"cat\") :input (vector :uint8 255 10))))";
    assert_eq!(process(line), "2:1: not valid UTF-8: [255]");
}

#[cfg(unix)]
#[test]
fn lines_streams_output_and_write_feeds_input() {
    let text = "(let ((p (process:start (list \"cat\"))))
                  (process:write p \"one\ntwo\n\")
                  (list (next (process:lines p)) (process:write p (vector :uint8 51 10)) (next (process:lines p))
                        (process:wait p) p))";
    let shown = process(text);
    assert!(shown.starts_with("(\"one\" [51 10] \"two\" {:status 0 :output \"3\n\"} #[closed process "));
    assert!(shown.ends_with(" cat])"), "{shown}");
    let ends = "(let ((cr (character 13))) (collect (process:lines (process:start (list \"cat\") :input (string \"a\" cr \"\nb\n\nc\")))))";
    assert_eq!(process(ends), "(\"a\" \"b\" \"\" \"c\")");
}

#[cfg(unix)]
#[test]
fn a_process_given_input_takes_no_writes_and_a_closed_input_fails_a_write() {
    let given = "(process:write (process:start (list \"cat\") :input \"x\") \"y\")";
    assert!(process(given).contains(": input given at start: #[process "), "{}", process(given));
    assert_eq!(kind(given), ":value");
    let closed = "(let ((p (process:start (list \"sh\" \"-c\" \"exec 0<&-; echo closed; sleep 5\"))))
                    (next (process:lines p))
                    (process:write p \"x\"))";
    assert!(process(closed).contains(": cannot write to #[process "), "{}", process(closed));
    assert_eq!(kind(closed), ":system");
}

#[cfg(unix)]
#[test]
fn input_given_a_process_pipes_its_output_in() {
    assert_eq!(
        process("(process:run (list \"sort\") :input (process:start (list \"printf\" \"b\na\n\")))"),
        "\"a\nb\n\""
    );
    assert_eq!(process("(process:run (list \"head\" \"-1\") :input (process:start (list \"yes\")))"), "\"y\n\"");
    let waited = "(let ((p (process:start (list \"sh\" \"-c\" \"echo a; exit 4\"))))
                    (list (process:run (list \"cat\") :input p) (process:wait p)))";
    assert_eq!(process(waited), "(\"a\n\" {:status 4 :output \"\"})");
    let read = "(let ((p (process:start (list \"printf\" \"a\nb\n\")))) (next (process:lines p)) (process:start (list \"cat\") :input p))";
    assert!(process(read).contains(": its output has been read: #[process "), "{}", process(read));
    let again = "(let ((p (process:start (list \"echo\")))) (process:start (list \"cat\") :input p) (process:start (list \"cat\") :input p))";
    assert!(process(again).contains(": its output goes to another process: "), "{}", process(again));
    let lines = "(let ((p (process:start (list \"echo\"))) (q (process:start (list \"cat\") :input p))) (list q (next (process:lines p))))";
    assert!(process(lines).contains(": its output goes to another process: "), "{}", process(lines));
    assert_eq!(kind(lines), ":value");
}

#[test]
fn a_program_that_cannot_start_leaves_the_output_of_the_process_given_as_its_input_unread() {
    let text = "(let ((a (process:start (list \"sort\") :input \"kept\n\")))
                  (try (process:start (list \"ashly-no-such-program\") :input a) (fn (e kind) kind))
                  (collect (process:lines a)))";
    assert_eq!(process(text), "(\"kept\")");
}

#[test]
fn a_feeder_ends_once_the_program_it_feeds_has_ended_without_reading() {
    let feeder = "(process:start (list \"sort\") :input (join (take (repeat \"line\n\") 40000)))";
    let ended = if cfg!(windows) { "(list \"cmd\" \"/c\" \"exit 0\")" } else { "(list \"true\")" };
    let text = format!(
        "(let ((a {feeder}) (b (process:start {ended} :input a))) (process:wait b) (>= (get (process:wait a) :status) 0))"
    );
    assert_eq!(process(&text), "true");
}

#[cfg(unix)]
#[test]
fn a_wait_serves_the_input_and_error_output_of_each_process_feeding_its_program() {
    let fed = "(process:start (list \"sh\" \"-c\" \"cat; echo fed >&2\") :input (fill :uint8 300000))";
    let text = format!(
        "(process:run (list \"sh\" \"-c\" \"wc -c | tr -d ' '\") :input (process:start (list \"cat\") :input {fed}))"
    );
    assert_eq!(complaining(&text), ("\"300000\n\"".to_owned(), "fed\n".to_owned()));
}

#[cfg(unix)]
#[test]
fn input_given_that_the_pipe_takes_at_once_is_ended_without_a_wait() {
    let _turn = one_at_a_time();
    let directory = "target/tests/process/ended";
    fs::create_dir_all(directory).unwrap();
    let ended = format!("{directory}/ended");
    let _ = fs::remove_file(&ended);
    let mut interpreter = interpreter();
    let program = format!("cat > {ended}.part; mv {ended}.part {ended}");
    let text = format!(
        "(require (ashly process)) (const p (process:start (list \"sh\" \"-c\" \"{program}\") :input \"fits\"))"
    );
    interpreter.load(&text).unwrap();
    let started = Instant::now();
    while fs::metadata(&ended).is_err() {
        assert!(started.elapsed() < Duration::from_secs(10), "the input was never ended");
        thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(fs::read_to_string(&ended).unwrap(), "fits");
}

#[cfg(target_os = "linux")]
#[test]
fn no_thread_serves_a_process() {
    if let Some(mut child) = alone("tests::process::no_thread_serves_a_process") {
        return passed(&child.output().unwrap());
    }
    let threads = || fs::read_dir("/proc/self/task").unwrap().count();
    let mut interpreter = interpreter();
    let before = threads();
    let text = "(require (ashly process))
                (const written (process:start (list \"cat\")))
                (const given (process:start (list \"cat\") :input (fill :uint8 300000 :with 10)))
                (const piped (process:start (list \"cat\") :input (process:start (list \"cat\") :input \"piped\n\")))
                (process:write written \"written\n\")
                (list (next (process:lines written)) (next (process:lines given)) (next (process:lines piped)))";
    assert_eq!(interpreter.load(text).unwrap().to_string(), "(\"written\" \"\" \"piped\")");
    assert_eq!(threads(), before);
}

#[cfg(unix)]
#[test]
fn error_output_is_written_where_os_print_error_writes_as_it_arrives() {
    let text = "(process:run (list \"sh\" \"-c\" \"echo first >&2; echo out; printf second >&2\"))";
    assert_eq!(complaining(text), ("\"out\n\"".to_owned(), "first\nsecond".to_owned()));
    let failed = complaining("(process:run (list \"sh\" \"-c\" \"echo why >&2; exit 1\"))");
    assert_eq!(failed, ("2:1: sh exited with status 1".to_owned(), "why\n".to_owned()));
    let streamed = "(let ((p (process:start (list \"sh\" \"-c\" \"echo a >&2; echo b; read x; echo c >&2\"))))
                      (list (next (process:lines p)) (process:wait p)))";
    assert_eq!(complaining(streamed), ("(\"b\" {:status 0 :output \"\"})".to_owned(), "a\nc\n".to_owned()));
    let broken = "(process:run (list \"sh\" \"-c\" \"printf 'a\\\\377b' >&2\"))";
    assert_eq!(complaining(broken).1, "a\u{FFFD}b");
}

#[cfg(unix)]
#[test]
fn directory_is_the_programs_working_directory_and_a_relative_program_is_found_from_it() {
    let directory = std::env::temp_dir().join(format!("ashly-process-{}", std::process::id()));
    fs::create_dir_all(&directory).unwrap();
    let script = directory.join("here.sh");
    fs::write(&script, "#!/bin/sh\npwd\n").unwrap();
    fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let real = fs::canonicalize(&directory).unwrap().display().to_string();
    let path = directory.display().to_string();
    let text = format!(
        "(list (process:run (list \"pwd\" \"-P\") :directory \"{path}\") (process:run (list \"./here.sh\") :directory \"{path}\"))"
    );
    let shown = process(&text);
    fs::remove_dir_all(&directory).unwrap();
    assert!(shown.starts_with(&format!("(\"{real}\n\" ")), "{shown}");
}

#[cfg(unix)]
#[test]
fn a_relative_program_is_found_from_a_relative_directory() {
    let directory = "target/tests/process/relative";
    fs::create_dir_all(directory).unwrap();
    let script = format!("{directory}/here.sh");
    fs::write(&script, "#!/bin/sh\necho found\n").unwrap();
    fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let run = format!("(process:run (list \"./here.sh\") :directory \"{directory}\")");
    assert_eq!(process(&run), "\"found\n\"");
}

#[cfg(unix)]
#[test]
fn a_program_is_looked_up_in_the_path_of_the_environment_it_is_given_as_rust_looks_it_up() {
    let directory = "target/tests/process/looked_up";
    fs::create_dir_all(format!("{directory}/bin")).unwrap();
    let files = [
        ("bin/ashly-tool", 0o755, "#!/bin/sh\necho $0 $1\n"),
        ("bin/ashly-plain", 0o755, "echo plain $0 $1\n"),
        ("ashly-shut", 0o644, "#!/bin/sh\n"),
    ];
    for (name, mode, text) in files {
        fs::write(format!("{directory}/{name}"), text).unwrap();
        let permissions = std::os::unix::fs::PermissionsExt::from_mode(mode);
        fs::set_permissions(format!("{directory}/{name}"), permissions).unwrap();
    }
    let bin = std::path::absolute(directory).unwrap().join("bin").to_str().unwrap().to_owned();
    let (wide, long) = (format!("/{}:{bin}", "a".repeat(300)), format!("/{}:{bin}", "b".repeat(5_000)));
    let cases = [
        ("ashly-tool", &*format!("/ashly-nowhere:{bin}")),
        ("ashly-tool", "/ashly-nowhere:bin"),
        ("ashly-tool", "bin/"),
        ("ashly-tool", ""),
        ("ashly-shut", ":/ashly-nowhere"),
        ("ashly-shut", "/ashly-nowhere:"),
        ("ashly-tool", &*wide),
        ("ashly-tool", &*long),
        ("ashly-plain", "bin"),
        (&*format!("{bin}/ashly-plain"), "bin"),
        ("ashly-none", "/ashly-nowhere"),
        ("ashly-none", "bin:ashly-shut"),
        ("ashly-none", "ashly-shut:/ashly-nowhere"),
        ("", "bin"),
    ];
    for (program, path) in cases {
        let options = format!(":environment {{\"PATH\" \"{path}\"}} :directory \"{directory}\"");
        let ours = process(&format!("(process:run (list \"{program}\" \"x\") {options})"));
        let mut command = std::process::Command::new(program);
        let theirs = match command.arg("x").env_clear().env("PATH", path).current_dir(directory).output() {
            Ok(ran) => format!("\"{}\"", String::from_utf8(ran.stdout).unwrap()),
            Err(error) => format!("2:1: cannot run {program}: {error}"),
        };
        assert_eq!(ours, theirs, "{program} in {path}");
    }
    let usual = "(process:run (list \"sh\" \"-c\" \"echo found\") :environment {})";
    assert_eq!(process(usual), "\"found\n\"");
}

#[cfg(unix)]
#[test]
fn a_program_is_ended_by_a_broken_pipe() {
    let ended = "(process:wait (process:start (list \"sh\" \"-c\" \"kill -PIPE $$; echo on\")))";
    assert_eq!(process(ended), "{:status 141 :output \"\"}");
}

#[cfg(target_os = "linux")]
#[test]
fn a_program_holds_none_of_the_descriptors_the_library_holds_for_another() {
    let held = "(require (ashly file))
        (fn held ()
          (let ((running (process:start (list \"sh\" \"-c\" \"echo $$; read line\"))))
            (let ((held (length (file:list (string \"/proc/\" (next (process:lines running)) \"/fd\")))))
              (process:kill running)
              held)))
        (let ((alone (held))
              (other (process:start (list \"cat\"))))
          (let ((beside (held)))
            (process:kill other)
            (list (>= alone 3) (= alone beside))))";
    assert_eq!(process(held), "(true true)");
}

#[cfg(unix)]
#[test]
fn environment_replaces_the_programs_whole_environment() {
    assert_eq!(process("(process:run (list \"/usr/bin/env\") :environment {\"A\" \"1\"})"), "\"A=1\n\"");
    let added = "(process:run (list \"sh\" \"-c\" \"echo $ASHLY_ADDED$HOME\") :environment (with process:environment {\"ASHLY_ADDED\" \"x\"}))";
    assert_eq!(process(added), format!("\"x{}\n\"", std::env::var("HOME").unwrap_or_default()));
    assert_eq!(process("(process:run (list \"/usr/bin/env\") :environment {})"), "\"\"");
}

#[cfg(unix)]
#[test]
fn kill_ends_a_program_and_closes_its_process_however_often_it_is_called() {
    let text = "(let ((p (process:start (list \"sleep\" \"30\")))) (list (process:kill p) (process:kill p) (type p) (= p p) p))";
    let shown = process(text);
    assert!(shown.starts_with("(() () :process true #[closed process "), "{shown}");
    let waited = "(let ((p (process:start (list \"sleep\" \"30\")))) (process:kill p) (process:wait p))";
    assert!(process(waited).contains(": closed: #[closed process "), "{}", process(waited));
    assert_eq!(process("(process:wait 3)"), "2:1: not of type :process: 3");
}

#[cfg(unix)]
fn alive(id: &str) -> bool {
    std::process::Command::new("kill").args(["-0", id]).stderr(std::process::Stdio::null()).status().unwrap().success()
}

#[cfg(unix)]
#[test]
fn a_process_nothing_holds_is_killed_and_a_defer_keeps_one_running() {
    let _turn = one_at_a_time();
    let mut interpreter = interpreter();
    let text = "(require (ashly process))
                (let ((dropped (process:start (list \"sleep\" \"30\"))))
                  (string dropped))";
    let shown = interpreter.load(text).unwrap().to_string();
    let id = shown.split(' ').nth(1).unwrap().to_owned();
    assert!(!alive(&id), "{shown}");
    let kept = "(let ((p (process:start (list \"sleep\" \"30\"))))
                  (defer (process:kill p))
                  (process:run (list \"kill\" \"-0\" (string (nth (split (string p)) 1)))))";
    assert_eq!(interpreter.load(kept).unwrap().to_string(), "\"\"");
}

#[cfg(unix)]
#[test]
fn a_stop_ends_a_wait_on_a_program_and_kills_runs() {
    for text in [
        "(process:run (list \"sleep\" \"30\"))",
        "(next (process:lines (process:start (list \"sleep\" \"30\"))))",
        "(process:wait (process:start (list \"sleep\" \"30\")))",
        "(let ((p (process:start (list \"sleep\" \"30\")))) (process:write p (fill :uint8 1000000)))",
        "(process:run (list \"yes\"))",
    ] {
        let _turn = one_at_a_time();
        let mut interpreter = interpreter();
        let flag = interpreter.stop_flag();
        let started = Instant::now();
        let shown = thread::scope(|scope| {
            scope.spawn(move || {
                thread::sleep(Duration::from_millis(150));
                flag.store(true, Ordering::Relaxed);
            });
            shown(interpreter.load(&format!("(require (ashly process))\n{text}")))
        });
        assert!(shown.ends_with(": stopped"), "{text} {shown}");
        assert!(started.elapsed() < Duration::from_secs(2), "{text} {:?}", started.elapsed());
    }
}

#[cfg(unix)]
fn asked_again_after_a_stop(program: &str, asked: &str, again: &str) -> String {
    let _turn = one_at_a_time();
    let mut interpreter = interpreter();
    let flag = interpreter.stop_flag();
    interpreter.print_errors(move |_| flag.store(true, Ordering::Relaxed));
    let started = format!("(require (ashly process)) (const p (process:start (list \"sh\" \"-c\" \"{program}\")))");
    let stopped = shown(interpreter.load(&format!("{started} {asked}")));
    assert!(stopped.ends_with(": stopped"), "{stopped}");
    shown(interpreter.load(again))
}

#[cfg(unix)]
#[test]
fn a_wait_a_stop_cuts_short_gives_the_output_it_had_read_once_asked_again() {
    let program = "echo out; exec >&-; sleep 0.2; echo stop >&2; sleep 0.3";
    let output = asked_again_after_a_stop(program, "(process:wait p)", "(get (process:wait p) :output)");
    assert_eq!(output, "\"out\n\"");
}

#[cfg(unix)]
#[test]
fn a_line_a_stop_cuts_short_is_whole_once_asked_for_again() {
    let program = "printf cut; sleep 0.2; echo stop >&2; sleep 0.3; echo ' short'; printf last";
    let lines = asked_again_after_a_stop(program, "(next (process:lines p))", "(collect (process:lines p))");
    assert_eq!(lines, "(\"cut short\" \"last\")");
}

#[cfg(unix)]
#[test]
fn a_write_a_stop_cuts_short_goes_on_once_the_script_waits() {
    let program = "echo stop >&2; sleep 0.2; wc -c | tr -d ' '";
    let write = "(process:write p (fill :uint8 1000000))";
    assert_eq!(asked_again_after_a_stop(program, write, "(get (process:wait p) :output)"), "\"1000000\n\"");
}

#[cfg(windows)]
#[test]
fn a_programs_status_is_its_exit_code_on_windows() {
    assert_eq!(process("(get (process:wait (process:start (list \"cmd\" \"/c\" \"exit 3\"))) :status)"), "3");
}

#[cfg(windows)]
#[test]
fn input_given_written_or_piped_reaches_a_program_on_windows() {
    let given = "(collect (process:lines (process:start (list \"sort\") :input \"banana\napple\n\")))";
    assert_eq!(process(given), "(\"apple\" \"banana\")");
    let sorted = "(string \"apple\" (character 13) \"\nbanana\" (character 13) \"\n\")";
    let written = "(let ((p (process:start (list \"sort\")))) (process:write p \"banana\napple\n\") (get (process:wait p) :output))";
    assert_eq!(process(&format!("(= {written} {sorted})")), "true");
    let piped = "(process:start (list \"cmd\" \"/c\" \"echo banana& echo apple\"))";
    assert_eq!(
        process(&format!("(collect (process:lines (process:start (list \"sort\") :input {piped})))")),
        "(\"apple\" \"banana\")"
    );
    let lines = "(join (take (repeat \"line\n\") 40000))";
    let twice = format!("(length (process:run (list \"sort\") :input (process:start (list \"sort\") :input {lines})))");
    assert_eq!(process(&twice), "240_000");
}
