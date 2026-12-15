use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use crate::error::Fault;
use crate::numbers::float;
use crate::printer::culprit;
use crate::value::Value;

const STEP: Duration = Duration::from_millis(10);

pub(crate) fn origin() -> Instant {
    static ORIGIN: OnceLock<Instant> = OnceLock::new();
    *ORIGIN.get_or_init(Instant::now)
}

pub(crate) fn clock() -> i64 {
    i64::try_from(origin().elapsed().as_nanos()).unwrap_or(i64::MAX)
}

pub(crate) fn duration(seconds: &Value) -> Result<Duration, Fault> {
    let number = float(seconds)?;
    if number < 0.0 {
        return Err(Fault::BelowZero(culprit(seconds)));
    }
    Ok(Duration::try_from_secs_f64(number).unwrap_or(Duration::MAX))
}

pub(crate) fn sleep(duration: Duration, stop: &AtomicBool) -> Result<(), Fault> {
    let start = Instant::now();
    loop {
        if stop.swap(false, Ordering::Relaxed) {
            return Err(Fault::Stopped);
        }
        let Some(left) = duration.checked_sub(start.elapsed()).filter(|left| !left.is_zero()) else { return Ok(()) };
        thread::sleep(left.min(STEP));
    }
}
