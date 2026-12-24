use std::fs;
use std::path::Path;

use ashly::{Error, ErrorKind, Interpreter, escaped_name};

use crate::{Failure, output, slashed};

const EXTENSION: &str = ".ash";

pub(crate) struct Testing {
    pub(crate) names: Vec<String>,
    pub(crate) files: Vec<(String, String)>,
}

pub(crate) fn files(paths: &[String]) -> Result<Vec<(String, String)>, String> {
    let mut found = Vec::new();
    if paths.is_empty() {
        walked(Path::new("."), "", &mut found)?;
    }
    for path in paths {
        let shown = slashed(Path::new(path));
        let metadata = fs::metadata(path).map_err(|error| format!("{}: {error}", escaped_name(&shown)))?;
        if metadata.is_dir() {
            let named = shown.trim_end_matches('/');
            walked(Path::new(path), if named.is_empty() { "/" } else { named }, &mut found)?;
        } else if shown.ends_with(EXTENSION) {
            found.push(shown);
        } else {
            return Err(format!("{}: not an .ash file", escaped_name(&shown)));
        }
    }
    found
        .into_iter()
        .map(|file| match fs::read_to_string(&file) {
            Ok(text) => Ok((file, text)),
            Err(error) => Err(format!("{}: {error}", escaped_name(&file))),
        })
        .collect()
}

fn walked(directory: &Path, shown: &str, found: &mut Vec<String>) -> Result<(), String> {
    let cannot = |error| format!("{}: {error}", if shown.is_empty() { ".".to_owned() } else { escaped_name(shown) });
    let mut entries = Vec::new();
    for entry in fs::read_dir(directory).map_err(cannot)? {
        let entry = entry.map_err(cannot)?;
        let Ok(name) = entry.file_name().into_string() else { continue };
        if !name.starts_with('.') {
            entries.push((name, entry.file_type().map_err(cannot)?));
        }
    }
    entries.sort_unstable_by(|(one, _), (other, _)| one.cmp(other));
    for (name, kind) in entries {
        let path = if matches!(shown, "" | "/") { format!("{shown}{name}") } else { format!("{shown}/{name}") };
        if kind.is_dir() {
            walked(&directory.join(&name), &path, found)?;
        } else if kind.is_file() && name.ends_with(EXTENSION) {
            found.push(path);
        }
    }
    Ok(())
}

pub(crate) fn run(interpreter: &mut Interpreter, testing: &Testing) -> Result<String, Failure> {
    let (mut modules, mut unloaded) = (Vec::new(), 0_usize);
    for (file, text) in &testing.files {
        let module = interpreter.module_of(file);
        if !interpreter.is_loaded(&module)
            && let Err(error) = interpreter.load_file(file, text)
        {
            stopped(&error)?;
            output::tell(format!("{error}\n\n").as_bytes());
            unloaded += 1;
            continue;
        }
        if !modules.contains(&module) {
            modules.push(module);
        }
    }
    let (mut passed, mut failed) = (0_usize, 0_usize);
    for module in &modules {
        let tests = interpreter.tests(module).map_err(|error| Failure::Error(error.to_string()))?;
        for (name, test) in tests.iter().filter(|(name, _)| chosen(name, &testing.names)) {
            match interpreter.call_value(test, &[]) {
                Ok(_) => passed += 1,
                Err(error) => {
                    stopped(&error)?;
                    output::tell(format!("{name} failed\n{error}\n\n").as_bytes());
                    failed += 1;
                }
            }
        }
    }
    let counts = counted(passed, failed, unloaded);
    if failed == 0 && unloaded == 0 {
        Ok(format!("{counts}\n"))
    } else {
        output::print(format!("{counts}\n").as_bytes());
        Err(Failure::Exit(1))
    }
}

fn chosen(name: &str, names: &[String]) -> bool {
    names.is_empty() || names.iter().any(|part| name.contains(&part.to_lowercase()))
}

fn counted(passed: usize, failed: usize, unloaded: usize) -> String {
    let tests = match (passed, failed) {
        (0, 0) => "no tests".to_owned(),
        (passed, 0) => format!("{passed} passed"),
        (passed, failed) => format!("{passed} passed, {failed} failed"),
    };
    match unloaded {
        0 => tests,
        1 => format!("{tests}, 1 file not loaded"),
        unloaded => format!("{tests}, {unloaded} files not loaded"),
    }
}

pub(crate) fn stopped(error: &Error) -> Result<(), Failure> {
    match error.exit_status() {
        Some(status) => Err(Failure::Exit(status)),
        None if error.kind() == ErrorKind::Stopped => Err(Failure::Interrupted(error.to_string())),
        None => Ok(()),
    }
}
