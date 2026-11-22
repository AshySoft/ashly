use std::cell::RefCell;
use std::iter;
use std::rc::Rc;

use crate::analyzer::Lambda;
use crate::value::{Owned, Symbol, Value, dismantle, unshare};

#[derive(Clone, Default)]
pub(crate) struct Env(pub(crate) Option<Rc<Frame>>);

pub(crate) struct Frame {
    pub(crate) binding: Binding,
    pub(crate) next: Env,
}

pub(crate) enum Binding {
    Variable(Symbol, RefCell<Value>),
    Functions(Rc<[Rc<Lambda>]>),
    Block(Rc<Symbol>),
}

impl Env {
    pub(crate) fn bind(&self, binding: Binding) -> Self {
        Self(Some(Rc::new(Frame { binding, next: self.clone() })))
    }

    pub(crate) fn variable(&self, name: &Symbol) -> Option<(&Rc<Frame>, &RefCell<Value>)> {
        self.frames().find_map(|frame| match &frame.binding {
            Binding::Variable(bound, value) if bound == name => Some((frame, value)),
            _ => None,
        })
    }

    pub(crate) fn function(&self, name: &Symbol) -> Option<(Rc<Lambda>, Self)> {
        self.frames().find_map(|frame| match &frame.binding {
            Binding::Functions(functions) => functions
                .iter()
                .find(|lambda| lambda.name.as_ref() == Some(name))
                .map(|lambda| (Rc::clone(lambda), Self(Some(Rc::clone(frame))))),
            _ => None,
        })
    }

    pub(crate) fn block(&self, name: &Symbol) -> Option<Rc<Symbol>> {
        self.frames().find_map(|frame| match &frame.binding {
            Binding::Block(block) if **block == *name => Some(Rc::clone(block)),
            _ => None,
        })
    }

    pub(crate) fn release(&mut self, owned: &mut Vec<Owned>) {
        owned.extend(self.0.take().and_then(|frame| Rc::try_unwrap(frame).ok()).map(Owned::Frame));
    }

    fn frames(&self) -> impl Iterator<Item = &Rc<Frame>> {
        iter::successors(self.0.as_ref(), |frame| frame.next.0.as_ref())
    }
}

impl Frame {
    pub(crate) fn release(&mut self, owned: &mut Vec<Owned>) {
        self.next.release(owned);
        if let Binding::Variable(_, value) = &mut self.binding {
            unshare(value.get_mut(), owned);
        }
    }
}

impl Drop for Frame {
    fn drop(&mut self) {
        dismantle(|owned| self.release(owned));
    }
}
