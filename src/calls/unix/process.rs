mod forked;
#[cfg(not(any(target_os = "netbsd", target_os = "openbsd")))]
mod spawned;

use std::ffi::{CString, OsStr, c_char};
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::ptr;

use rustix::fd::{AsRawFd, OwnedFd};
use rustix::io::retry_on_intr;
use rustix::process::{Pid, Signal, WaitOptions, kill_process, waitpid};

use super::{File, environ, terminated};
use crate::calls::{Program, Started};
#[cfg(any(target_os = "netbsd", target_os = "openbsd"))]
use forked::launched;
#[cfg(not(any(target_os = "netbsd", target_os = "openbsd")))]
use spawned::launched;

const NUL: &str = "nul byte found in provided data";

pub(crate) struct Child {
    id: Pid,
    status: Option<i64>,
}

impl Child {
    fn of(id: i32) -> Self {
        Self { id: Pid::from_raw(id).expect("a started program has an id"), status: None }
    }

    pub(crate) fn id(&self) -> u32 {
        self.id.as_raw_nonzero().get().cast_unsigned()
    }

    pub(crate) fn status(&mut self) -> io::Result<Option<i64>> {
        self.waited(WaitOptions::NOHANG)
    }

    fn waited(&mut self, options: WaitOptions) -> io::Result<Option<i64>> {
        if self.status.is_none()
            && let Some((_, ended)) = retry_on_intr(|| waitpid(Some(self.id), options))?
        {
            let signal = || 128 + i64::from(ended.terminating_signal().unwrap_or(0));
            self.status = Some(ended.exit_status().map_or_else(signal, i64::from));
        }
        Ok(self.status)
    }
}

impl Drop for Child {
    fn drop(&mut self) {
        if self.status.is_none() {
            let _ = kill_process(self.id, Signal::KILL);
            let _ = self.waited(WaitOptions::empty());
        }
    }
}

fn pipe() -> rustix::io::Result<(OwnedFd, OwnedFd)> {
    #[cfg(not(target_os = "macos"))]
    return rustix::pipe::pipe_with(rustix::pipe::PipeFlags::CLOEXEC);
    #[cfg(target_os = "macos")]
    {
        let (reading, writing) = rustix::pipe::pipe()?;
        rustix::io::ioctl_fioclex(&reading)?;
        rustix::io::ioctl_fioclex(&writing)?;
        Ok((reading, writing))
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
    let (its_input, input) = match program.input {
        Some(File(input)) if input.as_raw_fd() <= libc::STDERR_FILENO => {
            (rustix::io::fcntl_dupfd_cloexec(&input, libc::STDERR_FILENO + 1)?, None)
        }
        Some(File(input)) => (input, None),
        None => pipe().map(|(reading, writing)| (reading, Some(File(writing))))?,
    };
    let ((output, its_output), (errors, its_errors)) = (pipe()?, pipe()?);
    let descriptors = [&its_input, &its_output, &its_errors];
    let child = launched(&words, directory.as_deref(), variables.as_deref(), descriptors)?;
    Ok(Started { child, input, output: File(output), errors: File(errors) })
}

#[cfg(all(test, any(target_os = "linux", feature = "tls")))]
mod tests {
    use std::io::Read;

    use rustix::io::{FdFlags, fcntl_setfd};
    use rustix::stdio::{dup2_stdin, take_stdin};

    use super::{File, Program, pipe, start};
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
        let program = Program { words: &["cat".into()], directory: None, variables, input: Some(File(input)) };
        let (mut started, mut read) = (start(program).unwrap(), String::new());
        started.output.read_to_string(&mut read).unwrap();
        assert_eq!(read, "fed");
    }
}
