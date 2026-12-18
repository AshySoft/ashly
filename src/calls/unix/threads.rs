use std::ffi::{CStr, c_void};
use std::io;
use std::mem::MaybeUninit;
use std::ptr;
use std::time::Duration;

use rustix::event::PollFlags;
use rustix::fd::OwnedFd;

#[cfg(not(any(target_os = "macos", target_os = "netbsd")))]
pub(in crate::calls) use address::{wait, wake};
#[cfg(any(target_os = "macos", target_os = "netbsd"))]
pub(in crate::calls) use gate::{wait, wake};

use super::{pipe, ready};

pub(in crate::calls) struct Thread(OwnedFd);

struct Attributes(Box<MaybeUninit<libc::pthread_attr_t>>);

impl Attributes {
    fn with_stack(stack: usize) -> io::Result<Self> {
        let mut made = Box::new(MaybeUninit::uninit());
        assert_eq!(unsafe { libc::pthread_attr_init(made.as_mut_ptr()) }, 0, "thread attributes are made");
        let mut made = Self(made);
        let attributes = made.0.as_mut_ptr();
        #[cfg(all(target_os = "linux", target_env = "gnu"))]
        let least = match super::symbol(c"__pthread_get_minstack") {
            found if found.is_null() => libc::PTHREAD_STACK_MIN,
            found => unsafe {
                std::mem::transmute::<*mut c_void, unsafe extern "C" fn(*const libc::pthread_attr_t) -> usize>(found)(
                    attributes,
                )
            },
        };
        #[cfg(target_os = "netbsd")]
        let least = usize::try_from(unsafe { libc::sysconf(libc::_SC_THREAD_STACK_MIN) }).unwrap_or(2048);
        #[cfg(not(any(all(target_os = "linux", target_env = "gnu"), target_os = "netbsd")))]
        let least = libc::PTHREAD_STACK_MIN;
        let stack = stack.max(least);
        if unsafe { libc::pthread_attr_setstacksize(attributes, stack) } != 0 {
            let page = usize::try_from(unsafe { libc::sysconf(libc::_SC_PAGESIZE) }).unwrap_or(1);
            let paged = stack.checked_next_multiple_of(page);
            if paged.is_none_or(|paged| unsafe { libc::pthread_attr_setstacksize(attributes, paged) } != 0) {
                return Err(io::Error::new(io::ErrorKind::InvalidInput, "invalid stack size"));
            }
        }
        Ok(made)
    }
}

impl Drop for Attributes {
    fn drop(&mut self) {
        unsafe { libc::pthread_attr_destroy(self.0.as_mut_ptr()) };
    }
}

impl Thread {
    pub(in crate::calls) fn start(stack: usize, work: Box<dyn FnOnce() + Send>) -> io::Result<Self> {
        let (ended, ending) = pipe()?;
        Self::detached(
            stack,
            Box::new(move || {
                work();
                drop(ending);
            }),
        )?;
        Ok(Self(ended))
    }

    pub(in crate::calls) fn detached(stack: usize, work: Box<dyn FnOnce() + Send>) -> io::Result<()> {
        let attributes = Attributes::with_stack(stack)?;
        let (given, mut made) = (Box::into_raw(Box::new(work)), MaybeUninit::uninit());
        match unsafe { libc::pthread_create(made.as_mut_ptr(), attributes.0.as_ptr(), run, given.cast()) } {
            0 => {
                unsafe { libc::pthread_detach(made.assume_init()) };
                Ok(())
            }
            refused => {
                drop(unsafe { Box::from_raw(given) });
                Err(io::Error::from_raw_os_error(refused))
            }
        }
    }

    pub(in crate::calls) fn ended(&self, within: Duration) -> bool {
        ready(&self.0, PollFlags::IN, within).is_ok_and(|happened| !happened.is_empty())
    }
}

extern "C" fn run(given: *mut c_void) -> *mut c_void {
    let work = unsafe { Box::from_raw(given.cast::<Box<dyn FnOnce() + Send>>()) };
    work();
    ptr::null_mut()
}

pub(in crate::calls) fn name_thread(name: &CStr) {
    #[cfg(target_os = "linux")]
    let _ = rustix::thread::set_name(name);
    #[cfg(target_os = "macos")]
    unsafe {
        libc::pthread_setname_np(name.as_ptr())
    };
    #[cfg(target_os = "freebsd")]
    unsafe {
        libc::pthread_setname_np(libc::pthread_self(), name.as_ptr())
    };
    #[cfg(target_os = "openbsd")]
    unsafe {
        libc::pthread_set_name_np(libc::pthread_self(), name.as_ptr());
    }
    #[cfg(target_os = "netbsd")]
    unsafe {
        libc::pthread_setname_np(libc::pthread_self(), c"%s".as_ptr(), name.as_ptr().cast())
    };
}

pub(in crate::calls) fn yield_now() {
    rustix::thread::sched_yield();
}

#[cfg(not(any(target_os = "macos", target_os = "netbsd")))]
mod address {
    #[cfg(not(target_os = "linux"))]
    use std::ptr;
    use std::sync::atomic::AtomicU32;
    use std::time::Duration;

    #[cfg(target_os = "linux")]
    use rustix::thread::futex::{self, Flags};
    use rustix::time::Timespec;

    pub(in crate::calls) fn wait(address: &AtomicU32, seen: u32, within: Option<Duration>) {
        let within = within.and_then(|within| Timespec::try_from(within).ok());
        waited(address, seen, within.as_ref());
    }

    #[cfg(target_os = "linux")]
    fn waited(address: &AtomicU32, seen: u32, within: Option<&Timespec>) {
        let _ = futex::wait(address, Flags::PRIVATE, seen, within);
    }

    #[cfg(target_os = "freebsd")]
    fn waited(address: &AtomicU32, seen: u32, within: Option<&Timespec>) {
        let within = within.map_or(ptr::null_mut(), |within| ptr::from_ref(within).cast_mut().cast());
        let size = ptr::without_provenance_mut(size_of::<Timespec>());
        unsafe { libc::_umtx_op(address.as_ptr().cast(), libc::UMTX_OP_WAIT_UINT_PRIVATE, seen.into(), size, within) };
    }

    #[cfg(target_os = "openbsd")]
    fn waited(address: &AtomicU32, seen: u32, within: Option<&Timespec>) {
        let within = within.map_or(ptr::null(), |within| ptr::from_ref(within).cast());
        let seen = seen.cast_signed();
        unsafe { libc::futex(address.as_ptr(), libc::FUTEX_WAIT, seen, within, ptr::null_mut()) };
    }

    #[cfg(target_os = "linux")]
    pub(in crate::calls) fn wake(address: &AtomicU32) {
        let _ = futex::wake(address, Flags::PRIVATE, i32::MAX.cast_unsigned());
    }

    #[cfg(target_os = "freebsd")]
    pub(in crate::calls) fn wake(address: &AtomicU32) {
        let (every, none) = (i32::MAX as libc::c_ulong, ptr::null_mut());
        unsafe { libc::_umtx_op(address.as_ptr().cast(), libc::UMTX_OP_WAKE_PRIVATE, every, none, none) };
    }

    #[cfg(target_os = "openbsd")]
    pub(in crate::calls) fn wake(address: &AtomicU32) {
        unsafe { libc::futex(address.as_ptr(), libc::FUTEX_WAKE, i32::MAX, ptr::null(), ptr::null_mut()) };
    }
}

#[cfg(any(target_os = "macos", target_os = "netbsd"))]
mod gate {
    use std::cell::UnsafeCell;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::time::Duration;

    use crate::calls::Once;

    static GATE: Once<Gate> = Once::new();

    struct Gate {
        mutex: UnsafeCell<libc::pthread_mutex_t>,
        woken: UnsafeCell<libc::pthread_cond_t>,
    }

    unsafe impl Send for Gate {}
    unsafe impl Sync for Gate {}

    impl Gate {
        fn new() -> Self {
            let woken = UnsafeCell::new(libc::PTHREAD_COND_INITIALIZER);
            #[cfg(target_os = "netbsd")]
            unsafe {
                let mut attributes = std::mem::MaybeUninit::uninit();
                libc::pthread_condattr_init(attributes.as_mut_ptr());
                libc::pthread_condattr_setclock(attributes.as_mut_ptr(), libc::CLOCK_MONOTONIC);
                libc::pthread_cond_init(woken.get(), attributes.as_ptr());
                libc::pthread_condattr_destroy(attributes.as_mut_ptr());
            }
            Self { mutex: UnsafeCell::new(libc::PTHREAD_MUTEX_INITIALIZER), woken }
        }

        fn locked(&self, work: impl FnOnce()) {
            unsafe { libc::pthread_mutex_lock(self.mutex.get()) };
            work();
            unsafe { libc::pthread_mutex_unlock(self.mutex.get()) };
        }
    }

    fn timed(within: Duration) -> Option<libc::timespec> {
        Some(libc::timespec { tv_sec: within.as_secs().try_into().ok()?, tv_nsec: within.subsec_nanos().into() })
    }

    pub(in crate::calls) fn wait(address: &AtomicU32, seen: u32, within: Option<Duration>) {
        let gate = GATE.get(Gate::new);
        #[cfg(target_os = "netbsd")]
        let within = within.and_then(|within| within.checked_add(crate::calls::uptime()));
        let within = within.and_then(timed);
        gate.locked(|| {
            if address.load(Ordering::Relaxed) != seen {
                return;
            }
            let (woken, mutex) = (gate.woken.get(), gate.mutex.get());
            unsafe {
                match &within {
                    None => libc::pthread_cond_wait(woken, mutex),
                    #[cfg(target_os = "macos")]
                    Some(within) => libc::pthread_cond_timedwait_relative_np(woken, mutex, within),
                    #[cfg(target_os = "netbsd")]
                    Some(until) => libc::pthread_cond_timedwait(woken, mutex, until),
                }
            };
        });
    }

    pub(in crate::calls) fn wake(_: &AtomicU32) {
        let gate = GATE.get(Gate::new);
        gate.locked(|| {
            unsafe { libc::pthread_cond_broadcast(gate.woken.get()) };
        });
    }
}
