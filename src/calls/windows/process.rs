use std::cmp::Ordering;
use std::env;
use std::ffi::{OsStr, OsString};
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::ptr;
use std::time::Duration;

use windows_sys::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_BROKEN_PIPE, ERROR_HANDLE_EOF, ERROR_IO_INCOMPLETE, ERROR_IO_PENDING, GENERIC_READ,
    GENERIC_WRITE, HANDLE, HANDLE_FLAG_INHERIT, INVALID_HANDLE_VALUE, SetHandleInformation, WAIT_FAILED, WAIT_OBJECT_0,
    WAIT_TIMEOUT,
};
use windows_sys::Win32::Globalization::{CSTR_EQUAL, CSTR_LESS_THAN, CompareStringOrdinal};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, GetFileAttributesW, INVALID_FILE_ATTRIBUTES, OPEN_EXISTING,
    PIPE_ACCESS_INBOUND, PIPE_ACCESS_OUTBOUND, ReadFile, WriteFile,
};
use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows_sys::Win32::System::Pipes::{
    CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT,
};
use windows_sys::Win32::System::SystemInformation::{GetSystemDirectoryW, GetWindowsDirectoryW};
use windows_sys::Win32::System::SystemServices::MAXIMUM_WAIT_OBJECTS;
use windows_sys::Win32::System::Threading::{
    CREATE_UNICODE_ENVIRONMENT, CreateEventW, CreateProcessW, GetCurrentProcessId, GetExitCodeProcess, INFINITE,
    PROCESS_INFORMATION, STARTF_USESTDHANDLES, STARTUPINFOW, TerminateProcess, WaitForMultipleObjects,
    WaitForSingleObject,
};

use super::files::opened;
use super::{
    BACKSLASH, DOT, File, Handle, VERBATIM, done, failed, filled, filled_path, is_separator, last_code, milliseconds,
    plain, program_file, random, usual, variable, whole, wide,
};
use crate::buffer::Buffer;
use crate::calls::{CHUNK, Lock, Program, Started, sleep};
use crate::layout::{Array, Maybe};

const QUOTE: u16 = 0x22;
const SPACE: u16 = 0x20;
const EQUALS: u16 = 0x3D;
const PERCENT: u16 = 0x25;
const PIPE: u32 = 65_536;

static TURN: Lock<()> = Lock::new(());

#[repr(C)]
pub(crate) struct Child {
    handle: Handle,
    id: u32,
    status: Maybe<i64>,
}

impl Child {
    pub(crate) fn id(&self) -> u32 {
        self.id
    }

    pub(crate) fn status(&mut self) -> io::Result<Option<i64>> {
        if self.status.get().is_none() {
            match unsafe { WaitForSingleObject(self.handle.0, 0) } {
                WAIT_TIMEOUT => {}
                WAIT_OBJECT_0 => {
                    let mut code = 0;
                    done(unsafe { GetExitCodeProcess(self.handle.0, &raw mut code) })?;
                    self.status = Maybe::Just(code.into());
                }
                _ => return Err(failed(last_code())),
            }
        }
        Ok(self.status.into())
    }
}

impl Drop for Child {
    fn drop(&mut self) {
        if self.status.get().is_none() {
            unsafe {
                TerminateProcess(self.handle.0, 1);
                WaitForSingleObject(self.handle.0, INFINITE);
            }
        }
    }
}

#[repr(C)]
pub(crate) struct Pipe {
    handle: Handle,
    event: Handle,
    place: Box<OVERLAPPED>,
    bytes: Array<u8>,
    busy: bool,
}

impl Pipe {
    pub(crate) fn wait(pipes: &[&Self], within: Duration) -> io::Result<()> {
        if pipes.iter().any(|pipe| !pipe.busy) {
            return Ok(());
        }
        let events: Vec<HANDLE> = pipes.iter().take(MAXIMUM_WAIT_OBJECTS as usize).map(|pipe| pipe.event.0).collect();
        if events.is_empty() {
            sleep(within);
            return Ok(());
        }
        let count = u32::try_from(events.len()).expect("a wait takes at most 64 events");
        match unsafe { WaitForMultipleObjects(count, events.as_ptr(), 0, milliseconds(within)) } {
            WAIT_FAILED => Err(failed(last_code())),
            _ => Ok(()),
        }
    }

    pub(crate) fn read(&mut self, into: &mut Buffer) -> Option<io::Result<usize>> {
        let read = self.turn(|pipe| {
            let length = u32::try_from(pipe.bytes.len()).expect("a chunk's length fits");
            unsafe { ReadFile(pipe.handle.0, pipe.bytes.as_mut_ptr(), length, ptr::null_mut(), &raw mut *pipe.place) }
        });
        Some(match read? {
            Ok(count) => {
                into.add(&self.bytes[..count]);
                Ok(count)
            }
            Err(ERROR_BROKEN_PIPE | ERROR_HANDLE_EOF) => Ok(0),
            Err(refused) => Err(failed(refused)),
        })
    }

    pub(crate) fn write(&mut self, bytes: &[u8]) -> Option<io::Result<usize>> {
        let written = self.turn(|pipe| {
            let count = bytes.len().min(pipe.bytes.len());
            pipe.bytes[..count].copy_from_slice(&bytes[..count]);
            let length = u32::try_from(count).expect("a chunk's length fits");
            unsafe { WriteFile(pipe.handle.0, pipe.bytes.as_ptr(), length, ptr::null_mut(), &raw mut *pipe.place) }
        });
        written.map(|written| written.map_err(failed))
    }

    fn turn(&mut self, issue: impl FnOnce(&mut Self) -> i32) -> Option<Result<usize, u32>> {
        if !self.busy {
            let issued = issue(self);
            let refused = last_code();
            if issued == 0 && refused != ERROR_IO_PENDING {
                return Some(Err(refused));
            }
            self.busy = true;
        }
        let mut count = 0;
        let done = unsafe { GetOverlappedResult(self.handle.0, &raw const *self.place, &raw mut count, 0) };
        let refused = last_code();
        if done == 0 && refused == ERROR_IO_INCOMPLETE {
            return None;
        }
        self.busy = false;
        Some(if done == 0 { Err(refused) } else { Ok(count as usize) })
    }
}

impl Drop for Pipe {
    fn drop(&mut self) {
        if self.busy {
            let mut count = 0;
            unsafe {
                CancelIoEx(self.handle.0, &raw const *self.place);
                GetOverlappedResult(self.handle.0, &raw const *self.place, &raw mut count, 1);
            }
        }
    }
}

fn pipe(ours_reads: bool) -> io::Result<(Pipe, File)> {
    const ATTEMPTS: usize = 10;
    let (direction, theirs) =
        if ours_reads { (PIPE_ACCESS_INBOUND, GENERIC_WRITE) } else { (PIPE_ACCESS_OUTBOUND, GENERIC_READ) };
    let flags = direction | FILE_FLAG_FIRST_PIPE_INSTANCE | FILE_FLAG_OVERLAPPED;
    let mode = PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS;
    let mut attempts = 0;
    loop {
        let mut drawn = [0; size_of::<u64>()];
        random(&mut drawn, false)?;
        let name = format!(r"\\.\pipe\ashly.{}.{}", unsafe { GetCurrentProcessId() }, u64::from_ne_bytes(drawn));
        let name = wide(OsStr::new(&name))?;
        let made = unsafe { CreateNamedPipeW(name.as_ptr(), flags, mode, 1, PIPE, PIPE, 0, ptr::null()) };
        if made != INVALID_HANDLE_VALUE {
            let handle = Handle(made);
            let event = unsafe { CreateEventW(ptr::null(), 1, 0, ptr::null()) };
            if event.is_null() {
                return Err(failed(last_code()));
            }
            let place = Box::new(OVERLAPPED { hEvent: event, ..OVERLAPPED::default() });
            let bytes = Array::from(vec![0; CHUNK]);
            let ours = Pipe { handle, event: Handle(event), place, bytes, busy: false };
            return Ok((ours, opened(&name, theirs, OPEN_EXISTING, 0)?));
        }
        let refused = last_code();
        attempts += 1;
        if refused != ERROR_ACCESS_DENIED || attempts == ATTEMPTS {
            return Err(failed(refused));
        }
    }
}

fn has_end(name: &[u16], end: &str) -> bool {
    let start = name.len().checked_sub(end.len());
    let lower = |unit: u16| u8::try_from(unit).map_or(unit, |byte| byte.to_ascii_lowercase().into());
    start.is_some_and(|start| name[start..].iter().map(|&unit| lower(unit)).eq(end.encode_utf16()))
}

fn existing(path: &Path) -> Option<Vec<u16>> {
    let path = usual(wide(path.as_os_str()).ok()?).ok()?;
    (unsafe { GetFileAttributesW(path.as_ptr()) } != INVALID_FILE_ATTRIBUTES).then_some(path)
}

fn located(program: &Program<'_>) -> io::Result<Vec<u16>> {
    let name = &program.words[0];
    let units: Vec<u16> = name.encode_wide().collect();
    let ends = |&unit: &u16| if units.starts_with(&VERBATIM) { unit == BACKSLASH } else { is_separator(unit) };
    if units.last().is_none_or(ends) {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "program path has no file name"));
    }
    let mut longer = name.clone();
    longer.push(".exe");
    if units.iter().any(|&unit| is_separator(unit)) {
        let longer = if has_end(&units, ".exe") { None } else { existing(Path::new(&longer)) };
        return longer.map_or_else(|| usual(wide(name)?), Ok);
    }
    let file = if units.contains(&DOT) { name } else { &longer };
    let variables = program.variables.as_deref().unwrap_or_default();
    let given = variables.iter().rfind(|(name, _)| name.eq_ignore_ascii_case("PATH")).map(|(_, path)| path);
    let beside = program_file().and_then(|file| file.parent().map(Path::to_path_buf));
    let system = filled_path(|into, size| unsafe { GetSystemDirectoryW(into, size) }).ok();
    let windows = filled_path(|into, size| unsafe { GetWindowsDirectoryW(into, size) }).ok();
    let places =
        split(given).into_iter().chain(beside).chain(system).chain(windows).chain(split(variable("PATH").as_ref()));
    let found = places.into_iter().find_map(|place| existing(&place.join(file)));
    found.ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "program not found"))
}

fn split(path: Option<&OsString>) -> Vec<PathBuf> {
    let places = path.into_iter().flat_map(env::split_paths);
    places.filter(|place| !place.as_os_str().is_empty()).collect()
}

fn is_batch_file(program: &[u16]) -> io::Result<bool> {
    let name = if program.starts_with(&VERBATIM) { program[..program.len() - 1].to_vec() } else { whole(program)? };
    Ok(has_end(&name, ".bat") || has_end(&name, ".cmd"))
}

fn command_line(words: &[OsString]) -> Vec<u16> {
    let mut line = vec![QUOTE];
    line.extend(words[0].encode_wide());
    line.push(QUOTE);
    for word in &words[1..] {
        let word: Vec<u16> = word.encode_wide().collect();
        let quoted = word.is_empty() || word.iter().any(|&unit| unit == SPACE || unit == u16::from(b'\t'));
        add_word(&mut line, &word, quoted, |unit, slashes| match unit {
            QUOTE => [BACKSLASH].repeat(slashes + 1),
            _ => Vec::new(),
        });
    }
    line
}

fn batch_line(script: &[u16], words: &[OsString]) -> io::Result<Vec<u16>> {
    const UNQUOTED: &str = r"#$*+-./:?@\_";
    let refused = |reason| Err(io::Error::new(io::ErrorKind::InvalidInput, reason));
    let script = script.strip_suffix(&[0]).unwrap_or(script);
    if script.contains(&QUOTE) || script.last() == Some(&BACKSLASH) {
        return refused("Windows file names may not contain `\"` or end with `\\`");
    }
    let mut line: Vec<u16> = "cmd.exe /e:ON /v:OFF /d /c \"\"".encode_utf16().collect();
    line.extend_from_slice(script);
    line.push(QUOTE);
    for word in words {
        let word: Vec<u16> = word.encode_wide().collect();
        if word.iter().any(|&unit| unit == u16::from(b'\r') || unit == u16::from(b'\n')) {
            return refused("batch file arguments are invalid");
        }
        let unsafe_unquoted = |letter: char| {
            let known = letter.is_ascii_alphanumeric() || UNQUOTED.contains(letter);
            (letter.is_ascii() && !known) || letter.is_control()
        };
        let quoted = word.last().is_none_or(|&last| last == BACKSLASH)
            || char::decode_utf16(word.iter().copied()).flatten().any(unsafe_unquoted);
        add_word(&mut line, &word, quoted, |unit, slashes| match unit {
            QUOTE => [[BACKSLASH].repeat(slashes), vec![QUOTE]].concat(),
            PERCENT => "%%cd:~,".encode_utf16().collect(),
            _ => Vec::new(),
        });
    }
    line.push(QUOTE);
    Ok(line)
}

fn add_word(line: &mut Vec<u16>, word: &[u16], quoted: bool, before: impl Fn(u16, usize) -> Vec<u16>) {
    let quote = if quoted { &[QUOTE][..] } else { &[] };
    line.push(SPACE);
    line.extend_from_slice(quote);
    let mut slashes = 0;
    for &unit in word {
        if unit == BACKSLASH {
            slashes += 1;
        } else {
            line.extend(before(unit, slashes));
            slashes = 0;
        }
        line.push(unit);
    }
    if quoted {
        line.extend([BACKSLASH].repeat(slashes));
    }
    line.extend_from_slice(quote);
}

fn compared(one: &[u16], other: &[u16]) -> Ordering {
    let length = |name: &[u16]| i32::try_from(name.len()).expect("a variable's name is short");
    match unsafe { CompareStringOrdinal(one.as_ptr(), length(one), other.as_ptr(), length(other), 1) } {
        CSTR_LESS_THAN => Ordering::Less,
        CSTR_EQUAL => Ordering::Equal,
        _ => Ordering::Greater,
    }
}

fn block(variables: &[(OsString, OsString)]) -> Vec<u16> {
    let units = |text: &OsStr| text.encode_wide().collect::<Vec<u16>>();
    let mut variables: Vec<_> = variables.iter().map(|(name, value)| (units(name), units(value))).collect();
    variables.sort_by(|(one, _), (other, _)| compared(one, other));
    variables.dedup_by(|(name, value), (kept, held)| {
        let same = compared(name, kept) == Ordering::Equal;
        if same {
            std::mem::swap(value, held);
        }
        same
    });
    let mut block: Vec<u16> =
        variables.into_iter().flat_map(|(name, value)| [name, vec![EQUALS], value, vec![0]].concat()).collect();
    block.extend(if block.is_empty() { &[0, 0][..] } else { &[0] });
    block
}

pub(crate) fn start(program: Program<'_>) -> io::Result<Started> {
    let mut file = located(&program)?;
    let mut line = if is_batch_file(&file)? {
        let line = batch_line(&file, &program.words[1..])?;
        file = filled(|into, size| unsafe { GetSystemDirectoryW(into, size) })?;
        file.extend("\\cmd.exe\0".encode_utf16());
        line
    } else {
        command_line(program.words)
    };
    line.push(0);
    let directory = program.directory.map(|directory| plain(wide(directory.as_os_str())?)).transpose()?;
    let variables = program.variables.map(|variables| block(&variables));
    let _turn = TURN.lock();
    let (input, its_input) = pipe(false)?;
    let ((output, its_output), (errors, its_errors)) = (pipe(true)?, pipe(true)?);
    let handles = [&its_input, &its_output, &its_errors].map(|File(Handle(handle))| *handle);
    for handle in handles {
        done(unsafe { SetHandleInformation(handle, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) })?;
    }
    let mut given = STARTUPINFOW { dwFlags: STARTF_USESTDHANDLES, ..STARTUPINFOW::default() };
    given.cb = u32::try_from(size_of::<STARTUPINFOW>()).expect("a description is small");
    [given.hStdInput, given.hStdOutput, given.hStdError] = handles;
    let mut made = PROCESS_INFORMATION::default();
    done(unsafe {
        CreateProcessW(
            file.as_ptr(),
            line.as_mut_ptr(),
            ptr::null(),
            ptr::null(),
            1,
            CREATE_UNICODE_ENVIRONMENT,
            variables.as_ref().map_or(ptr::null(), |block| block.as_ptr().cast()),
            directory.as_ref().map_or(ptr::null(), Vec::as_ptr),
            &raw const given,
            &raw mut made,
        )
    })?;
    drop(Handle(made.hThread));
    let child = Child { handle: Handle(made.hProcess), id: made.dwProcessId, status: Maybe::Nothing };
    Ok(Started { child, input: Some(input), output, errors })
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;

    use super::{batch_line, command_line};

    fn words(words: &[&str]) -> Vec<OsString> {
        words.iter().map(OsString::from).collect()
    }

    fn line(given: &[&str]) -> String {
        String::from_utf16(&command_line(&words(given))).unwrap()
    }

    fn batch(given: &[&str]) -> Result<String, String> {
        let script: Vec<u16> = r"C:\run.bat".encode_utf16().chain([0]).collect();
        let line = batch_line(&script, &words(given)).map_err(|error| error.to_string())?;
        Ok(String::from_utf16(&line).unwrap())
    }

    #[test]
    fn a_program_reads_back_the_words_its_command_line_was_written_from() {
        assert_eq!(line(&["prog", "aaa", "bbb", "ccc"]), r#""prog" aaa bbb ccc"#);
        assert_eq!(line(&[r"C:\Program Files\x.exe", "a b", ""]), r#""C:\Program Files\x.exe" "a b" """#);
        assert_eq!(line(&["echo", r#"a"b"#, r"a\b", r"a b\"]), r#""echo" a\"b a\b "a b\\""#);
        assert_eq!(line(&["echo", r#"\\"x"#, "a\tb"]), "\"echo\" \\\\\\\\\\\"x \"a\tb\"");
        assert_eq!(line(&["echo", "\u{3c0}\u{42f}"]), "\"echo\" \u{3c0}\u{42f}");
    }

    #[test]
    fn a_batch_file_is_run_by_the_command_prompt_with_words_it_neither_expands_nor_splits() {
        let written = |words: &str| Ok(format!(r#"cmd.exe /e:ON /v:OFF /d /c ""C:\run.bat"{words}""#));
        assert_eq!(batch(&["plain", "x-1"]), written(" plain x-1"));
        assert_eq!(batch(&["a&b", "%PATH%", r#"a"b"#]), written(r#" "a&b" "%%cd:~,%PATH%%cd:~,%" "a""b""#));
        assert_eq!(batch(&["", r"dir\", r#"\"x"#]), written(r#" "" "dir\\" "\\""x""#));
        assert_eq!(batch(&["a\nb"]), Err("batch file arguments are invalid".to_owned()));
    }
}
