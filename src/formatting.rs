use std::io::{self, Read};
use std::path::Path;

use ashly::Interpreter;

use crate::{DEPTH_LIMIT, Failure, output, testing};

pub(crate) struct Formatting {
    pub(crate) check: bool,
    pub(crate) paths: Vec<String>,
}

pub(crate) fn run(formatting: &Formatting) -> Result<String, Failure> {
    let mut interpreter = Interpreter::new(DEPTH_LIMIT);
    interpreter.allow_modules(&ashly::BUILTIN_MODULES).expect("every builtin module is one");
    if formatting.paths.is_empty() {
        return given(&mut interpreter, formatting.check);
    }
    let (mut failed, mut changed) = (false, false);
    for (file, text) in testing::files(&formatting.paths)? {
        let laid = match interpreter.format(&text, Some(&file)) {
            Ok(laid) => laid,
            Err(error) => {
                output::tell(format!("{error}\n").as_bytes());
                failed = true;
                continue;
            }
        };
        if laid == text {
            continue;
        }
        changed = true;
        if formatting.check {
            output::print(format!("{}\n", ashly::escaped_name(&file)).as_bytes());
        } else if let Err(error) = ashly::replace_file(Path::new(&file), laid.as_bytes()) {
            output::tell(format!("{}: {error}\n", ashly::escaped_name(&file)).as_bytes());
            failed = true;
        }
    }
    if failed || (formatting.check && changed) { Err(Failure::Exit(1)) } else { Ok(String::new()) }
}

fn given(interpreter: &mut Interpreter, check: bool) -> Result<String, Failure> {
    let mut text = String::new();
    io::stdin().read_to_string(&mut text).map_err(|error| format!("standard input: {error}"))?;
    let laid = interpreter.format(&text, None).map_err(|error| error.to_string())?;
    match (check, laid == text) {
        (true, true) => Ok(String::new()),
        (true, false) => Err(Failure::Exit(1)),
        (false, _) => Ok(laid),
    }
}
