use std::cell::Ref;
use std::fs::{self, File, OpenOptions, Permissions};
use std::io::{self, IoSlice, Write as _};
use std::path::{Path, PathBuf};

use crate::error::Fault;
use crate::printer::culprit;
use crate::stamps::View;
use crate::system;
use crate::value::Value;
use crate::vector::{Element, Vector};

const LINKS: usize = 40;
const ATTEMPTS: usize = 16;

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

pub(crate) fn written(mut file: &File, pieces: &[&[u8]]) -> io::Result<()> {
    let mut slices: Vec<IoSlice> =
        pieces.iter().filter(|piece| !piece.is_empty()).map(|piece| IoSlice::new(piece)).collect();
    let mut left = &mut slices[..];
    while !left.is_empty() {
        match file.write_vectored(left) {
            Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
            Ok(wrote) => IoSlice::advance_slices(&mut left, wrote),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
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
    let mut source = File::open(path)?;
    let metadata = source.metadata()?;
    if metadata.is_dir() {
        return Err(system::is_a_directory());
    }
    if !metadata.is_file() {
        return Err(io::Error::other("not a file"));
    }
    if fs::canonicalize(new).is_ok_and(|new| fs::canonicalize(path).is_ok_and(|path| path == new)) {
        return Err(io::Error::other("the same file"));
    }
    swap(new, Some(metadata.permissions()), false, |mut file| io::copy(&mut source, &mut file).map(drop))
}

pub(crate) fn rename(path: &Path, new: &Path) -> io::Result<()> {
    if let Ok(there) = fs::symlink_metadata(new) {
        if there.is_dir() {
            return Err(system::is_a_directory());
        }
        if fs::symlink_metadata(path)?.is_dir() {
            return Err(system::already_exists());
        }
    }
    fs::rename(path, new)
}

pub(crate) fn unremovable(path: &Path) -> bool {
    let units = system::units(path.as_os_str());
    let end = units.iter().rposition(|&unit| !system::separates(unit)).map_or(0, |last| last + 1);
    let start = units[..end].iter().rposition(|&unit| system::separates(unit)).map_or(0, |at| at + 1);
    let dot = system::Unit::from(b'.');
    !units.is_empty() && (path.parent().is_none() || units[start..end] == [dot] || units[start..end] == [dot, dot])
}

pub(crate) fn remove(path: &Path) -> io::Result<()> {
    let kind = fs::symlink_metadata(path)?.file_type();
    if kind.is_dir() { fs::remove_dir_all(path) } else { system::remove_entry(path, kind) }
}

fn swap(
    path: &Path,
    permissions: Option<Permissions>,
    sync: bool,
    fill: impl FnOnce(&File) -> io::Result<()>,
) -> io::Result<()> {
    let target = followed(path)?;
    let kept = match fs::metadata(&target) {
        Ok(metadata) if metadata.is_dir() => return Err(system::is_a_directory()),
        Ok(metadata) if !metadata.is_file() => return Err(io::Error::other("not a file")),
        Ok(metadata) => {
            OpenOptions::new().write(true).open(&target)?;
            Some(metadata.permissions())
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(error),
    };
    let directory = target.parent().unwrap_or(Path::new(""));
    let permissions = permissions.or(kept).map(|permissions| system::ordinary(&permissions));
    let (new, file) = made(directory, permissions.is_some())?;
    let filled = filled(&file, fill, permissions, sync);
    drop(file);
    let swapped = filled.and_then(|()| fs::rename(&new, &target));
    if swapped.is_err() {
        let _ = fs::remove_file(&new);
    }
    swapped.map(|()| {
        if sync {
            system::sync_directory(directory);
        }
    })
}

fn followed(path: &Path) -> io::Result<PathBuf> {
    if let Err(error) = fs::metadata(path)
        && error.kind() != io::ErrorKind::NotFound
    {
        return Err(error);
    }
    let mut target = path.to_owned();
    for _ in 0..LINKS {
        if !fs::symlink_metadata(&target).is_ok_and(|metadata| metadata.file_type().is_symlink()) {
            return Ok(target);
        }
        let link = fs::read_link(&target)?;
        target = target.parent().map_or_else(|| link.clone(), |parent| parent.join(&link));
    }
    Err(io::Error::other("too many levels of symbolic links"))
}

fn made(directory: &Path, private: bool) -> io::Result<(PathBuf, File)> {
    let mut last = io::ErrorKind::AlreadyExists.into();
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    if private {
        system::private(&mut options);
    }
    for _ in 0..ATTEMPTS {
        let mut digits = [0; 8];
        getrandom::fill(&mut digits)?;
        let new = directory.join(format!(".ashly-{:016x}.tmp", u64::from_le_bytes(digits)));
        match options.open(&new) {
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => last = error,
            opened => return opened.map(|file| (new, file)),
        }
    }
    Err(last)
}

pub(crate) fn temporary(directory: &Path, folder: bool) -> io::Result<PathBuf> {
    let mut last = io::ErrorKind::AlreadyExists.into();
    for _ in 0..ATTEMPTS {
        let mut digits = [0; 8];
        getrandom::fill(&mut digits)?;
        let new = directory.join(format!("ashly-{:016x}", u64::from_le_bytes(digits)));
        match system::made_private(&new, folder) {
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => last = error,
            made => return made.map(|()| new),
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
    if sync { file.sync_all() } else { Ok(()) }
}

#[cfg(all(test, unix))]
mod tests {
    use std::fs::{self, Permissions};
    use std::os::unix::fs::PermissionsExt;

    use super::swap;

    fn mode_while_filled(old: Option<u32>, given: Option<u32>) -> u32 {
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
        swap(path.as_ref(), given.map(Permissions::from_mode), false, |file| {
            seen = file.metadata()?.permissions().mode() & 0o7777;
            Ok(())
        })
        .unwrap();
        assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o7777, seen);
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
}
