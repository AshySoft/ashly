use std::cell::UnsafeCell;
use std::ffi::CStr;
use std::io;
use std::marker::PhantomData;
use std::ops::{Deref, DerefMut};
use std::ptr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, Ordering};
use std::time::Duration;

use super::system::{Thread, Timer, name_thread, wait, wake, yield_now};
use super::variable;

const FREE: u32 = 0;
const HELD: u32 = 1;
const WANTED: u32 = 2;
const LEAST_STACK: usize = 2 * 1024 * 1024;

pub(crate) struct Lock<T> {
    state: AtomicU32,
    value: UnsafeCell<T>,
}

unsafe impl<T: Send> Sync for Lock<T> {}

pub(crate) struct Held<'a, T> {
    lock: &'a Lock<T>,
    value: PhantomData<&'a mut T>,
}

impl<T> Lock<T> {
    pub(crate) const fn new(value: T) -> Self {
        Self { state: AtomicU32::new(FREE), value: UnsafeCell::new(value) }
    }

    pub(crate) fn lock(&self) -> Held<'_, T> {
        self.try_lock().unwrap_or_else(|| {
            while self.state.swap(WANTED, Ordering::Acquire) != FREE {
                wait(&self.state, WANTED, None);
            }
            Held { lock: self, value: PhantomData }
        })
    }

    pub(crate) fn try_lock(&self) -> Option<Held<'_, T>> {
        let taken = self.state.compare_exchange(FREE, HELD, Ordering::Acquire, Ordering::Relaxed);
        taken.is_ok().then(|| Held { lock: self, value: PhantomData })
    }
}

impl<T: Default> Default for Lock<T> {
    fn default() -> Self {
        Self::new(T::default())
    }
}

impl<T> Deref for Held<'_, T> {
    type Target = T;

    fn deref(&self) -> &T {
        unsafe { &*self.lock.value.get() }
    }
}

impl<T> DerefMut for Held<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        unsafe { &mut *self.lock.value.get() }
    }
}

impl<T> Drop for Held<'_, T> {
    fn drop(&mut self) {
        if self.lock.state.swap(FREE, Ordering::Release) == WANTED {
            wake(&self.lock.state);
        }
    }
}

pub(crate) struct Once<T> {
    made: AtomicPtr<T>,
    value: PhantomData<T>,
}

impl<T> Once<T> {
    pub(crate) const fn new() -> Self {
        Self { made: AtomicPtr::new(ptr::null_mut()), value: PhantomData }
    }

    #[inline]
    pub(crate) fn get(&'static self, make: impl FnOnce() -> T) -> &'static T {
        let made = self.made.load(Ordering::Acquire);
        if made.is_null() { self.fill(make()) } else { unsafe { &*made } }
    }

    #[cold]
    fn fill(&'static self, value: T) -> &'static T {
        let made = Box::into_raw(Box::new(value));
        match self.made.compare_exchange(ptr::null_mut(), made, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => unsafe { &*made },
            Err(first) => {
                drop(unsafe { Box::from_raw(made) });
                unsafe { &*first }
            }
        }
    }
}

pub(crate) struct Working<T> {
    thread: Thread,
    done: Arc<Lock<Option<T>>>,
}

impl<T: Send + 'static> Working<T> {
    pub(crate) fn start(work: impl FnOnce() -> T + Send + 'static) -> io::Result<Self> {
        let done = Arc::new(Lock::new(None));
        let given = Arc::clone(&done);
        let thread = Thread::start(stack(), Box::new(move || *given.lock() = Some(work())))?;
        Ok(Self { thread, done })
    }

    pub(crate) fn done(&self, within: Duration) -> Option<T> {
        if self.thread.ended(within) { self.done.lock().take() } else { None }
    }
}

pub(crate) struct Ticker(Arc<AtomicBool>);

impl Ticker {
    pub(crate) fn start(name: &'static CStr, every: Duration, due: Arc<AtomicBool>) -> io::Result<Self> {
        let running = Arc::new(AtomicBool::new(false));
        let ticking = Arc::clone(&running);
        let tick = move || {
            name_thread(name);
            let timer = Timer::new(every);
            ticking.store(true, Ordering::Relaxed);
            loop {
                timer.wait();
                if !ticking.load(Ordering::Relaxed) {
                    break;
                }
                due.store(true, Ordering::Relaxed);
            }
        };
        Thread::detached(stack(), Box::new(tick))?;
        while !running.load(Ordering::Relaxed) {
            yield_now();
        }
        Ok(Self(running))
    }
}

impl Drop for Ticker {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Relaxed);
    }
}

fn stack() -> usize {
    static STACK: Once<usize> = Once::new();
    *STACK.get(|| {
        let given = variable("RUST_MIN_STACK");
        given.and_then(|given| given.to_str()?.parse().ok()).unwrap_or(LEAST_STACK)
    })
}

#[cfg(test)]
mod tests {
    use std::hint;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::thread;
    use std::time::Duration;

    use super::{Lock, Once, Ticker, Working};
    use crate::calls::{elapsed, uptime};

    const SOON: Duration = Duration::from_millis(20);

    #[test]
    fn a_lock_lets_one_thread_at_a_time_change_what_it_holds() {
        let count = Lock::new(0);
        thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| {
                    for _ in 0..10_000 {
                        let mut held = count.lock();
                        let seen = *held;
                        thread::yield_now();
                        *held = seen + 1;
                    }
                });
            }
        });
        assert_eq!(*count.lock(), 40_000);
        let held = count.lock();
        assert!(count.try_lock().is_none());
        drop(held);
        assert!(count.try_lock().is_some());
    }

    #[test]
    fn threads_asking_at_once_get_the_one_value_made() {
        static MADE: AtomicUsize = AtomicUsize::new(0);
        static VALUE: Once<usize> = Once::new();
        let ask = || *VALUE.get(|| MADE.fetch_add(1, Ordering::Relaxed));
        let first = thread::scope(|scope| {
            let asking = [(); 8].map(|()| scope.spawn(ask));
            asking.map(|asked| asked.join().unwrap())
        });
        assert!(first.iter().all(|&value| value == ask()));
    }

    #[test]
    fn work_on_a_thread_of_its_own_has_the_stack_rusts_threads_have() {
        let working = Working::start(|| hint::black_box([1_u8; 1 << 20]).iter().map(|&byte| usize::from(byte)).sum());
        let summed: usize = loop {
            if let Some(summed) = working.as_ref().unwrap().done(SOON) {
                break summed;
            }
        };
        assert_eq!(summed, 1 << 20);
    }

    #[test]
    fn a_ticker_raises_its_flag_about_every_millisecond_until_it_drops() {
        let due = Arc::new(AtomicBool::new(false));
        let ticker = Ticker::start(c"ashly ticking", Duration::from_millis(1), Arc::clone(&due)).unwrap();
        let least = if cfg!(any(target_os = "netbsd", target_os = "openbsd")) { 25 } else { 100 };
        let (started, mut raised) = (uptime(), 0);
        while raised < least && elapsed(started) < Duration::from_secs(1) {
            raised += usize::from(due.swap(false, Ordering::Relaxed));
            thread::yield_now();
        }
        assert_eq!(raised, least, "raised in {:?}", elapsed(started));
        drop(ticker);
        thread::sleep(SOON);
        due.store(false, Ordering::Relaxed);
        thread::sleep(SOON);
        assert!(!due.load(Ordering::Relaxed));
    }
}
