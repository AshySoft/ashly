#[cfg(not(any(target_os = "macos", target_os = "netbsd")))]
pub(in crate::calls) use address::{wait, wake};
#[cfg(any(target_os = "macos", target_os = "netbsd"))]
pub(in crate::calls) use gate::{wait, wake};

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
