use std::borrow::Cow;
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use crate::Interpreter;
use crate::analyzer::elements;
use crate::calls::{self, Kind};
use crate::error::{Error, Fault, Position, home, is_core};
use crate::hash::{HashMap, HashSet};
use crate::layout::Counted;
use crate::methods::Signature;
use crate::modules::{self, COMPILER, CORE, PACKAGES, Shorts, TLS, USER, is_part, path_parts, shown_module};
use crate::places;
use crate::printer::{QUOTA, culprit};
use crate::system;
use crate::value::{Inside, Symbol, Value};

pub(crate) struct Module {
    pub(crate) name: Rc<str>,
    pub(crate) shorts: Shorts,
    pub(crate) constants: HashSet<Symbol>,
    pub(crate) operators: HashMap<Symbol, &'static str>,
    pub(crate) types: HashSet<Symbol>,
    pub(crate) methods: HashMap<Symbol, Vec<Signature>>,
    pub(crate) exports: HashSet<Symbol>,
    pub(crate) exported: HashSet<Symbol>,
    pub(crate) tests: Vec<Symbol>,
    defined_tests: Option<Vec<Symbol>>,
    pub(crate) promised: Vec<(Symbol, Position)>,
    pub(crate) loaded: bool,
    pub(crate) registered: bool,
    pub(crate) text: Option<Rc<str>>,
    progress: Option<Progress>,
}

pub(crate) struct Tracked {
    constants: HashSet<Symbol>,
    operators: HashMap<Symbol, &'static str>,
    types: HashSet<Symbol>,
    methods: HashMap<Symbol, Vec<Signature>>,
    exported: HashSet<Symbol>,
    defined_tests: Option<Vec<Symbol>>,
    promised: Vec<(Symbol, Position)>,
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
    pub(crate) shadowed: bool,
    pub(crate) required: Vec<(String, Position)>,
    pub(crate) called: HashMap<Symbol, Vec<Position>>,
}

impl Module {
    fn new(name: &str, own: usize) -> Self {
        Self {
            name: name.into(),
            shorts: Shorts::of(own),
            constants: HashSet::default(),
            operators: HashMap::default(),
            types: HashSet::default(),
            methods: HashMap::default(),
            exports: HashSet::default(),
            exported: HashSet::default(),
            tests: Vec::new(),
            defined_tests: None,
            promised: Vec::new(),
            loaded: false,
            registered: false,
            text: None,
            progress: None,
        }
    }

    pub(crate) fn finish(&mut self) {
        self.progress = Some(Progress::Loaded);
    }

    pub(crate) fn is_loading(&self) -> bool {
        matches!(self.progress, Some(Progress::Loading))
    }

    pub(crate) fn is_loaded(&self) -> bool {
        matches!(self.progress, Some(Progress::Loaded))
    }
}

#[expect(clippy::disallowed_methods, reason = "a path to load is a form of the source")]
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
        if !calls::names(&place).is_ok_and(|mut names| names.any(|name| name.is_ok_and(|name| name == part))) {
            return false;
        }
        place.push(part);
    }
    calls::stat(&place).is_ok_and(|stat| stat.kind == Kind::File)
}

fn text_of(file: &Path) -> io::Result<String> {
    let refused = |_| io::Error::new(io::ErrorKind::InvalidData, "stream did not contain valid UTF-8");
    String::from_utf8(calls::contents(file)?).map_err(refused)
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

    pub(crate) fn tracked(&self) -> Vec<Tracked> {
        let tracked = |module: &Module| Tracked {
            constants: module.constants.clone(),
            operators: module.operators.clone(),
            types: module.types.clone(),
            methods: module.methods.clone(),
            exported: module.exported.clone(),
            defined_tests: module.defined_tests.clone(),
            promised: module.promised.clone(),
            progress: module.progress,
        };
        self.modules.iter().map(tracked).collect()
    }

    pub(crate) fn track(&mut self, tracked: Vec<Tracked>) {
        for (module, tracked) in self.modules.iter_mut().zip(tracked) {
            let Tracked { constants, operators, types, methods, exported, defined_tests, promised, progress } = tracked;
            (module.constants, module.operators, module.types, module.methods) = (constants, operators, types, methods);
            (module.exported, module.defined_tests, module.promised) = (exported, defined_tests, promised);
            module.progress = progress;
        }
    }

    pub(crate) fn begin(&mut self) {
        self.left = Some(QUOTA);
        for module in &mut self.modules {
            if module.is_loading() {
                module.progress = None;
            }
            module.constants.clear();
            module.operators.clear();
            module.types.clear();
            module.methods.clear();
            module.exported.clear();
            module.promised.clear();
        }
    }

    pub(crate) fn open(&mut self, source: u32) {
        let module = self.module_mut(source);
        module.shorts = Shorts::of(home(source));
        module.exported.clear();
        module.defined_tests = Some(Vec::new());
        module.promised.clear();
        module.loaded = true;
        module.progress = Some(Progress::Loading);
    }

    pub(crate) fn forget_parts(&mut self, source: u32) {
        let module = &self.modules[home(source)];
        if *module.name != *USER {
            self.symbols.groups.keep(&module.name, &module.types);
            self.dispatch += 1;
            let objects = self.operators.names.iter().zip(&self.operators.values);
            for (name, object) in objects.filter_map(|(name, object)| Some((name, object.as_ref()?))) {
                let mut inside = object.global().inside.borrow_mut();
                if let Inside::Methods(methods) = &mut *inside
                    && !Counted::get_mut(methods)
                        .expect("one function holds its methods")
                        .keep(&module.name, module.methods.get(name).map_or(&[], Vec::as_slice))
                {
                    *inside = Inside::Nothing;
                }
            }
        }
    }

    pub(crate) fn source(&mut self, module: &str, given: Option<String>) -> u32 {
        let index = self.modules.iter().position(|known| *known.name == *module).unwrap_or_else(|| {
            let path = given.or_else(|| self.file_of(module, true).map(|path| slashed(&path)));
            self.add_module(module, path.unwrap_or_default().into())
        });
        u32::try_from(index).expect("an interpreter loads fewer than 2^32 modules")
    }

    pub(crate) fn add_module(&mut self, module: &str, path: Arc<str>) -> usize {
        let added = Module::new(module, self.modules.len());
        self.symbols.add(&added.name);
        self.modules.push(added);
        self.paths.push(path);
        self.modules.len() - 1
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
                let private = module == TLS && is_core(from);
                if private || self.is_loadable(&module) {
                    Ok((module, None))
                } else {
                    Err(Fault::Missing(culprit(module)))
                }
            }
            Space::Package => {
                let module = format!("{PACKAGES}/{path}");
                let registered = self.modules.iter().any(|known| *known.name == *module && known.registered);
                let Some(root) = &self.outside.module_path else {
                    return if registered { Ok((module, None)) } else { Err(Fault::NoModulePath(culprit(module))) };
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
    ) -> Result<u32, Error> {
        let source = self.source(module, given);
        match self.module(source).progress {
            Some(Progress::Loaded) => return Ok(source),
            Some(Progress::Loading) => return Err(Fault::CircularLoad(shown_module(module).to_owned()).at(at)),
            None => {}
        }
        if matches!(module, TLS | COMPILER) {
            self.find_unread(source);
            self.module_mut(source).finish();
            return Ok(source);
        }
        let held = self.module(source);
        let core = modules::core_text(module);
        if (modules::is_built_in(module) && core.is_none()) || (held.registered && held.text.is_none()) {
            let module = self.module_mut(source);
            module.loaded = true;
            module.progress = Some(Progress::Loaded);
            return Ok(source);
        }
        let file = core.is_none() && held.text.is_none();
        let text = match (core, &held.text) {
            (Some(text), _) => Cow::Borrowed(text),
            (None, Some(text)) => Cow::Owned(text.to_string()),
            (None, None) => Cow::Owned(
                self.file_of(module, false)
                    .map_or_else(|| Err(system::not_found()), |file| text_of(&file))
                    .map_err(|error| Fault::CannotLoad(self.paths[source as usize].to_string(), error).at(at))?,
            ),
        };
        self.open(source);
        self.load_forms(source, &text, depth, file).map_err(|error| self.loaded_from(error, at))?;
        self.forget_parts(source);
        self.module_mut(source).progress = Some(Progress::Loaded);
        self.finished(source);
        Ok(source)
    }

    fn loaded_from(&self, error: Error, at: Position) -> Error {
        if at.in_core() && !self.core_frames { error } else { error.loaded_at(at) }
    }

    pub(crate) fn finished(&mut self, source: u32) {
        let built_ins = self.built_in_exports(home(source));
        let module = self.module_mut(source);
        module.exports = module.exported.union(&built_ins).cloned().collect();
        if let Some(defined) = module.defined_tests.take() {
            module.tests = defined;
        }
    }

    pub(crate) fn mark_test(&mut self, home: usize, name: &Symbol) {
        let module = &mut self.modules[home];
        if !module.tests.contains(name) {
            module.tests.push(name.clone());
        }
        if let Some(defined) = &mut module.defined_tests
            && !defined.contains(name)
        {
            defined.push(name.clone());
        }
    }
}
