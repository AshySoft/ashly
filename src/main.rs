mod interrupt;
mod repl;
mod server;

use std::ffi::OsString;
use std::io::{self, IsTerminal, Write};
use std::path::{Component, Path, PathBuf};
use std::process::{self, ExitCode};
use std::{env, fs, panic, thread};

use ashly::{HostValue, Interpreter, Shown, check_module};
use mimalloc::MiMalloc;

use repl::Console;
use server::Served;

#[global_allocator]
static ALLOCATOR: MiMalloc = MiMalloc;

const DEPTH_LIMIT: usize = 100_000;
const DISASSEMBLE: &str = "--disassemble";
const PASSED: &str = "--";
const REPL: &str = "--repl";
const MODULE_PATH: &str = "--module-path";
const MODULE_PATH_SHORT: &str = "-M";
const SERVER: &str = "--server";
const STACK: usize = 8 * 1024 * 1024;
const TEXT: &str = "-e";
const VERSION: &str = "--version";
const USER_DIRECTORY: &str = "ASHLY_MODULE_PATH";
const USAGE: &str = "usage: ashly [--disassemble] [-M | --module-path <directory>] (--repl | --server | <file.ash> | -e <forms>)... [-- <argument>...]\n       ashly --version";

struct Program {
    disassembles: bool,
    converses: bool,
    serves: bool,
    root: PathBuf,
    shared: Option<PathBuf>,
    sources: Vec<Source>,
    arguments: Vec<OsString>,
}

struct Source {
    module: Option<String>,
    text: String,
}

fn main() -> ExitCode {
    let shown = thread::Builder::new()
        .stack_size(STACK)
        .spawn(started)
        .map_err(|error| error.to_string())
        .and_then(|runner| runner.join().unwrap_or_else(|panic| panic::resume_unwind(panic)));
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

fn started() -> Result<String, String> {
    let words: Vec<OsString> = env::args_os().skip(1).collect();
    if words == [VERSION] {
        return Ok(format!("ashly {}\n", env!("ASHLY_VERSION")));
    }
    env::current_dir()
        .map_err(|error| error.to_string())
        .and_then(|working| read(words, &working, env::var_os(USER_DIRECTORY)))
        .map(|program| Program { shared: shared_directory(), ..program })
        .and_then(|program| match (program.serves, program.converses) {
            (true, _) => serve(&program),
            (false, true) => converse(&program),
            (false, false) => run(&program),
        })
}

fn shared_directory() -> Option<PathBuf> {
    ashly::data_dir().map(|data| data.join("ashly/modules"))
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

fn serve(program: &Program) -> Result<String, String> {
    let mut interpreter = interpreter(program, true);
    let served = Served { root: &program.root, disassembles: program.disassembles };
    let loading = |interpreter: &mut Interpreter| {
        interpreter.load_repl();
        if let Err(error) = load(interpreter, &program.sources) {
            eprintln!("{error}");
        }
    };
    server::serve(&mut interpreter, &served, loading).map_err(|error| error.to_string())?;
    Ok(String::new())
}

fn interpreter(program: &Program, screen: bool) -> Interpreter {
    let mut interpreter = Interpreter::new(&program.root, DEPTH_LIMIT);
    if let Some(shared) = &program.shared {
        interpreter.share_modules(shared);
    }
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

fn read(words: Vec<OsString>, working: &Path, user: Option<OsString>) -> Result<Program, String> {
    let (mut disassembles, mut converses, mut serves, mut named, mut given) = (false, false, false, None, Vec::new());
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
            SERVER if given.is_empty() => serves = true,
            MODULE_PATH | MODULE_PATH_SHORT if given.is_empty() => named = Some(PathBuf::from(next()?.ok_or(USAGE)?)),
            TEXT => given.push((None, next()?.ok_or(USAGE)?)),
            VERSION => return Err(USAGE.to_owned()),
            _ => given.push((Some(word), String::new())),
        }
    }
    if given.is_empty() && !converses && !serves {
        return Err(USAGE.to_owned());
    }
    let user = match named {
        Some(named) => Some(named),
        None => user_directory(user)?,
    };
    let first = given.iter().find_map(|(file, _)| file.as_ref()).map(Path::new);
    let root = module_path(first, user.as_deref(), working);
    let mut sources = Vec::with_capacity(given.len());
    for (file, text) in given {
        sources.push(match file {
            None => Source { module: None, text },
            Some(file) => {
                let named = |error| format!("{}: {error}", slashed(Path::new(&file)));
                let module = module_of(Path::new(&file), &root, working).map_err(named)?;
                let text = fs::read_to_string(&file).map_err(|error| named(error.to_string()))?;
                Source { module: Some(module), text }
            }
        });
    }
    Ok(Program { disassembles, converses, serves, root, shared: None, sources, arguments })
}

fn user_directory(variable: Option<OsString>) -> Result<Option<PathBuf>, String> {
    match variable.map(PathBuf::from) {
        Some(path) if path.as_os_str().is_empty() => Ok(None),
        Some(path) if path.is_absolute() => Ok(Some(path)),
        Some(path) => Err(format!("{USER_DIRECTORY} is not an absolute path: {}", slashed(&path))),
        None => Ok(None),
    }
}

fn module_path(first: Option<&Path>, user: Option<&Path>, working: &Path) -> PathBuf {
    let inside = |path: &Path| user.is_some_and(|user| whole(path, working).starts_with(whole(user, working)));
    match (first, user) {
        (Some(first), Some(user)) if inside(first) => user.to_owned(),
        (Some(first), _) => first.parent().map(Path::to_owned).unwrap_or_default(),
        (None, Some(user)) if inside(Path::new("")) => user.to_owned(),
        (None, _) => PathBuf::new(),
    }
}

fn text(word: OsString) -> Result<String, String> {
    word.into_string().map_err(|word| format!("{}: not valid UTF-8", word.to_string_lossy()))
}

fn module_of(file: &Path, root: &Path, working: &Path) -> Result<String, String> {
    let (file, root) = (whole(file, working), whole(root, working));
    let inside = file.strip_prefix(&root).map_err(|_| format!("outside the module path {}", slashed(&root)))?;
    let parts: Vec<_> = inside.components().map(|part| part.as_os_str().to_string_lossy()).collect();
    let module = parts.join("/");
    let module = module.strip_suffix(".ash").ok_or("not an .ash file")?;
    check_module(module).map_err(|error| error.message())?;
    Ok(module.to_owned())
}

fn slashed(path: &Path) -> String {
    let shown = path.display().to_string();
    if cfg!(windows) { shown.replace('\\', "/") } else { shown }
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
    use std::path::{Path, PathBuf};

    use super::{DEPTH_LIMIT, Program, Source, USAGE, read, run, shared_directory, slashed};

    const FILES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/src/tests/files");
    const PATHS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/src/tests/files/paths");
    const USER: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/src/tests/files/paths/user");
    const DOWNLOADS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/src/tests/files/paths/downloads");
    const SHARING: &str = "(require @json :as json) (require /os) (list (#json/parse \"x\") #/os/module-path)";

    fn loaded(sources: &[(&str, &str)]) -> Result<String, String> {
        let source = |&(module, text): &(&str, &str)| Source { module: Some(module.to_owned()), text: text.to_owned() };
        let sources = sources.iter().map(source).collect();
        let arguments = Vec::new();
        let root = PathBuf::new();
        run(&Program { disassembles: false, converses: false, serves: false, root, shared: None, sources, arguments })
            .map(|shown| shown.trim_end().to_owned())
    }

    fn ran_in(working: &str, arguments: &[&str]) -> Result<String, String> {
        ran_with(working, None, arguments)
    }

    fn ran_with(working: &str, user: Option<&str>, arguments: &[&str]) -> Result<String, String> {
        let program =
            read(arguments.iter().map(OsString::from).collect(), Path::new(working), user.map(OsString::from))?;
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
    fn the_shared_directory_is_ashly_modules_in_the_os_data_directory() {
        let data = loaded(&[("a", "(require /os) (string #/os/data-dir \"/ashly/modules\")")]);
        assert_eq!(shared_directory().map(|shared| format!("{:?}", slashed(&shared))), data.ok());
    }

    #[test]
    #[cfg(windows)]
    fn a_file_loads_as_the_module_its_paths_parts_name_whatever_separates_them() {
        let working = Path::new(env!("CARGO_MANIFEST_DIR"));
        let module = super::module_of(Path::new(r"src\tests\files\user1\foo.ash"), Path::new(FILES), working);
        assert_eq!(module, Ok("user1/foo".to_owned()));
    }

    #[test]
    fn a_file_that_cannot_be_read_is_named_in_the_error() {
        assert!(ran(&["missing.ash"]).is_err_and(|error| error.starts_with("missing.ash: ")));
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
        assert_eq!(ran(&["-e", "1", "src/tests/files/late.ash"]), Ok("#late/late".to_owned()));
    }

    #[test]
    fn an_error_in_a_text_has_its_place_and_no_name() {
        let crossed = "src/tests/files/late.ash:2:13: first of ()\n  called from 1:31";
        assert_eq!(
            ran(&["src/tests/files/late.ash", "-e", "(require late :as late) (list (#late/late))"]),
            Err(crossed.to_owned())
        );
        assert_eq!(ran(&["-e", "(first ())"]), Err("1:1: first of ()".to_owned()));
        assert_eq!(ran(&["-e", ""]), Err("1:1: no forms".to_owned()));
    }

    #[test]
    fn nothing_to_load_and_an_option_without_its_value_show_the_usage() {
        for arguments in [&[][..], &["-e", "1", "-e"], &["-M"], &["--module-path"], &["-M", "a"], &["--disassemble"]] {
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
    fn an_argument_that_is_not_text_is_its_units_and_any_other_word_is_refused() {
        let (word, units) = not_text();
        let words = |before: Vec<OsString>| {
            let given = [OsString::from("-e"), OsString::from("(require /os) (#/os/arguments)")];
            read([&given[..], &before].concat(), Path::new(FILES), None).map(|program| run(&program))
        };
        assert_eq!(words(vec![OsString::from("--"), word()]), Ok(Ok(format!("({units})\n"))));
        assert_eq!(words(vec![word()]).err(), Some("Bj\u{fffd}rk: not valid UTF-8".to_owned()));
        assert_eq!(words(vec![OsString::from("-e"), word()]).err(), Some("Bj\u{fffd}rk: not valid UTF-8".to_owned()));
    }

    #[cfg(unix)]
    fn not_text() -> (impl Fn() -> OsString, &'static str) {
        let word = || std::os::unix::ffi::OsStringExt::from_vec(b"Bj\xf6rk".to_vec());
        (word, "[:uint8 66 106 246 114 107]")
    }

    #[cfg(windows)]
    fn not_text() -> (impl Fn() -> OsString, &'static str) {
        let word = || std::os::windows::ffi::OsStringExt::from_wide(&[66, 106, 0xD800, 114, 107]);
        (word, "[:uint16 66 106 55_296 114 107]")
    }

    #[test]
    fn with_repl_files_may_be_left_out() {
        let given = |arguments: &[&str]| {
            let read = read(arguments.iter().map(OsString::from).collect(), Path::new(FILES), None);
            read.map(|program| (program.converses, program.disassembles, program.sources.len()))
        };
        assert_eq!(given(&["--repl"]), Ok((true, false, 0)));
        assert_eq!(given(&["--disassemble", "--repl", "-e", "1"]), Ok((true, true, 1)));
        assert_eq!(given(&["-e", "1"]), Ok((false, false, 1)));
        assert_eq!(given(&["-e", "1", "--repl"]), Err("--repl: not an .ash file".to_owned()));
    }

    #[test]
    fn a_file_inside_the_user_directory_reaches_every_project_there_from_any_working_directory() {
        for working in ["/elsewhere", USER, DOWNLOADS] {
            let ran = ran_with(working, Some(USER), &[&format!("{USER}/game/main.ash"), "-e", "(#game/main/run)"]);
            assert_eq!(ran, Ok(r#"("user util/strings" "user foo")"#.to_owned()), "{working}");
        }
    }

    #[test]
    fn a_file_outside_the_user_directory_finds_the_modules_beside_it_from_any_working_directory() {
        let tool = format!("{DOWNLOADS}/tool.ash");
        for working in ["/elsewhere", USER, DOWNLOADS, &format!("{USER}/game")] {
            for user in [Some(USER), None] {
                let ran = ran_with(working, user, &[&tool]);
                assert_eq!(ran, Ok(r#"("downloads foo" "downloads subdir/bar")"#.to_owned()), "{working} {user:?}");
            }
        }
    }

    #[test]
    fn a_file_outside_the_user_directory_has_no_name_leading_into_it() {
        let ran = ran_with(USER, Some(USER), &[&format!("{DOWNLOADS}/reach.ash")]);
        let downloads = slashed(Path::new(DOWNLOADS));
        let error = format!("{downloads}/reach.ash:1:1: cannot load {downloads}/util/strings.ash: ");
        assert!(ran.as_ref().is_err_and(|ran| ran.starts_with(&error)), "{ran:?}");
    }

    #[test]
    fn with_no_file_the_module_path_is_the_user_directory_from_inside_it_and_the_working_directory_otherwise() {
        let required = |working: &str| ran_with(working, Some(USER), &["-e", "(require foo) #foo/where"]);
        for working in [USER, &format!("{USER}/game"), &format!("{USER}/game/..")] {
            assert_eq!(required(working), Ok(r#""user foo""#.to_owned()), "{working}");
        }
        assert_eq!(super::module_path(None, Some(Path::new(USER)), Path::new(DOWNLOADS)), PathBuf::new());
    }

    #[test]
    fn m_names_the_user_directory_in_place_of_the_variable() {
        let main = format!("{USER}/game/main.ash");
        for flag in ["-M", "--module-path"] {
            let ran = ran_with("/elsewhere", Some("relative"), &[flag, USER, &main, "-e", "(#game/main/run)"]);
            assert_eq!(ran, Ok(r#"("user util/strings" "user foo")"#.to_owned()), "{flag}");
        }
        let outside = ran_with("/elsewhere", None, &["-M", USER, &format!("{DOWNLOADS}/tool.ash")]);
        assert_eq!(outside, Ok(r#"("downloads foo" "downloads subdir/bar")"#.to_owned()));
        assert_eq!(ran_in(FILES, &["--root", "a"]), Err("--root: not an .ash file".to_owned()));
    }

    #[test]
    fn the_variable_is_the_user_directory_when_absolute_none_when_empty_and_refused_when_relative() {
        let required = |user: &str| ran_with(USER, Some(user), &["-e", "(require foo) #foo/where"]);
        assert_eq!(required(USER), Ok(r#""user foo""#.to_owned()));
        assert_eq!(required(&format!("{USER}/")), Ok(r#""user foo""#.to_owned()));
        assert_eq!(required("code/ashly"), Err("ASHLY_MODULE_PATH is not an absolute path: code/ashly".to_owned()));
        assert_eq!(super::user_directory(Some(OsString::new())), Ok(None));
        assert_eq!(super::user_directory(None), Ok(None));
        let error = ran_with("/elsewhere", Some(""), &[&format!("{USER}/game/main.ash")]).unwrap_err();
        let user = slashed(Path::new(USER));
        assert!(
            error.starts_with(&format!("{user}/game/main.ash:1:1: cannot load {user}/game/util/strings.ash")),
            "{error}"
        );
    }

    #[test]
    fn a_later_file_outside_the_module_path_is_refused() {
        let file = format!("{DOWNLOADS}/foo.ash");
        let error = format!("{}: outside the module path {}", slashed(Path::new(&file)), slashed(Path::new(USER)));
        assert_eq!(ran_with("/elsewhere", Some(USER), &[&format!("{USER}/foo.ash"), &file]), Err(error));
        let files = slashed(Path::new(FILES));
        let error = format!("{files}/late.ash: outside the module path {files}/inner");
        assert_eq!(ran_in("/elsewhere", &[&format!("{FILES}/inner/up.ash"), &format!("{FILES}/late.ash")]), Err(error));
    }

    #[test]
    fn whether_a_path_lies_inside_the_user_directory_is_decided_on_whole_paths() {
        let module_path = |first: Option<&str>, user: &str, working: &str| {
            super::module_path(first.map(Path::new), Some(Path::new(user)), Path::new(working))
        };
        assert_eq!(module_path(Some("game/main.ash"), USER, USER), PathBuf::from(USER));
        assert_eq!(module_path(Some("./game/../foo.ash"), USER, USER), PathBuf::from(USER));
        assert_eq!(module_path(Some("../user/foo.ash"), USER, DOWNLOADS), PathBuf::from(USER));
        assert_eq!(module_path(Some("user/foo.ash"), "user", PATHS), PathBuf::from("user"));
        assert_eq!(module_path(Some("foo.ash"), "user", PATHS), PathBuf::new());
        assert_eq!(module_path(Some("../user-two/foo.ash"), USER, USER), PathBuf::from("../user-two"));
        assert_eq!(module_path(Some("foo.ash"), USER, DOWNLOADS), PathBuf::new());
        assert_eq!(module_path(None, USER, &format!("{USER}/game")), PathBuf::from(USER));
        assert_eq!(module_path(None, USER, &format!("{USER}-two")), PathBuf::new());
    }

    #[test]
    fn the_runner_shares_the_shared_directory_and_gives_its_module_path() {
        let words = [format!("{DOWNLOADS}/foo.ash"), "-e".to_owned(), SHARING.to_owned()].map(OsString::from);
        let program = read(words.into(), Path::new("/elsewhere"), None).unwrap();
        let program = Program { shared: Some(PathBuf::from(format!("{PATHS}/shared"))), ..program };
        let shown = run(&program).map(|shown| shown.trim_end().to_owned());
        assert_eq!(shown, Ok(format!(r#"((parsed "x") "{}")"#, slashed(Path::new(DOWNLOADS)))));
        assert_eq!(ran_in(DOWNLOADS, &["-e", "(require @json)"]), Err("1:1: no shared modules here: @json".to_owned()));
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
}
