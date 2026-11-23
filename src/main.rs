use std::process::ExitCode;
use std::{env, fs};

use ashly::{Interpreter, Value};

const DEPTH_LIMIT: usize = 100_000;
const DISASSEMBLE: &str = "--disassemble";

fn main() -> ExitCode {
    let mut paths: Vec<String> = env::args().skip(1).collect();
    let disassembles = paths.first().is_some_and(|first| first == DISASSEMBLE);
    if disassembles {
        paths.remove(0);
    }
    if paths.is_empty() {
        eprintln!("usage: ashly [{DISASSEMBLE}] <file.ash>...");
        return ExitCode::FAILURE;
    }
    let mut interpreter = Interpreter::new(DEPTH_LIMIT);
    if disassembles {
        interpreter.disassemble(|listing| println!("{listing}"));
    }
    match run(&mut interpreter, &paths) {
        Ok(_) if disassembles => ExitCode::SUCCESS,
        Ok(last) => {
            println!("{last}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

fn run(interpreter: &mut Interpreter, paths: &[String]) -> Result<Value, String> {
    let sources: Vec<(&str, String)> = paths
        .iter()
        .map(|path| {
            fs::read_to_string(path).map(|text| (path.as_str(), text)).map_err(|error| format!("{path}: {error}"))
        })
        .collect::<Result<_, _>>()?;
    load_all(interpreter, &sources)
}

fn load_all(interpreter: &mut Interpreter, sources: &[(&str, String)]) -> Result<Value, String> {
    sources
        .iter()
        .try_fold(Value::Empty, |_, (path, text)| interpreter.load_named(path, text).map_err(|error| error.to_string()))
}

#[cfg(test)]
mod tests {
    use ashly::Interpreter;

    use super::{DEPTH_LIMIT, load_all, run};

    fn load(sources: &[(&str, String)]) -> Result<String, String> {
        load_all(&mut Interpreter::new(DEPTH_LIMIT), sources).map(|last| last.to_string())
    }

    #[test]
    fn later_files_see_the_definitions_of_earlier_ones_and_the_last_value_prints() {
        let sources = [("a.ash", "(fn twice (x) (+ x x))".to_owned()), ("b.ash", "(twice 21)".to_owned())];
        assert_eq!(load(&sources), Ok("42".to_owned()));
    }

    #[test]
    fn an_error_names_the_file_it_came_from() {
        let sources = [("a.ash", "1".to_owned()), ("b.ash", "\n(car ())".to_owned())];
        assert_eq!(load(&sources), Err("b.ash:2:1: car of ()".to_owned()));
    }

    #[test]
    fn a_file_that_cannot_be_read_is_named_in_the_error() {
        let loaded = run(&mut Interpreter::new(DEPTH_LIMIT), &["missing.ash".to_owned()]);
        assert!(loaded.is_err_and(|error| error.starts_with("missing.ash: ")));
    }

    #[test]
    fn calls_wait_as_deep_as_the_depth_limit() {
        let sources = [("a.ash", format!("(fn down (n) (if (= n 1) 1 (+ 1 (down (- n 1))))) (down {DEPTH_LIMIT})"))];
        assert_eq!(load(&sources), Ok(DEPTH_LIMIT.to_string()));
    }
}
