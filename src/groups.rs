use std::collections::{HashMap, HashSet};
use std::iter;
use std::rc::Rc;

use crate::hash::ByAddress;
use crate::value::Symbol;

#[derive(Default)]
struct Group {
    modules: Vec<Rc<str>>,
    members: Vec<(Symbol, Vec<Rc<str>>)>,
}

impl Group {
    fn forget(&mut self, module: &Rc<str>) {
        self.modules.retain(|from| from != module);
        for (_, modules) in &mut self.members {
            modules.retain(|from| from != module);
        }
        self.members.retain(|(_, modules)| !modules.is_empty());
    }
}

#[derive(Default)]
pub(crate) struct Groups {
    entries: HashMap<Symbol, Group, ByAddress>,
    held: HashMap<Symbol, HashSet<Symbol, ByAddress>, ByAddress>,
    pub(crate) version: u64,
    pub(crate) vector: Option<Symbol>,
}

impl Groups {
    pub(crate) fn names(&self) -> impl Iterator<Item = &Symbol> {
        self.entries.keys()
    }

    pub(crate) fn has(&self, group: &Symbol) -> bool {
        self.entries.contains_key(group)
    }

    pub(crate) fn types(&self, group: &Symbol) -> Vec<Symbol> {
        self.entries
            .get(group)
            .into_iter()
            .flat_map(|group| group.members.iter().map(|(name, _)| name.clone()))
            .collect()
    }

    pub(crate) fn holding(&self, name: &Symbol) -> Vec<Symbol> {
        let holds = |group: &Group| group.members.iter().any(|(held, _)| held == name);
        let mut groups: Vec<Symbol> =
            self.entries.iter().filter(|(_, group)| holds(group)).map(|(group, _)| group.clone()).collect();
        if name.name().starts_with("(vector ")
            && let Some(vector) = &self.vector
        {
            groups.push(vector.clone());
        }
        groups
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
        let circular = |name: &Symbol| name == group || self.held.get(name).is_some_and(|held| held.contains(group));
        if types.iter().any(circular) {
            return false;
        }
        let entry = self.entries.entry(group.clone()).or_default();
        entry.forget(module);
        entry.modules.push(Rc::clone(module));
        for name in types {
            match entry.members.iter_mut().find(|(held, _)| held == name) {
                Some((_, modules)) if modules.contains(module) => {}
                Some((_, modules)) => modules.push(Rc::clone(module)),
                None => entry.members.push((name.clone(), vec![Rc::clone(module)])),
            }
        }
        self.refresh(group);
        true
    }

    pub(crate) fn keep(&mut self, module: &Rc<str>, groups: &HashSet<Symbol>) {
        let mut changed = false;
        self.entries.retain(|name, group| {
            if !groups.contains(name) && group.modules.contains(module) {
                group.forget(module);
                changed = true;
            }
            !group.modules.is_empty()
        });
        if changed {
            self.gather();
        }
    }

    pub(crate) fn remove(&mut self, group: &Symbol) {
        if self.entries.remove(group).is_some() {
            self.refresh(group);
        }
    }

    fn gather(&mut self) {
        self.version += 1;
        self.held = self.entries.keys().map(|group| (group.clone(), self.reached([group]))).collect();
    }

    fn refresh(&mut self, changed: &Symbol) {
        self.version += 1;
        let holders: Vec<Symbol> =
            self.held.iter().filter(|(_, held)| held.contains(changed)).map(|(group, _)| group.clone()).collect();
        for group in iter::once(changed.clone()).chain(holders) {
            if self.entries.contains_key(&group) {
                let reached = self.reached([&group]);
                self.held.insert(group, reached);
            } else {
                self.held.remove(&group);
            }
        }
    }

    fn reached<'a>(&'a self, names: impl IntoIterator<Item = &'a Symbol>) -> HashSet<Symbol, ByAddress> {
        let mut pending: Vec<&Symbol> = names.into_iter().collect();
        let mut reached = HashSet::default();
        while let Some(name) = pending.pop() {
            for (held, _) in self.entries.get(name).into_iter().flat_map(|group| &group.members) {
                if reached.insert(held.clone()) {
                    pending.push(held);
                }
            }
        }
        reached
    }
}
