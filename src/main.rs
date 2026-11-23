use std::process::ExitCode;
use std::{env, fs};

use ashly::{Interpreter, Value};

const DEPTH_LIMIT: usize = 100_000;
const DISASSEMBLE: &str = "--disassemble";
const TEXT: &str = "-e";
const USAGE: &str = "usage: ashly [--disassemble] (<file.ash> | -e <forms>)...";

struct Source {
    name: Option<String>,
    text: String,
}

fn main() -> ExitCode {
    let mut arguments: Vec<String> = env::args().skip(1).collect();
    let disassembles = arguments.first().is_some_and(|first| first == DISASSEMBLE);
    if disassembles {
        arguments.remove(0);
    }
    let mut interpreter = Interpreter::new("", DEPTH_LIMIT);
    if disassembles {
        interpreter.disassemble(|listing| println!("{listing}"));
    }
    match read(arguments).and_then(|sources| load(&mut interpreter, &sources)) {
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

fn read(arguments: Vec<String>) -> Result<Vec<Source>, String> {
    let mut sources = Vec::new();
    let mut arguments = arguments.into_iter();
    while let Some(argument) = arguments.next() {
        sources.push(if argument == TEXT {
            Source { name: None, text: arguments.next().ok_or(USAGE)? }
        } else {
            let text = fs::read_to_string(&argument).map_err(|error| format!("{argument}: {error}"))?;
            Source { name: Some(argument), text }
        });
    }
    if sources.is_empty() { Err(USAGE.to_owned()) } else { Ok(sources) }
}

fn load(interpreter: &mut Interpreter, sources: &[Source]) -> Result<Value, String> {
    sources.iter().try_fold(Value::Empty, |_, Source { name, text }| {
        let loaded = match name {
            Some(name) => interpreter.load_module(name.strip_suffix(".ash").unwrap_or(name), text),
            None => interpreter.load(text),
        };
        loaded.map_err(|error| error.to_string())
    })
}

#[cfg(test)]
mod tests {
    use ashly::Interpreter;

    use super::{DEPTH_LIMIT, Source, USAGE, load, read};

    fn loaded(sources: &[(&str, &str)]) -> Result<String, String> {
        let source = |&(name, text): &(&str, &str)| Source { name: Some(name.to_owned()), text: text.to_owned() };
        let sources: Vec<Source> = sources.iter().map(source).collect();
        load(&mut Interpreter::new("", DEPTH_LIMIT), &sources).map(|last| last.to_string())
    }

    fn run(arguments: &[&str]) -> Result<String, String> {
        let sources = read(arguments.iter().map(ToString::to_string).collect())?;
        load(&mut Interpreter::new("", DEPTH_LIMIT), &sources).map(|last| last.to_string())
    }

    #[test]
    fn later_files_see_the_definitions_of_earlier_ones_and_the_last_value_prints() {
        let sources = [("a.ash", "(fn twice (x) (+ x x))"), ("b.ash", "(a/twice 21)")];
        assert_eq!(loaded(&sources), Ok("42".to_owned()));
    }

    #[test]
    fn an_error_names_the_file_it_came_from() {
        assert_eq!(loaded(&[("a.ash", "1"), ("b.ash", "\n(car ())")]), Err("b.ash:2:1: car of ()".to_owned()));
    }

    #[test]
    fn a_file_that_cannot_be_read_is_named_in_the_error() {
        assert!(run(&["missing.ash"]).is_err_and(|error| error.starts_with("missing.ash: ")));
    }

    #[test]
    fn calls_wait_as_deep_as_the_depth_limit() {
        let text = format!("(fn down (n) (if (= n 1) 1 (+ 1 (down (- n 1))))) (down {DEPTH_LIMIT})");
        assert_eq!(loaded(&[("a.ash", &text)]), Ok(DEPTH_LIMIT.to_string()));
    }

    #[test]
    fn the_text_after_e_loads_in_place_of_a_file() {
        assert_eq!(run(&["-e", "(+ 1 2)"]), Ok("3".to_owned()));
        assert_eq!(run(&["-e", "(var a 1) (+ a 1)"]), Ok("2".to_owned()));
    }

    #[test]
    fn files_and_texts_load_in_the_order_given() {
        assert_eq!(run(&["src/tests/files/late.ash", "-e", "(fn f () 'f)", "-e", "(f)"]), Ok("f".to_owned()));
        assert_eq!(run(&["-e", "1", "src/tests/files/late.ash"]), Ok("src/tests/files/late/late".to_owned()));
    }

    #[test]
    fn an_error_in_a_text_has_its_place_and_no_name() {
        let crossed = "src/tests/files/late.ash:1:13: car of ()\n  called from 1:35";
        assert_eq!(
            run(&["src/tests/files/late.ash", "-e", "(load src/tests/files/late) (list (late/late))"]),
            Err(crossed.to_owned())
        );
        assert_eq!(run(&["-e", "(car ())"]), Err("1:1: car of ()".to_owned()));
        assert_eq!(run(&["-e", ""]), Err("1:1: no forms".to_owned()));
    }

    #[test]
    fn nothing_to_load_and_an_e_without_its_text_show_the_usage() {
        assert_eq!(run(&[]), Err(USAGE.to_owned()));
        assert_eq!(run(&["-e", "1", "-e"]), Err(USAGE.to_owned()));
    }
}
