use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use crate::budget;
use crate::error::Fault;
use crate::numbers::float;
use crate::printer::culprit;
use crate::value::Value;

const STEP: Duration = Duration::from_millis(10);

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
        budget::waited()?;
        let Some(left) = duration.checked_sub(start.elapsed()).filter(|left| !left.is_zero()) else { return Ok(()) };
        let piece = budget::time_left().map_or(left, |until| left.min(until));
        thread::sleep(piece.min(STEP));
    }
}
