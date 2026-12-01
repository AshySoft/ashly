use std::fs::File;
use std::io::Read;

use num_bigint::{BigInt, Sign};

use crate::builtins::natural;
use crate::error::Fault;
use crate::numbers::{MOST_BITS, value};
use crate::printer::culprit;
use crate::value::Value;

const DEVICE: &str = "/dev/urandom";

pub(crate) fn bits(count: &Value, device: &mut Option<File>) -> Result<Value, Fault> {
    let count = natural(count)?;
    if count < 64 {
        let mut word = [0; 8];
        read(device, &mut word[..count.div_ceil(8)])?;
        return Ok(Value::Integer((u64::from_le_bytes(word) & ((1 << count) - 1)).cast_signed()));
    }
    if count as u64 > MOST_BITS {
        return Err(Fault::IntegerTooLarge(culprit("#/os/urandom")));
    }
    let mut bytes = vec![0; count.div_ceil(8)];
    read(device, &mut bytes)?;
    if let Some(last) = bytes.last_mut() {
        *last &= u8::MAX >> ((8 - count % 8) % 8);
    }
    Ok(value(BigInt::from_bytes_le(Sign::Plus, &bytes)))
}

fn read(device: &mut Option<File>, bytes: &mut [u8]) -> Result<(), Fault> {
    if bytes.is_empty() {
        return Ok(());
    }
    let file = match device {
        Some(file) => file,
        None => device.insert(File::open(DEVICE).map_err(|error| Fault::CannotRead(DEVICE.to_owned(), error))?),
    };
    file.read_exact(bytes).map_err(|error| {
        *device = None;
        Fault::CannotRead(DEVICE.to_owned(), error)
    })
}
