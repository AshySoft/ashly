use std::process::ExitCode;
use std::{env, fs, thread};

use ashly::{Interpreter, Value};

const STACK: usize = 1024 * 1024 * 1024;
const DEPTH_LIMIT: usize = 100_000;

fn main() -> ExitCode {
    let paths: Vec<String> = env::args().skip(1).collect();
    if paths.is_empty() {
        eprintln!("usage: ashly <file.ash>...");
        return ExitCode::FAILURE;
    }
    let runner = thread::Builder::new().stack_size(STACK).spawn(move || run(&paths));
    match runner.map(thread::JoinHandle::join) {
        Ok(Ok(Ok(printed))) => {
            println!("{printed}");
            ExitCode::SUCCESS
        }
        Ok(Ok(Err(error))) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
        Ok(Err(_)) => ExitCode::FAILURE,
        Err(error) => {
            eprintln!("ashly: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run(paths: &[String]) -> Result<String, String> {
    let sources: Vec<(&str, String)> = paths
        .iter()
        .map(|path| {
            fs::read_to_string(path).map(|text| (path.as_str(), text)).map_err(|error| format!("{path}: {error}"))
        })
        .collect::<Result<_, _>>()?;
    load_all(&sources)
}

fn load_all(sources: &[(&str, String)]) -> Result<String, String> {
    let mut interpreter = Interpreter::new(DEPTH_LIMIT);
    let last = sources.iter().try_fold(Value::Empty, |_, (path, text)| {
        interpreter.load_named(path, text).map_err(|error| error.to_string())
    })?;
    Ok(last.to_string())
}

#[cfg(test)]
mod tests {
    use super::{load_all, run};

    #[test]
    fn later_files_see_the_definitions_of_earlier_ones_and_the_last_value_prints() {
        let sources = [("a.ash", "(fn twice (x) (+ x x))".to_owned()), ("b.ash", "(twice 21)".to_owned())];
        assert_eq!(load_all(&sources), Ok("42".to_owned()));
    }

    #[test]
    fn an_error_names_the_file_it_came_from() {
        let sources = [("a.ash", "1".to_owned()), ("b.ash", "\n(car ())".to_owned())];
        assert_eq!(load_all(&sources), Err("b.ash:2:1: car of ()".to_owned()));
    }

    #[test]
    fn a_file_that_cannot_be_read_is_named_in_the_error() {
        assert!(run(&["missing.ash".to_owned()]).is_err_and(|error| error.starts_with("missing.ash: ")));
    }
}
