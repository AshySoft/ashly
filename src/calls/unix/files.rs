use std::ffi::{CStr, OsString};
use std::io::{self, IoSlice, IoSliceMut};
use std::iter;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::ptr;

use rustix::fd::{BorrowedFd, OwnedFd};
use rustix::fs::{AtFlags, CWD, Dir, FileType, Mode, OFlags, RawMode, SeekFrom, openat, statat, unlinkat};
use rustix::io::{Errno, retry_on_intr};

use super::{NUL, micros, on, owned, terminated};
use crate::calls::{Kind, Opening, Stat};

const DIRECTORY: OFlags = OFlags::RDONLY.union(OFlags::DIRECTORY).union(OFlags::CLOEXEC);

#[repr(transparent)]
pub(crate) struct File(pub(super) OwnedFd);

#[derive(Clone, Copy)]
pub(crate) struct Permissions(pub(crate) RawMode);

impl Permissions {
    pub(crate) fn shown(self) -> i64 {
        i64::from(self.0 & 0o7777)
    }

    pub(crate) fn ordinary(self) -> Self {
        Self(self.0 & 0o777)
    }
}

impl From<rustix::fs::Stat> for Stat {
    fn from(stat: rustix::fs::Stat) -> Self {
        let kind = match FileType::from_raw_mode(stat.st_mode) {
            FileType::RegularFile => Kind::File,
            FileType::Directory => Kind::Directory,
            FileType::Symlink => Kind::Link,
            _ => Kind::Other,
        };
        let modified = micros(stat.st_mtime, stat.st_mtime_nsec);
        let permissions = Permissions(stat.st_mode);
        Self { kind, size: stat.st_size.cast_unsigned(), modified, permissions }
    }
}

impl File {
    pub(crate) fn open(path: &Path, opening: Opening) -> io::Result<Self> {
        let flag = |given, flag| if given { flag } else { OFlags::empty() };
        let (flags, mode) = match opening {
            Opening::Read => (OFlags::RDONLY, Mode::empty()),
            Opening::Write { read, append, create } => {
                let access = if read { OFlags::RDWR } else { OFlags::WRONLY };
                (access | flag(append, OFlags::APPEND) | flag(create, OFlags::CREATE), Mode::from_raw_mode(0o666))
            }
            Opening::New { private } => {
                let mode = Mode::from_raw_mode(if private { 0o600 } else { 0o666 });
                (OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL, mode)
            }
        };
        on(path, |path| openat(CWD, path, flags | OFlags::CLOEXEC, mode)).map(Self)
    }

    pub(crate) fn stat(&self) -> io::Result<Stat> {
        Ok(rustix::fs::fstat(&self.0)?.into())
    }

    pub(crate) fn read(&self, into: &mut [u8]) -> io::Result<usize> {
        Ok(retry_on_intr(|| rustix::io::read(&self.0, &mut *into))?)
    }

    pub(crate) fn read_at(&self, into: &mut [u8], at: u64) -> io::Result<usize> {
        Ok(retry_on_intr(|| rustix::io::pread(&self.0, &mut *into, at))?)
    }

    pub(crate) fn read_vectored(&self, into: &mut [IoSliceMut<'_>]) -> io::Result<usize> {
        Ok(retry_on_intr(|| rustix::io::readv(&self.0, into))?)
    }

    pub(crate) fn write_vectored(&self, pieces: &[IoSlice<'_>]) -> io::Result<usize> {
        Ok(retry_on_intr(|| rustix::io::writev(&self.0, pieces))?)
    }

    pub(crate) fn seek(&self, start: u64) -> io::Result<()> {
        rustix::fs::seek(&self.0, SeekFrom::Start(start))?;
        Ok(())
    }

    pub(crate) fn resize(&self, size: u64) -> io::Result<()> {
        Ok(retry_on_intr(|| rustix::fs::ftruncate(&self.0, size))?)
    }

    pub(crate) fn set_permissions(&self, Permissions(mode): Permissions) -> io::Result<()> {
        Ok(retry_on_intr(|| rustix::fs::fchmod(&self.0, Mode::from_raw_mode(mode)))?)
    }

    pub(crate) fn sync(&self) -> io::Result<()> {
        #[cfg(not(target_os = "macos"))]
        let sync = || rustix::fs::fsync(&self.0);
        #[cfg(target_os = "macos")]
        let sync = || rustix::fs::fcntl_fullfsync(&self.0);
        Ok(retry_on_intr(sync)?)
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn copy_in_kernel(&self, into: &Self) -> io::Result<bool> {
        const MOST: usize = 1 << 30;
        let mut copied = false;
        loop {
            match retry_on_intr(|| rustix::fs::copy_file_range(&self.0, None, &into.0, None, MOST)) {
                Ok(0) => return Ok(copied),
                Ok(_) => copied = true,
                Err(Errno::OVERFLOW) => return Ok(false),
                Err(Errno::NOSYS | Errno::XDEV | Errno::INVAL | Errno::PERM | Errno::OPNOTSUPP | Errno::BADF)
                    if !copied =>
                {
                    return Ok(false);
                }
                Err(error) => return Err(error.into()),
            }
        }
    }
}

pub(crate) fn stat(path: &Path) -> io::Result<Stat> {
    on(path, |path| statat(CWD, path, AtFlags::empty())).map(Stat::from)
}

pub(crate) fn link_stat(path: &Path) -> io::Result<Stat> {
    on(path, |path| statat(CWD, path, AtFlags::SYMLINK_NOFOLLOW)).map(Stat::from)
}

pub(crate) fn read_link(path: &Path) -> io::Result<PathBuf> {
    on(path, |path| rustix::fs::readlinkat(CWD, path, Vec::new())).map(|link| PathBuf::from(owned(link.as_bytes())))
}

pub(crate) fn canonical(path: &Path) -> io::Result<PathBuf> {
    let path = terminated(path.as_os_str().as_bytes(), NUL)?;
    let found = unsafe { libc::realpath(path.as_ptr(), ptr::null_mut()) };
    if found.is_null() {
        return Err(io::Error::last_os_error());
    }
    let whole = owned(unsafe { CStr::from_ptr(found) }.to_bytes());
    unsafe { libc::free(found.cast()) };
    Ok(PathBuf::from(whole))
}

pub(crate) fn names(path: &Path) -> io::Result<impl Iterator<Item = io::Result<OsString>>> {
    let mut entries = Dir::new(on(path, |path| openat(CWD, path, DIRECTORY, Mode::empty()))?)?;
    Ok(iter::from_fn(move || {
        loop {
            match entries.read()? {
                Ok(entry) if stands_for_directory(entry.file_name()) => {}
                read => return Some(read.map(|entry| owned(entry.file_name().to_bytes())).map_err(io::Error::from)),
            }
        }
    }))
}

fn stands_for_directory(name: &CStr) -> bool {
    name == c"." || name == c".."
}

pub(crate) fn make_directory(path: &Path, private: bool) -> io::Result<()> {
    let mode = Mode::from_raw_mode(if private { 0o700 } else { 0o777 });
    on(path, |path| rustix::fs::mkdirat(CWD, path, mode))
}

pub(crate) fn rename(path: &Path, new: &Path) -> io::Result<()> {
    on(path, |path| Ok(on(new, |new| rustix::fs::renameat(CWD, path, CWD, new))))?
}

pub(crate) fn remove(path: &Path) -> io::Result<()> {
    if link_stat(path)?.kind == Kind::Directory {
        on(path, |path| remove_tree(CWD, path))
    } else {
        on(path, |path| unlinkat(CWD, path, AtFlags::empty()))
    }
}

fn remove_tree(parent: BorrowedFd<'_>, name: &CStr) -> rustix::io::Result<()> {
    let opened = retry_on_intr(|| openat(parent, name, DIRECTORY | OFlags::NOFOLLOW, Mode::empty()))?;
    let mut entries = Dir::new(opened)?;
    while let Some(entry) = entries.read() {
        let entry = entry?;
        let name = entry.file_name();
        if stands_for_directory(name) {
            continue;
        }
        match remove_entry(entries.fd()?, name, entry.file_type()) {
            Err(Errno::NOENT) => {}
            removed => removed?,
        }
    }
    match unlinkat(parent, name, AtFlags::REMOVEDIR) {
        Err(Errno::NOENT) => Ok(()),
        removed => removed,
    }
}

fn remove_entry(parent: BorrowedFd<'_>, name: &CStr, kind: FileType) -> rustix::io::Result<()> {
    if matches!(kind, FileType::Directory | FileType::Unknown) {
        match remove_tree(parent, name) {
            Err(Errno::NOTDIR | Errno::LOOP) => {}
            removed => return removed,
        }
    }
    unlinkat(parent, name, AtFlags::empty())
}

pub(crate) fn sync_directory(directory: &Path) {
    let directory = if directory.as_os_str().is_empty() { Path::new(".") } else { directory };
    if let Ok(opened) = File::open(directory, Opening::Read) {
        let _ = opened.sync();
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::os::fd::AsFd;

    use super::{CWD, DIRECTORY, FileType, Mode, openat, remove_entry};

    #[test]
    fn an_entry_that_stopped_being_a_directory_is_removed_as_the_file_it_became() {
        let directory = "target/tests/calls/changed";
        let _ = fs::remove_dir_all(directory);
        fs::create_dir_all(directory).unwrap();
        fs::write(format!("{directory}/file"), "kept").unwrap();
        let parent = openat(CWD, directory, DIRECTORY, Mode::empty()).unwrap();
        remove_entry(parent.as_fd(), c"file", FileType::Directory).unwrap();
        assert_eq!(fs::read_dir(directory).unwrap().count(), 0);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_listing_the_system_cuts_short_gives_the_names_before_its_error() {
        let directory = "target/tests/calls/cut";
        fs::create_dir_all(directory).unwrap();
        for name in ["one", "two"] {
            fs::write(format!("{directory}/{name}"), name).unwrap();
        }
        let listed = std::thread::spawn(move || {
            let mut listing = super::names(directory.as_ref()).unwrap();
            let first = listing.next().unwrap().unwrap();
            crate::calls::refuse(libc::SYS_getdents64, libc::EIO);
            let second = listing.next().unwrap().unwrap();
            let refused = listing.next().unwrap().unwrap_err().raw_os_error();
            assert!(listing.next().is_none());
            (first, second, refused)
        });
        let (first, second, refused) = listed.join().unwrap();
        assert!([["one", "two"], ["two", "one"]].contains(&[first.to_str().unwrap(), second.to_str().unwrap()]));
        assert_eq!(refused, Some(libc::EIO));
    }
}
