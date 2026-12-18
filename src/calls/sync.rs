use std::cell::UnsafeCell;
use std::collections::VecDeque;
use std::io;
use std::marker::PhantomData;
use std::mem;
use std::ops::{Deref, DerefMut};
use std::ptr;
use std::sync::Arc;
use std::sync::atomic::{AtomicPtr, AtomicU32, Ordering};
use std::time::Duration;

use super::system::{Thread, wait, wake};
use super::{elapsed, uptime, variable};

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

struct Queue<T> {
    waiting: VecDeque<T>,
    ended: bool,
}

struct Channel<T> {
    queue: Lock<Queue<T>>,
    changes: AtomicU32,
}

pub(crate) struct Sender<T> {
    channel: Arc<Channel<T>>,
    most: usize,
}

pub(crate) struct Receiver<T>(Arc<Channel<T>>);

pub(crate) enum Nothing {
    Yet,
    Left,
}

pub(crate) fn channel<T>(most: usize) -> (Sender<T>, Receiver<T>) {
    let queue = Lock::new(Queue { waiting: VecDeque::new(), ended: false });
    let channel = Arc::new(Channel { queue, changes: AtomicU32::new(0) });
    (Sender { channel: Arc::clone(&channel), most }, Receiver(channel))
}

impl<T> Channel<T> {
    fn changed(&self) {
        self.changes.fetch_add(1, Ordering::Release);
        wake(&self.changes);
    }
}

impl<T> Sender<T> {
    pub(crate) fn send(&self, value: T) -> bool {
        loop {
            let seen = self.channel.changes.load(Ordering::Acquire);
            let mut queue = self.channel.queue.lock();
            if queue.ended {
                return false;
            }
            if queue.waiting.len() < self.most {
                queue.waiting.push_back(value);
                drop(queue);
                self.channel.changed();
                return true;
            }
            drop(queue);
            wait(&self.channel.changes, seen, None);
        }
    }
}

impl<T> Receiver<T> {
    pub(crate) fn receive(&self, within: Option<Duration>) -> Result<T, Nothing> {
        let started = uptime();
        loop {
            let seen = self.0.changes.load(Ordering::Acquire);
            let mut queue = self.0.queue.lock();
            let (value, ended) = (queue.waiting.pop_front(), queue.ended);
            drop(queue);
            if let Some(value) = value {
                self.0.changed();
                return Ok(value);
            }
            if ended {
                return Err(Nothing::Left);
            }
            let left = within.map(|within| within.saturating_sub(elapsed(started)));
            if left.is_some_and(|left| left.is_zero()) {
                return Err(Nothing::Yet);
            }
            wait(&self.0.changes, seen, left);
        }
    }
}

impl<T> Drop for Sender<T> {
    fn drop(&mut self) {
        self.channel.queue.lock().ended = true;
        self.channel.changed();
    }
}

impl<T> Drop for Receiver<T> {
    fn drop(&mut self) {
        let mut queue = self.0.queue.lock();
        queue.ended = true;
        let unread = mem::take(&mut queue.waiting);
        drop(queue);
        self.0.changed();
        drop(unread);
    }
}

pub(crate) struct Working<T> {
    thread: Thread,
    done: Arc<Lock<Option<T>>>,
}

impl<T: Send + 'static> Working<T> {
    pub(crate) fn start(work: impl FnOnce() -> T + Send + 'static) -> io::Result<Self> {
        static STACK: Once<usize> = Once::new();
        let stack = *STACK.get(|| {
            let given = variable("RUST_MIN_STACK");
            given.and_then(|given| given.to_str()?.parse().ok()).unwrap_or(LEAST_STACK)
        });
        let done = Arc::new(Lock::new(None));
        let given = Arc::clone(&done);
        let thread = Thread::start(stack, Box::new(move || *given.lock() = Some(work())))?;
        Ok(Self { thread, done })
    }

    pub(crate) fn done(&self, within: Duration) -> Option<T> {
        if self.thread.ended(within) { self.done.lock().take() } else { None }
    }
}

#[cfg(test)]
mod tests {
    use std::hint;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::thread;
    use std::time::Duration;

    use super::{Lock, Nothing, Once, Working, channel, elapsed, uptime};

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
    fn a_channel_gives_what_was_sent_in_order_then_tells_its_sender_is_gone() {
        let (sender, receiver) = channel(1);
        let sending = thread::spawn(move || (0..1_000).all(|value| sender.send(value)));
        for value in 0..1_000 {
            assert!(matches!(receiver.receive(None), Ok(received) if received == value));
        }
        assert!(sending.join().unwrap());
        assert!(matches!(receiver.receive(None), Err(Nothing::Left)));
    }

    #[test]
    fn what_a_dropped_receiver_left_unread_is_freed_at_once() {
        let held = Arc::new(());
        let (sender, receiver) = channel(2);
        assert!(sender.send(Arc::clone(&held)));
        drop(receiver);
        assert_eq!(Arc::strong_count(&held), 1);
        assert!(!sender.send(Arc::clone(&held)));
        assert_eq!(Arc::strong_count(&held), 1);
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
    fn a_wait_on_a_channel_ends_in_time_and_a_send_fails_once_the_receiver_is_gone() {
        let (sender, receiver) = channel(1);
        let started = uptime();
        assert!(matches!(receiver.receive(Some(SOON)), Err(Nothing::Yet)));
        assert!(elapsed(started) >= SOON);
        assert!(sender.send(1));
        let sending = thread::spawn(move || sender.send(2));
        thread::sleep(SOON);
        drop(receiver);
        assert!(!sending.join().unwrap());
    }
}
