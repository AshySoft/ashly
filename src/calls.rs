#[cfg(all(feature = "tls", any(windows, target_os = "macos")))]
mod trusted;

use std::env;
use std::ffi::OsString;
use std::fs::{self, Metadata};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[cfg(any(windows, target_os = "macos"))]
pub(crate) use std::env::temp_dir as temporary_directory;
pub(crate) use std::env::{current_dir as working_directory, home_dir as home, vars_os as environment};
pub(crate) use std::fs::{canonicalize as canonical, read as contents, read_link, rename};
pub(crate) use std::path::absolute;
pub(crate) use std::thread::sleep;
#[cfg(all(feature = "tls", any(windows, target_os = "macos")))]
pub(crate) use trusted::trusted_certificates;

use crate::system;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    File,
    Directory,
    Link,
    Other,
}

pub(crate) struct Stat {
    pub(crate) kind: Kind,
    pub(crate) size: u64,
    pub(crate) modified: i64,
    pub(crate) permissions: i64,
}

fn micros(time: SystemTime) -> i64 {
    match time.duration_since(UNIX_EPOCH) {
        Ok(since) => i64::try_from(since.as_micros()).unwrap_or(i64::MAX),
        Err(before) => i64::try_from(before.duration().as_micros()).map_or(i64::MIN, |micros| -micros),
    }
}

fn described(metadata: &Metadata) -> io::Result<Stat> {
    let kind = metadata.file_type();
    let kind = if kind.is_symlink() {
        Kind::Link
    } else if kind.is_dir() {
        Kind::Directory
    } else if kind.is_file() {
        Kind::File
    } else {
        Kind::Other
    };
    let (modified, permissions) = (micros(metadata.modified()?), system::permissions(metadata));
    Ok(Stat { kind, size: metadata.len(), modified, permissions })
}

pub(crate) fn stat(path: &Path) -> io::Result<Stat> {
    described(&fs::metadata(path)?)
}

pub(crate) fn link_stat(path: &Path) -> io::Result<Stat> {
    described(&fs::symlink_metadata(path)?)
}

pub(crate) fn is_directory(path: &Path) -> bool {
    stat(path).is_ok_and(|stat| stat.kind == Kind::Directory)
}

pub(crate) fn names(path: &Path) -> io::Result<impl Iterator<Item = io::Result<OsString>>> {
    Ok(fs::read_dir(path)?.map(|entry| entry.map(|entry| entry.file_name())))
}

pub(crate) fn program_file() -> Option<PathBuf> {
    env::current_exe().ok()
}

pub(crate) fn random(bytes: &mut [u8]) -> io::Result<()> {
    Ok(getrandom::fill(bytes)?)
}

pub(crate) fn variable(name: &str) -> Option<OsString> {
    env::var_os(name)
}

pub(crate) fn wall_clock() -> i64 {
    micros(SystemTime::now())
}

pub(crate) fn uptime() -> Duration {
    static ORIGIN: OnceLock<Instant> = OnceLock::new();
    ORIGIN.get_or_init(Instant::now).elapsed()
}

pub(crate) fn elapsed(since: Duration) -> Duration {
    uptime().saturating_sub(since)
}
