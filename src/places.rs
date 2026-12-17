use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};

use crate::calls;
use crate::files::slashed;

pub(crate) const VARIABLE: &str = "ASHLY_MODULE_PATH";

pub(crate) struct ModulePath {
    pub(crate) given: PathBuf,
    pub(crate) whole: PathBuf,
}

pub fn data_dir() -> Option<PathBuf> {
    place("data", calls::variable, home().as_deref())
}

pub fn module_path(variable: Option<OsString>) -> Result<Option<PathBuf>, String> {
    match variable.map(PathBuf::from).filter(|path| !path.as_os_str().is_empty()) {
        Some(path) if path.is_absolute() => Ok(Some(path)),
        Some(path) => Err(format!("{VARIABLE} is not an absolute path: {}", slashed(&path))),
        None => Ok(data_dir().map(|data| data.join("ashly/modules"))),
    }
}

pub(crate) fn home() -> Option<PathBuf> {
    calls::home().filter(|home| home.is_absolute())
}

pub(crate) fn place(which: &str, variable: impl Fn(&str) -> Option<OsString>, home: Option<&Path>) -> Option<PathBuf> {
    let absolute = |name: &str| variable(name).map(PathBuf::from).filter(|path| path.is_absolute());
    match which {
        "home" => home.map(Path::to_path_buf),
        "config" => absolute("XDG_CONFIG_HOME").or_else(|| conventional(which, absolute, home)),
        "data" => absolute("XDG_DATA_HOME").or_else(|| conventional(which, absolute, home)),
        "cache" => absolute("XDG_CACHE_HOME").or_else(|| conventional(which, absolute, home)),
        "temp" => conventional(which, absolute, home),
        _ => unreachable!("/os names its places"),
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
fn conventional(which: &str, absolute: impl Fn(&str) -> Option<PathBuf>, home: Option<&Path>) -> Option<PathBuf> {
    let inside = |folder: &str| home.map(|home| home.join(folder));
    match which {
        "config" => inside(".config"),
        "data" => inside(".local/share"),
        "cache" => inside(".cache"),
        _ => Some(absolute("TMPDIR").unwrap_or_else(|| PathBuf::from("/tmp"))),
    }
}

#[cfg(target_os = "macos")]
fn conventional(which: &str, absolute: impl Fn(&str) -> Option<PathBuf>, home: Option<&Path>) -> Option<PathBuf> {
    let inside = |folder: &str| home.map(|home| home.join(folder));
    let own = || Some(calls::temporary_directory()).filter(|temp| temp.is_absolute());
    match which {
        "config" | "data" => inside("Library/Application Support"),
        "cache" => inside("Library/Caches"),
        _ => Some(absolute("TMPDIR").or_else(own).unwrap_or_else(|| PathBuf::from("/tmp"))),
    }
}

#[cfg(windows)]
fn conventional(which: &str, absolute: impl Fn(&str) -> Option<PathBuf>, home: Option<&Path>) -> Option<PathBuf> {
    let inside = |folder: &str| home.map(|home| home.join(folder));
    match which {
        "config" | "data" => absolute("APPDATA").or_else(|| inside("AppData/Roaming")),
        "cache" => absolute("LOCALAPPDATA").or_else(|| inside("AppData/Local")),
        _ => Some(calls::temporary_directory()).filter(|temp| temp.is_absolute()),
    }
}

pub(crate) fn absolute(path: &Path, working: &Path) -> PathBuf {
    let mut whole = PathBuf::new();
    for part in working.join(path).components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                whole.pop();
            }
            part => whole.push(part),
        }
    }
    whole
}

pub(crate) fn trimmed(path: &Path) -> PathBuf {
    path.components().collect()
}
