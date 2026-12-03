use std::env;
use std::ffi::OsString;
use std::path::{Component, Path, PathBuf};

pub fn data_dir() -> Option<PathBuf> {
    place("data", |name| env::var_os(name), home().as_deref())
}

pub(crate) fn home() -> Option<PathBuf> {
    env::home_dir().filter(|home| home.is_absolute())
}

pub(crate) fn place(which: &str, variable: impl Fn(&str) -> Option<OsString>, home: Option<&Path>) -> Option<PathBuf> {
    let absolute = |name: &str| variable(name).map(PathBuf::from).filter(|path| path.is_absolute());
    let xdg = |name: &str, default: &str| absolute(name).or_else(|| home.map(|home| home.join(default)));
    match which {
        "home" => home.map(Path::to_path_buf),
        "config" => xdg("XDG_CONFIG_HOME", ".config"),
        "data" => xdg("XDG_DATA_HOME", ".local/share"),
        "cache" => xdg("XDG_CACHE_HOME", ".cache"),
        "temp" => Some(absolute("TMPDIR").unwrap_or_else(|| PathBuf::from("/tmp"))),
        _ => unreachable!("/os names its places"),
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
