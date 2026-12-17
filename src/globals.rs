use crate::hash::HashMap;
use crate::value::Symbol;

pub(crate) struct Globals<T> {
    pub(crate) names: Vec<Symbol>,
    pub(crate) values: Vec<Option<T>>,
    ids: HashMap<Symbol, usize>,
}

impl<T> Globals<T> {
    pub(crate) fn new() -> Self {
        Self { names: Vec::new(), values: Vec::new(), ids: HashMap::default() }
    }

    pub(crate) fn id(&mut self, name: &Symbol) -> usize {
        if let Some(&id) = self.ids.get(name) {
            return id;
        }
        let id = self.names.len();
        self.names.push(name.clone());
        self.values.push(None);
        self.ids.insert(name.clone(), id);
        id
    }

    pub(crate) fn get(&self, name: &Symbol) -> Option<&T> {
        self.ids.get(name).and_then(|&id| self.values[id].as_ref())
    }

    pub(crate) fn find(&self, name: &Symbol) -> Option<usize> {
        self.ids.get(name).copied()
    }

    pub(crate) fn clear(&mut self) {
        self.values.fill_with(|| None);
    }
}
