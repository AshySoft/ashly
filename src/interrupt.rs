use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

const STATUS: u8 = 130;

static STOP: OnceLock<Arc<AtomicBool>> = OnceLock::new();
static ENDS: AtomicBool = AtomicBool::new(false);

fn stop() {
    if let Some(flag) = STOP.get()
        && flag.swap(true, Ordering::Relaxed)
        && ENDS.load(Ordering::Relaxed)
    {
        system::end();
    }
}

#[cfg(unix)]
mod system {
    use libc::{SIG_DFL, SIG_IGN, SIGINT, c_int, raise, sighandler_t, signal};

    extern "C" fn interrupted(_: c_int) {
        super::stop();
    }

    pub(super) fn handle() {
        let handler = interrupted as extern "C" fn(c_int) as sighandler_t;
        if unsafe { signal(SIGINT, handler) } == SIG_IGN {
            unsafe { signal(SIGINT, SIG_IGN) };
        }
    }

    pub(super) fn end() {
        unsafe {
            signal(SIGINT, SIG_DFL);
            raise(SIGINT);
        }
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

    pub(super) fn end() {
        std::process::exit(super::STATUS.into());
    }
}

pub(crate) fn sets(flag: Arc<AtomicBool>) {
    if STOP.set(flag).is_ok() {
        system::handle();
    }
}

pub(crate) fn ends_on_another(flag: Arc<AtomicBool>) {
    ENDS.store(true, Ordering::Relaxed);
    sets(flag);
}

pub(crate) fn ended() -> ExitCode {
    if cfg!(unix) {
        system::end();
    }
    ExitCode::from(STATUS)
}
