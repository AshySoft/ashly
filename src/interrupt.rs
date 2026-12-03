use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

static STOP: OnceLock<Arc<AtomicBool>> = OnceLock::new();

fn stop() {
    if let Some(flag) = STOP.get() {
        flag.store(true, Ordering::Relaxed);
    }
}

#[cfg(unix)]
mod system {
    const SIGINT: i32 = 2;

    unsafe extern "C" {
        fn signal(signal: i32, handler: extern "C" fn(i32)) -> usize;
    }

    extern "C" fn interrupted(_: i32) {
        super::stop();
    }

    pub(super) fn handle() {
        unsafe { signal(SIGINT, interrupted) };
    }
}

#[cfg(windows)]
mod system {
    const CTRL_C_EVENT: u32 = 0;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetConsoleCtrlHandler(handler: Option<unsafe extern "system" fn(u32) -> i32>, add: i32) -> i32;
    }

    unsafe extern "system" fn interrupted(event: u32) -> i32 {
        if event == CTRL_C_EVENT {
            super::stop();
        }
        i32::from(event == CTRL_C_EVENT)
    }

    pub(super) fn handle() {
        unsafe { SetConsoleCtrlHandler(Some(interrupted), 1) };
    }
}

pub(crate) fn sets(flag: Arc<AtomicBool>) {
    if STOP.set(flag).is_ok() {
        system::handle();
    }
}
