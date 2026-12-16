use crate::error::Fault;
use crate::printer::culprit;
use crate::value::Value;
use crate::vector::{Element, Item, Vector};
use crate::writing::data_of;

const STANDARD: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
const URL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
const DIGITS: &[u8; 16] = b"0123456789abcdef";

fn flag(value: &Value) -> Result<bool, Fault> {
    match value {
        Value::True => Ok(true),
        Value::False => Ok(false),
        other => Err(Fault::NotA(culprit(":boolean"), culprit(other))),
    }
}

pub(crate) fn bytes(data: &Value) -> Result<Vec<u8>, Fault> {
    Ok(data_of(data)?.pieces().concat())
}

pub(crate) fn vector(bytes: &[u8]) -> Value {
    Value::vector(Vector::of_bytes(&Item::Number(Element::Uint8), bytes))
}

pub(crate) fn text(bytes: Vec<u8>) -> Result<Value, Fault> {
    match String::from_utf8(bytes) {
        Ok(text) => Ok(Value::string(text)),
        Err(error) => Err(Fault::NotText(culprit(vector(&error.into_bytes())))),
    }
}

fn place(text: &[u8], at: usize) -> u64 {
    text[..at].iter().filter(|&&byte| byte & 0xc0 != 0x80).count() as u64 + 1
}

pub(crate) fn base64_encode(data: &Value, url: &Value) -> Result<Value, Fault> {
    let url = flag(url)?;
    let alphabet = if url { URL } else { STANDARD };
    let bytes = bytes(data)?;
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for group in bytes.chunks(3) {
        let word = group.iter().enumerate().fold(0u32, |word, (at, &byte)| word | u32::from(byte) << (16 - 8 * at));
        let written = group.len() + 1;
        for at in 0..4 {
            if at < written {
                out.push(char::from(alphabet[(word >> (18 - 6 * at) & 63) as usize]));
            } else if !url {
                out.push('=');
            }
        }
    }
    Ok(Value::string(out))
}

pub(crate) fn base64_decode(text: &Value, url: &Value, loose: &Value) -> Result<Value, Fault> {
    let alphabet = if flag(url)? { URL } else { STANDARD };
    let loose = flag(loose)?;
    let mut text = bytes(text)?;
    if loose {
        text.retain(|byte| !matches!(byte, b'\t'..=b'\r' | b' '));
    }
    let bad = |at: usize| Fault::NotBase64(place(&text, at));
    let padding = text.iter().rev().take_while(|&&byte| byte == b'=').count();
    let body = text.len() - padding;
    let mut out = Vec::with_capacity(body / 4 * 3 + 2);
    let mut word = 0u32;
    for (at, &byte) in text[..body].iter().enumerate() {
        let digit = alphabet.iter().position(|&letter| letter == byte).ok_or_else(|| bad(at))?;
        word = word << 6 | digit as u32;
        if at % 4 == 3 {
            out.extend_from_slice(&word.to_be_bytes()[1..]);
            word = 0;
        }
    }
    if body % 4 == 1 {
        return Err(bad(body - 1));
    }
    if padding > 0 && padding != (4 - body % 4) % 4 {
        return Err(bad(body));
    }
    let left = body % 4;
    if left > 0 {
        let spare = 6 * left - 8 * (left - 1);
        if !loose && word & ((1 << spare) - 1) != 0 {
            return Err(bad(body - 1));
        }
        let word = word >> spare;
        out.extend_from_slice(&word.to_be_bytes()[4 - (left - 1)..]);
    }
    Ok(vector(&out))
}

pub(crate) fn hex_encode(data: &Value) -> Result<Value, Fault> {
    let bytes = bytes(data)?;
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(char::from(DIGITS[usize::from(byte >> 4)]));
        out.push(char::from(DIGITS[usize::from(byte & 15)]));
    }
    Ok(Value::string(out))
}

pub(crate) fn hex_decode(text: &Value) -> Result<Value, Fault> {
    let text = bytes(text)?;
    let digit = |at: usize| {
        char::from(text[at]).to_digit(16).map(|digit| digit as u8).ok_or_else(|| Fault::NotHex(place(&text, at)))
    };
    let mut out = Vec::with_capacity(text.len() / 2);
    for at in (0..text.len()).step_by(2) {
        let high = digit(at)?;
        if at + 1 == text.len() {
            return Err(Fault::NotHex(place(&text, at)));
        }
        out.push(high << 4 | digit(at + 1)?);
    }
    Ok(vector(&out))
}
