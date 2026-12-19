mod backtraces;
mod bits;
mod builtins;
mod bytes;
mod calls;
mod case;
mod catching;
mod chain;
mod compression;
mod constants;
mod core_text;
mod csv;
mod debugger;
mod decimal;
mod declarations;
mod defer;
mod disassembly;
mod embedding;
mod encodings;
mod entries;
mod exports;
mod field_types;
mod file;
mod file_streams;
mod files;
mod flatten;
mod float32;
mod for_loops;
mod format;
mod forms;
mod function_objects;
mod grants;
mod hashes;
mod host;
mod http;
mod inlined_records;
mod inspect;
mod json;
mod kinds;
mod layout;
mod lint;
mod lists;
mod literals;
mod load;
mod lookup;
mod machine_code;
mod macros;
mod math;
mod memory;
mod methods;
mod module_paths;
mod modules;
pub(crate) mod net;
mod numbers;
mod optimizing;
mod os;
mod parameter_types;
mod partition;
mod pathnames;
mod paths;
mod patterns;
mod printer;
mod printing_symbols;
mod process;
mod profile;
mod property;
mod put;
mod random;
mod reader;
mod record_vectors;
mod records;
mod regex;
mod sets;
mod shadowing;
mod shown;
mod sleep;
mod slice;
mod sort;
mod spread;
mod stamps;
mod standard;
mod stats;
mod stickers;
mod stop;
mod streams;
mod strings;
mod symbol_identity;
mod symbols;
mod tables;
mod tail;
mod temporary;
mod testing;
mod text;
mod time;
#[cfg(feature = "tls")]
mod tls;
mod toml;
mod tracing;
mod type_groups;
mod typecase;
mod unread;
mod url;
mod vectors;
mod websocket;
mod while_loops;
mod yaml;
mod zip;

use std::path::PathBuf;

use crate::{BUILTIN_MODULES, Error, HostValue, Interpreter, Value};

const DEPTH_LIMIT: usize = 100;
const LONG: usize = 20_000;
const FILES: &str = "src/tests/files";

pub(crate) fn interpreter() -> Interpreter {
    let mut interpreter = Interpreter::new(DEPTH_LIMIT);
    interpreter.allow_modules(&BUILTIN_MODULES).expect("every builtin module is one");
    interpreter.set_grants(&crate::Grants::everything());
    interpreter
}

fn packages() -> Interpreter {
    let mut interpreter = interpreter();
    interpreter.set_module_path(Some(PathBuf::from(FILES)));
    interpreter
}

fn module(interpreter: &mut Interpreter, name: &str, text: &str) -> Result<HostValue, Error> {
    interpreter.load_file(format!("{FILES}/{name}.ash"), text)
}

fn in_files(shown: &str) -> String {
    let here = format!("{}/", env!("CARGO_MANIFEST_DIR").replace('\\', "/"));
    shown.replace(&format!("{here}{FILES}/"), "").replace(&here, "").replace(&format!("{FILES}/"), "")
}

fn read(text: &str) -> String {
    match interpreter().read(text) {
        Ok(forms) => forms.iter().map(ToString::to_string).collect::<Vec<_>>().join(" "),
        Err(error) => error.to_string(),
    }
}

fn digits(count: usize) -> String {
    Value::Integer(count.try_into().unwrap()).to_string()
}

fn load(text: &str) -> String {
    shown(interpreter().load(text))
}

fn loaded_in_turn(texts: &[&str]) -> String {
    let mut interpreter = interpreter();
    shown(texts.iter().try_fold(HostValue::neutral(Value::Empty), |_, text| interpreter.load(text)))
}

pub(crate) fn unhex(text: &str) -> Vec<u8> {
    (0..text.len()).step_by(2).map(|at| u8::from_str_radix(&text[at..at + 2], 16).unwrap()).collect()
}

#[cfg(any(target_os = "linux", feature = "tls", feature = "compiled-code"))]
pub(crate) fn alone(test: &str) -> Option<std::process::Command> {
    const ALONE: &str = "ASHLY_TEST_ALONE";
    if std::env::var_os(ALONE).is_some() {
        return None;
    }
    let mut child = std::process::Command::new(std::env::current_exe().unwrap());
    child.args(["--exact", test, "--test-threads", "1"]).env(ALONE, "1");
    Some(child)
}

#[cfg(any(target_os = "linux", feature = "tls", feature = "compiled-code"))]
pub(crate) fn passed(ran: &std::process::Output) {
    let (shown, errors) = (String::from_utf8_lossy(&ran.stdout), String::from_utf8_lossy(&ran.stderr));
    assert!(ran.status.success() && shown.contains("1 passed"), "{}: {shown}{errors}", ran.status);
}

fn shown(result: Result<HostValue, Error>) -> String {
    result.map_or_else(headline, |value| value.to_string())
}

fn headline(mut error: Error) -> String {
    error.frames.clear();
    error.to_string()
}

fn traced(result: Result<HostValue, Error>) -> String {
    result.map_or_else(|error| error.to_string(), |value| value.to_string())
}
