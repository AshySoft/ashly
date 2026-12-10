use std::collections::HashMap;
use std::mem;
use std::sync::Arc;
use std::time::Instant;

use crate::Interpreter;
use crate::analyzer::Analyzer;
use crate::budget::{Budget, Spending};
use crate::error::{CORE_SOURCE, Position};
use crate::made;
use crate::modules::{self, CORE};
use crate::printer::Viewing;
use crate::reader::Reader;
use crate::value::{CORE_HOME, Symbol};

const DEPTH: usize = 1_000;

#[derive(Clone, Copy)]
pub(crate) struct Unread {
    at: usize,
    line: u32,
    expands: bool,
}

impl Interpreter {
    pub(crate) fn find_core(&mut self) {
        let text = core();
        let (mut at, mut line) = (0, 1);
        for written in text.split_inclusive('\n') {
            let name = |definer: &str| written.strip_prefix(definer)?.split([' ', '\n']).next();
            let unread = |expands| Unread { at, line, expands };
            if let Some(name) = name("(fn ") {
                self.unread.insert(self.symbols.intern(CORE_HOME, name), unread(false));
            } else if let Some(name) = name("(macro ") {
                self.unread.insert(self.symbols.intern(CORE_HOME, name), unread(true));
            } else if written.starts_with('(') {
                self.read_core(unread(false));
            }
            at += written.len();
            line += 1;
        }
    }

    pub(crate) fn ready(&mut self, name: &Symbol) {
        if name.is_core()
            && let Some(unread) = self.unread.remove(name)
        {
            self.read_core(unread);
        }
    }

    pub(crate) fn is_unread_macro(&self, name: &Symbol) -> bool {
        name.is_core() && self.unread.get(name).is_some_and(|unread| unread.expands)
    }

    pub(crate) fn ready_macro(&mut self, name: &Symbol) {
        if self.is_unread_macro(name) {
            self.ready(name);
        }
    }

    pub(crate) fn ready_all(&mut self) {
        while let Some(name) = self.unread.keys().next().cloned() {
            self.ready(&name);
        }
    }

    #[cold]
    #[inline(never)]
    fn read_core(&mut self, unread: Unread) {
        let (started, counts) = (Instant::now(), made::counts());
        let (above, raised) = self.machine.above();
        let mut machine = mem::replace(&mut self.machine, above);
        let unit = mem::take(&mut self.unit);
        let budget = mem::replace(&mut self.budget, Budget::new(Arc::default()));
        let depths = (mem::replace(&mut self.depth_limit, DEPTH), mem::replace(&mut self.fast_depth, DEPTH));
        let (carried, numbered) = (self.carried.take(), self.symbols.renumber(HashMap::new()));
        let (disassembly, profile, sticking) = (self.disassembly.take(), self.profile.take(), self.sticking.take());
        self.define_core(unread);
        (self.disassembly, self.profile, self.sticking) = (disassembly, profile, sticking);
        self.carried.replace(carried);
        self.symbols.renumber(numbered);
        (self.depth_limit, self.fast_depth) = depths;
        mem::swap(&mut self.machine, &mut machine);
        self.machine.back(machine, raised);
        (self.unit, self.budget) = (unit, budget);
        made::restore(counts);
        if let Some(profile) = &mut self.profile {
            profile.leave_out(started.elapsed());
        }
    }

    fn define_core(&mut self, Unread { at, line, .. }: Unread) {
        let _spending = Spending::new(&self.budget);
        let _viewing = Viewing::new(Some(self.view(CORE_SOURCE)));
        let mut reader = Reader::starting(&core()[at..], Position { source: CORE_SOURCE, line, column: 1 });
        let form = reader.form(&mut self.symbols, &self.modules).expect("core reads");
        let (at, form) = form.expect("a form of core's is found where it starts");
        Analyzer::new(self, CORE_SOURCE, 0).top_level(&form, at).expect("core compiles");
    }
}

fn core() -> &'static str {
    modules::core_text(CORE).expect("core is compiled in")
}
