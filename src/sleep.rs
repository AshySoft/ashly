use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crate::calls::{self, elapsed, uptime};
use crate::error::Fault;
use crate::numbers::float;
use crate::printer::culprit;
use crate::value::Value;

const STEP: Duration = Duration::from_millis(10);

pub(crate) fn origin() -> Duration {
    static ORIGIN: OnceLock<Duration> = OnceLock::new();
    *ORIGIN.get_or_init(uptime)
}

pub(crate) fn clock() -> i64 {
    i64::try_from(elapsed(origin()).as_nanos()).unwrap_or(i64::MAX)
}

pub(crate) fn duration(seconds: &Value) -> Result<Duration, Fault> {
    let number = float(seconds)?;
    if number < 0.0 {
        return Err(Fault::BelowZero(culprit(seconds)));
    }
    Ok(Duration::try_from_secs_f64(number).unwrap_or(Duration::MAX))
}

pub(crate) fn sleep(duration: Duration, stop: &AtomicBool) -> Result<(), Fault> {
    let start = uptime();
    loop {
        if stop.swap(false, Ordering::Relaxed) {
            return Err(Fault::Stopped);
        }
        let Some(left) = duration.checked_sub(elapsed(start)).filter(|left| !left.is_zero()) else { return Ok(()) };
        calls::sleep(left.min(STEP));
    }
}
