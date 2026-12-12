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
        if let Some(stop) = &self.0 {
            loop {
                if stop.load(Ordering::Relaxed) {
                    return Err(io::Error::new(io::ErrorKind::Interrupted, "stopped"));
                }
                if ready()? {
                    break;
                }
            }
        }
        let start = pending.len();
        pending.resize(start + PIECE, 0);
        let read = io::stdin().lock().read(&mut pending[start..]);
        pending.truncate(start + *read.as_ref().unwrap_or(&0));
        read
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

#[cfg(unix)]
fn ready() -> io::Result<bool> {
    use rustix::event::{PollFd, PollFlags, Timespec, poll};

    let stdin = io::stdin();
    let mut waited = [PollFd::new(&stdin, PollFlags::IN)];
    let within = Timespec::try_from(PAUSE).unwrap_or(Timespec { tv_sec: 0, tv_nsec: 100_000_000 });
    match poll(&mut waited, Some(&within)) {
        Ok(count) => Ok(count > 0),
        Err(rustix::io::Errno::INTR) => Ok(false),
        Err(error) => Err(error.into()),
    }
}

#[cfg(not(unix))]
#[expect(clippy::unnecessary_wraps, reason = "it takes the place of the systems' own wait, which can fail")]
fn ready() -> io::Result<bool> {
    Ok(true)
}
