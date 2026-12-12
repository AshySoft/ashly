use std::io::{self, Read};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use ashly::Input;

use crate::output;

const PIECE: usize = 65_536;
const PAUSE: Duration = Duration::from_millis(100);

static PENDING: Mutex<Vec<u8>> = Mutex::new(Vec::new());

pub(crate) struct StandardInput(pub(crate) Option<Arc<AtomicBool>>);

impl StandardInput {
    fn filled(&self, pending: &mut Vec<u8>) -> io::Result<usize> {
        let start = pending.len();
        pending.resize(start + PIECE, 0);
        let read = self.read(&mut pending[start..]);
        pending.truncate(start + *read.as_ref().unwrap_or(&0));
        read
    }

    fn read(&self, into: &mut [u8]) -> io::Result<usize> {
        let stdin = io::stdin();
        match &self.0 {
            Some(stop) => system::read(&stdin, into, stop),
            None => stdin.lock().read(into),
        }
    }
}

impl Input for StandardInput {
    fn line(&mut self, into: &mut Vec<u8>) -> io::Result<usize> {
        output::settle();
        let mut pending = PENDING.lock().unwrap_or_else(PoisonError::into_inner);
        let mut searched = 0;
        loop {
            if let Some(at) = pending[searched..].iter().position(|&byte| byte == b'\n') {
                into.extend(pending.drain(..=searched + at));
                return Ok(searched + at + 1);
            }
            searched = pending.len();
            if self.filled(&mut pending)? == 0 {
                into.append(&mut pending);
                return Ok(searched);
            }
        }
    }

    fn rest(&mut self, into: &mut Vec<u8>) -> io::Result<usize> {
        output::settle();
        let mut pending = PENDING.lock().unwrap_or_else(PoisonError::into_inner);
        let start = into.len();
        into.append(&mut pending);
        while self.filled(&mut pending)? > 0 {
            into.append(&mut pending);
        }
        Ok(into.len() - start)
    }
}

fn stopped() -> io::Error {
    io::Error::new(io::ErrorKind::Interrupted, "stopped")
}

fn waited(input: &impl system::Handle, stop: &AtomicBool) -> io::Result<()> {
    loop {
        if stop.load(Ordering::Relaxed) {
            return Err(stopped());
        }
        if system::ready(input)? {
            return Ok(());
        }
    }
}

#[cfg(unix)]
mod system {
    use std::io::{self, Read};
    use std::sync::atomic::AtomicBool;

    use rustix::event::{PollFd, PollFlags, Timespec, poll};

    pub(super) use std::os::fd::AsFd as Handle;

    pub(super) fn read(stdin: &io::Stdin, into: &mut [u8], stop: &AtomicBool) -> io::Result<usize> {
        super::waited(stdin, stop)?;
        stdin.lock().read(into)
    }

    pub(super) fn ready(input: &impl Handle) -> io::Result<bool> {
        let mut waited = [PollFd::new(input, PollFlags::IN)];
        let within = Timespec::try_from(super::PAUSE).unwrap_or(Timespec { tv_sec: 0, tv_nsec: 100_000_000 });
        match poll(&mut waited, Some(&within)) {
            Ok(count) => Ok(count > 0),
            Err(rustix::io::Errno::INTR) => Ok(false),
            Err(error) => Err(error.into()),
        }
    }
}

#[cfg(windows)]
mod system {
    use std::ffi::c_void;
    use std::io::{self, Read};
    use std::ptr;
    use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};
    use std::thread;
    use std::time::{Duration, Instant};

    pub(super) use std::os::windows::io::AsRawHandle as Handle;

    const FILE_TYPE_CHAR: u32 = 2;
    const FILE_TYPE_PIPE: u32 = 3;
    const ERROR_OPERATION_ABORTED: u32 = 995;
    const CTRL_Z: u16 = 0x1a;
    const UNITS: usize = 4_096;
    const NAP: Duration = Duration::from_millis(5);

    static HELD: AtomicU16 = AtomicU16::new(0);

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetFileType(file: *mut c_void) -> u32;
        fn GetConsoleMode(console: *mut c_void, mode: *mut u32) -> i32;
        fn PeekNamedPipe(
            pipe: *mut c_void,
            buffer: *mut c_void,
            size: u32,
            read: *mut u32,
            available: *mut u32,
            left: *mut u32,
        ) -> i32;
        fn ReadConsoleW(
            console: *mut c_void,
            buffer: *mut c_void,
            count: u32,
            read: *mut u32,
            control: *const [u32; 4],
        ) -> i32;
        fn GetLastError() -> u32;
        fn SetLastError(code: u32);
    }

    pub(super) fn read(stdin: &io::Stdin, into: &mut [u8], stop: &AtomicBool) -> io::Result<usize> {
        if is_console(stdin) {
            return read_console(stdin, into, stop);
        }
        super::waited(stdin, stop)?;
        stdin.lock().read(into)
    }

    pub(super) fn ready(input: &impl Handle) -> io::Result<bool> {
        let handle = input.as_raw_handle();
        if unsafe { GetFileType(handle) } != FILE_TYPE_PIPE {
            return Ok(true);
        }
        let started = Instant::now();
        loop {
            let mut available = 0;
            let peeked = unsafe {
                PeekNamedPipe(handle, ptr::null_mut(), 0, ptr::null_mut(), &raw mut available, ptr::null_mut())
            };
            if peeked == 0 || available > 0 {
                return Ok(true);
            }
            if started.elapsed() >= super::PAUSE {
                return Ok(false);
            }
            thread::sleep(NAP);
        }
    }

    fn is_console(input: &impl Handle) -> bool {
        let handle = input.as_raw_handle();
        let mut mode = 0;
        unsafe { GetFileType(handle) == FILE_TYPE_CHAR && GetConsoleMode(handle, &raw mut mode) != 0 }
    }

    fn read_console(input: &impl Handle, into: &mut [u8], stop: &AtomicBool) -> io::Result<usize> {
        let handle = input.as_raw_handle();
        let mut units = [0_u16; UNITS];
        let held = HELD.swap(0, Ordering::Relaxed);
        let start = usize::from(held != 0);
        units[0] = held;
        let control: [u32; 4] = [16, 0, 1 << CTRL_Z, 0];
        let room = u32::try_from(UNITS - start).expect("the units fit 32 bits");
        let read = loop {
            let mut read = 0;
            let done = unsafe {
                SetLastError(0);
                ReadConsoleW(handle, units[start..].as_mut_ptr().cast(), room, &raw mut read, &raw const control)
            };
            if done == 0 {
                return Err(io::Error::last_os_error());
            }
            if read == 0 && unsafe { GetLastError() } == ERROR_OPERATION_ABORTED {
                if seen(stop) {
                    return Err(super::stopped());
                }
                continue;
            }
            break usize::try_from(read).expect("a read fits its buffer");
        };
        let mut end = start + read;
        if read > 0 && units[end - 1] == CTRL_Z {
            end -= 1;
        }
        if end > 0 && (0xd800..0xdc00).contains(&units[end - 1]) {
            end -= 1;
            HELD.store(units[end], Ordering::Relaxed);
        }
        let text = String::from_utf16(&units[..end])
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "the console gave text that is not UTF-16"))?;
        into[..text.len()].copy_from_slice(text.as_bytes());
        Ok(text.len())
    }

    fn seen(stop: &AtomicBool) -> bool {
        let started = Instant::now();
        while !stop.load(Ordering::Relaxed) {
            if started.elapsed() >= super::PAUSE {
                return false;
            }
            thread::sleep(NAP);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use std::io::{self, Write};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread;
    use std::time::{Duration, Instant};

    use super::{system, waited};

    #[test]
    fn an_open_pipe_holding_nothing_is_not_ready() {
        let (reader, _writer) = io::pipe().unwrap();
        assert!(!system::ready(&reader).unwrap());
    }

    #[test]
    fn a_pipe_holding_bytes_is_ready() {
        let (reader, mut writer) = io::pipe().unwrap();
        writer.write_all(b"x").unwrap();
        assert!(system::ready(&reader).unwrap());
    }

    #[test]
    fn a_pipe_whose_writer_is_gone_is_ready_to_read_its_end() {
        let (reader, writer) = io::pipe().unwrap();
        drop(writer);
        assert!(system::ready(&reader).unwrap());
    }

    #[test]
    fn a_wait_on_an_open_pipe_holding_nothing_ends_at_a_stop() {
        let (reader, _writer) = io::pipe().unwrap();
        let stop = AtomicBool::new(false);
        let started = Instant::now();
        let ended = thread::scope(|scope| {
            scope.spawn(|| {
                thread::sleep(Duration::from_millis(50));
                stop.store(true, Ordering::Relaxed);
            });
            waited(&reader, &stop)
        });
        assert_eq!(ended.map_err(|error| error.kind()), Err(io::ErrorKind::Interrupted));
        assert!(started.elapsed() < Duration::from_secs(5));
    }
}
