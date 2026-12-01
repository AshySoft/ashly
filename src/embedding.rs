use std::ops::{Bound, RangeBounds};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::builtins::{self, Builtin};
use crate::code::Code;
use crate::error::{ANONYMOUS, CORE_SOURCE, Error, ErrorKind, Fault, Position};
use crate::files::Module;
use crate::modules::{self, BITS, CORE, FILE, LIBRARY, MATH, OS, OWN, RANDOM, REPL};
use crate::printer::culprit;
use crate::reader;
use crate::record::Record;
use crate::table::Table;
use crate::value::{Float, Float32, Symbol, Value};
use crate::{Interpreter, analyzer};

const HOST_CALL: Position = Position::start(CORE_SOURCE);

pub type Raised = (ErrorKind, String);

type HostFunction = Box<dyn FnMut(&[Value]) -> Result<Value, Raised>>;

struct Hosted {
    counts: (Bound<usize>, Bound<usize>),
    function: HostFunction,
}

pub(crate) struct Hosts {
    functions: Vec<Hosted>,
    stop: Arc<AtomicBool>,
}

impl Hosts {
    pub(crate) fn new(stop: Arc<AtomicBool>) -> Self {
        Self { functions: Vec::new(), stop }
    }

    pub(crate) fn takes(&self, index: u32, count: usize) -> bool {
        self.functions[index as usize].counts.contains(&count)
    }

    pub(crate) fn call(&mut self, index: u32, name: &Symbol, arguments: &[Value]) -> Result<Value, Fault> {
        if !self.takes(index, arguments.len()) {
            return Err(Fault::ArgumentCount(culprit(name.name())));
        }
        let given = (self.functions[index as usize].function)(arguments);
        if self.stop.swap(false, Ordering::Relaxed) {
            return Err(Fault::Stopped);
        }
        match given {
            Ok(value) => Ok(value),
            Err((kind, message)) if kind.is_raised() => Err(Fault::Signaled(kind, message)),
            Err((kind, _)) => Err(Fault::NotAKind(culprit(&*format!(":{}", kind.name())))),
        }
    }
}

impl Interpreter {
    pub fn symbol(&mut self, name: &str) -> Result<Value, Error> {
        builtins::symbol(&Value::from(name), &mut self.symbols).map_err(unplaced)
    }

    pub fn keyword(&mut self, name: &str) -> Result<Value, Error> {
        builtins::keyword(&Value::from(name), &mut self.symbols).map_err(unplaced)
    }

    pub fn call(&mut self, name: &str, arguments: &[Value]) -> Result<Value, Error> {
        let name = Value::Symbol(self.symbols.intern(name));
        self.call_value(&name, arguments)
    }

    pub fn call_value(&mut self, function: &Value, arguments: &[Value]) -> Result<Value, Error> {
        self.begin();
        let values = [function].into_iter().chain(arguments).cloned().collect();
        let code = Code::calling(values, self.symbols.intern("call"), HOST_CALL);
        let called = self.run(Rc::new(code)).map_err(|error| error.placed(&self.paths));
        self.returned();
        called
    }

    pub fn give(
        &mut self,
        module: &str,
        name: &str,
        arguments: impl RangeBounds<usize>,
        function: impl FnMut(&[Value]) -> Result<Value, Raised> + 'static,
    ) -> Result<(), Error> {
        let home = self.host_module(module).map_err(unplaced)?;
        if name.to_lowercase() != name || !reader::is_symbol(name) || modules::own(&format!("{OWN}{name}")).is_none() {
            return Err(unplaced(Fault::Unnameable(culprit(name))));
        }
        let counts = (arguments.start_bound().cloned(), arguments.end_bound().cloned());
        let hosted = Hosted { counts, function: Box::new(function) };
        let symbol = self.symbols.intern(&modules::full(module, name));
        let hosts = &mut self.outside.hosts.functions;
        if let Some(Builtin::Hosted(index)) = symbol.builtin() {
            hosts[index as usize] = hosted;
        } else {
            let index = u32::try_from(hosts.len()).expect("a host gives fewer than 2^32 functions");
            hosts.push(hosted);
            symbol.host(Builtin::Hosted(index), home);
        }
        Ok(())
    }

    fn host_module(&mut self, module: &str) -> Result<usize, Fault> {
        if matches!(module, CORE | OS | RANDOM | BITS | MATH | FILE | REPL) {
            return Err(Fault::ReservedModule(culprit(module)));
        }
        let Some(rest) = module.strip_prefix('/') else { return Err(Fault::Unslashed(culprit(module))) };
        if !rest.split('/').all(modules::is_part) {
            return Err(Fault::NotAModule(culprit(module)));
        }
        if let Some(home) = self.modules.iter().position(|known| *known.name == *module) {
            return Ok(home);
        }
        let mut hosted = Module::new(module);
        hosted.hosted = true;
        self.modules.push(hosted);
        self.paths.push(Arc::default());
        Ok(self.modules.len() - 1)
    }

    pub fn allow_modules(&mut self, modules: &[&str]) -> Result<(), Error> {
        let mut allowed = Vec::with_capacity(modules.len());
        for module in modules {
            let standard = LIBRARY.iter().find(|standard| *standard == module);
            allowed.push(*standard.ok_or_else(|| unplaced(Fault::NotStandard(culprit(*module))))?);
        }
        self.allowed = Some(allowed);
        Ok(())
    }

    pub(crate) fn is_loadable(&self, module: &str) -> bool {
        if self.modules.iter().any(|known| *known.name == *module && known.hosted) {
            return true;
        }
        LIBRARY.contains(&module) && self.allowed.as_ref().is_none_or(|allowed| allowed.contains(&module))
    }
}

impl Value {
    pub fn table(pairs: impl IntoIterator<Item = (Value, Value)>) -> Result<Value, Error> {
        let pairs = pairs.into_iter();
        let mut table = Table::sized(pairs.size_hint().0);
        for (key, value) in pairs {
            table.insert(key, value).map_err(unplaced)?;
        }
        Ok(Value::Table(Rc::new(table)))
    }

    pub fn as_str(&self) -> Option<&str> {
        if let Value::String(text) = self { Some(text) } else { None }
    }

    pub fn as_integer(&self) -> Option<i64> {
        if let &Value::Integer(integer) = self { Some(integer) } else { None }
    }

    pub fn as_float(&self) -> Option<f64> {
        if let Value::Float(float) = self { Some(float.get()) } else { None }
    }

    pub fn as_float32(&self) -> Option<f32> {
        if let Value::Float32(float) = self { Some(float.get()) } else { None }
    }

    pub fn elements(&self) -> Option<Vec<Value>> {
        match self {
            Value::Empty | Value::Cons(_) => Some(analyzer::items(self).cloned().collect()),
            Value::Vector(vector) => Some(vector.values().collect()),
            _ => None,
        }
    }
}

impl From<bool> for Value {
    fn from(truth: bool) -> Self {
        builtins::truth(truth)
    }
}

impl From<i64> for Value {
    fn from(integer: i64) -> Self {
        Value::Integer(integer)
    }
}

impl From<&str> for Value {
    fn from(text: &str) -> Self {
        Value::String(Rc::new(text.to_owned()))
    }
}

impl From<String> for Value {
    fn from(text: String) -> Self {
        Value::String(Rc::new(text))
    }
}

impl TryFrom<f64> for Value {
    type Error = Error;

    fn try_from(float: f64) -> Result<Self, Error> {
        if float.is_finite() {
            Ok(Value::Float(Float::new(float)))
        } else {
            Err(unplaced(Fault::FloatOutOfRange(culprit(&*float.to_string()))))
        }
    }
}

impl TryFrom<f32> for Value {
    type Error = Error;

    fn try_from(float: f32) -> Result<Self, Error> {
        if float.is_finite() {
            Ok(Value::Float32(Float32::new(float)))
        } else {
            Err(unplaced(Fault::FloatOutOfRange(culprit(&*float.to_string()))))
        }
    }
}

impl FromIterator<Value> for Value {
    fn from_iter<T: IntoIterator<Item = Value>>(values: T) -> Self {
        Value::listed(values.into_iter().collect::<Vec<_>>())
    }
}

impl Table {
    pub fn lookup(&self, key: &Value) -> Option<&Value> {
        self.get(key).ok().flatten()
    }

    pub fn pairs(&self) -> impl Iterator<Item = (&Value, &Value)> {
        self.entries()
    }
}

impl Record {
    pub fn fields(&self) -> impl Iterator<Item = (&str, Value)> {
        self.entries().map(|(field, value)| (field.name(), value.into_owned()))
    }
}

fn unplaced(fault: Fault) -> Error {
    fault.at(Position::start(ANONYMOUS))
}
