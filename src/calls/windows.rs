mod files;
mod net;
mod process;
mod threads;

use std::ffi::{OsStr, OsString};
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Component, Path, PathBuf};
use std::ptr;
use std::time::Duration;

use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_INSUFFICIENT_BUFFER, FILETIME, GetLastError, HANDLE, SetLastError, WAIT_OBJECT_0,
};
use windows_sys::Win32::Security::Cryptography::ProcessPrng;
use windows_sys::Win32::Storage::FileSystem::{GetFullPathNameW, GetTempPathW, SYNCHRONIZE};
use windows_sys::Win32::System::Environment::{
    FreeEnvironmentStringsW, GetCurrentDirectoryW, GetEnvironmentStringsW, GetEnvironmentVariableW,
};
use windows_sys::Win32::System::LibraryLoader::{GetModuleFileNameW, GetModuleHandleW, GetProcAddress};
use windows_sys::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
use windows_sys::Win32::System::SystemInformation::GetSystemTimePreciseAsFileTime;
use windows_sys::Win32::System::Threading::{
    CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, CreateWaitableTimerExW, INFINITE, SetWaitableTimer, Sleep,
    TIMER_MODIFY_STATE, WaitForSingleObject,
};
use windows_sys::Win32::UI::Shell::GetUserProfileDirectoryW;

pub(crate) use files::{
    File, Permissions, canonical, link_stat, make_directory, names, read_link, remove, rename, stat, sync_directory,
};
pub(crate) use net::{Socket, resolve};
pub(crate) use process::{Child, Pipe, start};
pub(super) use threads::{Thread, name_thread, wait, wake, yield_now};

const BACKSLASH: u16 = 0x5C;
const SLASH: u16 = 0x2F;
const QUESTION: u16 = 0x3F;
const COLON: u16 = 0x3A;
const DOT: u16 = 0x2E;
const VERBATIM: [u16; 4] = [BACKSLASH, BACKSLASH, QUESTION, BACKSLASH];
const NATIVE: [u16; 4] = [BACKSLASH, QUESTION, QUESTION, BACKSLASH];
const SHARED: [u16; 8] = [BACKSLASH, BACKSLASH, QUESTION, BACKSLASH, 0x55, 0x4E, 0x43, BACKSLASH];

#[repr(transparent)]
struct Handle(HANDLE);

unsafe impl Send for Handle {}
unsafe impl Sync for Handle {}

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

fn failed(code: u32) -> io::Error {
    io::Error::from_raw_os_error(code.cast_signed())
}

fn last_code() -> u32 {
    unsafe { GetLastError() }
}

pub(crate) fn done(status: i32) -> io::Result<()> {
    if status == 0 { Err(failed(last_code())) } else { Ok(()) }
}

fn filled(mut fill: impl FnMut(*mut u16, u32) -> u32) -> io::Result<Vec<u16>> {
    let mut room = vec![0_u16; 512];
    loop {
        let size = u32::try_from(room.len()).unwrap_or(u32::MAX);
        unsafe { SetLastError(0) };
        let written = fill(room.as_mut_ptr(), size);
        match last_code() {
            code if written == 0 && code != 0 => return Err(failed(code)),
            _ if written < size => {
                room.truncate(written as usize);
                return Ok(room);
            }
            _ => room.resize(written.max(size.saturating_mul(2)) as usize, 0),
        }
    }
}

fn text(units: &[u16]) -> OsString {
    OsString::from_wide(units)
}

fn path_of(units: &[u16]) -> PathBuf {
    PathBuf::from(text(units))
}

fn filled_path(fill: impl FnMut(*mut u16, u32) -> u32) -> io::Result<PathBuf> {
    filled(fill).map(|units| path_of(&units))
}

fn wide(name: &OsStr) -> io::Result<Vec<u16>> {
    let mut units: Vec<u16> = name.encode_wide().collect();
    if units.contains(&0) {
        let refused = "strings passed to WinAPI cannot contain NULs";
        return Err(io::Error::new(io::ErrorKind::InvalidInput, refused));
    }
    units.push(0);
    Ok(units)
}

fn whole(path: &[u16]) -> io::Result<Vec<u16>> {
    filled(|into, size| unsafe { GetFullPathNameW(path.as_ptr(), size, into, ptr::null_mut()) })
}

fn is_separator(unit: u16) -> bool {
    unit == BACKSLASH || unit == SLASH
}

fn reaching(path: &Path) -> io::Result<Vec<u16>> {
    long(wide(path.as_os_str())?, true)
}

fn long(given: Vec<u16>, always: bool) -> io::Result<Vec<u16>> {
    const SHORT: usize = 248;
    if given.starts_with(&VERBATIM) || given.starts_with(&NATIVE) || given == [0] {
        return Ok(given);
    }
    let absolute = match given[..] {
        [drive, COLON, 0] => !is_separator(drive),
        [drive, COLON, next, ..] => !is_separator(drive) && is_separator(next),
        [first, second, ..] => is_separator(first) && is_separator(second),
        _ => false,
    };
    if absolute && given.len() < SHORT {
        return Ok(given);
    }
    let whole = whole(&given)?;
    let (prefix, rest): (&[u16], &[u16]) = match &whole[..] {
        _ if !always && whole.len() + 1 < SHORT => (&[], &whole),
        [_, COLON, BACKSLASH, ..] => (&VERBATIM, &whole),
        [BACKSLASH, BACKSLASH, DOT, BACKSLASH, rest @ ..] => (&VERBATIM, rest),
        [BACKSLASH, BACKSLASH, QUESTION, BACKSLASH, ..] => (&[], &whole),
        [BACKSLASH, BACKSLASH, rest @ ..] => (&SHARED, rest),
        _ => (&[], &whole),
    };
    Ok([prefix, rest, &[0]].concat())
}

fn usual(path: Vec<u16>) -> io::Result<Vec<u16>> {
    const LONGEST: usize = 260;
    if path.len() > LONGEST {
        Ok(path)
    } else if path.starts_with(&VERBATIM) {
        plain(path)
    } else {
        long(path, false)
    }
}

fn plain(mut path: Vec<u16>) -> io::Result<Vec<u16>> {
    let start = if path.starts_with(&SHARED) {
        path[SHARED.len() - 2] = BACKSLASH;
        SHARED.len() - 2
    } else if path.starts_with(&VERBATIM) {
        VERBATIM.len()
    } else {
        return Ok(path);
    };
    if path[start..] != [0] && whole(&path[start..])? == path[start..path.len() - 1] {
        path.drain(..start);
    } else if start > VERBATIM.len() {
        path[start] = SHARED[start];
    }
    Ok(path)
}

fn micros(time: FILETIME) -> i64 {
    const EPOCH: i64 = 11_644_473_600 * 10_000_000;
    let intervals = u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime);
    (intervals.cast_signed() - EPOCH) / 10
}

fn milliseconds(duration: Duration) -> u32 {
    u32::try_from(duration.as_nanos().div_ceil(1_000_000)).unwrap_or(INFINITE)
}

pub(crate) fn wall_clock() -> i64 {
    let mut now = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
    unsafe { GetSystemTimePreciseAsFileTime(&raw mut now) };
    micros(now)
}

pub(crate) fn uptime() -> Duration {
    let (mut ticks, mut second) = (0, 0);
    unsafe {
        QueryPerformanceCounter(&raw mut ticks);
        QueryPerformanceFrequency(&raw mut second);
    }
    let nanoseconds = u128::from(ticks.cast_unsigned()) * 1_000_000_000 / u128::from(second.cast_unsigned());
    Duration::from_nanos(u64::try_from(nanoseconds).unwrap_or(u64::MAX))
}

pub(super) struct Timer {
    made: Option<Handle>,
    every: Duration,
}

impl Timer {
    pub(super) fn new(every: Duration) -> Self {
        let access = SYNCHRONIZE | TIMER_MODIFY_STATE;
        let made =
            unsafe { CreateWaitableTimerExW(ptr::null(), ptr::null(), CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, access) };
        Self { made: Some(made).filter(|made| !made.is_null()).map(Handle), every }
    }

    pub(super) fn wait(&self) {
        let after = i64::try_from(self.every.as_nanos() / 100).ok().map(|intervals| -intervals);
        let waited = self.made.as_ref().zip(after).is_some_and(|(timer, after)| unsafe {
            SetWaitableTimer(timer.0, &raw const after, 0, None, ptr::null(), 0) != 0
                && WaitForSingleObject(timer.0, INFINITE) == WAIT_OBJECT_0
        });
        if !waited {
            unsafe { Sleep(milliseconds(self.every)) };
        }
    }
}

pub(crate) fn random(bytes: &mut [u8], _: bool) -> io::Result<()> {
    done(unsafe { ProcessPrng(bytes.as_mut_ptr(), bytes.len()) })
}

pub(crate) fn variable(name: &str) -> Option<OsString> {
    let name = wide(OsStr::new(name)).ok()?;
    let value = filled(|into, size| unsafe { GetEnvironmentVariableW(name.as_ptr(), into, size) });
    value.ok().map(|value| text(&value))
}

pub(crate) fn environment() -> Vec<(OsString, OsString)> {
    let block = unsafe { GetEnvironmentStringsW() };
    let mut variables = Vec::new();
    if block.is_null() {
        return variables;
    }
    let mut place = block.cast_const();
    while unsafe { *place } != 0 {
        let mut length = 0;
        while unsafe { *place.add(length) } != 0 {
            length += 1;
        }
        let variable = unsafe { std::slice::from_raw_parts(place, length) };
        if let Some(end) = variable.iter().skip(1).position(|&unit| unit == u16::from(b'=')) {
            variables.push((text(&variable[..=end]), text(&variable[end + 2..])));
        }
        place = unsafe { place.add(length + 1) };
    }
    unsafe { FreeEnvironmentStringsW(block) };
    variables
}

pub(crate) fn working_directory() -> io::Result<PathBuf> {
    filled_path(|into, size| unsafe { GetCurrentDirectoryW(size, into) })
}

pub(crate) fn absolute(path: &Path) -> io::Result<PathBuf> {
    let units = wide(path.as_os_str())?;
    match path.components().next() {
        Some(Component::Prefix(prefix)) if prefix.kind().is_verbatim() => Ok(path.to_owned()),
        _ => whole(&units).map(|whole| path_of(&whole)),
    }
}

pub(crate) fn temporary_directory() -> PathBuf {
    type Ask = unsafe extern "system" fn(u32, *mut u16) -> u32;
    let library = wide(OsStr::new("kernel32.dll")).expect("the library's name holds no NUL");
    let newer = unsafe { GetProcAddress(GetModuleHandleW(library.as_ptr()), c"GetTempPath2W".as_ptr().cast()) };
    let ask: Ask = match newer {
        Some(newer) => unsafe { std::mem::transmute::<unsafe extern "system" fn() -> isize, Ask>(newer) },
        None => GetTempPathW,
    };
    filled_path(|into, size| unsafe { ask(size, into) }).unwrap_or_default()
}

pub(crate) fn home() -> Option<PathBuf> {
    variable("USERPROFILE").filter(|home| !home.is_empty()).map(PathBuf::from).or_else(listed_home)
}

fn listed_home() -> Option<PathBuf> {
    const OWN: HANDLE = ptr::without_provenance_mut(-4_isize as usize);
    let listed = filled_path(|into, mut size| match unsafe { GetUserProfileDirectoryW(OWN, into, &raw mut size) } {
        0 if last_code() != ERROR_INSUFFICIENT_BUFFER => 0,
        0 => size,
        _ => size - 1,
    });
    listed.ok()
}

pub(crate) fn program_file() -> Option<PathBuf> {
    filled_path(|into, size| unsafe { GetModuleFileNameW(ptr::null_mut(), into, size) }).ok()
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;
    use std::path::Path;

    use super::{path_of, plain, usual, wide, working_directory};

    fn written(how: fn(Vec<u16>) -> std::io::Result<Vec<u16>>, path: &str) -> String {
        let units = how(wide(OsStr::new(path)).unwrap()).unwrap();
        path_of(units.strip_suffix(&[0]).unwrap()).to_str().unwrap().to_owned()
    }

    #[test]
    fn a_program_is_named_by_its_whole_path_and_without_a_prefix_it_does_not_need() {
        let inside = working_directory().unwrap().join("a").join("b.exe");
        assert_eq!(Path::new(&written(usual, r"a\b.exe")), inside);
        assert_eq!(written(usual, r"\\?\C:\a\b.exe"), r"C:\a\b.exe");
        assert_eq!(written(usual, r"\\?\UNC\server\a\b.exe"), r"\\server\a\b.exe");
        assert_eq!(written(usual, r"\\?\C:\a\..\b.exe"), r"\\?\C:\a\..\b.exe");
        let long = format!(r"C:\{}.exe", "b".repeat(246));
        assert_eq!(written(usual, &long), format!(r"\\?\{long}"));
    }

    #[test]
    fn a_directory_is_named_as_it_is_given_but_for_a_prefix_it_does_not_need() {
        assert_eq!(written(plain, r"a\b"), r"a\b");
        assert_eq!(written(plain, ""), "");
        assert_eq!(written(plain, r"\\?\C:\a"), r"C:\a");
        assert_eq!(written(plain, r"\\?\C:\a."), r"\\?\C:\a.");
    }
}
