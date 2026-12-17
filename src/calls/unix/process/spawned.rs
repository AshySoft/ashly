use std::ffi::{CStr, CString, c_char};
use std::io;
use std::mem::MaybeUninit;

use rustix::fd::{AsRawFd, OwnedFd};

use super::{Child, environ, forked, listed};

type Change = unsafe extern "C" fn(*mut libc::posix_spawn_file_actions_t, *const c_char) -> i32;

fn done(status: i32) -> io::Result<()> {
    if status == 0 { Ok(()) } else { Err(io::Error::from_raw_os_error(status)) }
}

struct Actions(Box<MaybeUninit<libc::posix_spawn_file_actions_t>>);

impl Actions {
    fn new() -> io::Result<Self> {
        let mut made = Box::new(MaybeUninit::uninit());
        done(unsafe { libc::posix_spawn_file_actions_init(made.as_mut_ptr()) })?;
        Ok(Self(made))
    }

    fn duplicate(&mut self, descriptor: &OwnedFd, at: i32) -> io::Result<()> {
        let descriptor = descriptor.as_raw_fd();
        done(unsafe { libc::posix_spawn_file_actions_adddup2(self.0.as_mut_ptr(), descriptor, at) })
    }

    fn change_directory(&mut self, change: Change, directory: &CStr) -> io::Result<()> {
        done(unsafe { change(self.0.as_mut_ptr(), directory.as_ptr()) })
    }
}

impl Drop for Actions {
    fn drop(&mut self) {
        unsafe { libc::posix_spawn_file_actions_destroy(self.0.as_mut_ptr()) };
    }
}

struct Attributes(Box<MaybeUninit<libc::posix_spawnattr_t>>);

impl Attributes {
    fn with_broken_pipes_ending() -> io::Result<Self> {
        let mut made = Box::new(MaybeUninit::uninit());
        done(unsafe { libc::posix_spawnattr_init(made.as_mut_ptr()) })?;
        let mut made = Self(made);
        let mut signals = MaybeUninit::uninit();
        let flags = libc::POSIX_SPAWN_SETSIGDEF.try_into().expect("a flag fits the system's");
        unsafe {
            libc::sigemptyset(signals.as_mut_ptr());
            libc::sigaddset(signals.as_mut_ptr(), libc::SIGPIPE);
            done(libc::posix_spawnattr_setsigdefault(made.0.as_mut_ptr(), signals.as_ptr()))?;
            done(libc::posix_spawnattr_setflags(made.0.as_mut_ptr(), flags))?;
        }
        Ok(made)
    }
}

impl Drop for Attributes {
    fn drop(&mut self) {
        unsafe { libc::posix_spawnattr_destroy(self.0.as_mut_ptr()) };
    }
}

fn change() -> Option<Change> {
    #[cfg(target_env = "musl")]
    let change: Option<Change> = Some(libc::posix_spawn_file_actions_addchdir_np);
    #[cfg(not(target_env = "musl"))]
    let change = [c"posix_spawn_file_actions_addchdir_np", c"posix_spawn_file_actions_addchdir"].into_iter().find_map(
        |name| unsafe { std::mem::transmute::<*mut std::ffi::c_void, Option<Change>>(super::super::symbol(name)) },
    );
    change
}

#[cfg(target_env = "gnu")]
fn tells_failures() -> bool {
    let version = unsafe { CStr::from_ptr(libc::gnu_get_libc_version()) }.to_str().unwrap_or_default();
    let mut numbers = version.split('.').map_while(|number| number.parse::<u32>().ok());
    (numbers.next(), numbers.next()) >= (Some(2), Some(24))
}

#[cfg(not(target_env = "gnu"))]
fn tells_failures() -> bool {
    true
}

pub(super) fn launched(
    words: &[CString],
    directory: Option<&CStr>,
    variables: Option<&[CString]>,
    descriptors: [&OwnedFd; 3],
) -> io::Result<Child> {
    let searched = variables.is_some() && !words[0].to_bytes().contains(&b'/');
    let change = change();
    if searched || !tells_failures() || (directory.is_some() && change.is_none()) {
        return forked::launched(words, directory, variables, descriptors);
    }
    let mut actions = Actions::new()?;
    for (at, descriptor) in (libc::STDIN_FILENO..).zip(descriptors) {
        actions.duplicate(descriptor, at)?;
    }
    if let (Some(change), Some(directory)) = (change, directory) {
        actions.change_directory(change, directory)?;
    }
    let attributes = Attributes::with_broken_pipes_ending()?;
    let (arguments, held) = (listed(words), variables.map(listed));
    let environment = held.as_ref().map_or_else(|| unsafe { *environ() }, Vec::as_ptr);
    let (mut id, program, actions, attributes) = (0, words[0].as_ptr(), actions.0.as_ptr(), attributes.0.as_ptr());
    done(unsafe { libc::posix_spawnp(&raw mut id, program, actions, attributes, arguments.as_ptr(), environment) })?;
    Ok(Child::of(id))
}
