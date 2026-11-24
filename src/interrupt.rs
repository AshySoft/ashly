use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

const SIGINT: i32 = 2;

static STOP: OnceLock<Arc<AtomicBool>> = OnceLock::new();

unsafe extern "C" {
    fn signal(signal: i32, handler: extern "C" fn(i32)) -> usize;
}

extern "C" fn stop(_: i32) {
    if let Some(flag) = STOP.get() {
        flag.store(true, Ordering::Relaxed);
    }
}

pub(crate) fn sets(flag: Arc<AtomicBool>) {
    if STOP.set(flag).is_ok() {
        unsafe { signal(SIGINT, stop) };
    }
}
