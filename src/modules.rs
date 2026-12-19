use std::rc::Rc;

use crate::Interpreter;
use crate::builtins;
use crate::error::{Error, Fault};
use crate::files::Module;
use crate::hash::{HashMap, HashSet};
use crate::layout::Counted;
use crate::printer::culprit;
use crate::value::{CORE_HOME, Function, Symbol, Symbols, Value};

pub(crate) const CORE: &str = "ashly";
pub(crate) const USER: &str = "user";
pub(crate) const OS: &str = "ashly/os";
pub(crate) const RANDOM: &str = "ashly/random";
pub(crate) const BITS: &str = "ashly/bits";
pub(crate) const MATH: &str = "ashly/math";
pub(crate) const FILE: &str = "ashly/file";
pub(crate) const REGEX: &str = "ashly/regex";
pub(crate) const NET: &str = "ashly/net";
pub(crate) const URL: &str = "ashly/url";
pub(crate) const HTTP: &str = "ashly/http";
pub(crate) const WEBSOCKET: &str = "ashly/websocket";
pub(crate) const PROCESS: &str = "ashly/process";
pub(crate) const PROPERTY: &str = "ashly/property";
pub(crate) const JSON: &str = "ashly/json";
pub(crate) const CSV: &str = "ashly/csv";
pub(crate) const TIME: &str = "ashly/time";
pub(crate) const TOML: &str = "ashly/toml";
pub(crate) const YAML: &str = "ashly/yaml";
pub(crate) const BASE64: &str = "ashly/base64";
pub(crate) const HEX: &str = "ashly/hex";
pub(crate) const BYTES: &str = "ashly/bytes";
pub(crate) const HASH: &str = "ashly/hash";
pub(crate) const GZIP: &str = "ashly/gzip";
pub(crate) const ZLIB: &str = "ashly/zlib";
pub(crate) const DEFLATE: &str = "ashly/deflate";
pub(crate) const ZSTD: &str = "ashly/zstd";
pub(crate) const DECIMAL: &str = "ashly/decimal";
pub(crate) const STATS: &str = "ashly/stats";
pub(crate) const TLS: &str = "ashly/tls";
pub(crate) const COMPILER: &str = "ashly/compiler";
pub const BUILTIN_MODULES: [&str; 27] = [
    OS, RANDOM, BITS, MATH, FILE, REGEX, NET, URL, HTTP, WEBSOCKET, PROCESS, PROPERTY, JSON, CSV, TIME, TOML, YAML,
    BASE64, HEX, BYTES, HASH, GZIP, ZLIB, DEFLATE, ZSTD, DECIMAL, STATS,
];
pub(crate) const PACKAGES: &str = "pkg";
const DEVICES: [&str; 22] = [
    "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8", "com9", "lpt1", "lpt2",
    "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
];

#[derive(Clone)]
pub(crate) struct View {
    pub(crate) own: usize,
    pub(crate) names: HashMap<usize, Rc<str>>,
    pub(crate) shadows: HashSet<String>,
}

pub(crate) struct Shorts {
    names: HashMap<String, usize>,
    pub(crate) view: Rc<View>,
}

impl Shorts {
    pub(crate) fn of(own: usize) -> Self {
        let view = View { own, names: HashMap::default(), shadows: HashSet::default() };
        Self { names: HashMap::default(), view: Rc::new(view) }
    }

    pub(crate) fn get(&self, short: &str) -> Option<usize> {
        self.names.get(short).copied()
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = (&String, usize)> {
        self.names.iter().map(|(short, &module)| (short, module))
    }

    pub(crate) fn give(&mut self, short: &str, module: usize) {
        self.names.insert(short.to_owned(), module);
        Rc::make_mut(&mut self.view).names.insert(module, short.into());
    }

    pub(crate) fn shadow(&mut self, names: impl IntoIterator<Item = String>, base: &str) {
        Rc::make_mut(&mut self.view).shadows.extend(names);
        self.give(base, CORE_HOME);
    }

    pub(crate) fn shadows(&self, name: &str) -> bool {
        self.view.shadows.contains(name)
    }
}

pub(crate) fn exports(module: &Module, symbol: &Symbol) -> bool {
    symbol.builtin().is_some() || module.exports.contains(symbol)
}

pub(crate) fn plain(symbols: &mut Symbols, modules: &[Module], home: usize, name: &str) -> Symbol {
    let core = symbols.find(CORE_HOME, name).filter(|core| exports(&modules[CORE_HOME], core));
    match core {
        Some(core) if !modules[home].shorts.shadows(name) => core.clone(),
        _ => symbols.intern(home, name),
    }
}

pub(crate) fn qualified(
    symbols: &Symbols,
    modules: &[Module],
    home: usize,
    (short, name): (&str, &str),
    written: &str,
) -> Result<Symbol, Fault> {
    let target = modules[home].shorts.get(short).ok_or_else(|| Fault::NoModule(culprit(short), culprit(written)))?;
    let found = symbols.find(target, name).filter(|symbol| exports(&modules[target], symbol));
    found.cloned().ok_or_else(|| Fault::Private(culprit(written)))
}

impl Interpreter {
    pub(crate) fn constant(&self, name: &Symbol) -> Option<Value> {
        if let Some(value) = self.frame_variable(name) {
            return value.clone();
        }
        if let Some(value) = builtins::constant(name) {
            return Some(value);
        }
        if let Some(module) = name.home().map(|home| &self.modules[home])
            && module.is_loading()
            && !module.constants.contains(name)
        {
            return None;
        }
        self.globals.get(name).cloned()
    }

    pub(crate) fn function(&mut self, name: &Symbol) -> Option<Counted<Function>> {
        self.ready(name);
        let module = name.home().map(|home| &self.modules[home]);
        let defined = match module.and_then(|module| module.operators.get(name)) {
            Some(&definer) => definer != "macro",
            None if name.builtin().is_some() => true,
            None if module.is_some_and(Module::is_loading) => false,
            None => self.operators.get(name).is_some_and(|function| function.defines()),
        };
        defined.then(|| {
            let global = self.operators.id(name);
            Counted::clone(self.object(global))
        })
    }

    pub(crate) fn reads(&mut self, home: usize, name: &str) -> Symbol {
        plain(&mut self.symbols, &self.modules, home, name)
    }

    pub(crate) fn view(&self, source: u32) -> Rc<View> {
        Rc::clone(&self.module(source).shorts.view)
    }

    pub(crate) fn defines(&self, name: &Symbol) -> bool {
        self.defines_operator(name) || self.globals.get(name).is_some() || self.symbols.names_type(name)
    }

    pub(crate) fn defines_operator(&self, name: &Symbol) -> bool {
        self.unread.contains_key(name)
            || self.macros.contains_key(name)
            || self.operators.get(name).is_some_and(|object| object.defines())
    }

    pub(crate) fn keep_promises(&mut self, source: u32) -> Result<(), Error> {
        let promised = std::mem::take(&mut self.module_mut(source).promised);
        for (name, at) in promised {
            if !self.defines(&name) {
                return Err(Fault::NotDefinedToExport(culprit(&name)).at(at));
            }
        }
        Ok(())
    }

    pub(crate) fn core_exports(&self, name: &str) -> bool {
        self.symbols.find(CORE_HOME, name).is_some_and(|core| exports(&self.modules[CORE_HOME], core))
    }
}

pub(crate) fn is_builtin(module: &str) -> bool {
    module == CORE || module.strip_prefix(CORE).is_some_and(|rest| rest.starts_with('/'))
}

pub(crate) fn is_part(part: &str) -> bool {
    part.starts_with(|first: char| first.is_ascii_lowercase())
        && part.chars().all(|next| matches!(next, 'a'..='z' | '0'..='9' | '-'))
}

pub(crate) fn path_parts(path: &str) -> Result<Vec<&str>, Fault> {
    let parts: Vec<&str> = path.split('/').collect();
    if !parts.iter().all(|part| is_part(part)) {
        return Err(Fault::NotAModule(culprit(path)));
    }
    if parts.iter().any(|part| DEVICES.contains(part)) {
        return Err(Fault::ReservedModule(culprit(path)));
    }
    Ok(parts)
}

pub fn shown_module(module: &str) -> &str {
    module.strip_prefix('{').and_then(|inner| inner.strip_suffix('}')).unwrap_or(module)
}

pub fn core_text(module: &str) -> Option<&'static str> {
    match module {
        CORE => Some(include_str!("ash/core.ash")),
        OS => Some(include_str!("ash/os.ash")),
        FILE => Some(include_str!("ash/file.ash")),
        NET => Some(include_str!("ash/net.ash")),
        HTTP => Some(include_str!("ash/http.ash")),
        WEBSOCKET => Some(include_str!("ash/websocket.ash")),
        RANDOM => Some(include_str!("ash/random.ash")),
        REGEX => Some(include_str!("ash/regex.ash")),
        PROCESS => Some(include_str!("ash/process.ash")),
        PROPERTY => Some(include_str!("ash/property.ash")),
        JSON => Some(include_str!("ash/json.ash")),
        CSV => Some(include_str!("ash/csv.ash")),
        TIME => Some(include_str!("ash/time.ash")),
        TOML => Some(include_str!("ash/toml.ash")),
        YAML => Some(include_str!("ash/yaml.ash")),
        BASE64 => Some(include_str!("ash/base64.ash")),
        HEX => Some(include_str!("ash/hex.ash")),
        BYTES => Some(include_str!("ash/bytes.ash")),
        HASH => Some(include_str!("ash/hash.ash")),
        GZIP => Some(include_str!("ash/gzip.ash")),
        ZLIB => Some(include_str!("ash/zlib.ash")),
        DEFLATE => Some(include_str!("ash/deflate.ash")),
        ZSTD => Some(include_str!("ash/zstd.ash")),
        DECIMAL => Some(include_str!("ash/decimal.ash")),
        STATS => Some(include_str!("ash/stats.ash")),
        TLS => Some(include_str!("private/tls.ash")),
        COMPILER => Some(include_str!("private/compiler.ash")),
        _ => None,
    }
}

pub(crate) fn is_built_in(module: &str) -> bool {
    builtins::STANDARD.iter().any(|standard| standard.module == module)
}
