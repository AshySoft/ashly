use std::collections::HashSet;
use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{self, ErrorKind, Write};
#[cfg(unix)]
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::{mem, process};

const LIMIT: usize = 10_000;

pub(crate) struct History {
    entries: Vec<String>,
    file: Option<PathBuf>,
    told: bool,
}

impl History {
    pub(crate) fn open(file: Option<PathBuf>) -> (Self, Option<String>) {
        let mut history = Self { entries: Vec::new(), file, told: false };
        let Some(path) = history.file.clone() else { return (history, None) };
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) if error.kind() == ErrorKind::NotFound => return (history, None),
            Err(error) => {
                let told = history.failed(&error);
                return (history, told);
            }
        };
        let lines: Vec<&str> = text.lines().collect();
        let mut seen = HashSet::new();
        let kept = lines.iter().rev().map(|line| unescaped(line)).filter(|entry| seen.insert(entry.clone()));
        history.entries = kept.take(LIMIT).collect();
        history.entries.reverse();
        if history.entries.len() == lines.len() {
            return (history, None);
        }
        let told = rewritten(&path, &history.entries).err().and_then(|error| history.failed(&error));
        (history, told)
    }

    pub(crate) fn entries(&self) -> &[String] {
        &self.entries
    }

    pub(crate) fn add(&mut self, entry: &str) -> Option<String> {
        if entry.chars().all(|next| matches!(next, ' ' | '\n')) {
            return None;
        }
        self.entries.retain(|held| held != entry);
        self.entries.push(entry.to_owned());
        if self.entries.len() > LIMIT {
            self.entries.drain(..self.entries.len() - LIMIT);
        }
        let path = self.file.as_ref()?;
        let appended = made(path).and_then(|()| {
            let mut file = private(OpenOptions::new().create(true).append(true)).open(path)?;
            file.write_all(format!("{}\n", escaped(entry)).as_bytes())
        });
        let error = appended.err()?;
        self.failed(&error)
    }

    fn failed(&mut self, error: &io::Error) -> Option<String> {
        let path = self.file.take()?;
        if mem::replace(&mut self.told, true) {
            return None;
        }
        Some(format!("history: {}: {error}", path.display()))
    }
}

pub(crate) fn made(path: &Path) -> io::Result<()> {
    match path.parent() {
        Some(directory) if !directory.as_os_str().is_empty() => {
            let mut builder = DirBuilder::new();
            builder.recursive(true);
            #[cfg(unix)]
            builder.mode(0o700);
            builder.create(directory)
        }
        _ => Ok(()),
    }
}

fn private(options: &mut OpenOptions) -> &mut OpenOptions {
    #[cfg(unix)]
    options.mode(0o600);
    options
}

pub(crate) fn rewritten_whole(path: &Path, text: &str) -> io::Result<()> {
    made(path)?;
    let path = &fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    let temporary = path.with_file_name(format!("{name}-{}", process::id()));
    let _ = fs::remove_file(&temporary);
    let mut file = private(OpenOptions::new().write(true).create_new(true)).open(&temporary)?;
    #[cfg(unix)]
    if let Ok(kept) = fs::metadata(path) {
        file.set_permissions(kept.permissions())?;
    }
    let written = file.write_all(text.as_bytes());
    drop(file);
    written.and_then(|()| fs::rename(&temporary, path)).inspect_err(|_| drop(fs::remove_file(&temporary)))
}

fn rewritten(path: &Path, entries: &[String]) -> io::Result<()> {
    let text: String = entries.iter().flat_map(|entry| [escaped(entry), "\n".to_owned()]).collect();
    rewritten_whole(path, &text)
}

fn escaped(entry: &str) -> String {
    entry.replace('\\', "\\\\").replace('\n', "\\n")
}

fn unescaped(line: &str) -> String {
    let mut entry = String::with_capacity(line.len());
    let mut characters = line.chars();
    while let Some(next) = characters.next() {
        match (next, characters.clone().next()) {
            ('\\', Some('n')) => {
                characters.next();
                entry.push('\n');
            }
            ('\\', Some('\\')) => {
                characters.next();
                entry.push('\\');
            }
            _ => entry.push(next),
        }
    }
    entry
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use super::{History, LIMIT};

    fn place(name: &str) -> PathBuf {
        let directory = std::env::temp_dir().join(format!("ashly-history-{}-{name}", std::process::id()));
        fs::remove_dir_all(&directory).ok();
        directory.join("deeper/history")
    }

    #[cfg(unix)]
    #[test]
    fn the_history_is_private_in_a_private_folder_and_keeps_a_mode_its_user_set_and_a_link_to_it() {
        use std::os::unix::fs::PermissionsExt;

        let file = place("modes");
        let mode = |path: &std::path::Path| fs::metadata(path).expect("the path is there").permissions().mode() & 0o777;
        let (mut history, _) = History::open(Some(file.clone()));
        assert_eq!(history.add("(a)"), None);
        let folder = file.parent().expect("a directory");
        assert_eq!((mode(&file), mode(folder), mode(folder.parent().expect("a directory"))), (0o600, 0o700, 0o700));
        fs::set_permissions(&file, fs::Permissions::from_mode(0o640)).expect("the mode is set");
        fs::set_permissions(folder, fs::Permissions::from_mode(0o750)).expect("the mode is set");
        let (mut history, _) = History::open(Some(file.clone()));
        assert_eq!(history.add("(b)"), None);
        assert_eq!((mode(&file), mode(folder)), (0o640, 0o750));
        let linked = folder.join("linked");
        fs::rename(&file, &linked).expect("the file moves");
        std::os::unix::fs::symlink("linked", &file).expect("a link names it");
        assert_eq!(history.add("(a)"), None);
        History::open(Some(file.clone()));
        assert_eq!(fs::read_to_string(&linked).expect("the file is rewritten"), "(b)\n(a)\n");
        assert!(file.is_symlink());
        fs::remove_dir_all(folder.parent().expect("a directory")).ok();
    }

    #[test]
    fn entries_are_kept_whole_once_each_and_read_back_by_the_next_session() {
        let file = place("whole");
        let (mut history, told) = History::open(Some(file.clone()));
        assert_eq!(told, None);
        for entry in ["(a)", "(b\n  \"c\\\\d\")", "  \n", "(a)"] {
            assert_eq!(history.add(entry), None);
        }
        assert_eq!(history.entries(), ["(b\n  \"c\\\\d\")", "(a)"]);
        assert_eq!(fs::read_to_string(&file).expect("the file is written"), "(a)\n(b\\n  \"c\\\\\\\\d\")\n(a)\n");
        let (history, _) = History::open(Some(file.clone()));
        assert_eq!(history.entries(), ["(b\n  \"c\\\\d\")", "(a)"]);
        assert_eq!(fs::read_to_string(&file).expect("the file is rewritten"), "(b\\n  \"c\\\\\\\\d\")\n(a)\n");
        fs::remove_dir_all(file.parent().and_then(|parent| parent.parent()).expect("a directory")).ok();
    }

    #[test]
    fn only_the_newest_entries_are_kept() {
        let file = place("newest");
        fs::create_dir_all(file.parent().expect("a directory")).expect("the directory is made");
        let lines = (0..LIMIT + 5).map(|at| format!("({at})")).collect::<Vec<_>>().join("\n");
        fs::write(&file, lines).expect("the file is written");
        let (history, _) = History::open(Some(file.clone()));
        assert_eq!(history.entries().len(), LIMIT);
        assert_eq!(history.entries()[0], "(5)");
        fs::remove_dir_all(file.parent().and_then(|parent| parent.parent()).expect("a directory")).ok();
    }

    #[test]
    fn a_file_that_cannot_be_written_is_told_once_and_the_entries_kept_in_the_session() {
        let file = place("unwritable");
        fs::create_dir_all(&file).expect("a directory stands where the file would");
        let (mut history, told) = History::open(Some(file.clone()));
        assert!(told.is_some_and(|told| told.starts_with("history: ")));
        assert_eq!(history.add("(a)"), None);
        assert_eq!(history.entries(), ["(a)"]);
        let (mut history, told) =
            (History { entries: Vec::new(), file: Some(file.clone()), told: false }, None::<String>);
        assert_eq!(told, None);
        assert!(history.add("(a)").is_some_and(|told| told.starts_with("history: ")));
        assert_eq!(history.add("(b)"), None);
        assert_eq!(history.entries(), ["(a)", "(b)"]);
        fs::remove_dir_all(file.parent().and_then(|parent| parent.parent()).expect("a directory")).ok();
    }
}
