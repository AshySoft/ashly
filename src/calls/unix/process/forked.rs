use std::convert::Infallible;
use std::ffi::{CStr, CString, c_char};
use std::io;

use rustix::fd::OwnedFd;
use rustix::io::retry_on_intr;
use rustix::process::chdir;
use rustix::stdio::{dup2_stderr, dup2_stdin, dup2_stdout};

use super::super::last_error;
use super::{Child, File, environ, listed, pipe};

pub(super) fn launched(
    words: &[CString],
    directory: Option<&CStr>,
    variables: Option<&[CString]>,
    descriptors: [&OwnedFd; 3],
) -> io::Result<Child> {
    let (arguments, variables) = (listed(words), variables.map(listed));
    let (reading, writing) = pipe()?;
    let child = match unsafe { libc::fork() } {
        0 => {
            let Err(refused) = turned(&arguments, directory, variables.as_deref(), descriptors);
            let _ = rustix::io::write(&writing, &refused.raw_os_error().to_ne_bytes());
            unsafe { libc::_exit(1) }
        }
        -1 => return Err(last_error().into()),
        id => Child::of(id),
    };
    drop(writing);
    let mut refused = [0; size_of::<i32>()];
    match File(reading).read(&mut refused)? {
        0 => Ok(child),
        _ => Err(io::Error::from_raw_os_error(i32::from_ne_bytes(refused))),
    }
}

fn turned(
    arguments: &[*mut c_char],
    directory: Option<&CStr>,
    variables: Option<&[*mut c_char]>,
    [input, output, errors]: [&OwnedFd; 3],
) -> rustix::io::Result<Infallible> {
    retry_on_intr(|| dup2_stdin(input))?;
    retry_on_intr(|| dup2_stdout(output))?;
    retry_on_intr(|| dup2_stderr(errors))?;
    if let Some(directory) = directory {
        chdir(directory)?;
    }
    unsafe {
        libc::signal(libc::SIGPIPE, libc::SIG_DFL);
        if let Some(variables) = variables {
            *environ() = variables.as_ptr();
        }
        libc::execvp(*arguments.as_ptr(), arguments.as_ptr().cast());
    }
    Err(last_error())
}
