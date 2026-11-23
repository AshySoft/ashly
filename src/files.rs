use std::path::Path;
use std::{fs, io};

use crate::Interpreter;
use crate::error::{Error, ErrorKind, Position};

pub(crate) enum Progress {
    Loading,
    Loaded,
}

impl Interpreter {
    pub(crate) fn load_file(&mut self, path: &str, at: Position, depth: usize) -> Result<(), Error> {
        let source = at.source_in(&self.sources).unwrap_or_default();
        let path = Path::new(source).with_file_name(path);
        let name = path.to_string_lossy().into_owned();
        let unreadable = |error: io::Error| ErrorKind::CannotLoad(name.clone(), error).at(at);
        let file = fs::canonicalize(&path).map_err(unreadable)?;
        match self.files.get(&file) {
            Some(Progress::Loaded) => return Ok(()),
            Some(Progress::Loading) => return Err(ErrorKind::CircularLoad(name).at(at)),
            None => {}
        }
        let text = fs::read_to_string(&path).map_err(unreadable)?;
        self.files.insert(file.clone(), Progress::Loading);
        let source = self.source(&name);
        self.load_forms(source, &text, depth).map_err(|error| error.called_from(at))?;
        self.files.insert(file, Progress::Loaded);
        Ok(())
    }
}
