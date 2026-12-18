mod forked;
#[cfg(not(any(target_os = "netbsd", target_os = "openbsd")))]
mod spawned;

use std::cell::Cell;
use std::ffi::{CString, OsStr, c_char};
use std::io::{self, IoSlice};
use std::os::unix::ffi::OsStrExt;
use std::ptr;
use std::time::Duration;

use rustix::event::{PollFd, PollFlags};
use rustix::fd::OwnedFd;
use rustix::io::{ioctl_fionbio, retry_on_intr};
use rustix::process::{Pid, Signal, WaitOptions, kill_process, waitpid};

use super::{File, environ, pipe, polled, terminated};
use crate::buffer::Buffer;
use crate::calls::{CHUNK, Program, Started};
use crate::layout::Maybe;
#[cfg(any(target_os = "netbsd", target_os = "openbsd"))]
use forked::launched;
#[cfg(not(any(target_os = "netbsd", target_os = "openbsd")))]
use spawned::launched;

const NUL: &str = "nul byte found in provided data";

#[repr(C)]
pub(crate) struct Child {
    id: Pid,
    status: Maybe<i64>,
}

impl Child {
    fn of(id: i32) -> Self {
        Self { id: Pid::from_raw(id).expect("a started program has an id"), status: Maybe::Nothing }
    }

    pub(crate) fn id(&self) -> u32 {
        self.id.as_raw_nonzero().get().cast_unsigned()
    }

    pub(crate) fn status(&mut self) -> io::Result<Option<i64>> {
        self.waited(WaitOptions::NOHANG)
    }

    fn waited(&mut self, options: WaitOptions) -> io::Result<Option<i64>> {
        if self.status.get().is_none()
            && let Some((_, ended)) = retry_on_intr(|| waitpid(Some(self.id), options))?
        {
            let signal = || 128 + i64::from(ended.terminating_signal().unwrap_or(0));
            self.status = Maybe::Just(ended.exit_status().map_or_else(signal, i64::from));
        }
        Ok(self.status.into())
    }
}

impl Drop for Child {
    fn drop(&mut self) {
        if self.status.get().is_none() {
            let _ = kill_process(self.id, Signal::KILL);
            let _ = self.waited(WaitOptions::empty());
        }
    }
}

#[repr(C)]
pub(crate) struct Pipe {
    file: File,
    events: PollFlags,
    ready: Cell<bool>,
}

impl Pipe {
    fn reading(descriptor: OwnedFd) -> Self {
        Self { file: File(descriptor), events: PollFlags::IN, ready: Cell::new(false) }
    }

    pub(crate) fn wait(pipes: &[&Self], within: Duration) -> io::Result<()> {
        let mut waited: Vec<PollFd<'_>> = pipes.iter().map(|pipe| PollFd::new(&pipe.file.0, pipe.events)).collect();
        polled(&mut waited, within)?;
        for (pipe, waited) in pipes.iter().zip(&waited) {
            pipe.ready.set(!waited.revents().is_empty());
        }
        Ok(())
    }

    pub(crate) fn read(&mut self, into: &mut Buffer) -> Option<io::Result<usize>> {
        let file = &self.file;
        self.ready.take().then(|| into.fill(CHUNK, |room| file.read(room)))
    }

    pub(crate) fn write(&mut self, bytes: &[u8]) -> Option<io::Result<usize>> {
        if !self.ready.take() {
            return None;
        }
        match self.file.write_vectored(&[IoSlice::new(bytes)]) {
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => None,
            written => Some(written),
        }
    }
}

fn listed(texts: &[CString]) -> Vec<*mut c_char> {
    texts.iter().map(|text| text.as_ptr().cast_mut()).chain([ptr::null_mut()]).collect()
}

pub(crate) fn start(program: Program<'_>) -> io::Result<Started> {
    let text = |text: &OsStr| terminated(text.as_bytes(), NUL);
    let words = program.words.iter().map(|word| text(word)).collect::<io::Result<Vec<_>>>()?;
    let directory = program.directory.map(|directory| text(directory.as_os_str())).transpose()?;
    let variables = program.variables.map(|mut variables| {
        variables.sort_unstable();
        let written = variables.iter().map(|(name, value)| [name.as_bytes(), b"=", value.as_bytes()].concat());
        written.map(|variable| terminated(&variable, NUL)).collect::<io::Result<Vec<_>>>()
    });
    let variables = variables.transpose()?;
    let (its_input, input) = if let Some(fed) = program.input {
        (rustix::io::fcntl_dupfd_cloexec(&fed.file.0, libc::STDERR_FILENO + 1)?, None)
    } else {
        let (reading, writing) = pipe()?;
        ioctl_fionbio(&writing, true)?;
        (reading, Some(Pipe { file: File(writing), events: PollFlags::OUT, ready: Cell::new(true) }))
    };
    let ((output, its_output), (errors, its_errors)) = (pipe()?, pipe()?);
    let descriptors = [&its_input, &its_output, &its_errors];
    let child = launched(&words, directory.as_deref(), variables.as_deref(), descriptors)?;
    Ok(Started { child, input, output: Pipe::reading(output), errors: Pipe::reading(errors) })
}

#[cfg(all(test, any(target_os = "linux", feature = "tls")))]
mod tests {
    use rustix::io::{FdFlags, fcntl_setfd};
    use rustix::stdio::{dup2_stdin, take_stdin};

    use super::{Buffer, Duration, Pipe, Program, pipe, start};
    use crate::tests::{alone, passed};

    #[test]
    fn an_input_held_where_the_programs_own_goes_reaches_the_program() {
        if let Some(mut child) =
            alone("calls::unix::process::tests::an_input_held_where_the_programs_own_goes_reaches_the_program")
        {
            return passed(&child.output().unwrap());
        }
        let (reading, writing) = pipe().unwrap();
        dup2_stdin(&reading).unwrap();
        let input = unsafe { take_stdin() };
        fcntl_setfd(&input, FdFlags::CLOEXEC).unwrap();
        rustix::io::write(&writing, b"fed").unwrap();
        drop((reading, writing));
        let variables = Some(vec![("PATH".into(), "/bin:/usr/bin".into())]);
        let fed = Pipe::reading(input);
        let program = Program { words: &["cat".into()], directory: None, variables, input: Some(&fed) };
        let (mut started, mut read) = (start(program).unwrap(), Buffer::new());
        loop {
            Pipe::wait(&[&started.output], Duration::from_secs(10)).unwrap();
            if let Some(Ok(0)) = started.output.read(&mut read) {
                break;
            }
        }
        assert_eq!(&read[..], b"fed");
    }
}
