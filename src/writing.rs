use std::fs::{self, File, OpenOptions, Permissions};
use std::io::{self, IoSlice, Write as _};
use std::path::{Path, PathBuf};

use crate::error::Fault;
use crate::printer::culprit;
use crate::system;
use crate::value::Value;
use crate::vector::Element;

const LINKS: usize = 40;
const ATTEMPTS: usize = 16;

pub(crate) fn pieces(data: &Value) -> Result<Vec<&[u8]>, Fault> {
    match data {
        Value::String(text) => Ok(vec![text.as_bytes()]),
        Value::Vector(vector) if vector.element() == Some(Element::Uint8) => Ok(vector.chunks().collect()),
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
    let target = followed(path)?;
    let permissions = match fs::metadata(&target) {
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
    let (new, file) = made(directory)?;
    let filled = filled(&file, pieces, permissions);
    drop(file);
    let swapped = filled.and_then(|()| fs::rename(&new, &target));
    if swapped.is_err() {
        let _ = fs::remove_file(&new);
    }
    swapped.map(|()| system::sync_directory(directory))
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

fn made(directory: &Path) -> io::Result<(PathBuf, File)> {
    let mut last = io::ErrorKind::AlreadyExists.into();
    for _ in 0..ATTEMPTS {
        let mut digits = [0; 8];
        getrandom::fill(&mut digits)?;
        let new = directory.join(format!(".ashly-{:016x}.tmp", u64::from_le_bytes(digits)));
        match OpenOptions::new().write(true).create_new(true).open(&new) {
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => last = error,
            opened => return opened.map(|file| (new, file)),
        }
    }
    Err(last)
}

fn filled(file: &File, pieces: &[&[u8]], permissions: Option<Permissions>) -> io::Result<()> {
    written(file, pieces)?;
    if let Some(permissions) = permissions {
        file.set_permissions(permissions)?;
    }
    file.sync_all()
}
