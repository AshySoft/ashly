use std::borrow::Cow;
use std::env;
use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::{self, IoSliceMut, Read as _, Seek, SeekFrom};
use std::mem;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::UNIX_EPOCH;

use crate::builtins::truth;
use crate::embedding::Hosts;
use crate::error::Fault;
use crate::numbers::whole;
use crate::places::{self, ModulePath};
use crate::printer::{controls_escaped, culprit};
use crate::regex::Patterns;
use crate::standard::{self, Input, Terminals};
use crate::system::{self, Unit};
use crate::table::Table;
use crate::value::{Symbol, Symbols, Value};
use crate::vector::{Element, Item, Vector};
use crate::writing::{self, pieces, written};

#[derive(Clone, Copy)]
pub(crate) enum Read {
    Arguments,
    Place,
    Fill,
    Byte,
    Size,
    List,
    Directory,
    Line,
    Bytes,
    Terminal,
    Width,
    Exit,
    Write,
    Append,
    Resize,
    Replace,
    MakeDirectory,
    Remove,
    Rename,
    Copy,
    Info,
    TemporaryFile,
    TemporaryDirectory,
}

const CHECKED: usize = 16;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Access {
    Read,
    Write,
    Append,
}

struct Kept {
    path: PathBuf,
    file: File,
    access: Access,
    readable: bool,
}

pub(crate) struct Outside {
    arguments: Vec<Value>,
    kept: Option<Kept>,
    pub(crate) input: Option<Box<dyn Input>>,
    pub(crate) terminals: Option<Terminals>,
    pub(crate) hosts: Hosts,
    pub(crate) stop: Arc<AtomicBool>,
    pub(crate) patterns: Patterns,
    pub(crate) runner_dir: Option<PathBuf>,
    pub(crate) module_path: Option<ModulePath>,
    temporaries: Vec<PathBuf>,
    checked: usize,
}

impl Outside {
    pub(crate) fn new(stop: Arc<AtomicBool>, owner: u64) -> Self {
        Self {
            arguments: Vec::new(),
            kept: None,
            input: None,
            terminals: None,
            hosts: Hosts::new(Arc::clone(&stop), owner),
            stop,
            patterns: Patterns::default(),
            runner_dir: None,
            module_path: None,
            temporaries: Vec::new(),
            checked: CHECKED,
        }
    }

    pub(crate) fn pass(&mut self, arguments: impl IntoIterator<Item = OsString>) {
        self.arguments = arguments.into_iter().map(|argument| named(&system::units(&argument))).collect();
    }

    pub(crate) fn close(&mut self) {
        self.kept = None;
    }

    pub(crate) fn compute(
        &mut self,
        read: Read,
        name: &Symbol,
        arguments: &mut [Value],
        symbols: &mut Symbols,
    ) -> Result<Value, Fault> {
        match (read, arguments) {
            (Read::Arguments, []) => Ok(Value::list(&self.arguments)),
            (Read::Place, [Value::Keyword(which)]) => Ok(self.place(which.name())),
            (Read::Fill, [buffer, path, at]) => {
                self.fill(buffer, path, at)?;
                Ok(mem::replace(buffer, Value::Empty))
            }
            (Read::Byte, [path, at]) => self.byte(path, at),
            (Read::Size, [path]) => {
                let path = path_of(path)?;
                self.size(&path).map(|size| Value::Integer(size.cast_signed()))
            }
            (Read::List, [path]) => list(&path_of(path)?),
            (Read::Directory, [path]) => Ok(truth(path_of(path)?.is_dir())),
            (Read::Info, [path]) => info(&path_of(path)?, symbols),
            (Read::TemporaryFile, []) => self.temporary(false),
            (Read::TemporaryDirectory, []) => self.temporary(true),
            (Read::Line, [end]) => standard::line(self.input.as_mut(), end),
            (Read::Bytes, []) => standard::rest(self.input.as_mut()),
            (Read::Terminal, [stream]) => standard::is_terminal(self.terminals.as_ref(), stream),
            (Read::Width, [stream]) => standard::width(self.terminals.as_ref(), stream),
            (Read::Exit, [status]) => Err(standard::exit(status)),
            (Read::Write, [data, path, at]) => {
                self.write(data, path, at)?;
                Ok(mem::replace(data, Value::Empty))
            }
            (Read::Append, [data, path]) => {
                self.append(data, path)?;
                Ok(mem::replace(data, Value::Empty))
            }
            (Read::Resize, [path, size]) => {
                self.resize(path, size)?;
                Ok(mem::replace(path, Value::Empty))
            }
            (Read::Replace, [data, path]) => {
                let pieces = pieces(data)?;
                let path = path_of(path)?;
                self.kept = None;
                writing::replace(&path, &pieces).map_err(|error| Fault::CannotWrite(shown(&path), error))?;
                Ok(mem::replace(data, Value::Empty))
            }
            (Read::MakeDirectory | Read::Remove, [path]) => {
                self.change(read, path)?;
                Ok(mem::replace(path, Value::Empty))
            }
            (Read::Rename | Read::Copy, [path, new]) => {
                self.move_or_copy(read, path, new)?;
                Ok(mem::replace(new, Value::Empty))
            }
            _ => Err(Fault::ArgumentCount(culprit(name))),
        }
    }

    fn fill(&mut self, buffer: &mut Value, path: &Value, at: &Value) -> Result<(), Fault> {
        let Value::Vector(vector) = buffer else { return Err(not_a_buffer(buffer)) };
        if vector.element() != Some(Element::Uint8) {
            return Err(not_a_buffer(buffer));
        }
        let (path, position) = (path_of(path)?, whole(at)?);
        let size = self.size(&path)?;
        let Some(start) = u64::try_from(position).ok().filter(|&start| start <= size) else {
            return Err(past_end(&path, at.clone()));
        };
        let end = Value::Integer(size.cast_signed());
        if vector.length() as u64 > size - start {
            return Err(past_end(&path, end));
        }
        let file = &self.kept.as_ref().expect("a sized file is kept").file;
        let read = if let Some(vector) = Rc::get_mut(vector) {
            read_into(file, vector.leaves_mut(), start)
        } else {
            let mut fresh = Vector::zeroed(Element::Uint8, vector.length());
            read_into(file, fresh.leaves_mut(), start).map(|()| *vector = Rc::new(fresh))
        };
        read.map_err(|error| match error {
            Some(error) => Fault::CannotRead(shown(&path), error),
            None => past_end(&path, end),
        })
    }

    fn byte(&mut self, path: &Value, at: &Value) -> Result<Value, Fault> {
        let (path, position) = (path_of(path)?, whole(at)?);
        let file = self.open(&path)?;
        let Some(start) = u64::try_from(position).ok().filter(|&start| start < i64::MAX.cast_unsigned()) else {
            return Err(past_end(&path, at.clone()));
        };
        let mut byte = [0];
        match system::read_at(file, &mut byte, start) {
            Ok(1) => Ok(Value::Integer(byte[0].into())),
            Ok(_) => Err(past_end(&path, at.clone())),
            Err(error) => Err(Fault::CannotRead(shown(&path), error)),
        }
    }

    fn size(&mut self, path: &Path) -> Result<u64, Fault> {
        let metadata = self.open(path)?.metadata().map_err(|error| Fault::CannotRead(shown(path), error))?;
        Ok(metadata.len())
    }

    fn open(&mut self, path: &Path) -> Result<&File, Fault> {
        if !self.kept.as_ref().is_some_and(|kept| kept.path == path && kept.readable) {
            let cannot = |error| Fault::CannotRead(shown(path), error);
            let file = File::open(path).map_err(cannot)?;
            if file.metadata().map_err(cannot)?.is_dir() {
                return Err(cannot(system::is_a_directory()));
            }
            self.kept = Some(Kept { path: path.to_owned(), file, access: Access::Read, readable: true });
        }
        Ok(&self.kept.as_ref().expect("a file was kept").file)
    }

    fn opened(&mut self, path: &Path, access: Access, create: bool) -> io::Result<&File> {
        if !self.kept.as_ref().is_some_and(|kept| kept.path == path && kept.access == access) {
            let mut options = OpenOptions::new();
            options.read(true).create(create);
            if access == Access::Append {
                options.append(true);
            } else {
                options.write(true);
            }
            let (file, readable) = match options.open(path) {
                Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {
                    (options.read(false).open(path)?, false)
                }
                opened => (opened?, true),
            };
            self.kept = Some(Kept { path: path.to_owned(), file, access, readable });
        }
        Ok(&self.kept.as_ref().expect("a file was kept").file)
    }

    fn write(&mut self, data: &Value, path: &Value, at: &Value) -> Result<(), Fault> {
        let pieces = pieces(data)?;
        let (path, position) = (path_of(path)?, whole(at)?);
        let past = || past_end(&path, at.clone());
        let start = u64::try_from(position).map_err(|_| past())?;
        let cannot = |error| Fault::CannotWrite(shown(&path), error);
        let mut file = match self.opened(&path, Access::Write, start == 0) {
            Err(error) if start > 0 && error.kind() == io::ErrorKind::NotFound => return Err(past()),
            opened => opened.map_err(cannot)?,
        };
        if start > file.metadata().map_err(cannot)?.len() {
            return Err(past());
        }
        file.seek(SeekFrom::Start(start)).and_then(|_| written(file, &pieces)).map_err(cannot)
    }

    fn append(&mut self, data: &Value, path: &Value) -> Result<(), Fault> {
        let pieces = pieces(data)?;
        let path = path_of(path)?;
        let file = self.opened(&path, Access::Append, true);
        file.and_then(|file| written(file, &pieces)).map_err(|error| Fault::CannotWrite(shown(&path), error))
    }

    fn change(&mut self, read: Read, path: &Value) -> Result<(), Fault> {
        let path = path_of(path)?;
        self.kept = None;
        if matches!(read, Read::MakeDirectory) {
            return fs::create_dir_all(&path).map_err(|error| Fault::CannotMake(shown(&path), error));
        }
        if writing::unremovable(&path) {
            return Err(Fault::Unremovable(shown(&path)));
        }
        writing::remove(&path).map_err(|error| Fault::CannotRemove(shown(&path), error))
    }

    fn temporary(&mut self, folder: bool) -> Result<Value, Fault> {
        let what = if folder { "a temporary directory" } else { "a temporary file" };
        let Some(directory) = places::place("temp", |name| env::var_os(name), places::home().as_deref()) else {
            let none = io::Error::new(io::ErrorKind::NotFound, "the system names no temporary directory");
            return Err(Fault::CannotMake(what.to_owned(), none));
        };
        let made = writing::temporary(&directory, folder);
        let made = made.map_err(|error| Fault::CannotMake(format!("{what} in {}", shown(&directory)), error))?;
        if self.temporaries.len() >= 2 * self.checked {
            self.temporaries.retain(|path| fs::symlink_metadata(path).is_ok());
            self.checked = self.temporaries.len().max(CHECKED);
        }
        self.temporaries.push(made.clone());
        Ok(path_value(Some(made)))
    }

    fn move_or_copy(&mut self, read: Read, path: &Value, new: &Value) -> Result<(), Fault> {
        let (path, new) = (path_of(path)?, path_of(new)?);
        self.kept = None;
        if matches!(read, Read::Rename) {
            return writing::rename(&path, &new).map_err(|error| Fault::CannotRename(shown(&path), shown(&new), error));
        }
        writing::copy(&path, &new).map_err(|error| Fault::CannotCopy(shown(&path), shown(&new), error))
    }

    fn resize(&mut self, path: &Value, size: &Value) -> Result<(), Fault> {
        let path = path_of(path)?;
        let size = u64::try_from(whole(size)?).map_err(|_| Fault::BelowZero(culprit(size)))?;
        let file = self.opened(&path, Access::Write, true);
        file.and_then(|file| file.set_len(size)).map_err(|error| Fault::CannotWrite(shown(&path), error))
    }
}

fn read_into(mut file: &File, mut leaves: Vec<&mut [u8]>, start: u64) -> Result<(), Option<io::Error>> {
    leaves.retain(|leaf| !leaf.is_empty());
    let mut slices: Vec<IoSliceMut> = leaves.iter_mut().map(|leaf| IoSliceMut::new(leaf)).collect();
    let mut left = &mut slices[..];
    file.seek(SeekFrom::Start(start)).map_err(Some)?;
    while !left.is_empty() {
        match file.read_vectored(left) {
            Ok(0) => return Err(None),
            Ok(read) => IoSliceMut::advance_slices(&mut left, read),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(Some(error)),
        }
    }
    Ok(())
}

fn list(path: &Path) -> Result<Value, Fault> {
    let cannot = |error| Fault::CannotList(shown(path), error);
    let mut names = Vec::new();
    for entry in fs::read_dir(path).map_err(cannot)? {
        let name = system::units(&entry.map_err(cannot)?.file_name());
        names.push((system::code_points(&name), name));
    }
    names.sort_unstable();
    let mut directory = system::units(path.as_os_str());
    if !directory.last().is_some_and(|&unit| system::separates(unit)) {
        directory.push(system::SLASH);
    }
    Ok(Value::listed(names.into_iter().map(|(_, name)| named(&[&directory[..], &name].concat()))))
}

fn info(path: &Path, symbols: &mut Symbols) -> Result<Value, Fault> {
    let cannot = |error| Fault::CannotRead(shown(path), error);
    let metadata = fs::symlink_metadata(path).map_err(cannot)?;
    let kind = metadata.file_type();
    let (which, size) = if kind.is_symlink() {
        ("link", 0)
    } else if kind.is_dir() {
        ("directory", 0)
    } else if kind.is_file() {
        ("file", metadata.len())
    } else {
        ("other", 0)
    };
    let modified = match metadata.modified().map_err(cannot)?.duration_since(UNIX_EPOCH) {
        Ok(since) => i64::try_from(since.as_micros()).unwrap_or(i64::MAX),
        Err(before) => i64::try_from(before.duration().as_micros()).map_or(i64::MIN, |micros| -micros),
    };
    let mut entries = vec![
        ("kind", Value::Keyword(symbols.keyword(which))),
        ("size", Value::Integer(size.cast_signed())),
        ("modified", Value::Integer(modified)),
        ("permissions", Value::Integer(system::permissions(&metadata))),
    ];
    if kind.is_symlink() {
        let target = fs::read_link(path).map_err(cannot)?;
        entries.push(("target", named(&system::written(&system::units(target.as_os_str())))));
    }
    let mut table = Table::sized(entries.len());
    for (key, value) in entries {
        table.insert(Value::Keyword(symbols.keyword(key)), value)?;
    }
    Ok(Value::Table(Rc::new(table)))
}

pub(crate) fn path_of(path: &Value) -> Result<Cow<'_, Path>, Fault> {
    match path {
        Value::String(text) => Ok(Cow::Borrowed(Path::new(text.as_str()))),
        Value::Vector(units) if units.element() == Some(system::ELEMENT) => {
            let bytes: Vec<u8> = units.chunks().flatten().copied().collect();
            let units = bytes.as_chunks::<{ size_of::<Unit>() }>().0.iter().map(|&unit| Unit::from_le_bytes(unit));
            Ok(Cow::Owned(PathBuf::from(system::name(&units.collect::<Vec<_>>()))))
        }
        _ => Err(Fault::NotAPath(culprit(path))),
    }
}

impl Drop for Outside {
    fn drop(&mut self) {
        self.kept = None;
        for path in self.temporaries.drain(..).rev() {
            let _ = writing::remove(&path);
        }
    }
}

impl Outside {
    fn place(&self, which: &str) -> Value {
        path_value(match which {
            "runner-dir" => self.runner_dir.clone(),
            "runner-file" => env::current_exe().ok().filter(|file| file.is_absolute()),
            "module-path" => self.module_path.as_ref().map(|root| root.whole.clone()),
            _ => places::place(which, |name| env::var_os(name), places::home().as_deref()),
        })
    }
}

pub(crate) fn path_value(path: Option<PathBuf>) -> Value {
    path.map_or(Value::False, |path| named(&system::written(&system::units(places::trimmed(&path).as_os_str()))))
}

pub(crate) fn named(units: &[Unit]) -> Value {
    let vector = || {
        let bytes: Vec<u8> = units.iter().flat_map(|unit| unit.to_le_bytes()).collect();
        Value::Vector(Rc::new(Vector::of_bytes(&Item::Number(system::ELEMENT), &bytes)))
    };
    system::text(units).map_or_else(vector, |text| Value::String(Rc::new(text)))
}

pub(crate) fn shown(path: &Path) -> String {
    controls_escaped(&path.to_string_lossy())
}

fn not_a_buffer(buffer: &Value) -> Fault {
    Fault::NotA(culprit("(vector :uint8)"), culprit(buffer))
}

fn past_end(path: &Path, first: Value) -> Fault {
    Fault::NoByte(shown(path), culprit(first))
}
