mod interrupt;
mod repl;
mod server;

use std::ffi::OsString;
use std::io::{self, IsTerminal, Write};
use std::path::{Component, Path, PathBuf};
use std::process::{self, ExitCode};
use std::{env, fs};

use ashly::{HostValue, Interpreter, Shown, check_module};
use mimalloc::MiMalloc;

use repl::Console;

#[global_allocator]
static ALLOCATOR: MiMalloc = MiMalloc;

const DEPTH_LIMIT: usize = 100_000;
const DISASSEMBLE: &str = "--disassemble";
const PASSED: &str = "--";
const REPL: &str = "--repl";
const ROOT: &str = "--root";
const SERVER: &str = "--server";
const TEXT: &str = "-e";
const USAGE: &str = "usage: ashly [--disassemble] [--root <directory>] (--repl | --server <socket> | <file.ash> | -e <forms>)... [-- <argument>...]";

struct Program {
    disassembles: bool,
    converses: bool,
    serves: Option<PathBuf>,
    root: PathBuf,
    sources: Vec<Source>,
    arguments: Vec<OsString>,
}

struct Source {
    module: Option<String>,
    text: String,
}

fn main() -> ExitCode {
    let shown = env::current_dir()
        .map_err(|error| error.to_string())
        .and_then(|working| read(env::args_os().skip(1).collect(), &working))
        .and_then(|program| match &program.serves {
            Some(socket) => serve(&program, socket),
            None if program.converses => converse(&program),
            None => run(&program),
        });
    match shown {
        Ok(shown) => {
            print!("{shown}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn converse(program: &Program) -> Result<String, String> {
    let mut interpreter = interpreter(program, io::stdout().is_terminal());
    interpreter.load_repl();
    let input = io::stdin().lock();
    let prompts = input.is_terminal();
    if prompts {
        interrupt::sets(interpreter.stop_flag());
    }
    if let Err(error) = load(&mut interpreter, &program.sources) {
        eprintln!("{error}");
    }
    let (output, errors) = (io::stdout(), io::stderr());
    let mut console = Console { input, output, errors, prompts, shows_values: !program.disassembles };
    console.run(&mut interpreter).map_err(|error| error.to_string())?;
    Ok(String::new())
}

fn serve(program: &Program, socket: &Path) -> Result<String, String> {
    let mut interpreter = interpreter(program, true);
    interpreter.load_repl();
    if let Err(error) = load(&mut interpreter, &program.sources) {
        eprintln!("{error}");
    }
    server::serve(&mut interpreter, socket, &program.root).map_err(|error| format!("{}: {error}", socket.display()))?;
    Ok(String::new())
}

fn interpreter(program: &Program, screen: bool) -> Interpreter {
    let mut interpreter = Interpreter::new(&program.root, DEPTH_LIMIT);
    interpreter.pass_arguments(program.arguments.iter().cloned());
    if screen {
        interpreter.print_on_screen(write_out);
    } else {
        interpreter.print(write_out);
    }
    if program.disassembles {
        interpreter.disassemble(|listing| println!("{listing}"));
    }
    interpreter
}

fn write_out(text: &str) {
    let mut output = io::stdout().lock();
    if output.write_all(text.as_bytes()).and_then(|()| output.flush()).is_err() {
        process::exit(1);
    }
}

fn run(program: &Program) -> Result<String, String> {
    let mut interpreter = interpreter(program, io::stdout().is_terminal());
    let last = load(&mut interpreter, &program.sources)?;
    Ok(if program.disassembles { String::new() } else { format!("{}\n", Shown(&last)) })
}

fn read(words: Vec<OsString>, working: &Path) -> Result<Program, String> {
    let (mut disassembles, mut converses, mut serves, mut root, mut given) = (false, false, None, None, Vec::new());
    let mut words = words.into_iter();
    let mut next = || words.next().map(text).transpose();
    let mut arguments = Vec::new();
    while let Some(word) = next()? {
        match word.as_str() {
            PASSED => {
                arguments.extend(words);
                break;
            }
            DISASSEMBLE if given.is_empty() => disassembles = true,
            REPL if given.is_empty() => converses = true,
            SERVER if given.is_empty() => serves = Some(PathBuf::from(next()?.ok_or(USAGE)?)),
            ROOT if given.is_empty() => root = Some(PathBuf::from(next()?.ok_or(USAGE)?)),
            TEXT => given.push((None, next()?.ok_or(USAGE)?)),
            _ => given.push((Some(word), String::new())),
        }
    }
    if given.is_empty() && !converses && serves.is_none() {
        return Err(USAGE.to_owned());
    }
    let first = given.iter().find_map(|(file, _)| file.as_ref());
    let root = root.unwrap_or_else(|| first.map_or_else(PathBuf::new, |first| root_of(Path::new(first), working)));
    let mut sources = Vec::with_capacity(given.len());
    for (file, text) in given {
        sources.push(match file {
            None => Source { module: None, text },
            Some(file) => {
                let module = module_of(Path::new(&file), &root, working).map_err(|error| format!("{file}: {error}"))?;
                let text = fs::read_to_string(&file).map_err(|error| format!("{file}: {error}"))?;
                Source { module: Some(module), text }
            }
        });
    }
    Ok(Program { disassembles, converses, serves, root, sources, arguments })
}

fn text(word: OsString) -> Result<String, String> {
    word.into_string().map_err(|word| format!("{}: not valid UTF-8", word.to_string_lossy()))
}

fn root_of(file: &Path, working: &Path) -> PathBuf {
    let inside = whole(file, working).starts_with(whole(Path::new(""), working));
    if inside { PathBuf::new() } else { file.parent().map(Path::to_owned).unwrap_or_default() }
}

fn module_of(file: &Path, root: &Path, working: &Path) -> Result<String, String> {
    let (file, root) = (whole(file, working), whole(root, working));
    let inside = file.strip_prefix(&root).map_err(|_| format!("outside the root {}", root.display()))?;
    let module = inside.to_string_lossy();
    let module = module.strip_suffix(".ash").ok_or("not an .ash file")?;
    check_module(module).map_err(|error| error.message())?;
    Ok(module.to_owned())
}

fn whole(path: &Path, working: &Path) -> PathBuf {
    let mut whole = PathBuf::new();
    for part in working.join(path).components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                whole.pop();
            }
            part => whole.push(part),
        }
    }
    whole
}

fn load(interpreter: &mut Interpreter, sources: &[Source]) -> Result<HostValue, String> {
    let nothing = HostValue::list([]).map_err(|error| error.to_string())?;
    sources.iter().try_fold(nothing, |_, Source { module, text }| {
        let loaded = match module {
            Some(module) => interpreter.load_module(module, text),
            None => interpreter.load(text),
        };
        loaded.map_err(|error| error.to_string())
    })
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;
    use std::path::{Path, PathBuf};

    use super::{DEPTH_LIMIT, Program, Source, USAGE, read, run};

    const FILES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/src/tests/files");

    fn loaded(sources: &[(&str, &str)]) -> Result<String, String> {
        let source = |&(module, text): &(&str, &str)| Source { module: Some(module.to_owned()), text: text.to_owned() };
        let sources = sources.iter().map(source).collect();
        let arguments = Vec::new();
        run(&Program { disassembles: false, converses: false, serves: None, root: PathBuf::new(), sources, arguments })
            .map(|shown| shown.trim_end().to_owned())
    }

    fn ran_in(working: &str, arguments: &[&str]) -> Result<String, String> {
        let program = read(arguments.iter().map(OsString::from).collect(), Path::new(working))?;
        run(&program).map(|shown| shown.trim_end().to_owned())
    }

    fn ran(arguments: &[&str]) -> Result<String, String> {
        ran_in(env!("CARGO_MANIFEST_DIR"), arguments)
    }

    #[test]
    fn later_files_see_the_definitions_of_earlier_ones_and_the_last_value_prints() {
        assert_eq!(
            loaded(&[("a", "(fn twice (x) (+ x x)) (export twice)"), ("b", "(#a/twice 21)")]),
            Ok("42".to_owned())
        );
    }

    #[test]
    fn an_error_names_the_file_it_came_from() {
        assert_eq!(loaded(&[("a", "1"), ("b", "\n(first ())")]), Err("b.ash:2:1: first of ()".to_owned()));
    }

    #[test]
    fn a_file_that_cannot_be_read_is_named_in_the_error() {
        assert!(ran(&["missing.ash"]).is_err_and(|error| error.starts_with("missing.ash: No such file")));
    }

    #[test]
    fn calls_wait_as_deep_as_the_depth_limit() {
        let text = format!("(fn down (n) (if (= n 1) 1 (+ 1 (down (- n 1))))) (down {DEPTH_LIMIT})");
        assert_eq!(loaded(&[("a", &text)]), Ok("100_000".to_owned()));
    }

    #[test]
    fn the_text_after_e_loads_in_place_of_a_file() {
        assert_eq!(ran(&["-e", "(+ 1 2)"]), Ok("3".to_owned()));
        assert_eq!(ran(&["-e", "(const a 1) (+ a 1)"]), Ok("2".to_owned()));
    }

    #[test]
    fn files_and_texts_load_in_the_order_given() {
        assert_eq!(ran(&["src/tests/files/late.ash", "-e", "(fn f () 'f)", "-e", "(f)"]), Ok("f".to_owned()));
        assert_eq!(ran(&["-e", "1", "src/tests/files/late.ash"]), Ok("#src/tests/files/late/late".to_owned()));
    }

    #[test]
    fn an_error_in_a_text_has_its_place_and_no_name() {
        let crossed = "src/tests/files/late.ash:2:13: first of ()\n  called from 1:47";
        assert_eq!(
            ran(&["src/tests/files/late.ash", "-e", "(require src/tests/files/late :as late) (list (#late/late))"]),
            Err(crossed.to_owned())
        );
        assert_eq!(ran(&["-e", "(first ())"]), Err("1:1: first of ()".to_owned()));
        assert_eq!(ran(&["-e", ""]), Err("1:1: no forms".to_owned()));
    }

    #[test]
    fn nothing_to_load_and_an_option_without_its_value_show_the_usage() {
        for arguments in [&[][..], &["-e", "1", "-e"], &["--root"], &["--root", "a"], &["--disassemble"]] {
            assert_eq!(ran(arguments), Err(USAGE.to_owned()));
        }
    }

    #[test]
    fn the_words_after_two_dashes_are_the_scripts_arguments_and_load_nothing() {
        let arguments = |words: &[&str]| ran(&[&["-e", "(require /os) (#/os/arguments)"], words].concat());
        assert_eq!(arguments(&[]), Ok("()".to_owned()));
        assert_eq!(arguments(&["--"]), Ok("()".to_owned()));
        assert_eq!(
            arguments(&["--", "a.ash", "two words", "--", "-e"]),
            Ok(r#"("a.ash" "two words" "--" "-e")"#.to_owned())
        );
        assert_eq!(ran(&["--", "-e", "1"]), Err(USAGE.to_owned()));
    }

    #[test]
    fn an_argument_that_is_not_utf8_is_its_bytes_and_any_other_word_is_refused() {
        let word = || OsString::from_vec(b"Bj\xf6rk".to_vec());
        let words = |before: Vec<OsString>| {
            let given = [OsString::from("-e"), OsString::from("(require /os) (#/os/arguments)")];
            read([&given[..], &before].concat(), Path::new(FILES)).map(|program| run(&program))
        };
        assert_eq!(words(vec![OsString::from("--"), word()]), Ok(Ok("([:uint8 66 106 246 114 107])\n".to_owned())));
        assert_eq!(words(vec![word()]).err(), Some("Bj\u{fffd}rk: not valid UTF-8".to_owned()));
        assert_eq!(words(vec![OsString::from("-e"), word()]).err(), Some("Bj\u{fffd}rk: not valid UTF-8".to_owned()));
    }

    #[test]
    fn with_repl_files_may_be_left_out() {
        let given = |arguments: &[&str]| {
            let read = read(arguments.iter().map(OsString::from).collect(), Path::new(FILES));
            read.map(|program| (program.converses, program.disassembles, program.sources.len()))
        };
        assert_eq!(given(&["--repl"]), Ok((true, false, 0)));
        assert_eq!(given(&["--disassemble", "--repl", "-e", "1"]), Ok((true, true, 1)));
        assert_eq!(given(&["-e", "1"]), Ok((false, false, 1)));
        assert_eq!(given(&["-e", "1", "--repl"]), Err("--repl: not an .ash file".to_owned()));
    }

    #[test]
    fn the_root_is_the_working_directory_when_the_first_file_lies_inside_it() {
        for file in ["late.ash", "./late.ash", "inner/../late.ash", &format!("{FILES}/late.ash")] {
            assert_eq!(module_in(FILES, file), Ok("late".to_owned()), "{file}");
        }
        assert_eq!(module_in(FILES, "inner/up.ash"), Ok("inner/up".to_owned()));
        assert_eq!(module_in(&format!("{FILES}/inner/.."), "inner/up.ash"), Ok("inner/up".to_owned()));
    }

    #[test]
    fn the_root_is_the_first_files_directory_when_it_lies_outside_the_working_directory() {
        assert_eq!(ran_in("/elsewhere", &[&format!("{FILES}/late.ash")]), Ok("#late/late".to_owned()));
        let error = ran_in("/elsewhere", &[&format!("{FILES}/late.ash"), "-e", "(#late/late)"]);
        assert_eq!(error, Err(format!("{FILES}/late.ash:2:13: first of ()\n  called from 1:1")));
    }

    #[test]
    fn root_gives_another_root() {
        assert_eq!(ran(&["--root", "src/tests", "src/tests/files/late.ash"]), Ok("#files/late/late".to_owned()));
        assert_eq!(ran(&["--root", FILES, "-e", "(require user1/foo :as foo) (#foo/same 1 1)"]), Ok("true".to_owned()));
    }

    #[test]
    fn a_file_outside_the_root_is_refused() {
        let file = format!("{FILES}/late.ash");
        let error = format!("{file}: outside the root {FILES}/inner");
        assert_eq!(ran(&["--root", &format!("{FILES}/inner"), &file]), Err(error.clone()));
        assert_eq!(ran_in("/elsewhere", &[&format!("{FILES}/inner/up.ash"), &file]), Err(error));
    }

    #[test]
    fn a_file_that_names_no_module_is_refused() {
        let refused = [
            ("late", "not an .ash file"),
            ("Late.ash", "module names begin with a letter and hold only a-z, 0-9, - and _: Late"),
            ("1.0.ash", "module names begin with a letter and hold only a-z, 0-9, - and _: 1.0"),
            ("user.ash", "reserved name: user"),
        ];
        for (file, error) in refused {
            assert_eq!(ran(&[file]), Err(format!("{file}: {error}")));
        }
    }

    fn module_in(working: &str, file: &str) -> Result<String, String> {
        let root = super::root_of(Path::new(file), Path::new(working));
        assert_eq!(root, PathBuf::new());
        super::module_of(Path::new(file), &root, Path::new(working))
    }
}
