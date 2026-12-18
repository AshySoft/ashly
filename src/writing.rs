use std::borrow::Cow;
use std::io::{self, IoSlice};
use std::path::{Path, PathBuf};

use crate::calls::{self, File, Kind, Opening, Permissions, Stat};
use crate::error::Fault;
use crate::layout::Ref;
use crate::printer::culprit;
use crate::stamps::View;
use crate::system;
use crate::value::Value;
use crate::vector::{Element, Vector};

const LINKS: usize = 40;
const ATTEMPTS: usize = 16;
const CHUNK: usize = 65_536;

pub(crate) enum Data<'a> {
    Text(Ref<'a, str>),
    Bytes(View<'a, Vector>),
}

impl Data<'_> {
    pub(crate) fn pieces(&self) -> Vec<&[u8]> {
        match self {
            Self::Text(text) => vec![text.as_bytes()],
            Self::Bytes(vector) => vector.chunks().collect(),
        }
    }

    pub(crate) fn bytes(&self) -> Cow<'_, [u8]> {
        let pieces = self.pieces();
        if let [piece] = pieces[..] { Cow::Borrowed(piece) } else { Cow::Owned(pieces.concat()) }
    }
}

pub(crate) fn data_of(data: &Value) -> Result<Data<'_>, Fault> {
    match data {
        Value::String(stamp, text) => Ok(Data::Text(text.text(*stamp))),
        Value::Vector(stamp, vector) if vector.at(*stamp).element() == Some(Element::Uint8) => {
            Ok(Data::Bytes(vector.at(*stamp)))
        }
        _ => Err(Fault::NotA(culprit(":string or (vector :uint8)"), culprit(data))),
    }
}

pub(crate) fn written(file: &File, pieces: &[&[u8]]) -> io::Result<()> {
    let mut slices: Vec<IoSlice> =
        pieces.iter().filter(|piece| !piece.is_empty()).map(|piece| IoSlice::new(piece)).collect();
    let mut left = &mut slices[..];
    while !left.is_empty() {
        match file.write_vectored(left) {
            Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
            Ok(wrote) => IoSlice::advance_slices(&mut left, wrote),
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

pub(crate) fn replace(path: &Path, pieces: &[&[u8]]) -> io::Result<()> {
    swap(path, None, true, |file| written(file, pieces))
}

pub fn replace_file(path: &Path, bytes: &[u8]) -> io::Result<()> {
    replace(path, &[bytes])
}

pub(crate) fn copy(path: &Path, new: &Path) -> io::Result<()> {
    let source = File::open(path, Opening::Read)?;
    let stat = source.stat()?;
    plain(&stat)?;
    if calls::canonical(new).is_ok_and(|new| calls::canonical(path).is_ok_and(|path| path == new)) {
        return Err(io::Error::other("the same file"));
    }
    swap(new, Some(stat.permissions), false, |file| {
        #[cfg(target_os = "linux")]
        if source.copy_in_kernel(file)? {
            return Ok(());
        }
        let mut chunk = vec![0; CHUNK];
        loop {
            match source.read(&mut chunk)? {
                0 => return Ok(()),
                read => written(file, &[&chunk[..read]])?,
            }
        }
    })
}

fn plain(stat: &Stat) -> io::Result<()> {
    match stat.kind {
        Kind::File => Ok(()),
        Kind::Directory => Err(system::is_a_directory()),
        Kind::Link | Kind::Other => Err(io::Error::other("not a file")),
    }
}

pub(crate) fn rename(path: &Path, new: &Path) -> io::Result<()> {
    if let Ok(there) = calls::link_stat(new) {
        if there.kind == Kind::Directory {
            return Err(system::is_a_directory());
        }
        if calls::link_stat(path)?.kind == Kind::Directory {
            return Err(system::already_exists());
        }
    }
    calls::rename(path, new)
}

pub(crate) fn make_directories(path: &Path) -> io::Result<()> {
    let mut missing = Vec::new();
    for directory in path.ancestors().filter(|directory| directory.parent().is_some()) {
        match made_directory(directory) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => missing.push(directory),
            made => {
                made?;
                break;
            }
        }
    }
    missing.into_iter().rev().try_for_each(made_directory)
}

fn made_directory(path: &Path) -> io::Result<()> {
    match calls::make_directory(path, false) {
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists && calls::is_directory(path) => Ok(()),
        made => made,
    }
}

pub(crate) fn unremovable(path: &Path) -> bool {
    let units = system::units(path.as_os_str());
    let end = units.iter().rposition(|&unit| !system::separates(unit)).map_or(0, |last| last + 1);
    let start = units[..end].iter().rposition(|&unit| system::separates(unit)).map_or(0, |at| at + 1);
    let dot = system::Unit::from(b'.');
    !units.is_empty() && (path.parent().is_none() || units[start..end] == [dot] || units[start..end] == [dot, dot])
}

fn swap(
    path: &Path,
    permissions: Option<Permissions>,
    sync: bool,
    fill: impl FnOnce(&File) -> io::Result<()>,
) -> io::Result<()> {
    let target = followed(path)?;
    let kept = match calls::stat(&target) {
        Ok(stat) => {
            plain(&stat)?;
            File::open(&target, Opening::Write { read: false, append: false, create: false })?;
            Some(stat.permissions)
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(error),
    };
    let directory = target.parent().unwrap_or(Path::new(""));
    let permissions = permissions.or(kept).map(Permissions::ordinary);
    let (new, file) = made(directory, permissions.is_some())?;
    let filled = filled(&file, fill, permissions, sync);
    drop(file);
    let swapped = filled.and_then(|()| calls::rename(&new, &target));
    if swapped.is_err() {
        let _ = calls::remove(&new);
    }
    swapped.map(|()| {
        if sync {
            calls::sync_directory(directory);
        }
    })
}

fn followed(path: &Path) -> io::Result<PathBuf> {
    if let Err(error) = calls::stat(path)
        && error.kind() != io::ErrorKind::NotFound
    {
        return Err(error);
    }
    let mut target = path.to_owned();
    for _ in 0..LINKS {
        if !calls::link_stat(&target).is_ok_and(|stat| stat.kind == Kind::Link) {
            return Ok(target);
        }
        let link = calls::read_link(&target)?;
        target = target.parent().map_or_else(|| link.clone(), |parent| parent.join(&link));
    }
    Err(io::Error::other("too many levels of symbolic links"))
}

fn made(directory: &Path, private: bool) -> io::Result<(PathBuf, File)> {
    named(directory, ".ashly-", ".tmp", |new| File::open(new, Opening::New { private }))
}

pub(crate) fn temporary(directory: &Path, folder: bool) -> io::Result<PathBuf> {
    let (path, ()) = named(directory, "ashly-", "", |new| {
        if folder {
            calls::make_directory(new, true)
        } else {
            File::open(new, Opening::New { private: true }).map(drop)
        }
    })?;
    Ok(path)
}

fn named<T>(
    directory: &Path,
    start: &str,
    end: &str,
    make: impl Fn(&Path) -> io::Result<T>,
) -> io::Result<(PathBuf, T)> {
    let mut last = io::ErrorKind::AlreadyExists.into();
    for _ in 0..ATTEMPTS {
        let mut digits = [0; 8];
        calls::random(&mut digits, true)?;
        let new = directory.join(format!("{start}{:016x}{end}", u64::from_le_bytes(digits)));
        match make(&new) {
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => last = error,
            made => return made.map(|made| (new, made)),
        }
    }
    Err(last)
}

fn filled(
    file: &File,
    fill: impl FnOnce(&File) -> io::Result<()>,
    permissions: Option<Permissions>,
    sync: bool,
) -> io::Result<()> {
    if let Some(permissions) = permissions {
        file.set_permissions(permissions)?;
    }
    fill(file)?;
    if sync { file.sync() } else { Ok(()) }
}

#[cfg(all(test, unix))]
mod tests {
    use std::fs::{self, Permissions};
    use std::os::unix::fs::PermissionsExt;

    use super::swap;
    use crate::calls;

    fn mode_while_filled(old: Option<u32>, given: Option<rustix::fs::RawMode>) -> i64 {
        let directory = format!("target/tests/writing/{}-{}", old.unwrap_or(0), given.unwrap_or(0));
        let _ = fs::remove_dir_all(&directory);
        fs::create_dir_all(&directory).unwrap();
        let path = format!("{directory}/file");
        if let Some(old) = old {
            fs::write(&path, b"old").unwrap();
            let special = |mode| fs::set_permissions(&path, Permissions::from_mode(mode));
            special(old).or_else(|_| special(old & !0o1000)).unwrap();
        }
        let mut seen = 0;
        swap(path.as_ref(), given.map(calls::Permissions), false, |file| {
            seen = file.stat()?.permissions.shown();
            Ok(())
        })
        .unwrap();
        assert_eq!(i64::from(fs::metadata(&path).unwrap().permissions().mode() & 0o7777), seen);
        seen
    }

    #[test]
    fn new_contents_are_written_under_the_permissions_they_end_with_and_no_special_bit() {
        assert_eq!(mode_while_filled(Some(0o600), None), 0o600);
        assert_eq!(mode_while_filled(Some(0o640), None), 0o640);
        assert_eq!(mode_while_filled(Some(0o7755), None), 0o755);
        assert_eq!(mode_while_filled(None, Some(0o6700)), 0o700);
        assert_eq!(mode_while_filled(Some(0o644), Some(0o600)), 0o600);
    }
    #[cfg(target_os = "linux")]
    #[test]
    fn a_copy_is_made_by_hand_where_the_kernel_makes_none_and_raises_its_other_errors() {
        let directory = "target/tests/writing/copied";
        fs::create_dir_all(directory).unwrap();
        let (path, new) = (format!("{directory}/old"), format!("{directory}/new"));
        let contents = "a line\n".repeat(50_000);
        fs::write(&path, &contents).unwrap();
        let copied = |refused: i32| {
            let _ = fs::remove_file(&new);
            let copied = std::thread::scope(|scope| {
                let copying = scope.spawn(|| {
                    calls::refuse(libc::SYS_copy_file_range, refused);
                    super::copy(path.as_ref(), new.as_ref()).map_err(|error| error.raw_os_error())
                });
                copying.join().unwrap()
            });
            copied.map(|()| fs::read_to_string(&new).unwrap() == contents)
        };
        for refused in [libc::ENOSYS, libc::EXDEV, libc::EINVAL, libc::EPERM, libc::EOPNOTSUPP, libc::EOVERFLOW] {
            assert_eq!(copied(refused), Ok(true), "{refused}");
        }
        for raised in [libc::ETXTBSY, libc::EIO, libc::ENOSPC] {
            assert_eq!(copied(raised), Err(Some(raised)));
        }
        assert_eq!(fs::read_dir(directory).unwrap().count(), 1);
    }
}
