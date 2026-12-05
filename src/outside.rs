use std::borrow::Cow;
use std::env;
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, IoSliceMut, Read as _, Seek, SeekFrom};
use std::mem;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use crate::builtins::truth;
use crate::embedding::Hosts;
use crate::error::Fault;
use crate::numbers::whole;
use crate::places::{self, ModulePath};
use crate::printer::{controls_escaped, culprit};
use crate::regex::Patterns;
use crate::standard::{self, Input, Terminals};
use crate::system::{self, Unit};
use crate::value::{Symbol, Value};
use crate::vector::{Element, Item, Vector};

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
}

pub(crate) struct Outside {
    arguments: Vec<Value>,
    kept: Option<(PathBuf, File)>,
    pub(crate) input: Option<Box<dyn Input>>,
    pub(crate) terminals: Option<Terminals>,
    pub(crate) hosts: Hosts,
    pub(crate) patterns: Patterns,
    pub(crate) runner_dir: Option<PathBuf>,
    pub(crate) module_path: Option<ModulePath>,
}

impl Outside {
    pub(crate) fn new(stop: Arc<AtomicBool>, owner: u64) -> Self {
        Self {
            arguments: Vec::new(),
            kept: None,
            input: None,
            terminals: None,
            hosts: Hosts::new(stop, owner),
            patterns: Patterns::default(),
            runner_dir: None,
            module_path: None,
        }
    }

    pub(crate) fn pass(&mut self, arguments: impl IntoIterator<Item = OsString>) {
        self.arguments = arguments.into_iter().map(|argument| named(&system::units(&argument))).collect();
    }

    pub(crate) fn close(&mut self) {
        self.kept = None;
    }

    pub(crate) fn compute(&mut self, read: Read, name: &Symbol, arguments: &mut [Value]) -> Result<Value, Fault> {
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
            (Read::Line, [end]) => standard::line(self.input.as_mut(), end),
            (Read::Bytes, []) => standard::rest(self.input.as_mut()),
            (Read::Terminal, [stream]) => standard::is_terminal(self.terminals.as_ref(), stream),
            (Read::Width, [stream]) => standard::width(self.terminals.as_ref(), stream),
            (Read::Exit, [status]) => Err(standard::exit(status)),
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
        let file = &self.kept.as_ref().expect("a sized file is kept").1;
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
        if self.kept.as_ref().is_none_or(|(kept, _)| kept != path) {
            let cannot = |error| Fault::CannotRead(shown(path), error);
            let file = File::open(path).map_err(cannot)?;
            if file.metadata().map_err(cannot)?.is_dir() {
                return Err(cannot(system::is_a_directory()));
            }
            self.kept = Some((path.to_owned(), file));
        }
        Ok(&self.kept.as_ref().expect("a file was kept").1)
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

fn path_of(path: &Value) -> Result<Cow<'_, Path>, Fault> {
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

fn named(units: &[Unit]) -> Value {
    let vector = || {
        let bytes: Vec<u8> = units.iter().flat_map(|unit| unit.to_le_bytes()).collect();
        Value::Vector(Rc::new(Vector::of_bytes(&Item::Number(system::ELEMENT), &bytes)))
    };
    system::text(units).map_or_else(vector, |text| Value::String(Rc::new(text)))
}

fn shown(path: &Path) -> String {
    controls_escaped(&path.to_string_lossy())
}

fn not_a_buffer(buffer: &Value) -> Fault {
    Fault::NotA(culprit("(vector :uint8)"), culprit(buffer))
}

fn past_end(path: &Path, first: Value) -> Fault {
    Fault::NoByte(shown(path), culprit(first))
}
