mod sync;
#[cfg(all(feature = "tls", any(windows, target_os = "macos")))]
mod trusted;
#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

use std::ffi::OsString;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::Duration;

#[cfg(unix)]
use unix as system;
#[cfg(windows)]
use windows as system;

pub(crate) use sync::{Lock, Once, Ticker, Working};
use system::Timer;
#[cfg(all(windows, feature = "compiled-code"))]
pub(crate) use system::done;
#[cfg(all(test, target_os = "linux"))]
pub(crate) use system::refuse;
#[cfg(any(windows, target_os = "macos"))]
pub(crate) use system::temporary_directory;
pub(crate) use system::{
    Child, File, Permissions, Pipe, Socket, canonical, environment, home, link_stat, make_directory, names,
    program_file, random, read_link, remove, rename, resolve, start, stat, sync_directory, uptime, variable,
    wall_clock, working_directory,
};
#[cfg(all(feature = "tls", any(windows, target_os = "macos")))]
pub(crate) use trusted::trusted_certificates;

const CHUNK: usize = 65_536;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    File,
    Directory,
    Link,
    #[cfg_attr(windows, expect(dead_code, reason = "Windows has files, directories and links alone"))]
    Other,
}

pub(crate) struct Stat {
    pub(crate) kind: Kind,
    pub(crate) size: u64,
    pub(crate) modified: i64,
    pub(crate) permissions: Permissions,
}

#[derive(Clone, Copy)]
pub(crate) enum Opening {
    Read,
    Write {
        read: bool,
        append: bool,
        create: bool,
    },
    New {
        #[cfg_attr(windows, expect(dead_code, reason = "a new file takes its directory's permissions on Windows"))]
        private: bool,
    },
}

pub(crate) struct Program<'a> {
    pub(crate) words: &'a [OsString],
    pub(crate) directory: Option<&'a Path>,
    pub(crate) variables: Option<Vec<(OsString, OsString)>>,
    #[cfg_attr(windows, expect(dead_code, reason = "a Windows program fed by another reads a pipe of its own"))]
    pub(crate) input: Option<&'a Pipe>,
}

pub(crate) struct Started {
    pub(crate) child: Child,
    pub(crate) input: Option<Pipe>,
    pub(crate) output: Pipe,
    pub(crate) errors: Pipe,
}

impl Read for File {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        File::read(self, into)
    }
}

pub(crate) fn absolute(path: &Path) -> io::Result<PathBuf> {
    if path.as_os_str().is_empty() { Ok(PathBuf::new()) } else { system::absolute(path) }
}

pub(crate) fn open_file(path: &Path) -> io::Result<File> {
    let file = File::open(path, Opening::Read)?;
    if file.stat()?.kind == Kind::Directory { Err(crate::system::is_a_directory()) } else { Ok(file) }
}

pub(crate) fn is_directory(path: &Path) -> bool {
    stat(path).is_ok_and(|stat| stat.kind == Kind::Directory)
}

pub(crate) fn contents(path: &Path) -> io::Result<Vec<u8>> {
    let mut file = File::open(path, Opening::Read)?;
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(file.stat().map_or(0, |stat| usize::try_from(stat.size).unwrap_or(usize::MAX)))?;
    file.read_to_end(&mut bytes)?;
    Ok(bytes)
}

pub(crate) fn elapsed(since: Duration) -> Duration {
    uptime().saturating_sub(since)
}

pub(crate) fn sleep(duration: Duration) {
    Timer::new(duration).wait();
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;
    #[cfg(target_os = "linux")]
    use std::{fs, io, path::Path};

    use super::{Duration, Socket, elapsed, uptime};

    #[cfg(target_os = "linux")]
    #[test]
    fn a_file_larger_than_memory_is_an_error() {
        let path = Path::new("target/tests/calls/large");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let file = fs::File::create(path).unwrap();
        file.set_len(i64::MAX.cast_unsigned()).or_else(|_| file.set_len(1 << 43)).unwrap();
        assert_eq!(super::contents(path).unwrap_err().kind(), io::ErrorKind::OutOfMemory);
        fs::remove_file(path).unwrap();
    }

    #[test]
    fn a_connection_is_made_within_any_time_however_long() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        for within in [Duration::from_secs(10_000_000_000), Duration::MAX] {
            let socket = Socket::connect(&listener.local_addr().unwrap(), within).unwrap();
            assert_eq!(socket.local().unwrap(), listener.accept().unwrap().1);
        }
    }

    #[test]
    fn a_connection_this_machine_refuses_fails_at_once() {
        for address in ["127.0.0.1:1", "[::1]:1"] {
            let started = uptime();
            assert!(Socket::connect(&address.parse().unwrap(), Duration::from_secs(10)).is_err(), "{address}");
            assert!(elapsed(started) < Duration::from_secs(1), "{address} took {:?}", elapsed(started));
        }
    }
}
