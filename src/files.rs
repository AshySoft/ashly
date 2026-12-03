use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use crate::error::{Error, Fault, Position, home};
use crate::methods::Signature;
use crate::modules::{self, Shorts, USER};
use crate::printer::QUOTA;
use crate::system;
use crate::value::Symbol;
use crate::{Interpreter, Operator, Printing};

pub(crate) struct Module {
    pub(crate) name: Rc<str>,
    pub(crate) shorts: Shorts,
    pub(crate) constants: HashSet<Symbol>,
    pub(crate) operators: HashSet<Symbol>,
    pub(crate) types: HashSet<Symbol>,
    pub(crate) methods: HashMap<Symbol, Vec<Signature>>,
    pub(crate) shadows: HashSet<String>,
    pub(crate) cores: HashSet<Symbol>,
    pub(crate) exports: HashSet<Symbol>,
    pub(crate) exported: HashSet<Symbol>,
    pub(crate) promised: Vec<(Symbol, Position)>,
    pub(crate) loaded: bool,
    pub(crate) hosted: bool,
    progress: Option<Progress>,
}

#[derive(Clone, Copy)]
enum Progress {
    Loading,
    Loaded,
}

impl Module {
    pub(crate) fn new(name: &str) -> Self {
        let mut module = Self {
            name: name.into(),
            shorts: Shorts::default(),
            constants: HashSet::new(),
            operators: HashSet::new(),
            types: HashSet::new(),
            methods: HashMap::new(),
            shadows: HashSet::new(),
            cores: HashSet::new(),
            exports: HashSet::new(),
            exported: HashSet::new(),
            promised: Vec::new(),
            loaded: false,
            hosted: false,
            progress: None,
        };
        module.forget_shorts();
        module
    }

    pub(crate) fn finish(&mut self) {
        self.progress = Some(Progress::Loaded);
    }

    pub(crate) fn is_loading(&self) -> bool {
        matches!(self.progress, Some(Progress::Loading))
    }

    fn forget_shorts(&mut self) {
        self.shorts = Shorts::of(&self.name);
    }
}

impl Interpreter {
    pub(crate) fn module(&self, source: u32) -> &Module {
        &self.modules[home(source)]
    }

    pub(crate) fn module_mut(&mut self, source: u32) -> &mut Module {
        &mut self.modules[home(source)]
    }

    pub(crate) fn begin(&mut self) {
        if !matches!(self.printing, Printing::Whole) {
            self.printing = Printing::Shown(QUOTA);
        }
        for module in &mut self.modules {
            if module.is_loading() {
                module.progress = None;
            }
            module.constants.clear();
            module.operators.clear();
            module.types.clear();
            module.methods.clear();
            module.cores.clear();
            module.exported.clear();
            module.promised.clear();
        }
    }

    pub(crate) fn open(&mut self, source: u32) {
        let module = self.module_mut(source);
        module.forget_shorts();
        module.shadows.clear();
        module.cores.clear();
        module.exported.clear();
        module.promised.clear();
        module.loaded = true;
        module.progress = Some(Progress::Loading);
    }

    pub(crate) fn forget_parts(&mut self, source: u32) {
        let module = &self.modules[home(source)];
        if *module.name != *USER {
            self.symbols.groups.keep(&module.name, &module.types);
            self.dispatch += 1;
            for (name, operator) in self.operators.names.iter().zip(&mut self.operators.values) {
                if let Some(Operator::Methods(methods)) = operator
                    && !methods.keep(&module.name, module.methods.get(name).map_or(&[], Vec::as_slice))
                {
                    *operator = None;
                }
            }
        }
    }

    pub(crate) fn source(&mut self, module: &str) -> u32 {
        let index = self.modules.iter().position(|known| *known.name == *module).unwrap_or_else(|| {
            let path = self.path(module).unwrap_or_default();
            self.paths.push(system::name(&system::written(&system::units(path.as_os_str()))).to_string_lossy().into());
            self.modules.push(Module::new(module));
            self.modules.len() - 1
        });
        u32::try_from(index).expect("an interpreter loads fewer than 2^32 modules")
    }

    pub(crate) fn unload(&mut self, module: &str) {
        let source = self.source(module);
        let module = self.module_mut(source);
        if !module.is_loading() {
            module.progress = None;
        }
    }

    fn placed<'a>(&self, module: &'a str) -> Option<(&Path, &'a str)> {
        match module.strip_prefix(modules::SHARED) {
            Some(inner) => Some((self.shared.as_deref()?, inner)),
            None => Some((&self.root, module)),
        }
    }

    pub(crate) fn found(&self, module: &str) -> io::Result<PathBuf> {
        let (directory, name) = self.placed(module).ok_or_else(system::not_found)?;
        let mut place = directory.to_path_buf();
        for part in format!("{name}.ash").split('/') {
            let listed = if place.as_os_str().is_empty() { Path::new(".") } else { &place };
            if !fs::read_dir(listed)?.any(|entry| entry.is_ok_and(|entry| entry.file_name() == part)) {
                return Err(system::not_found());
            }
            place.push(part);
        }
        Ok(self.path(module).expect("a placed module has a path"))
    }

    pub(crate) fn path(&self, module: &str) -> Option<PathBuf> {
        let (directory, module) = self.placed(module)?;
        let mut path = directory.as_os_str().to_owned();
        if system::units(&path).last().is_some_and(|&unit| !system::separates(unit)) {
            path.push("/");
        }
        path.push(format!("{module}.ash"));
        Some(PathBuf::from(path))
    }

    pub(crate) fn load_file(&mut self, module: &str, at: Position, depth: usize) -> Result<(), Error> {
        let source = self.source(module);
        match self.module(source).progress {
            Some(Progress::Loaded) => return Ok(()),
            Some(Progress::Loading) => return Err(Fault::CircularLoad(module.to_owned()).at(at)),
            None => {}
        }
        if modules::is_built_in(module) || self.module(source).hosted {
            let module = self.module_mut(source);
            module.loaded = true;
            module.progress = Some(Progress::Loaded);
            return Ok(());
        }
        let path = &self.paths[source as usize];
        let text = match modules::core_text(module) {
            Some(text) => Cow::Borrowed(text),
            None => Cow::Owned(
                self.found(module)
                    .and_then(fs::read_to_string)
                    .map_err(|error| Fault::CannotLoad(path.to_string(), error).at(at))?,
            ),
        };
        self.open(source);
        self.load_forms(source, &text, depth).map_err(|error| error.called_from(at))?;
        self.forget_parts(source);
        self.module_mut(source).progress = Some(Progress::Loaded);
        self.finished(source)
    }

    pub(crate) fn finished(&mut self, source: u32) -> Result<(), Error> {
        let module = self.module_mut(source);
        module.exports = module.exported.clone();
        let name = Rc::clone(&module.name);
        self.check_deferred(&name)
    }
}
