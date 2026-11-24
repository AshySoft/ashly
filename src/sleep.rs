use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use crate::builtins::{Number, number};
use crate::error::ErrorKind;
use crate::printer::culprit;
use crate::value::Value;

const STEP: Duration = Duration::from_millis(10);

pub(crate) fn duration(seconds: &Value) -> Result<Duration, ErrorKind> {
    let number = number(seconds).map(Number::float).ok_or_else(|| ErrorKind::NotANumber(culprit(seconds)))?;
    if number < 0.0 {
        return Err(ErrorKind::BelowZero(culprit(seconds)));
    }
    Ok(Duration::try_from_secs_f64(number).unwrap_or(Duration::MAX))
}

pub(crate) fn sleep(duration: Duration, stop: &AtomicBool) {
    let start = Instant::now();
    while let Some(left) = duration.checked_sub(start.elapsed())
        && !left.is_zero()
        && !stop.load(Ordering::Relaxed)
    {
        thread::sleep(left.min(STEP));
    }
}
