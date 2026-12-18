#![expect(clippy::disallowed_methods, reason = "a host reads values outside a run")]

use crate::layout::{Counted, Ref};
use std::fmt::{self, Debug, Display, Formatter};
use std::iter;
use std::ops::{Bound, RangeBounds};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use crate::builtins::{self, Builtin};
use crate::code::Code;
use crate::error::{ANONYMOUS, Error, ErrorKind, Fault, HOST_CALL, Position, home};
use crate::files::wanted;
use crate::modules::{self, BUILTIN_MODULES, PACKAGES, View};
use crate::printer::{Viewing, culprit};
use crate::reader;
use crate::table::Table;
use crate::value::{Float, Float32, Symbol, Value};
use crate::vector::Item;
use crate::{Interpreter, analyzer};

static INTERPRETERS: AtomicU64 = AtomicU64::new(0);

pub type Raised = (ErrorKind, String);

type HostFunction = Box<dyn FnMut(&Arguments<'_>) -> Result<HostValue, Raised>>;

struct Hosted {
    counts: (Bound<usize>, Bound<usize>),
    function: HostFunction,
}

pub(crate) struct Hosts {
    functions: Vec<Hosted>,
    stop: Arc<AtomicBool>,
    owner: u64,
}

pub(crate) fn interpreter_id() -> u64 {
    INTERPRETERS.fetch_add(1, Ordering::Relaxed) + 1
}

impl Hosts {
    pub(crate) fn new(stop: Arc<AtomicBool>, owner: u64) -> Self {
        Self { functions: Vec::new(), stop, owner }
    }

    pub(crate) fn takes(&self, index: u32, count: usize) -> bool {
        self.functions[index as usize].counts.contains(&count)
    }

    pub(crate) fn call(&mut self, index: u32, name: &Symbol, arguments: &[Value]) -> Result<Value, Fault> {
        if !self.takes(index, arguments.len()) {
            return Err(Fault::ArgumentCount(culprit(name)));
        }
        let given = (self.functions[index as usize].function)(&Arguments { values: arguments, owner: self.owner });
        if self.stop.swap(false, Ordering::Relaxed) {
            return Err(Fault::Stopped);
        }
        match given {
            Ok(HostValue { value, owner: Some(owner), .. }) if owner != self.owner => {
                Err(Fault::OtherInterpreter(culprit(&value)))
            }
            Ok(HostValue { value, .. }) => Ok(value),
            Err((kind, message)) if kind.is_raised() => Err(Fault::Signaled(kind, message, None)),
            Err((kind, _)) => Err(Fault::NotAKind(culprit(&*format!(":{}", kind.name())))),
        }
    }
}

impl Interpreter {
    pub fn symbol(&mut self, module: Option<&str>, name: &str) -> Result<HostValue, Error> {
        let Some(module) = module else {
            let name = builtins::name(&Value::string(name.to_owned()), reader::reads_as_symbol).map_err(unplaced)?;
            let symbol = self.reads(home(ANONYMOUS), &name);
            return Ok(self.given(Value::Symbol(symbol)));
        };
        plain_name(name).map_err(unplaced)?;
        let Some(home) = self.modules.iter().position(|known| *known.name == *module && known.loaded) else {
            return Err(unplaced(Fault::NotEntered(culprit(modules::shown_module(module)))));
        };
        let found = self.symbols.find(home, name).filter(|symbol| modules::exports(&self.modules[home], symbol));
        let written = format!("{}:{name}", modules::shown_module(module));
        let symbol = found.ok_or_else(|| unplaced(Fault::Private(culprit(written))))?;
        Ok(self.given(Value::Symbol(symbol.clone())))
    }

    pub fn keyword(&mut self, name: &str) -> Result<HostValue, Error> {
        let name = Value::string(name.to_owned());
        builtins::keyword(&name, &mut self.symbols).map(|keyword| self.given(keyword)).map_err(unplaced)
    }

    pub fn call(&mut self, module: Option<&str>, name: &str, arguments: &[HostValue]) -> Result<HostValue, Error> {
        let function = self.symbol(module, name)?;
        self.call_value(&function, arguments)
    }

    pub fn require(&mut self, path: &str) -> Result<String, Error> {
        let at = Position::start(ANONYMOUS);
        let read = self.read(path)?;
        let [path] = read.as_slice() else { return Err(unplaced(Fault::Malformed(culprit("require")))) };
        let Some((space, path)) = wanted(path.value()) else {
            return Err(unplaced(Fault::Malformed(culprit("require"))));
        };
        let path = path.name().to_owned();
        let (module, given) = self.find(space, &path, ANONYMOUS).map_err(unplaced)?;
        self.begin();
        let loaded = self.load_once(&module, given, at, 0).map_err(|error| error.placed(&self.paths));
        self.returned();
        loaded.map(|_| module)
    }

    pub fn register(&mut self, path: &str, text: &str) -> Result<(), Error> {
        let home = self.registered(path).map_err(unplaced)?;
        self.modules[home].text = Some(text.into());
        Ok(())
    }

    pub fn call_value(&mut self, function: &HostValue, arguments: &[HostValue]) -> Result<HostValue, Error> {
        let values = iter::once(function).chain(arguments).map(|value| self.taken(value)).collect::<Result<_, _>>()?;
        self.begin();
        let code = Code::calling(values, self.symbols.core("call"), HOST_CALL);
        let called = self.run(Counted::new(code)).map_err(|error| error.placed(&self.paths));
        self.returned();
        called.map(|value| self.given(value))
    }

    pub(crate) fn given(&self, value: Value) -> HostValue {
        HostValue::of(value, self.id)
    }

    pub(crate) fn given_in(&self, value: Value, source: u32) -> HostValue {
        HostValue { view: Some(self.view(source)), ..HostValue::of(value, self.id) }
    }

    pub(crate) fn taken(&self, value: &HostValue) -> Result<Value, Error> {
        match value.owner {
            Some(owner) if owner != self.id => {
                Err(Fault::OtherInterpreter(culprit(&value.value)).at(HOST_CALL).placed(&self.paths))
            }
            _ => Ok(value.value.clone()),
        }
    }

    pub fn give(
        &mut self,
        module: &str,
        name: &str,
        arguments: impl RangeBounds<usize>,
        function: impl FnMut(&Arguments<'_>) -> Result<HostValue, Raised> + 'static,
    ) -> Result<(), Error> {
        let home = self.registered(module).map_err(unplaced)?;
        plain_name(name).map_err(unplaced)?;
        let counts = (arguments.start_bound().cloned(), arguments.end_bound().cloned());
        let hosted = Hosted { counts, function: Box::new(function) };
        let symbol = self.symbols.intern(home, name);
        let hosts = &mut self.outside.hosts.functions;
        if let Some(Builtin::Hosted(index)) = symbol.builtin() {
            hosts[index as usize] = hosted;
        } else {
            let index = u32::try_from(hosts.len()).expect("a host gives fewer than 2^32 functions");
            hosts.push(hosted);
            symbol.host(Builtin::Hosted(index));
        }
        Ok(())
    }

    fn registered(&mut self, path: &str) -> Result<usize, Fault> {
        modules::path_parts(path)?;
        let module = format!("{PACKAGES}/{path}");
        if let Some(home) = self.modules.iter().position(|known| *known.name == *module) {
            return if self.modules[home].registered { Ok(home) } else { Err(Fault::RegisteredFile(culprit(module))) };
        }
        let home = self.add_module(&module, Arc::default());
        self.modules[home].registered = true;
        Ok(home)
    }

    pub fn allow_modules(&mut self, modules: &[&str]) -> Result<(), Error> {
        let mut allowed = Vec::with_capacity(modules.len());
        for module in modules {
            let builtin = BUILTIN_MODULES.iter().find(|builtin| *builtin == module);
            allowed.push(*builtin.ok_or_else(|| unplaced(Fault::Missing(culprit(*module))))?);
        }
        self.allowed = allowed;
        Ok(())
    }

    pub(crate) fn is_loadable(&self, module: &str) -> bool {
        BUILTIN_MODULES.contains(&module) && self.allowed.contains(&module)
    }
}

pub struct HostValue {
    value: Value,
    owner: Option<u64>,
    view: Option<Rc<View>>,
}

pub struct Arguments<'a> {
    values: &'a [Value],
    owner: u64,
}

impl HostValue {
    pub(crate) fn of(value: Value, owner: u64) -> Self {
        let owner = (!holds_none(&value)).then_some(owner);
        Self { value, owner, view: None }
    }

    pub(crate) fn viewed(value: Value, owner: u64, view: Option<Rc<View>>) -> Self {
        Self { view, ..Self::of(value, owner) }
    }

    pub(crate) fn neutral(value: Value) -> Self {
        Self { value, owner: None, view: None }
    }

    pub(crate) fn value(&self) -> &Value {
        &self.value
    }

    pub(crate) fn view(&self) -> Option<Rc<View>> {
        self.view.clone()
    }

    #[cfg(test)]
    pub(crate) fn into_value(self) -> Value {
        self.value
    }

    fn part(&self, value: Value) -> Self {
        let owner = if holds_none(&value) { None } else { self.owner };
        Self { value, owner, view: self.view.clone() }
    }

    pub fn list(elements: impl IntoIterator<Item = HostValue>) -> Result<HostValue, Error> {
        let mut owner = None;
        let mut values = Vec::new();
        for element in elements {
            owner = joined(owner, &element)?;
            values.push(element.value);
        }
        Ok(Self { value: Value::listed(values), owner, view: None })
    }

    pub fn table(pairs: impl IntoIterator<Item = (HostValue, HostValue)>) -> Result<HostValue, Error> {
        let pairs = pairs.into_iter();
        let mut table = Table::sized(pairs.size_hint().0);
        let mut owner = None;
        for (key, value) in pairs {
            owner = joined(joined(owner, &key)?, &value)?;
            table.insert(key.value, value.value).map_err(unplaced)?;
        }
        Ok(Self { value: Value::table(table), owner, view: None })
    }

    pub fn as_str(&self) -> Option<Ref<'_, str>> {
        self.value.as_text()
    }

    pub fn as_integer(&self) -> Option<i64> {
        if let Value::Integer(integer) = self.value { Some(integer) } else { None }
    }

    pub fn as_float(&self) -> Option<f64> {
        if let Value::Float(float) = self.value { Some(float.get()) } else { None }
    }

    pub fn as_float32(&self) -> Option<f32> {
        if let Value::Float32(float) = self.value { Some(float.get()) } else { None }
    }

    pub fn as_keyword(&self) -> Option<&str> {
        if let Value::Keyword(keyword) = &self.value { Some(keyword.name()) } else { None }
    }

    pub fn elements(&self) -> Option<Vec<HostValue>> {
        let values: Vec<Value> = match &self.value {
            Value::Empty | Value::Cons(_) => analyzer::items(&self.value).cloned().collect(),
            Value::Vector(stamp, vector) => vector.at(*stamp).values().collect(),
            Value::Set(stamp, set) => set.at(*stamp).keys().cloned().collect(),
            _ => return None,
        };
        Some(values.into_iter().map(|value| self.part(value)).collect())
    }

    pub fn lookup(&self, key: &HostValue) -> Result<Option<HostValue>, Error> {
        joined(self.owner, key)?;
        let Some(table) = self.value.as_table() else { return Ok(None) };
        Ok(table.get(&key.value).ok().flatten().map(|value| self.part(value.clone())))
    }

    pub fn pairs(&self) -> Option<Vec<(HostValue, HostValue)>> {
        let table = self.value.as_table()?;
        Some(table.entries().map(|(key, value)| (self.part(key.clone()), self.part(value.clone()))).collect())
    }

    pub fn fields(&self) -> Option<Vec<(String, HostValue)>> {
        let Value::Record(record) = &self.value else { return None };
        Some(record.entries().map(|(field, value)| (field.name().to_owned(), self.part(value.into_owned()))).collect())
    }
}

impl Clone for HostValue {
    fn clone(&self) -> Self {
        Self { value: self.value.clone(), owner: self.owner, view: self.view.clone() }
    }
}

impl Display for HostValue {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let _viewing = Viewing::new(self.view());
        Display::fmt(&self.value, f)
    }
}

impl Debug for HostValue {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        let _viewing = Viewing::new(self.view());
        Debug::fmt(&self.value, f)
    }
}

impl From<bool> for HostValue {
    fn from(truth: bool) -> Self {
        Self::neutral(builtins::truth(truth))
    }
}

impl From<i64> for HostValue {
    fn from(integer: i64) -> Self {
        Self::neutral(Value::Integer(integer))
    }
}

impl From<&str> for HostValue {
    fn from(text: &str) -> Self {
        Self::neutral(Value::string(text.to_owned()))
    }
}

impl From<String> for HostValue {
    fn from(text: String) -> Self {
        Self::neutral(Value::string(text))
    }
}

impl TryFrom<f64> for HostValue {
    type Error = Error;

    fn try_from(float: f64) -> Result<Self, Error> {
        if float.is_finite() {
            Ok(Self::neutral(Value::Float(Float::new(float))))
        } else {
            Err(unplaced(Fault::FloatOutOfRange(culprit(&*float.to_string()))))
        }
    }
}

impl TryFrom<f32> for HostValue {
    type Error = Error;

    fn try_from(float: f32) -> Result<Self, Error> {
        if float.is_finite() {
            Ok(Self::neutral(Value::Float32(Float32::new(float))))
        } else {
            Err(unplaced(Fault::FloatOutOfRange(culprit(&*float.to_string()))))
        }
    }
}

impl Arguments<'_> {
    pub fn len(&self) -> usize {
        self.values.len()
    }

    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    pub fn get(&self, at: usize) -> Option<HostValue> {
        self.values.get(at).map(|value| HostValue::of(value.clone(), self.owner))
    }
}

fn holds_none(value: &Value) -> bool {
    match value {
        Value::Empty
        | Value::False
        | Value::True
        | Value::Integer(_)
        | Value::Big(_)
        | Value::Float(_)
        | Value::Float32(_)
        | Value::String(..)
        | Value::Short(_) => true,
        Value::Symbol(symbol) => !symbol.is_interned(),
        Value::Vector(stamp, vector) => matches!(vector.at(*stamp).item(), Item::Number(_)),
        _ => false,
    }
}

fn joined(owner: Option<u64>, value: &HostValue) -> Result<Option<u64>, Error> {
    match (owner, value.owner) {
        (Some(held), Some(other)) if held != other => Err(unplaced(Fault::OtherInterpreter(culprit(&value.value)))),
        (held, other) => Ok(held.or(other)),
    }
}

fn plain_name(name: &str) -> Result<(), Fault> {
    if name.to_lowercase() != name || !reader::is_symbol(name) {
        return Err(Fault::Unnameable(culprit(name)));
    }
    Ok(())
}

fn unplaced(fault: Fault) -> Error {
    fault.at(Position::start(ANONYMOUS))
}
