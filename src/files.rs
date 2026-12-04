use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use crate::analyzer::elements;
use crate::error::{Error, Fault, Position, home};
use crate::methods::Signature;
use crate::modules::{self, CORE, PACKAGES, Shorts, USER, is_part, path_parts, shown_module};
use crate::places;
use crate::printer::{QUOTA, culprit};
use crate::system;
use crate::value::{Symbol, Value};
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
    pub(crate) registered: bool,
    pub(crate) text: Option<Rc<str>>,
    progress: Option<Progress>,
}

#[derive(Clone, Copy)]
enum Progress {
    Loading,
    Loaded,
}

#[derive(Clone, Copy)]
pub(crate) enum Space {
    Builtin,
    Package,
    Relative,
}

#[derive(Default)]
pub(crate) struct Unit {
    pub(crate) names: HashSet<String>,
    pub(crate) begun: bool,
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
            registered: false,
            text: None,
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

pub(crate) fn wanted(path: &Value) -> Option<(Space, &Symbol)> {
    match path {
        Value::Symbol(path) => Some((Space::Relative, path)),
        Value::Cons(_) => match elements(path)?.as_slice() {
            [Value::Symbol(space), Value::Symbol(path)] => match space.name() {
                CORE => Some((Space::Builtin, path)),
                PACKAGES => Some((Space::Package, path)),
                _ => None,
            },
            _ => None,
        },
        _ => None,
    }
}

pub(crate) fn slashed(path: &Path) -> String {
    system::name(&system::written(&system::units(path.as_os_str()))).to_string_lossy().into_owned()
}

fn exists(directory: &Path, path: &str) -> bool {
    let mut place = directory.to_path_buf();
    for part in format!("{path}.ash").split('/') {
        let Ok(mut entries) = fs::read_dir(&place) else { return false };
        if !entries.any(|entry| entry.is_ok_and(|entry| entry.file_name() == part)) {
            return false;
        }
        place.push(part);
    }
    place.is_file()
}

fn joined(directory: &Path, path: &str) -> PathBuf {
    let mut joined = directory.as_os_str().to_owned();
    if system::units(&joined).last().is_some_and(|&unit| !system::separates(unit)) {
        joined.push("/");
    }
    joined.push(path);
    PathBuf::from(joined)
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

    pub(crate) fn source(&mut self, module: &str, given: Option<String>) -> u32 {
        let index = self.modules.iter().position(|known| *known.name == *module).unwrap_or_else(|| {
            let path = given.or_else(|| self.file_of(module, true).map(|path| slashed(&path)));
            self.paths.push(path.unwrap_or_default().into());
            self.modules.push(Module::new(module));
            self.modules.len() - 1
        });
        u32::try_from(index).expect("an interpreter loads fewer than 2^32 modules")
    }

    pub(crate) fn file_of(&self, module: &str, given: bool) -> Option<PathBuf> {
        if let Some(path) = module.strip_prefix('{').and_then(|inner| inner.strip_suffix('}')) {
            return Some(PathBuf::from(format!("{path}.ash")));
        }
        let path = module.strip_prefix(PACKAGES)?.strip_prefix('/')?;
        let root = self.outside.module_path.as_ref()?;
        let held = self.modules.iter().find(|known| *known.name == *module);
        (!held.is_some_and(|known| known.registered))
            .then(|| joined(if given { &root.given } else { &root.whole }, &format!("{path}.ash")))
    }

    pub fn module_of(&self, path: impl AsRef<Path>) -> String {
        let working = self.outside.runner_dir.clone().unwrap_or_default();
        let file = places::absolute(path.as_ref(), &working);
        self.package_name(&file).unwrap_or_else(|| {
            let written = slashed(&file);
            format!("{{{}}}", written.strip_suffix(".ash").unwrap_or(&written))
        })
    }

    fn package_name(&self, file: &Path) -> Option<String> {
        let inside = file.strip_prefix(&self.outside.module_path.as_ref()?.whole).ok()?;
        let mut parts = inside.iter().map(|part| part.to_str()).collect::<Option<Vec<_>>>()?;
        let last = parts.pop()?.strip_suffix(".ash")?;
        parts.push(last);
        (parts.len() > 1 && parts.iter().all(|part| is_part(part))).then(|| format!("{PACKAGES}/{}", parts.join("/")))
    }

    pub(crate) fn find(&self, space: Space, path: &str, from: u32) -> Result<(String, Option<String>), Fault> {
        let parts = path_parts(path)?;
        match space {
            Space::Builtin => {
                let module = format!("{CORE}/{path}");
                if self.is_loadable(&module) { Ok((module, None)) } else { Err(Fault::Missing(culprit(module))) }
            }
            Space::Package => {
                let module = format!("{PACKAGES}/{path}");
                let registered = self.modules.iter().any(|known| *known.name == *module && known.registered);
                let Some(root) = &self.outside.module_path else {
                    return match (registered, &self.refused) {
                        (true, _) => Ok((module, None)),
                        (false, Some(refused)) => Err(Fault::RefusedModulePath(refused.clone())),
                        (false, None) => Err(Fault::NoModulePath(culprit(module))),
                    };
                };
                let main = format!("{path}/main");
                let found = |path: &str| self.began(&format!("{PACKAGES}/{path}")) || exists(&root.whole, path);
                let found =
                    if found(&main) { Some(main.as_str()) } else { (parts.len() > 1 && found(path)).then_some(path) };
                match (registered, found) {
                    (true, None) => Ok((module, None)),
                    (true, Some(_)) => Err(Fault::RegisteredFile(culprit(module))),
                    (false, Some(found)) => Ok((format!("{PACKAGES}/{found}"), None)),
                    (false, None) => Err(Fault::Missing(culprit(module))),
                }
            }
            Space::Relative => {
                let Some(file) = self.file_of(&self.module(from).name, false) else {
                    return Err(Fault::NoFile(culprit(path)));
                };
                let directory = file.parent().unwrap_or(Path::new(""));
                let module = self.module_of(joined(directory, &format!("{path}.ash")));
                if !self.began(&module) && !exists(directory, path) {
                    return Err(Fault::Missing(culprit(shown_module(&module))));
                }
                let requirer = Path::new(&*self.paths[home(from)]);
                let given = joined(requirer.parent().unwrap_or(Path::new("")), &format!("{path}.ash"));
                Ok((module, Some(slashed(&given))))
            }
        }
    }

    fn began(&self, module: &str) -> bool {
        self.modules.iter().any(|known| *known.name == *module && known.progress.is_some() && !known.registered)
    }

    pub(crate) fn load_once(
        &mut self,
        module: &str,
        given: Option<String>,
        at: Position,
        depth: usize,
    ) -> Result<(), Error> {
        let source = self.source(module, given);
        match self.module(source).progress {
            Some(Progress::Loaded) => return Ok(()),
            Some(Progress::Loading) => return Err(Fault::CircularLoad(shown_module(module).to_owned()).at(at)),
            None => {}
        }
        let held = self.module(source);
        if modules::is_built_in(module) || (held.registered && held.text.is_none()) {
            let module = self.module_mut(source);
            module.loaded = true;
            module.progress = Some(Progress::Loaded);
            return Ok(());
        }
        let text = match (modules::core_text(module), &held.text) {
            (Some(text), _) => Cow::Borrowed(text),
            (None, Some(text)) => Cow::Owned(text.to_string()),
            (None, None) => Cow::Owned(
                self.file_of(module, false)
                    .map_or_else(|| Err(system::not_found()), fs::read_to_string)
                    .map_err(|error| Fault::CannotLoad(self.paths[source as usize].to_string(), error).at(at))?,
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
