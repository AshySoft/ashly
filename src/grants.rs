use std::borrow::Cow;
use std::fs;
use std::io;
use std::net::IpAddr;
use std::path::{self, Component, Path, PathBuf};

use crate::system;

const LINKS: usize = 40;

#[derive(Clone, Debug, Default)]
pub struct Grants {
    everything: bool,
    read: Vec<PathBuf>,
    write: Vec<PathBuf>,
    hosts: Vec<(String, Option<u16>)>,
    programs: bool,
}

impl Grants {
    pub fn everything() -> Self {
        Self { everything: true, ..Self::default() }
    }

    pub fn nothing() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn read(mut self, path: impl Into<PathBuf>) -> Self {
        self.read.push(path.into());
        self
    }

    #[must_use]
    pub fn write(mut self, path: impl Into<PathBuf>) -> Self {
        self.write.push(path.into());
        self
    }

    #[must_use]
    pub fn host(mut self, host: impl Into<String>, port: Option<u16>) -> Self {
        self.hosts.push((host.into(), port));
        self
    }

    #[must_use]
    pub fn programs(mut self) -> Self {
        self.programs = true;
        self
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Access {
    Read,
    Write,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Follow {
    Links,
    NotLast,
}

#[derive(PartialEq, Eq)]
enum Host {
    Name(String),
    Address(IpAddr),
}

impl Host {
    fn of(text: &str) -> Self {
        text.parse().map_or_else(|_| Self::Name(text.to_lowercase()), Self::Address)
    }
}

#[derive(Default)]
struct Granted {
    read: Vec<PathBuf>,
    write: Vec<PathBuf>,
    hosts: Vec<(Host, Option<u16>)>,
    programs: bool,
}

pub(crate) struct Reach {
    granted: Option<Box<Granted>>,
    own: Vec<PathBuf>,
}

impl Reach {
    pub(crate) fn new() -> Self {
        Self { granted: Some(Box::default()), own: Vec::new() }
    }

    pub(crate) fn set(&mut self, grants: &Grants) {
        let paths = |paths: &[PathBuf]| -> Vec<PathBuf> {
            paths.iter().filter(|path| !path.as_os_str().is_empty()).filter_map(|path| placed(path).ok()).collect()
        };
        self.granted = (!grants.everything).then(|| {
            Box::new(Granted {
                read: paths(&grants.read),
                write: paths(&grants.write),
                hosts: grants.hosts.iter().map(|(host, port)| (Host::of(host), *port)).collect(),
                programs: grants.programs,
            })
        });
    }

    pub(crate) fn path<'a>(&self, path: &'a Path, access: Access, follow: Follow) -> io::Result<Cow<'a, Path>> {
        let Some(granted) = &self.granted else { return Ok(Cow::Borrowed(path)) };
        let resolved = resolve(path, follow)?;
        if self.holds(granted, &resolved, access) { Ok(Cow::Owned(resolved)) } else { Err(not_granted()) }
    }

    pub(crate) fn making<'a>(&self, path: &'a Path) -> io::Result<Cow<'a, Path>> {
        let Some(granted) = &self.granted else { return Ok(Cow::Borrowed(path)) };
        let resolved = resolve(path, Follow::Links)?;
        let first = resolved.ancestors().take_while(|made| fs::symlink_metadata(made).is_err()).last();
        if self.holds(granted, first.unwrap_or(&resolved), Access::Write) {
            Ok(Cow::Owned(resolved))
        } else {
            Err(not_granted())
        }
    }

    pub(crate) fn grants(&self, path: &Path, access: Access) -> bool {
        self.path(path, access, Follow::Links).is_ok()
    }

    fn holds(&self, granted: &Granted, path: &Path, access: Access) -> bool {
        let under = |grants: &[PathBuf]| grants.iter().any(|grant| path.starts_with(grant));
        under(&self.own) || under(&granted.write) || (access == Access::Read && under(&granted.read))
    }

    pub(crate) fn host(&self, host: &str, port: Option<u16>) -> io::Result<()> {
        let Some(granted) = &self.granted else { return Ok(()) };
        let given = Host::of(host);
        let holds =
            |(grant, at): &(Host, Option<u16>)| *grant == given && (port.is_none() || at.is_none() || *at == port);
        if granted.hosts.iter().any(holds) { Ok(()) } else { Err(not_granted()) }
    }

    pub(crate) fn programs(&self) -> io::Result<()> {
        match &self.granted {
            Some(granted) if !granted.programs => Err(not_granted()),
            _ => Ok(()),
        }
    }

    pub(crate) fn own(&mut self, made: &Path) {
        if let Ok(resolved) = placed(made) {
            self.own.push(resolved);
        }
    }

    pub(crate) fn forget_gone(&mut self) {
        self.own.retain(|path| fs::symlink_metadata(path).is_ok());
    }
}

pub(crate) fn not_granted() -> io::Error {
    io::Error::new(io::ErrorKind::PermissionDenied, "not granted")
}

fn resolve(path: &Path, follow: Follow) -> io::Result<PathBuf> {
    if path.as_os_str().is_empty() {
        return Err(not_granted());
    }
    let whole = path::absolute(path)?;
    if follow == Follow::NotLast
        && names_last(path)
        && let Some(Component::Normal(name)) = whole.components().next_back()
    {
        let parent = whole.parent().expect("a path ending in a name has a parent");
        return Ok(resolved(parent)?.join(name));
    }
    resolved(&whole)
}

fn names_last(path: &Path) -> bool {
    let units = system::units(path.as_os_str());
    let start = units.iter().rposition(|&unit| system::separates(unit)).map_or(0, |at| at + 1);
    let dot = system::Unit::from(b'.');
    !(units[start..].is_empty() || units[start..] == [dot] || units[start..] == [dot, dot])
}

fn placed(path: &Path) -> io::Result<PathBuf> {
    resolved(&path::absolute(path)?)
}

enum Step {
    Done(PathBuf),
    Link(PathBuf),
}

fn resolved(whole: &Path) -> io::Result<PathBuf> {
    if let Ok(found) = fs::canonicalize(whole) {
        return Ok(found);
    }
    let mut whole = whole.to_owned();
    for _ in 0..LINKS {
        match step(&whole)? {
            Step::Done(found) => return Ok(found),
            Step::Link(next) => whole = next,
        }
    }
    Err(io::Error::other("too many levels of symbolic links"))
}

fn step(whole: &Path) -> io::Result<Step> {
    let mut base = PathBuf::new();
    let mut parts = whole.components();
    while let Some(part) = parts.next() {
        match part {
            Component::Prefix(_) | Component::RootDir => base.push(part),
            Component::CurDir => {}
            Component::ParentDir => {
                base.pop();
            }
            Component::Normal(name) => {
                let next = base.join(name);
                match fs::symlink_metadata(&next) {
                    Ok(metadata) if metadata.file_type().is_symlink() => {
                        let mut further = base.join(fs::read_link(&next)?);
                        further.extend(parts);
                        return Ok(Step::Link(path::absolute(further)?));
                    }
                    Ok(_) => base = next,
                    Err(_) => {
                        let mut found = fs::canonicalize(&base)?;
                        found.push(name);
                        for part in parts {
                            match part {
                                Component::Normal(name) => found.push(name),
                                Component::ParentDir => {
                                    found.pop();
                                }
                                _ => {}
                            }
                        }
                        return Ok(Step::Done(found));
                    }
                }
            }
        }
    }
    fs::canonicalize(&base).map(Step::Done)
}
