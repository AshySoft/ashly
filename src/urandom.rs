use num_bigint::{BigInt, Sign};

use crate::builtins::natural;
use crate::calls;
use crate::error::Fault;
use crate::numbers::{MOST_BITS, value};
use crate::printer::culprit;
use crate::value::{Symbol, Value};

const SOURCE: &str = "the system's random source";

pub(crate) fn bits(count: &Value, name: &Symbol) -> Result<Value, Fault> {
    let count = natural(count)?;
    if count < 64 {
        let mut word = [0; 8];
        read(&mut word[..count.div_ceil(8)])?;
        return Ok(Value::Integer((u64::from_le_bytes(word) & ((1 << count) - 1)).cast_signed()));
    }
    if count as u64 > MOST_BITS {
        return Err(Fault::IntegerTooLarge(culprit(name)));
    }
    let mut bytes = vec![0; count.div_ceil(8)];
    read(&mut bytes)?;
    if let Some(last) = bytes.last_mut() {
        *last &= u8::MAX >> ((8 - count % 8) % 8);
    }
    Ok(value(BigInt::from_bytes_le(Sign::Plus, &bytes)))
}

pub(crate) fn read(bytes: &mut [u8]) -> Result<(), Fault> {
    calls::random(bytes, true).map_err(|error| Fault::CannotRead(SOURCE.to_owned(), error))
}
