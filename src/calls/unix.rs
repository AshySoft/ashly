mod files;
mod net;
mod process;
mod threads;

#[cfg(not(any(target_env = "musl", target_os = "openbsd")))]
use std::ffi::c_void;
use std::ffi::{CStr, CString, OsStr, OsString, c_char};
use std::io;
#[cfg(target_os = "linux")]
use std::io::Read;
use std::mem::MaybeUninit;
use std::os::unix::ffi::OsStrExt;
use std::path::{Component, Path, PathBuf};
use std::ptr;
use std::time::Duration;

use rustix::event::{PollFd, PollFlags, poll};
use rustix::fd::OwnedFd;
use rustix::io::{Errno, retry_on_intr};
#[cfg(target_os = "linux")]
use rustix::rand::{GetRandomFlags, getrandom};
use rustix::thread::{NanosleepRelativeResult, nanosleep};
use rustix::time::{ClockId, Timespec, clock_gettime};

pub(crate) use files::{
    File, Permissions, canonical, link_stat, make_directory, names, read_link, remove, rename, stat, sync_directory,
};
pub(crate) use net::{Socket, resolve};
pub(crate) use process::{Child, Pipe, start};
pub(super) use threads::{Thread, name_thread, wait, wake, yield_now};

#[cfg(target_os = "netbsd")]
use crate::calls::Kind;
#[cfg(target_os = "linux")]
use crate::calls::Opening;

#[cfg(any(target_os = "macos", target_os = "netbsd", target_os = "openbsd"))]
const MOST: usize = 256;
const NUL: &str = "file name contained an unexpected NUL byte";

fn on<T>(path: &Path, call: impl Fn(&CStr) -> rustix::io::Result<T>) -> io::Result<T> {
    let path = terminated(path.as_os_str().as_bytes(), NUL)?;
    Ok(retry_on_intr(|| call(&path))?)
}

fn terminated(text: &[u8], refused: &'static str) -> io::Result<CString> {
    CString::new(text).map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, refused))
}

fn owned(bytes: &[u8]) -> OsString {
    OsStr::from_bytes(bytes).to_owned()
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

fn ready(descriptor: &OwnedFd, events: PollFlags, within: Duration) -> io::Result<PollFlags> {
    let mut waited = [PollFd::new(descriptor, events)];
    polled(&mut waited, within)?;
    Ok(waited[0].revents())
}

fn polled(waited: &mut [PollFd<'_>], within: Duration) -> io::Result<()> {
    const LONGEST: Duration = Duration::from_hours(1);
    match poll(waited, Timespec::try_from(within.min(LONGEST)).ok().as_ref()) {
        Err(Errno::INTR) => Ok(()),
        polled => Ok(polled.map(drop)?),
    }
}

fn micros(seconds: i64, nanoseconds: impl Into<i128>) -> i64 {
    let whole = (i128::from(seconds) * 1_000_000_000 + nanoseconds.into()) / 1_000;
    i64::try_from(whole).unwrap_or(if seconds < 0 { i64::MIN } else { i64::MAX })
}

pub(crate) fn wall_clock() -> i64 {
    let now = clock_gettime(ClockId::Realtime);
    micros(now.tv_sec, now.tv_nsec)
}

pub(crate) fn uptime() -> Duration {
    #[cfg(not(target_os = "macos"))]
    let now = clock_gettime(ClockId::Monotonic);
    #[cfg(target_os = "macos")]
    let now = {
        let mut now = libc::timespec { tv_sec: 0, tv_nsec: 0 };
        unsafe { libc::clock_gettime(libc::CLOCK_UPTIME_RAW, &raw mut now) };
        now
    };
    let nanoseconds = u32::try_from(now.tv_nsec).expect("a clock's nanoseconds are below a second");
    Duration::new(now.tv_sec.cast_unsigned(), nanoseconds)
}

pub(super) struct Timer(Timespec);

impl Timer {
    pub(super) fn new(every: Duration) -> Self {
        Self(Timespec::try_from(every).unwrap_or(Timespec { tv_sec: i64::MAX, tv_nsec: 0 }))
    }

    pub(super) fn wait(&self) {
        let mut left = self.0;
        while let NanosleepRelativeResult::Interrupted(rest) = nanosleep(&left) {
            left = rest;
        }
    }
}

#[cfg(target_os = "linux")]
pub(crate) fn random(bytes: &mut [u8], waits: bool) -> io::Result<()> {
    let ways =
        if waits { &[GetRandomFlags::empty()][..] } else { &[GetRandomFlags::INSECURE, GetRandomFlags::NONBLOCK] };
    for &way in ways {
        match fill(bytes, |bytes| getrandom(bytes, way)) {
            Err(Errno::NOSYS | Errno::PERM | Errno::INVAL | Errno::AGAIN) => {}
            filled => return Ok(filled?),
        }
    }
    random_from_device(bytes, waits)
}

#[cfg(target_os = "linux")]
fn random_from_device(bytes: &mut [u8], waits: bool) -> io::Result<()> {
    if waits {
        let File(random) = File::open(Path::new("/dev/random"), Opening::Read)?;
        retry_on_intr(|| poll(&mut [PollFd::new(&random, PollFlags::IN)], None))?;
    }
    File::open(Path::new("/dev/urandom"), Opening::Read)?.read_exact(bytes)
}

#[cfg(not(target_os = "linux"))]
pub(crate) fn random(bytes: &mut [u8], _: bool) -> io::Result<()> {
    Ok(fill(bytes, drawn)?)
}

fn fill(mut bytes: &mut [u8], draw: impl Fn(&mut [u8]) -> rustix::io::Result<usize>) -> rustix::io::Result<()> {
    while !bytes.is_empty() {
        let drawn = retry_on_intr(|| draw(bytes))?;
        bytes = &mut bytes[drawn..];
    }
    Ok(())
}

#[cfg(target_os = "freebsd")]
fn drawn(bytes: &mut [u8]) -> rustix::io::Result<usize> {
    let drawn = unsafe { libc::getrandom(bytes.as_mut_ptr().cast(), bytes.len(), 0) };
    usize::try_from(drawn).map_err(|_| last_error())
}

#[cfg(target_os = "netbsd")]
fn drawn(bytes: &mut [u8]) -> rustix::io::Result<usize> {
    type Draw = unsafe extern "C" fn(*mut c_void, usize, u32) -> isize;
    let newer = symbol(c"getrandom");
    if !newer.is_null() {
        let draw = unsafe { std::mem::transmute::<*mut c_void, Draw>(newer) };
        let drawn = unsafe { draw(bytes.as_mut_ptr().cast(), bytes.len(), 0) };
        return usize::try_from(drawn).map_err(|_| last_error());
    }
    let (name, mut count) = ([libc::CTL_KERN, libc::KERN_ARND], bytes.len().min(MOST));
    let into = bytes.as_mut_ptr().cast();
    match unsafe { libc::sysctl(name.as_ptr(), 2, into, &raw mut count, ptr::null(), 0) } {
        0 => Ok(count),
        _ => Err(last_error()),
    }
}

#[cfg(any(target_os = "macos", target_os = "openbsd"))]
fn drawn(bytes: &mut [u8]) -> rustix::io::Result<usize> {
    let count = bytes.len().min(MOST);
    match unsafe { libc::getentropy(bytes.as_mut_ptr().cast(), count) } {
        0 => Ok(count),
        _ => Err(last_error()),
    }
}

#[cfg(not(any(target_env = "musl", target_os = "openbsd")))]
fn symbol(name: &CStr) -> *mut c_void {
    unsafe { libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr()) }
}

#[cfg(target_env = "gnu")]
fn glibc_version() -> Option<(u32, u32)> {
    let version = unsafe { CStr::from_ptr(libc::gnu_get_libc_version()) }.to_str().ok()?;
    let mut numbers = version.split('.').map(str::parse);
    Some((numbers.next()?.ok()?, numbers.next()?.ok()?))
}

fn last_error() -> Errno {
    let code = io::Error::last_os_error().raw_os_error().unwrap_or_default();
    Errno::from_raw_os_error(code)
}

pub(crate) fn variable(name: &str) -> Option<OsString> {
    let name = CString::new(name).ok()?;
    let value = unsafe { libc::getenv(name.as_ptr()) };
    (!value.is_null()).then(|| owned(unsafe { CStr::from_ptr(value) }.to_bytes()))
}

#[cfg(target_os = "macos")]
fn environ() -> *mut *const *mut c_char {
    unsafe { libc::_NSGetEnviron().cast() }
}

#[cfg(all(target_os = "freebsd", not(target_feature = "crt-static")))]
fn environ() -> *mut *const *mut c_char {
    static mut NONE: *const *mut c_char = ptr::null();
    let found = symbol(c"environ");
    if found.is_null() { &raw mut NONE } else { found.cast() }
}

#[cfg(not(any(target_os = "macos", all(target_os = "freebsd", not(target_feature = "crt-static")))))]
fn environ() -> *mut *const *mut c_char {
    unsafe extern "C" {
        static mut environ: *const *mut c_char;
    }
    &raw mut environ
}

pub(crate) fn environment() -> Vec<(OsString, OsString)> {
    let mut variables = Vec::new();
    let mut place = unsafe { *environ() };
    while !place.is_null() && !unsafe { *place }.is_null() {
        let variable = unsafe { CStr::from_ptr(*place) }.to_bytes();
        if let Some(end) = variable.iter().skip(1).position(|&byte| byte == b'=') {
            variables.push((owned(&variable[..=end]), owned(&variable[end + 2..])));
        }
        place = unsafe { place.add(1) };
    }
    variables
}

pub(crate) fn working_directory() -> io::Result<PathBuf> {
    let directory = PathBuf::from(owned(rustix::process::getcwd(Vec::new())?.as_bytes()));
    if directory.is_absolute() { Ok(directory) } else { Err(Errno::NOENT.into()) }
}

pub(crate) fn absolute(path: &Path) -> io::Result<PathBuf> {
    let given = path.as_os_str().as_bytes();
    let mut whole = if path.is_relative() {
        working_directory()?
    } else if given.starts_with(b"//") && !given.starts_with(b"///") {
        PathBuf::from("//")
    } else {
        PathBuf::from("/")
    };
    whole.extend(path.components().filter(|part| matches!(part, Component::Normal(_) | Component::ParentDir)));
    if given.ends_with(b"/") {
        whole.push("");
    }
    Ok(whole)
}

pub(crate) fn home() -> Option<PathBuf> {
    variable("HOME").filter(|home| !home.is_empty()).or_else(listed_home).map(PathBuf::from)
}

fn listed_home() -> Option<OsString> {
    const ROOM: usize = 512;
    let room = usize::try_from(unsafe { libc::sysconf(libc::_SC_GETPW_R_SIZE_MAX) }).unwrap_or(ROOM);
    let mut texts = vec![0; room];
    let mut entry = MaybeUninit::uninit();
    let mut found = ptr::null_mut();
    let user = unsafe { libc::getuid() };
    let status = unsafe { libc::getpwuid_r(user, entry.as_mut_ptr(), texts.as_mut_ptr(), texts.len(), &raw mut found) };
    if status != 0 || found.is_null() {
        return None;
    }
    Some(owned(unsafe { CStr::from_ptr((*found).pw_dir) }.to_bytes()))
}

#[cfg(target_os = "macos")]
pub(crate) fn temporary_directory() -> PathBuf {
    if let Some(given) = variable("TMPDIR") {
        return PathBuf::from(given);
    }
    let asked = |into: *mut c_char, room| unsafe { libc::confstr(libc::_CS_DARWIN_USER_TEMP_DIR, into, room) };
    let mut held = vec![0_u8; asked(ptr::null_mut(), 0)];
    let written = asked(held.as_mut_ptr().cast(), held.len());
    path_in(&held).filter(|_| written == held.len()).unwrap_or_else(|| PathBuf::from("/tmp"))
}

#[cfg(not(target_os = "linux"))]
fn path_in(held: &[u8]) -> Option<PathBuf> {
    CStr::from_bytes_until_nul(held).ok().map(|found| PathBuf::from(owned(found.to_bytes())))
}

#[cfg(target_os = "linux")]
pub(crate) fn program_file() -> Option<PathBuf> {
    read_link(Path::new("/proc/self/exe")).ok()
}

#[cfg(target_os = "macos")]
pub(crate) fn program_file() -> Option<PathBuf> {
    unsafe extern "C" {
        fn _NSGetExecutablePath(into: *mut c_char, room: *mut u32) -> i32;
    }
    let mut room = 0;
    unsafe { _NSGetExecutablePath(ptr::null_mut(), &raw mut room) };
    let mut held = vec![0_u8; room as usize];
    let found = unsafe { _NSGetExecutablePath(held.as_mut_ptr().cast(), &raw mut room) } == 0;
    path_in(&held).filter(|_| found)
}

#[cfg(target_os = "freebsd")]
pub(crate) fn program_file() -> Option<PathBuf> {
    path_in(&setting([libc::CTL_KERN, libc::KERN_PROC, libc::KERN_PROC_PATHNAME, -1])?)
}

#[cfg(target_os = "netbsd")]
pub(crate) fn program_file() -> Option<PathBuf> {
    let named = setting([libc::CTL_KERN, libc::KERN_PROC_ARGS, -1, libc::KERN_PROC_PATHNAME]);
    named.as_deref().and_then(path_in).filter(|named| !named.as_os_str().is_empty()).or_else(|| {
        let program = Path::new("/proc/curproc/exe");
        stat(program).is_ok_and(|stat| stat.kind == Kind::File).then(|| read_link(program).ok())?
    })
}

#[cfg(target_os = "openbsd")]
pub(crate) fn program_file() -> Option<PathBuf> {
    let process = rustix::process::getpid().as_raw_nonzero().get();
    let words = setting([libc::CTL_KERN, libc::KERN_PROC_ARGS, process, libc::KERN_PROC_ARGV])?;
    let first = usize::from_ne_bytes(*words.first_chunk()?).checked_sub(words.as_ptr().addr())?;
    let name = path_in(words.get(first..)?)?;
    if name.as_os_str().as_bytes().contains(&b'/') { canonical(&name).ok() } else { Some(name) }
}

#[cfg(any(target_os = "freebsd", target_os = "netbsd", target_os = "openbsd"))]
fn setting(name: [i32; 4]) -> Option<Vec<u8>> {
    let asked = |into: *mut u8, mut size: usize| {
        let done = unsafe { libc::sysctl(name.as_ptr(), 4, into.cast(), &raw mut size, ptr::null_mut(), 0) } == 0;
        done.then_some(size)
    };
    let mut held = vec![0_u8; asked(ptr::null_mut(), 0)?];
    let size = asked(held.as_mut_ptr(), held.len())?;
    held.truncate(size);
    Some(held)
}

#[cfg(all(test, target_os = "linux"))]
pub(crate) fn refuse(call: libc::c_long, error: i32) {
    let step = |code, k, jf| libc::sock_filter { code, jt: 0, jf, k };
    let mut steps = [
        step(0x20, 0, 0),
        step(0x15, u32::try_from(call).unwrap(), 1),
        step(0x06, libc::SECCOMP_RET_ERRNO | error.cast_unsigned(), 0),
        step(0x06, libc::SECCOMP_RET_ALLOW, 0),
    ];
    let filter = libc::sock_fprog { len: 4, filter: steps.as_mut_ptr() };
    rustix::thread::set_no_new_privs(true).unwrap();
    let set = unsafe { libc::prctl(libc::PR_SET_SECCOMP, libc::SECCOMP_MODE_FILTER, &raw const filter) };
    assert_eq!(set, 0, "{}", io::Error::last_os_error());
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use std::thread;

    use super::{random, refuse};

    #[test]
    fn random_bytes_are_drawn_where_the_systems_call_is_refused() {
        let drawn = thread::spawn(|| {
            refuse(libc::SYS_getrandom, libc::EPERM);
            [true, false, true].map(|waits| {
                let mut bytes = [0; 600];
                random(&mut bytes, waits).unwrap();
                bytes
            })
        });
        let drawn = drawn.join().unwrap();
        assert!(drawn[0] != drawn[1] && drawn[1] != drawn[2] && drawn[0] != drawn[2]);
        assert!(drawn.iter().all(|bytes| bytes[590..].iter().any(|&byte| byte != 0)));
    }
}
