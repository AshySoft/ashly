use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::error::Fault;
use crate::value::Value;

const INTERVAL: u64 = 1_024;

thread_local! {
    static TICKS: Cell<u64> = const { Cell::new(u64::MAX) };
    static DEBT: Cell<u64> = const { Cell::new(0) };
    static FAILED: Cell<Option<Failure>> = const { Cell::new(None) };
    static CURRENT: RefCell<Option<Rc<Budget>>> = const { RefCell::new(None) };
}

#[derive(Clone, Copy)]
enum Failure {
    Stopped,
    Steps,
    Time,
}

impl Failure {
    fn of(fault: &Fault) -> Self {
        match fault {
            Fault::OutOfSteps => Self::Steps,
            Fault::OutOfTime => Self::Time,
            _ => Self::Stopped,
        }
    }

    fn fault(self) -> Fault {
        match self {
            Self::Stopped => Fault::Stopped,
            Self::Steps => Fault::OutOfSteps,
            Self::Time => Fault::OutOfTime,
        }
    }
}

pub(crate) struct Budget {
    steps: Cell<Option<u64>>,
    deadline: Cell<Option<Instant>>,
    expired: Cell<bool>,
    granted: Cell<u64>,
    spent: Cell<u64>,
    stop: Arc<AtomicBool>,
}

impl Budget {
    pub(crate) fn new(stop: Arc<AtomicBool>) -> Rc<Self> {
        Rc::new(Self {
            steps: Cell::new(None),
            deadline: Cell::new(None),
            expired: Cell::new(false),
            granted: Cell::new(0),
            spent: Cell::new(0),
            stop,
        })
    }

    pub(crate) fn set_steps(&self, steps: Option<u64>) {
        self.steps.set(steps);
    }

    pub(crate) fn steps_left(&self) -> Option<u64> {
        self.steps.get()
    }

    pub(crate) fn set_deadline(&self, deadline: Option<Instant>) {
        self.deadline.set(deadline);
        self.expired.set(false);
    }

    pub(crate) fn spent(&self) -> &Cell<u64> {
        &self.spent
    }

    fn settle(&self) -> bool {
        let granted = self.granted.replace(0);
        let spent = (granted - TICKS.get().min(granted)).saturating_add(DEBT.replace(0));
        TICKS.set(0);
        self.spent.set(self.spent.get().saturating_add(spent));
        let Some(left) = self.steps.get() else { return false };
        self.steps.set(Some(left - spent.min(left)));
        spent > left
    }

    fn check(&self, needed: u64) -> Result<(), Fault> {
        let overdrawn = self.settle();
        if self.stop.swap(false, Ordering::Relaxed) {
            return Err(Fault::Stopped);
        }
        self.over()?;
        let left = match self.steps.get() {
            Some(left) if left < needed || overdrawn => {
                self.steps.set(Some(0));
                return Err(Fault::OutOfSteps);
            }
            Some(left) => Some(left - needed),
            None => None,
        };
        self.steps.set(left);
        self.spent.set(self.spent.get().saturating_add(needed));
        let grant = left.map_or(INTERVAL, |left| left.min(INTERVAL));
        self.granted.set(grant);
        TICKS.set(grant);
        Ok(())
    }

    fn over(&self) -> Result<(), Fault> {
        let Some(deadline) = self.deadline.get() else { return Ok(()) };
        if self.expired.get() || Instant::now() >= deadline {
            self.expired.set(true);
            return Err(Fault::OutOfTime);
        }
        Ok(())
    }
}

pub(crate) struct Spending {
    installed: bool,
    outer: Option<Rc<Budget>>,
}

impl Spending {
    pub(crate) fn new(budget: &Rc<Budget>) -> Self {
        CURRENT.with_borrow_mut(|current| {
            if current.as_ref().is_some_and(|current| Rc::ptr_eq(current, budget)) {
                return Self { installed: false, outer: None };
            }
            if let Some(outer) = current {
                outer.settle();
            }
            budget.granted.set(0);
            TICKS.set(0);
            FAILED.set(None);
            Self { installed: true, outer: current.replace(Rc::clone(budget)) }
        })
    }
}

impl Drop for Spending {
    fn drop(&mut self) {
        if !self.installed {
            return;
        }
        let outer = self.outer.take();
        CURRENT.with_borrow_mut(|current| {
            if let Some(budget) = current.as_ref() {
                budget.settle();
            }
            TICKS.set(if outer.is_some() { 0 } else { u64::MAX });
            FAILED.set(None);
            *current = outer;
        });
    }
}

#[inline(always)]
pub(crate) fn due() -> bool {
    let ticks = TICKS.get();
    if ticks == 0 {
        return true;
    }
    TICKS.set(ticks - 1);
    false
}

#[inline]
pub(crate) fn tick() -> Result<(), Fault> {
    if due() { check() } else { Ok(()) }
}

#[cold]
#[inline(never)]
pub(crate) fn check() -> Result<(), Fault> {
    checked(1)
}

#[inline]
pub(crate) fn spend(steps: u64) -> Result<(), Fault> {
    let ticks = TICKS.get();
    if ticks < steps {
        return checked(steps);
    }
    TICKS.set(ticks - steps);
    Ok(())
}

pub(crate) fn spend_count(count: usize) -> Result<(), Fault> {
    spend(u64::try_from(count).unwrap_or(u64::MAX))
}

#[inline]
pub(crate) fn charge(steps: u64) {
    let ticks = TICKS.get();
    if ticks < steps {
        DEBT.set(DEBT.get().saturating_add(steps - ticks));
        TICKS.set(0);
    } else {
        TICKS.set(ticks - steps);
    }
}

pub(crate) fn charge_count(count: usize) {
    charge(u64::try_from(count).unwrap_or(u64::MAX));
}

#[inline]
pub(crate) fn going() -> bool {
    let ticks = TICKS.get();
    if ticks > 0 {
        TICKS.set(ticks - 1);
        return true;
    }
    halted()
}

pub(crate) fn going_for(steps: usize) -> bool {
    let steps = u64::try_from(steps).unwrap_or(u64::MAX);
    let ticks = TICKS.get();
    if ticks >= steps {
        TICKS.set(ticks - steps);
        return true;
    }
    halted_for(steps)
}

#[cold]
#[inline(never)]
fn halted() -> bool {
    halted_for(1)
}

fn halted_for(steps: u64) -> bool {
    if FAILED.get().is_some() {
        return false;
    }
    match checked(steps) {
        Ok(()) => true,
        Err(fault) => {
            FAILED.set(Some(Failure::of(&fault)));
            TICKS.set(0);
            false
        }
    }
}

pub(crate) fn owed() -> Result<(), Fault> {
    if TICKS.get() == 0 { checked(0) } else { Ok(()) }
}

#[cold]
#[inline(never)]
fn checked(steps: u64) -> Result<(), Fault> {
    if let Some(failure) = FAILED.take() {
        TICKS.set(0);
        return Err(failure.fault());
    }
    CURRENT.with_borrow(|current| {
        if let Some(budget) = current {
            return budget.check(steps);
        }
        TICKS.set(u64::MAX);
        Ok(())
    })
}

pub(crate) fn waited() -> Result<(), Fault> {
    CURRENT.with_borrow(|current| current.as_ref().map_or(Ok(()), |budget| budget.over()))
}

pub(crate) fn time_left() -> Option<Duration> {
    CURRENT.with_borrow(|current| {
        let deadline = current.as_ref()?.deadline.get()?;
        Some(deadline.saturating_duration_since(Instant::now()))
    })
}

fn size(value: &Value) -> usize {
    match value {
        Value::Table(stamp, table) => {
            let table = table.at(*stamp);
            table.values().map(flat_size).fold(table.length(), usize::saturating_add)
        }
        _ => flat_size(value),
    }
}

fn flat_size(value: &Value) -> usize {
    match value {
        Value::String(stamp, text) => text.text(*stamp).len(),
        Value::Vector(stamp, vector) => vector.at(*stamp).length(),
        Value::Table(stamp, table) | Value::Set(stamp, table) => table.at(*stamp).length(),
        _ => 0,
    }
}

pub(crate) fn spend_sizes(values: &[Value]) -> Result<(), Fault> {
    spend_count(values.iter().map(size).fold(0, usize::saturating_add))
}

pub(crate) fn charge_size(value: &Value) {
    charge_count(size(value));
}
