use aws_lc_rs::aead::{self, Aad, LessSafeKey, Nonce, UnboundKey};
use aws_lc_rs::agreement::{self, PrivateKey, UnparsedPublicKey, X25519};
use aws_lc_rs::error::Unspecified;
use aws_lc_rs::hkdf::{self, KeyType, Prk};
use aws_lc_rs::kem::{Ciphertext, DecapsulationKey, ML_KEM_768};
use aws_lc_rs::signature::{self, VerificationAlgorithm};
use aws_lc_rs::{digest, hmac};

use super::{Tls, trusted};
use crate::builtins::{natural, truth};
use crate::encodings::{bytes, vector};
use crate::error::Fault;
use crate::printer::culprit;
use crate::value::{Symbol, Value};

pub(crate) fn compute(tls: Tls, name: &Symbol, arguments: &[Value]) -> Result<Value, Fault> {
    match (tls, arguments) {
        (Tls::Digest, [hash, data]) => Ok(vector(digest::digest(Hash::of(hash).digest, &bytes(data)?).as_ref())),
        (Tls::Extract, [hash, salt, secret]) => {
            let key = hmac::Key::new(Hash::of(hash).hmac, &bytes(salt)?);
            Ok(vector(hmac::sign(&key, &bytes(secret)?).as_ref()))
        }
        (Tls::Expand, [hash, secret, info, length]) => {
            let mut expanded = vec![0; natural(length)?];
            let secret = Prk::new_less_safe(Hash::of(hash).hkdf, &bytes(secret)?);
            let filled =
                secret.expand(&[&bytes(info)?], Length(expanded.len())).and_then(|okm| okm.fill(&mut expanded));
            filled.expect("a TLS key is far shorter than HKDF's most");
            Ok(vector(&expanded))
        }
        (Tls::Seal | Tls::Open, [cipher, key, nonce, aad, data]) => {
            let cipher = match keyword(cipher) {
                "aes-128-gcm" => &aead::AES_128_GCM,
                "aes-256-gcm" => &aead::AES_256_GCM,
                _ => &aead::CHACHA20_POLY1305,
            };
            let key = UnboundKey::new(cipher, &bytes(key)?).expect("the key is as long as its cipher takes");
            let (key, aad, mut data) = (LessSafeKey::new(key), Aad::from(bytes(aad)?), bytes(data)?);
            let nonce = Nonce::try_assume_unique_for_key(&bytes(nonce)?).expect("a nonce is twelve bytes");
            if let Tls::Open = tls {
                return Ok(made(key.open_in_place(nonce, aad, &mut data).map(|opened| &*opened)));
            }
            let sealed = key.seal_in_place_append_tag(nonce, aad, &mut data);
            sealed.expect("a record is far shorter than a cipher's most");
            Ok(vector(&data))
        }
        (Tls::Share, [private]) => Ok(made(private_key(private)?.compute_public_key())),
        (Tls::Agree, [private, peer]) => {
            let peer = UnparsedPublicKey::new(&X25519, bytes(peer)?);
            Ok(made(agreement::agree(&private_key(private)?, peer, Unspecified, |secret| Ok(secret.to_vec()))))
        }
        (Tls::Encapsulation, []) => {
            let made = DecapsulationKey::generate(&ML_KEM_768)
                .and_then(|key| Ok((key.key_bytes()?, key.encapsulation_key()?.key_bytes()?)));
            let (private, public) = made.expect("a key pair is made from the system's random bytes");
            Ok(Value::listed([vector(private.as_ref()), vector(public.as_ref())]))
        }
        (Tls::Decapsulate, [private, ciphertext]) => {
            let key = DecapsulationKey::new(&ML_KEM_768, &bytes(private)?).expect("the private key is one made here");
            Ok(made(key.decapsulate(Ciphertext::from(&*bytes(ciphertext)?))))
        }
        (Tls::Verify, [scheme, hash, key, message, signed]) => {
            let (algorithm, key) = (verifier(scheme, hash), bytes(key)?);
            let curved = matches!(keyword(scheme), "p256" | "p384" | "p521");
            let pointed = !curved || matches!(key.first(), Some(2..=4));
            let key = signature::UnparsedPublicKey::new(algorithm, key);
            Ok(truth(pointed && key.verify(&bytes(message)?, &bytes(signed)?).is_ok()))
        }
        (Tls::Trusted, []) => Ok(trusted::certificates()),
        _ => Err(Fault::ArgumentCount(culprit(name))),
    }
}

struct Hash {
    digest: &'static digest::Algorithm,
    hmac: hmac::Algorithm,
    hkdf: hkdf::Algorithm,
}

impl Hash {
    fn of(name: &Value) -> Self {
        match keyword(name) {
            "sha256" => Self { digest: &digest::SHA256, hmac: hmac::HMAC_SHA256, hkdf: hkdf::HKDF_SHA256 },
            _ => Self { digest: &digest::SHA384, hmac: hmac::HMAC_SHA384, hkdf: hkdf::HKDF_SHA384 },
        }
    }
}

struct Length(usize);

impl KeyType for Length {
    fn len(&self) -> usize {
        self.0
    }
}

fn keyword(name: &Value) -> &str {
    if let Value::Keyword(name) = name { name.name() } else { "" }
}

fn made<T: AsRef<[u8]>>(made: Result<T, Unspecified>) -> Value {
    made.map_or(Value::False, |made| vector(made.as_ref()))
}

fn private_key(private: &Value) -> Result<PrivateKey, Fault> {
    Ok(PrivateKey::from_private_key(&X25519, &bytes(private)?).expect("a private key is 32 bytes"))
}

fn verifier(scheme: &Value, hash: &Value) -> &'static dyn VerificationAlgorithm {
    match (keyword(scheme), keyword(hash)) {
        ("p256", "sha256") => &signature::ECDSA_P256_SHA256_ASN1,
        ("p256", "sha384") => &signature::ECDSA_P256_SHA384_ASN1,
        ("p256", _) => &signature::ECDSA_P256_SHA512_ASN1,
        ("p384", "sha256") => &signature::ECDSA_P384_SHA256_ASN1,
        ("p384", "sha384") => &signature::ECDSA_P384_SHA384_ASN1,
        ("p384", _) => &signature::ECDSA_P384_SHA512_ASN1,
        ("p521", "sha256") => &signature::ECDSA_P521_SHA256_ASN1,
        ("p521", "sha384") => &signature::ECDSA_P521_SHA384_ASN1,
        ("p521", _) => &signature::ECDSA_P521_SHA512_ASN1,
        ("rsa", "sha256") => &signature::RSA_PKCS1_2048_8192_SHA256,
        ("rsa", "sha384") => &signature::RSA_PKCS1_2048_8192_SHA384,
        ("rsa", _) => &signature::RSA_PKCS1_2048_8192_SHA512,
        ("rsa-pss", "sha256") => &signature::RSA_PSS_2048_8192_SHA256,
        ("rsa-pss", "sha384") => &signature::RSA_PSS_2048_8192_SHA384,
        ("rsa-pss", _) => &signature::RSA_PSS_2048_8192_SHA512,
        _ => &signature::ED25519,
    }
}
