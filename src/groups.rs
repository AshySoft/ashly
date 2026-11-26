use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use crate::value::Symbol;

type Part = (Rc<str>, Box<[Symbol]>);

#[derive(Default)]
pub(crate) struct Groups {
    parts: HashMap<Symbol, Vec<Part>>,
    held: HashMap<Symbol, HashSet<Symbol>>,
    pub(crate) version: u64,
    pub(crate) vector: Option<Symbol>,
}

impl Groups {
    pub(crate) fn names(&self) -> impl Iterator<Item = &Symbol> {
        self.parts.keys()
    }

    pub(crate) fn has(&self, group: &Symbol) -> bool {
        self.parts.contains_key(group)
    }

    pub(crate) fn holds(&self, group: &Symbol, name: &Symbol) -> bool {
        let held = self.held.get(group);
        held.is_some_and(|held| held.contains(name))
            || name.name().starts_with("(vector ")
                && self
                    .vector
                    .as_ref()
                    .is_some_and(|vector| vector == group || held.is_some_and(|held| held.contains(vector)))
    }

    pub(crate) fn put(&mut self, group: &Symbol, module: &Rc<str>, types: &[Symbol]) -> bool {
        let mut others: Vec<Part> = self.parts.get(group).cloned().unwrap_or_default();
        others.retain(|(from, _)| from != module);
        let circular = |name: &Symbol| name == group || self.reached([name]).contains(group);
        if types.iter().any(circular) {
            return false;
        }
        others.push((Rc::clone(module), types.into()));
        self.parts.insert(group.clone(), others);
        self.gather();
        true
    }

    pub(crate) fn keep(&mut self, module: &Rc<str>, groups: &HashSet<Symbol>) {
        self.parts.retain(|group, parts| {
            parts.retain(|(from, _)| from != module || groups.contains(group));
            !parts.is_empty()
        });
        self.gather();
    }

    pub(crate) fn remove(&mut self, group: &Symbol) {
        if self.parts.remove(group).is_some() {
            self.gather();
        }
    }

    fn gather(&mut self) {
        self.version += 1;
        self.held = self.parts.keys().map(|group| (group.clone(), self.reached([group]))).collect();
    }

    fn reached<'a>(&'a self, names: impl IntoIterator<Item = &'a Symbol>) -> HashSet<Symbol> {
        let mut pending: Vec<&Symbol> = names.into_iter().collect();
        let mut reached = HashSet::new();
        while let Some(name) = pending.pop() {
            for (_, types) in self.parts.get(name).into_iter().flatten() {
                pending.extend(types.iter().filter(|name| reached.insert((*name).clone())));
            }
        }
        reached
    }
}
