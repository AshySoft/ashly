use std::rc::Rc;

use sha2::digest::DynDigest;
use xxhash_rust::{xxh3, xxh32, xxh64};

use crate::error::Fault;
use crate::printer::culprit;
use crate::value::Value;
use crate::vector::{Element, Item, Vector};
use crate::writing::pieces;

pub(crate) enum State {
    Digest(Box<dyn DynDigest>),
    Blake3(Box<blake3::Hasher>),
    Crc32(crc32fast::Hasher),
    Adler32(adler2::Adler32),
    Xxh32(xxh32::Xxh32),
    Xxh64(xxh64::Xxh64),
    Xxh3(Box<xxh3::Xxh3>),
    Xxh128(Box<xxh3::Xxh3>),
}

fn digest(name: &str) -> Option<Box<dyn DynDigest>> {
    Some(match name {
        "md5" => Box::new(md5::Md5::default()),
        "sha1" => Box::new(sha1::Sha1::default()),
        "sha224" => Box::new(sha2::Sha224::default()),
        "sha256" => Box::new(sha2::Sha256::default()),
        "sha384" => Box::new(sha2::Sha384::default()),
        "sha512" => Box::new(sha2::Sha512::default()),
        "sha512-224" => Box::new(sha2::Sha512_224::default()),
        "sha512-256" => Box::new(sha2::Sha512_256::default()),
        "sha3-224" => Box::new(sha3::Sha3_224::default()),
        "sha3-256" => Box::new(sha3::Sha3_256::default()),
        "sha3-384" => Box::new(sha3::Sha3_384::default()),
        "sha3-512" => Box::new(sha3::Sha3_512::default()),
        "blake2s" => Box::new(blake2::Blake2s256::default()),
        "blake2b" => Box::new(blake2::Blake2b512::default()),
        _ => return None,
    })
}

impl State {
    pub(crate) fn named(name: &str) -> Option<Self> {
        if let Some(digest) = digest(name) {
            return Some(Self::Digest(digest));
        }
        Some(match name {
            "blake3" => Self::Blake3(Box::default()),
            "crc32" => Self::Crc32(crc32fast::Hasher::new()),
            "adler32" => Self::Adler32(adler2::Adler32::new()),
            "xxh32" => Self::Xxh32(xxh32::Xxh32::new(0)),
            "xxh64" => Self::Xxh64(xxh64::Xxh64::new(0)),
            "xxh3" => Self::Xxh3(Box::default()),
            "xxh128" => Self::Xxh128(Box::default()),
            _ => return None,
        })
    }

    pub(crate) fn feed(&mut self, chunk: &Value) -> Result<(), Fault> {
        for piece in pieces(chunk)? {
            match self {
                Self::Digest(digest) => digest.update(piece),
                Self::Blake3(hasher) => {
                    hasher.update(piece);
                }
                Self::Crc32(hasher) => hasher.update(piece),
                Self::Adler32(hasher) => hasher.write_slice(piece),
                Self::Xxh32(hasher) => hasher.update(piece),
                Self::Xxh64(hasher) => hasher.update(piece),
                Self::Xxh3(hasher) | Self::Xxh128(hasher) => hasher.update(piece),
            }
        }
        Ok(())
    }

    pub(crate) fn end(&mut self) -> Value {
        match self {
            Self::Digest(digest) => {
                let mut out = vec![0; digest.output_size()];
                digest.finalize_into_reset(&mut out).expect("the buffer is the digest's size");
                bytes(&out)
            }
            Self::Blake3(hasher) => bytes(hasher.finalize().as_bytes()),
            Self::Crc32(hasher) => Value::Integer(i64::from(hasher.clone().finalize())),
            Self::Adler32(hasher) => Value::Integer(i64::from(hasher.checksum())),
            Self::Xxh32(hasher) => Value::Integer(i64::from(hasher.digest())),
            Self::Xxh64(hasher) => Value::Integer(hasher.digest().cast_signed()),
            Self::Xxh3(hasher) => Value::Integer(hasher.digest().cast_signed()),
            Self::Xxh128(hasher) => bytes(&hasher.digest128().to_be_bytes()),
        }
    }
}

fn bytes(bytes: &[u8]) -> Value {
    Value::Vector(Rc::new(Vector::of_bytes(&Item::Number(Element::Uint8), bytes)))
}

pub(crate) fn of(name: &Value) -> Result<State, Fault> {
    match name {
        Value::Keyword(keyword) => State::named(keyword.name()),
        _ => None,
    }
    .ok_or_else(|| Fault::NotA(culprit("a hash's name"), culprit(name)))
}
