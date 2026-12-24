#[cfg(unix)]
mod units {
    use std::ffi::{OsStr, OsString};
    use std::fs::{self, File, FileType, Metadata, OpenOptions, Permissions};
    use std::io;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::{DirBuilderExt, FileExt, MetadataExt, OpenOptionsExt, PermissionsExt};
    use std::path::Path;

    use crate::vector::Element;

    pub(crate) type Unit = u8;

    pub(crate) const ELEMENT: Element = Element::Uint8;

    pub(crate) const SLASH: Unit = b'/';

    const EEXIST: i32 = 17;
    const EISDIR: i32 = 21;
    const ENOENT: i32 = 2;

    pub(crate) fn units(name: &OsStr) -> Vec<Unit> {
        name.as_bytes().to_vec()
    }

    pub(crate) fn name(units: &[Unit]) -> OsString {
        OsStr::from_bytes(units).to_owned()
    }

    pub(crate) fn text(units: &[Unit]) -> Option<String> {
        str::from_utf8(units).ok().map(str::to_owned)
    }

    pub(crate) fn code_points(units: &[Unit]) -> Vec<u32> {
        let mut points = Vec::with_capacity(units.len());
        for chunk in units.utf8_chunks() {
            points.extend(chunk.valid().chars().map(u32::from));
            points.extend(chunk.invalid().iter().map(|&byte| u32::from(byte)));
        }
        points
    }

    pub(crate) fn separates(unit: Unit) -> bool {
        unit == SLASH
    }

    pub(crate) fn written(units: &[Unit]) -> Vec<Unit> {
        units.to_vec()
    }

    pub(crate) fn read_at(file: &File, buffer: &mut [u8], at: u64) -> io::Result<usize> {
        file.read_at(buffer, at)
    }

    pub(crate) fn is_a_directory() -> io::Error {
        io::Error::from_raw_os_error(EISDIR)
    }

    pub(crate) fn not_found() -> io::Error {
        io::Error::from_raw_os_error(ENOENT)
    }

    pub(crate) fn already_exists() -> io::Error {
        io::Error::from_raw_os_error(EEXIST)
    }

    pub(crate) fn permissions(metadata: &Metadata) -> i64 {
        i64::from(metadata.permissions().mode() & 0o7777)
    }

    pub(crate) fn root(units: &[Unit]) -> (Vec<Unit>, usize) {
        let length = units.iter().take_while(|&&unit| separates(unit)).count();
        (if length > 0 { vec![SLASH] } else { Vec::new() }, length)
    }

    pub(crate) fn remove_entry(path: &Path, _: FileType) -> io::Result<()> {
        fs::remove_file(path)
    }

    pub(crate) fn made_private(path: &Path, directory: bool) -> io::Result<()> {
        if directory {
            fs::DirBuilder::new().mode(0o700).create(path)
        } else {
            fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(path).map(drop)
        }
    }

    pub(crate) fn private(options: &mut OpenOptions) -> &mut OpenOptions {
        options.mode(0o600)
    }

    pub(crate) fn ordinary(permissions: &Permissions) -> Permissions {
        Permissions::from_mode(permissions.mode() & 0o777)
    }

    pub(crate) fn identity(found: io::Result<Metadata>) -> Option<(u64, u64)> {
        found.ok().map(|found| (found.dev(), found.ino()))
    }

    pub(crate) fn sync_directory(directory: &Path) {
        let directory = if directory.as_os_str().is_empty() { Path::new(".") } else { directory };
        if let Ok(opened) = File::open(directory) {
            let _ = opened.sync_all();
        }
    }
}

#[cfg(windows)]
mod units {
    use std::ffi::{OsStr, OsString};
    use std::fs::{self, File, FileType, Metadata, OpenOptions, Permissions};
    use std::io;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use std::os::windows::fs::{FileExt, FileTypeExt};
    use std::path::{Component, Path};

    use crate::vector::Element;

    pub(crate) type Unit = u16;

    pub(crate) const ELEMENT: Element = Element::Uint16;

    pub(crate) const SLASH: Unit = 0x2F;
    const BACKSLASH: Unit = 0x5C;
    const COLON: Unit = 0x3A;
    const VERBATIM: [Unit; 4] = [BACKSLASH, BACKSLASH, 0x3F, BACKSLASH];
    const ERROR_FILE_NOT_FOUND: i32 = 2;
    const ERROR_ALREADY_EXISTS: i32 = 183;

    pub(crate) fn units(name: &OsStr) -> Vec<Unit> {
        name.encode_wide().collect()
    }

    pub(crate) fn name(units: &[Unit]) -> OsString {
        OsString::from_wide(units)
    }

    pub(crate) fn text(units: &[Unit]) -> Option<String> {
        String::from_utf16(units).ok()
    }

    pub(crate) fn code_points(units: &[Unit]) -> Vec<u32> {
        let points = char::decode_utf16(units.iter().copied());
        points.map(|point| point.map_or_else(|lone| lone.unpaired_surrogate().into(), u32::from)).collect()
    }

    pub(crate) fn separates(unit: Unit) -> bool {
        unit == SLASH || unit == BACKSLASH
    }

    pub(crate) fn written(units: &[Unit]) -> Vec<Unit> {
        let start = match units.strip_prefix(&VERBATIM) {
            Some(rest) if drive(rest) => VERBATIM.len(),
            _ => 0,
        };
        units[start..].iter().map(|&unit| if unit == BACKSLASH { SLASH } else { unit }).collect()
    }

    fn drive(units: &[Unit]) -> bool {
        let letter = |unit: &Unit| u8::try_from(*unit).is_ok_and(|letter| letter.is_ascii_alphabetic());
        matches!(units, [first, COLON, ..] if letter(first))
    }

    pub(crate) fn read_at(file: &File, buffer: &mut [u8], at: u64) -> io::Result<usize> {
        file.seek_read(buffer, at)
    }

    pub(crate) fn is_a_directory() -> io::Error {
        io::ErrorKind::IsADirectory.into()
    }

    pub(crate) fn not_found() -> io::Error {
        io::Error::from_raw_os_error(ERROR_FILE_NOT_FOUND)
    }

    pub(crate) fn already_exists() -> io::Error {
        io::Error::from_raw_os_error(ERROR_ALREADY_EXISTS)
    }

    pub(crate) fn permissions(metadata: &Metadata) -> i64 {
        if metadata.permissions().readonly() { 0o444 } else { 0o666 }
    }

    pub(crate) fn root(units: &[Unit]) -> (Vec<Unit>, usize) {
        let name = OsString::from_wide(units);
        let prefix = match Path::new(&name).components().next() {
            Some(Component::Prefix(prefix)) => prefix.as_os_str().encode_wide().count(),
            _ => 0,
        };
        let separators = units[prefix..].iter().take_while(|&&unit| separates(unit)).count();
        let mut root = written(&units[..prefix]);
        if separators > 0 {
            root.push(SLASH);
        }
        (root, prefix + separators)
    }

    pub(crate) fn remove_entry(path: &Path, kind: FileType) -> io::Result<()> {
        if kind.is_symlink_dir() { fs::remove_dir(path) } else { fs::remove_file(path) }
    }

    pub(crate) fn made_private(path: &Path, directory: bool) -> io::Result<()> {
        if directory {
            fs::create_dir(path)
        } else {
            fs::OpenOptions::new().write(true).create_new(true).open(path).map(drop)
        }
    }

    pub(crate) fn private(options: &mut OpenOptions) -> &mut OpenOptions {
        options
    }

    pub(crate) fn ordinary(permissions: &Permissions) -> Permissions {
        permissions.clone()
    }

    pub(crate) fn identity(_: io::Result<Metadata>) -> Option<(u64, u64)> {
        None
    }

    pub(crate) fn sync_directory(_: &Path) {}
}

pub(crate) use units::{
    ELEMENT, SLASH, Unit, already_exists, code_points, identity, is_a_directory, made_private, name, not_found,
    ordinary, permissions, private, read_at, remove_entry, root, separates, sync_directory, text, units, written,
};
