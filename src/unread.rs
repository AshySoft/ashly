use std::mem;

use crate::Interpreter;
use crate::analyzer::Analyzer;
use crate::calls::{elapsed, uptime};
use crate::error::{COMPILER, Position, TLS, home};
use crate::hash::HashMap;
use crate::made;
use crate::modules;
use crate::printer::Viewing;
use crate::reader::Reader;
use crate::value::{CORE_HOME, Symbol};

const DEPTH: usize = 1_000;
const TLS_HOME: usize = home(TLS);
const COMPILER_HOME: usize = home(COMPILER);

#[derive(Clone, Copy)]
pub(crate) struct Unread {
    source: u32,
    at: usize,
    line: u32,
    expands: bool,
}

impl Interpreter {
    pub(crate) fn find_unread(&mut self, source: u32) {
        let text = self.unread_text(source);
        let (mut at, mut line) = (0, 1);
        for written in text.split_inclusive('\n') {
            let name = |definer: &str| written.strip_prefix(definer)?.split([' ', '\n']).next();
            let unread = |expands| Unread { source, at, line, expands };
            if let Some(name) = name("(fn ") {
                self.unread.insert(self.symbols.intern(home(source), name), unread(false));
            } else if let Some(name) = name("(macro ") {
                self.unread.insert(self.symbols.intern(home(source), name), unread(true));
            } else if written.starts_with('(') {
                self.read_core(unread(false));
            }
            at += written.len();
            line += 1;
        }
    }

    pub(crate) fn ready(&mut self, name: &Symbol) {
        if matches!(name.home(), Some(CORE_HOME | TLS_HOME | COMPILER_HOME))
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
        let stop = mem::take(&mut self.stop);
        self.unseen(DEPTH, |interpreter| interpreter.define_core(unread));
        self.stop = stop;
    }

    pub(crate) fn unseen<T>(&mut self, depth: usize, run: impl FnOnce(&mut Self) -> T) -> T {
        let (started, counts) = (uptime(), made::counts());
        let (above, raised) = self.machine.above();
        let mut machine = mem::replace(&mut self.machine, above);
        let unit = mem::take(&mut self.unit);
        let depths = (mem::replace(&mut self.depth_limit, depth), mem::replace(&mut self.fast_depth, depth));
        let (carried, numbered) = (self.carried.take(), self.symbols.renumber(HashMap::default()));
        let (disassembly, profile, sticking) = (self.disassembly.take(), self.profile.take(), self.sticking.take());
        let debugging = self.debugging.take();
        let ran = run(self);
        (self.disassembly, self.profile, self.sticking, self.debugging) = (disassembly, profile, sticking, debugging);
        self.carried.replace(carried);
        self.symbols.renumber(numbered);
        (self.depth_limit, self.fast_depth) = depths;
        mem::swap(&mut self.machine, &mut machine);
        self.machine.back(machine, raised);
        self.unit = unit;
        made::restore(counts);
        if let Some(profile) = &mut self.profile {
            profile.leave_out(elapsed(started));
        }
        ran
    }

    fn unread_text(&self, source: u32) -> &'static str {
        modules::core_text(&self.module(source).name).expect("the module is compiled in")
    }

    fn define_core(&mut self, Unread { source, at, line, .. }: Unread) {
        let _viewing = Viewing::new(Some(self.view(source)));
        let text = &self.unread_text(source)[at..];
        let mut reader = Reader::starting(text, Position { source, line, column: 1 });
        let form = reader.form(&mut self.symbols, &self.modules).expect("core reads");
        let (at, form) = form.expect("a form of core's is found where it starts");
        Analyzer::new(self, source, 0).top_level(&form, at).expect("core compiles");
    }
}
