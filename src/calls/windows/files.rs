use std::ffi::{OsString, c_void};
use std::io::{self, IoSlice, IoSliceMut};
use std::iter;
use std::mem::offset_of;
use std::path::{Path, PathBuf};
use std::ptr;

use windows_sys::Wdk::Foundation::OBJECT_ATTRIBUTES;
use windows_sys::Wdk::Storage::FileSystem::{
    FILE_OPEN_REPARSE_POINT, FILE_RENAME_POSIX_SEMANTICS, FILE_RENAME_REPLACE_IF_EXISTS, FILE_SYNCHRONOUS_IO_NONALERT,
    NtOpenFile, SYMLINK_FLAG_RELATIVE,
};
use windows_sys::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_BAD_NET_NAME, ERROR_BAD_NETPATH, ERROR_BROKEN_PIPE, ERROR_CANT_ACCESS_FILE,
    ERROR_DELETE_PENDING, ERROR_DIR_NOT_EMPTY, ERROR_FILE_NOT_FOUND, ERROR_HANDLE_EOF, ERROR_INVALID_FUNCTION,
    ERROR_INVALID_PARAMETER, ERROR_NO_MORE_FILES, ERROR_NOT_SUPPORTED, ERROR_PATH_NOT_FOUND, ERROR_SHARING_VIOLATION,
    FILETIME, GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE, OBJ_DONT_REPARSE, RtlNtStatusToDosError,
    STATUS_DELETE_PENDING, UNICODE_STRING,
};
use windows_sys::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, CREATE_NEW, CreateDirectoryW, CreateFileW, DELETE, DeleteFileW,
    FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_READONLY, FILE_ATTRIBUTE_REPARSE_POINT, FILE_ATTRIBUTE_TAG_INFO,
    FILE_BASIC_INFO, FILE_BEGIN, FILE_DISPOSITION_FLAG_DELETE, FILE_DISPOSITION_FLAG_IGNORE_READONLY_ATTRIBUTE,
    FILE_DISPOSITION_FLAG_POSIX_SEMANTICS, FILE_DISPOSITION_INFO, FILE_DISPOSITION_INFO_EX, FILE_END_OF_FILE_INFO,
    FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_GENERIC_WRITE, FILE_ID_BOTH_DIR_INFO,
    FILE_INFO_BY_HANDLE_CLASS, FILE_LIST_DIRECTORY, FILE_RENAME_INFO, FILE_SHARE_DELETE, FILE_SHARE_READ,
    FILE_SHARE_WRITE, FILE_WRITE_DATA, FileAttributeTagInfo, FileBasicInfo, FileDispositionInfo, FileDispositionInfoEx,
    FileEndOfFileInfo, FileIdBothDirectoryInfo, FileRenameInfoEx, FindClose, FindExInfoBasic, FindExSearchNameMatch,
    FindFirstFileExW, FindNextFileW, FlushFileBuffers, GetFileInformationByHandle, GetFileInformationByHandleEx,
    GetFinalPathNameByHandleW, GetLogicalDrives, MAXIMUM_REPARSE_DATA_BUFFER_SIZE, MOVEFILE_REPLACE_EXISTING,
    MoveFileExW, OPEN_ALWAYS, OPEN_EXISTING, QueryDosDeviceW, ReadFile, RemoveDirectoryW, SYNCHRONIZE,
    SetFileInformationByHandle, SetFilePointerEx, VOLUME_NAME_DOS, VOLUME_NAME_NT, WIN32_FIND_DATAW, WriteFile,
};
use windows_sys::Win32::System::IO::{DeviceIoControl, IO_STATUS_BLOCK, OVERLAPPED};
use windows_sys::Win32::System::Ioctl::FSCTL_GET_REPARSE_POINT;
use windows_sys::Win32::System::SystemServices::{IO_REPARSE_TAG_MOUNT_POINT, IO_REPARSE_TAG_SYMLINK};
use windows_sys::Win32::System::Threading::SwitchToThread;

use super::{BACKSLASH, DOT, Handle, NATIVE, done, failed, filled, last_code, micros, path_of, reaching, text, usual};
use crate::calls::{Kind, Opening, Stat};

const EVERYONE: u32 = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
const ATTEMPTS: usize = 50;

#[repr(transparent)]
pub(crate) struct File(pub(super) Handle);

#[derive(Clone, Copy)]
pub(crate) struct Permissions(u32);

impl Permissions {
    pub(crate) fn shown(self) -> i64 {
        if self.0 & FILE_ATTRIBUTE_READONLY == 0 { 0o666 } else { 0o444 }
    }

    pub(crate) fn ordinary(self) -> Self {
        self
    }
}

fn described(attributes: u32, tag: u32, written: FILETIME, (high, low): (u32, u32)) -> Stat {
    const STANDS_FOR_ANOTHER: u32 = 0x2000_0000;
    let kind = if attributes & FILE_ATTRIBUTE_REPARSE_POINT != 0 && tag & STANDS_FOR_ANOTHER != 0 {
        Kind::Link
    } else if attributes & FILE_ATTRIBUTE_DIRECTORY != 0 {
        Kind::Directory
    } else {
        Kind::File
    };
    let size = u64::from(high) << 32 | u64::from(low);
    Stat { kind, size, modified: micros(written), permissions: Permissions(attributes) }
}

pub(super) fn opened(path: &[u16], access: u32, creation: u32, flags: u32) -> io::Result<File> {
    let handle = unsafe { CreateFileW(path.as_ptr(), access, EVERYONE, ptr::null(), creation, flags, ptr::null_mut()) };
    if handle == INVALID_HANDLE_VALUE { Err(failed(last_code())) } else { Ok(File(Handle(handle))) }
}

impl File {
    pub(crate) fn open(path: &Path, opening: Opening) -> io::Result<Self> {
        let (access, creation, flags) = match opening {
            Opening::Read => (GENERIC_READ, OPEN_EXISTING, 0),
            Opening::Write { read, append, create } => {
                let writes = if append { FILE_GENERIC_WRITE & !FILE_WRITE_DATA } else { GENERIC_WRITE };
                (writes | if read { GENERIC_READ } else { 0 }, if create { OPEN_ALWAYS } else { OPEN_EXISTING }, 0)
            }
            Opening::New { .. } => (GENERIC_WRITE, CREATE_NEW, FILE_FLAG_OPEN_REPARSE_POINT),
        };
        opened(&reaching(path)?, access, creation, flags)
    }

    fn handle(&self) -> HANDLE {
        self.0.0
    }

    fn set<T>(&self, class: FILE_INFO_BY_HANDLE_CLASS, value: &T) -> Result<(), u32> {
        let size = u32::try_from(size_of::<T>()).expect("a setting is small");
        let set = unsafe { SetFileInformationByHandle(self.handle(), class, ptr::from_ref(value).cast(), size) };
        if set == 0 { Err(last_code()) } else { Ok(()) }
    }

    pub(crate) fn stat(&self) -> io::Result<Stat> {
        let mut held = BY_HANDLE_FILE_INFORMATION::default();
        done(unsafe { GetFileInformationByHandle(self.handle(), &raw mut held) })?;
        let mut tagged = FILE_ATTRIBUTE_TAG_INFO::default();
        if held.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            let size = u32::try_from(size_of::<FILE_ATTRIBUTE_TAG_INFO>()).expect("an answer is small");
            let into = (&raw mut tagged).cast();
            done(unsafe { GetFileInformationByHandleEx(self.handle(), FileAttributeTagInfo, into, size) })?;
        }
        let size = (held.nFileSizeHigh, held.nFileSizeLow);
        Ok(described(held.dwFileAttributes, tagged.ReparseTag, held.ftLastWriteTime, size))
    }

    fn read_placed(&self, into: &mut [u8], place: *mut OVERLAPPED) -> io::Result<usize> {
        let (length, mut count) = (u32::try_from(into.len()).unwrap_or(u32::MAX), 0);
        match unsafe { ReadFile(self.handle(), into.as_mut_ptr(), length, &raw mut count, place) } {
            0 if matches!(last_code(), ERROR_BROKEN_PIPE | ERROR_HANDLE_EOF) => Ok(0),
            status => done(status).map(|()| count as usize),
        }
    }

    pub(crate) fn read(&self, into: &mut [u8]) -> io::Result<usize> {
        self.read_placed(into, ptr::null_mut())
    }

    pub(crate) fn read_at(&self, into: &mut [u8], at: u64) -> io::Result<usize> {
        let mut place = OVERLAPPED::default();
        place.Anonymous.Anonymous.Offset = u32::try_from(at & u64::from(u32::MAX)).expect("half a place fits");
        place.Anonymous.Anonymous.OffsetHigh = u32::try_from(at >> 32).expect("half a place fits");
        self.read_placed(into, &raw mut place)
    }

    pub(crate) fn read_vectored(&self, into: &mut [IoSliceMut<'_>]) -> io::Result<usize> {
        into.iter_mut().find(|piece| !piece.is_empty()).map_or(Ok(0), |piece| self.read(piece))
    }

    pub(crate) fn write_vectored(&self, pieces: &[IoSlice<'_>]) -> io::Result<usize> {
        let Some(piece) = pieces.iter().find(|piece| !piece.is_empty()) else { return Ok(0) };
        let (length, mut count) = (u32::try_from(piece.len()).unwrap_or(u32::MAX), 0);
        done(unsafe { WriteFile(self.handle(), piece.as_ptr(), length, &raw mut count, ptr::null_mut()) })?;
        Ok(count as usize)
    }

    pub(crate) fn seek(&self, start: u64) -> io::Result<()> {
        done(unsafe { SetFilePointerEx(self.handle(), start.cast_signed(), ptr::null_mut(), FILE_BEGIN) })
    }

    pub(crate) fn resize(&self, size: u64) -> io::Result<()> {
        self.set(FileEndOfFileInfo, &FILE_END_OF_FILE_INFO { EndOfFile: size.cast_signed() }).map_err(failed)
    }

    pub(crate) fn set_permissions(&self, Permissions(attributes): Permissions) -> io::Result<()> {
        let kept = FILE_BASIC_INFO { FileAttributes: attributes, ..FILE_BASIC_INFO::default() };
        self.set(FileBasicInfo, &kept).map_err(failed)
    }

    pub(crate) fn sync(&self) -> io::Result<()> {
        done(unsafe { FlushFileBuffers(self.handle()) })
    }

    fn remove_at_once(&self) -> Result<(), u32> {
        let flags = FILE_DISPOSITION_FLAG_DELETE
            | FILE_DISPOSITION_FLAG_POSIX_SEMANTICS
            | FILE_DISPOSITION_FLAG_IGNORE_READONLY_ATTRIBUTE;
        self.set(FileDispositionInfoEx, &FILE_DISPOSITION_INFO_EX { Flags: flags })
    }

    fn remove(self) -> Result<(), u32> {
        match self.remove_at_once() {
            Err(ERROR_INVALID_PARAMETER | ERROR_NOT_SUPPORTED | ERROR_INVALID_FUNCTION) => {
                self.set(FileDispositionInfo, &FILE_DISPOSITION_INFO { DeleteFile: true })
            }
            removed => removed,
        }
    }

    fn open_inside(&self, name: &[u16], access: u32, options: u32) -> Result<Option<Self>, u32> {
        let size = u16::try_from(size_of_val(name)).expect("a name in a directory is short");
        let name = UNICODE_STRING { Length: size, MaximumLength: size, Buffer: name.as_ptr().cast_mut() };
        let open = |attributes| {
            let place = OBJECT_ATTRIBUTES {
                Length: u32::try_from(size_of::<OBJECT_ATTRIBUTES>()).expect("a description is small"),
                RootDirectory: self.handle(),
                ObjectName: &raw const name,
                Attributes: attributes,
                ..OBJECT_ATTRIBUTES::default()
            };
            let (mut handle, mut status) = (ptr::null_mut(), IO_STATUS_BLOCK::default());
            let options = FILE_OPEN_REPARSE_POINT | options;
            let (into, place) = (&raw mut handle, &raw const place);
            match unsafe { NtOpenFile(into, access, place, &raw mut status, EVERYONE, options) } {
                0.. => Ok(Some(Self(Handle(handle)))),
                STATUS_DELETE_PENDING => Err(ERROR_DELETE_PENDING),
                refused => Err(unsafe { RtlNtStatusToDosError(refused) }),
            }
        };
        let opened = match open(OBJ_DONT_REPARSE) {
            Err(ERROR_INVALID_PARAMETER) => open(0),
            opened => opened,
        };
        match opened {
            Err(
                ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND | ERROR_BAD_NETPATH | ERROR_BAD_NET_NAME
                | ERROR_DELETE_PENDING,
            ) => Ok(None),
            opened => opened,
        }
    }

    fn remove_inside(&self, name: &[u16], waits_for: u32) -> Result<(), u32> {
        let remove = || self.open_inside(name, DELETE, 0)?.map_or(Ok(()), Self::remove);
        for _ in 1..ATTEMPTS {
            match remove() {
                Err(refused) if refused == waits_for => drop(unsafe { SwitchToThread() }),
                removed => return removed,
            }
        }
        remove()
    }

    fn remove_tree(self) -> Result<(), u32> {
        let mut room = Room([0; _]);
        let mut open = vec![(self, Vec::<(Vec<u16>, bool)>::new())];
        while let Some((directory, left)) = open.last_mut() {
            match left.pop() {
                Some((name, false)) => directory.remove_inside(&name, ERROR_SHARING_VIOLATION)?,
                Some((name, true)) => {
                    let access = SYNCHRONIZE | FILE_LIST_DIRECTORY;
                    let inner = directory.open_inside(&name, access, FILE_SYNCHRONOUS_IO_NONALERT)?;
                    open.extend(inner.map(|inner| (inner, Vec::new())));
                }
                None if directory.fill(&mut room)? => *left = entries(&room.0),
                None => {
                    directory.remove_inside(&[], ERROR_DIR_NOT_EMPTY)?;
                    open.pop();
                }
            }
        }
        Ok(())
    }

    fn fill(&self, room: &mut Room) -> Result<bool, u32> {
        let (into, size) = ((&raw mut room.0).cast(), u32::try_from(room.0.len()).expect("the room is small"));
        match unsafe { GetFileInformationByHandleEx(self.handle(), FileIdBothDirectoryInfo, into, size) } {
            0 => match last_code() {
                ERROR_NO_MORE_FILES => Ok(false),
                refused => Err(refused),
            },
            _ => Ok(true),
        }
    }
}

#[repr(C, align(8))]
struct Room([u8; 1024]);

fn entries(mut left: &[u8]) -> Vec<(Vec<u16>, bool)> {
    let mut entries = Vec::new();
    loop {
        let field = |at: usize| u32::from_le_bytes(*left[at..].first_chunk().expect("an entry holds its fields"));
        let length = field(offset_of!(FILE_ID_BOTH_DIR_INFO, FileNameLength)) as usize;
        let directory = field(offset_of!(FILE_ID_BOTH_DIR_INFO, FileAttributes)) & FILE_ATTRIBUTE_DIRECTORY != 0;
        let name = &left[offset_of!(FILE_ID_BOTH_DIR_INFO, FileName)..][..length];
        let name: Vec<u16> = name.as_chunks().0.iter().map(|&unit| u16::from_le_bytes(unit)).collect();
        if !stands_for_directory(&name) {
            entries.push((name, directory));
        }
        match field(offset_of!(FILE_ID_BOTH_DIR_INFO, NextEntryOffset)) {
            0 => return entries,
            next => left = &left[next as usize..],
        }
    }
}

fn stands_for_directory(name: &[u16]) -> bool {
    matches!(name, [DOT] | [DOT, DOT])
}

struct Found(HANDLE);

impl Drop for Found {
    fn drop(&mut self) {
        unsafe { FindClose(self.0) };
    }
}

fn found(path: &[u16]) -> Result<(Found, WIN32_FIND_DATAW), u32> {
    let mut entry = WIN32_FIND_DATAW::default();
    let (into, none) = ((&raw mut entry).cast::<c_void>(), ptr::null());
    let handle = unsafe { FindFirstFileExW(path.as_ptr(), FindExInfoBasic, into, FindExSearchNameMatch, none, 0) };
    if handle == INVALID_HANDLE_VALUE { Err(last_code()) } else { Ok((Found(handle), entry)) }
}

fn described_at(path: &Path, flags: u32) -> io::Result<Stat> {
    const REFUSED: [i32; 2] = [ERROR_SHARING_VIOLATION.cast_signed(), ERROR_ACCESS_DENIED.cast_signed()];
    let path = reaching(path)?;
    let error = match opened(&path, 0, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS | flags) {
        Err(error) if error.raw_os_error().is_some_and(|code| REFUSED.contains(&code)) => error,
        opened => return opened?.stat(),
    };
    let Ok((_, entry)) = found(&path) else { return Err(error) };
    let size = (entry.nFileSizeHigh, entry.nFileSizeLow);
    let stat = described(entry.dwFileAttributes, entry.dwReserved0, entry.ftLastWriteTime, size);
    if flags == 0 && stat.kind == Kind::Link { Err(error) } else { Ok(stat) }
}

pub(crate) fn stat(path: &Path) -> io::Result<Stat> {
    const UNREACHED: i32 = ERROR_CANT_ACCESS_FILE.cast_signed();
    described_at(path, 0).or_else(|error| {
        if error.raw_os_error() != Some(UNREACHED) {
            return Err(error);
        }
        match link_stat(path) {
            Ok(stat) if stat.kind != Kind::Link => Ok(stat),
            _ => Err(error),
        }
    })
}

pub(crate) fn link_stat(path: &Path) -> io::Result<Stat> {
    described_at(path, FILE_FLAG_OPEN_REPARSE_POINT)
}

pub(crate) fn read_link(path: &Path) -> io::Result<PathBuf> {
    let flags = FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS;
    let link = opened(&reaching(path)?, 0, OPEN_EXISTING, flags)?;
    let mut held = vec![0_u16; MAXIMUM_REPARSE_DATA_BUFFER_SIZE as usize / size_of::<u16>()];
    let (into, mut count) = (held.as_mut_ptr().cast(), 0);
    let room = MAXIMUM_REPARSE_DATA_BUFFER_SIZE;
    let (none, unasked) = (ptr::null(), ptr::null_mut());
    done(unsafe {
        DeviceIoControl(link.handle(), FSCTL_GET_REPARSE_POINT, none, 0, into, room, &raw mut count, unasked)
    })?;
    let (names, relative) = match u32::from(held[1]) << 16 | u32::from(held[0]) {
        IO_REPARSE_TAG_SYMLINK => (10, u32::from(held[8]) & SYMLINK_FLAG_RELATIVE != 0),
        IO_REPARSE_TAG_MOUNT_POINT => (8, false),
        _ => return Err(io::Error::other("Unsupported reparse point type")),
    };
    let (start, length) = (names + usize::from(held[4]) / 2, usize::from(held[5]) / 2);
    let mut name = held[start..start + length].to_vec();
    if !relative && name.starts_with(&NATIVE) {
        name[1] = BACKSLASH;
        name.push(0);
        name = usual(name)?;
        name.pop();
    }
    Ok(path_of(&name))
}

pub(crate) fn canonical(path: &Path) -> io::Result<PathBuf> {
    let file = opened(&reaching(path)?, 0, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS)?;
    let named = |kind| filled(|into, size| unsafe { GetFinalPathNameByHandleW(file.handle(), into, size, kind) });
    match named(VOLUME_NAME_DOS) {
        Err(error) if error.raw_os_error() == Some(ERROR_INVALID_FUNCTION.cast_signed()) => {
            named(VOLUME_NAME_NT).ok().and_then(|name| on_drive(&name)).ok_or(error)
        }
        named => named.map(|name| path_of(&name)),
    }
}

fn on_drive(name: &[u16]) -> Option<PathBuf> {
    let drives = unsafe { GetLogicalDrives() };
    (b'A'..=b'Z').enumerate().filter(|(at, _)| drives & 1 << at != 0).find_map(|(_, letter)| {
        let drive = [u16::from(letter), u16::from(b':'), 0];
        let mut device = [0_u16; 260];
        unsafe { QueryDosDeviceW(drive.as_ptr(), device.as_mut_ptr(), 260) };
        let device = device.split(|&unit| unit == 0).next().filter(|device| !device.is_empty())?;
        let rest = text(name.strip_prefix(device)?);
        let mut whole = OsString::from(format!(r"\\?\{}:", char::from(letter)));
        whole.push(rest);
        Some(whole.into())
    })
}

pub(crate) fn names(path: &Path) -> io::Result<impl Iterator<Item = io::Result<OsString>>> {
    if path.as_os_str().is_empty() {
        return Err(failed(ERROR_PATH_NOT_FOUND));
    }
    let (mut listing, mut entry) = match found(&reaching(&path.join("*"))?) {
        Err(ERROR_FILE_NOT_FOUND) => (None, WIN32_FIND_DATAW::default()),
        found => found.map(|(listing, entry)| (Some(listing), entry)).map_err(failed)?,
    };
    let mut read = true;
    Ok(iter::from_fn(move || {
        loop {
            let open = listing.as_ref()?;
            if !read && unsafe { FindNextFileW(open.0, &raw mut entry) } == 0 {
                let refused = last_code();
                listing = None;
                return (refused != ERROR_NO_MORE_FILES).then(|| Err(failed(refused)));
            }
            read = false;
            let name = entry.cFileName.split(|&unit| unit == 0).next().unwrap_or_default();
            if !stands_for_directory(name) {
                return Some(Ok(text(name)));
            }
        }
    }))
}

pub(crate) fn make_directory(path: &Path, _: bool) -> io::Result<()> {
    let path = reaching(path)?;
    done(unsafe { CreateDirectoryW(path.as_ptr(), ptr::null()) })
}

pub(crate) fn rename(path: &Path, new: &Path) -> io::Result<()> {
    let (path, new) = (reaching(path)?, reaching(new)?);
    if unsafe { MoveFileExW(path.as_ptr(), new.as_ptr(), MOVEFILE_REPLACE_EXISTING) } != 0 {
        return Ok(());
    }
    match last_code() {
        ERROR_ACCESS_DENIED => match rename_read_only(&path, &new) {
            Err(ERROR_DIR_NOT_EMPTY) => Err(failed(ERROR_DIR_NOT_EMPTY)),
            renamed => renamed.map_err(|_| failed(ERROR_ACCESS_DENIED)),
        },
        refused => Err(failed(refused)),
    }
}

fn rename_read_only(path: &[u16], new: &[u16]) -> Result<(), u32> {
    const NAME: usize = offset_of!(FILE_RENAME_INFO, FileName);
    let flags = FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS;
    let file = opened(path, DELETE, OPEN_EXISTING, flags).map_err(|_| ERROR_ACCESS_DENIED)?;
    let size = NAME + size_of_val(new);
    let mut held = vec![0_u64; size.div_ceil(size_of::<u64>()).max(size_of::<FILE_RENAME_INFO>() / size_of::<u64>())];
    let into = held.as_mut_ptr().cast::<FILE_RENAME_INFO>();
    let (length, size) = (size_of_val(new) - size_of::<u16>(), u32::try_from(size).map_err(|_| ERROR_ACCESS_DENIED)?);
    let set = unsafe {
        (*into).Anonymous.Flags = FILE_RENAME_REPLACE_IF_EXISTS | FILE_RENAME_POSIX_SEMANTICS;
        (*into).FileNameLength = u32::try_from(length).map_err(|_| ERROR_ACCESS_DENIED)?;
        ptr::copy_nonoverlapping(new.as_ptr(), into.byte_add(NAME).cast(), new.len());
        SetFileInformationByHandle(file.handle(), FileRenameInfoEx, into.cast(), size)
    };
    if set == 0 { Err(last_code()) } else { Ok(()) }
}

pub(crate) fn remove(path: &Path) -> io::Result<()> {
    let stat = link_stat(path)?;
    let path = reaching(path)?;
    if stat.kind == Kind::Directory {
        let flags = FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT;
        return opened(&path, FILE_LIST_DIRECTORY, OPEN_EXISTING, flags)?.remove_tree().map_err(failed);
    }
    if stat.permissions.0 & FILE_ATTRIBUTE_DIRECTORY != 0 {
        return done(unsafe { RemoveDirectoryW(path.as_ptr()) });
    }
    if unsafe { DeleteFileW(path.as_ptr()) } != 0 {
        return Ok(());
    }
    let refused = last_code();
    let removed = refused == ERROR_ACCESS_DENIED
        && opened(&path, DELETE, OPEN_EXISTING, FILE_FLAG_OPEN_REPARSE_POINT)
            .is_ok_and(|file| file.remove_at_once().is_ok());
    if removed { Ok(()) } else { Err(failed(refused)) }
}

pub(crate) fn sync_directory(_: &Path) {}
