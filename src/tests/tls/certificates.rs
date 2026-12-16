use std::collections::BTreeSet;
use std::num::NonZero;
use std::sync::OnceLock;
use std::thread;

use aws_lc_rs::encoding::{AsDer, Pkcs8V1Der};
use aws_lc_rs::rand::SystemRandom;
use aws_lc_rs::rsa::KeySize;
use aws_lc_rs::signature::{
    self, ECDSA_P256_SHA256_ASN1_SIGNING, ECDSA_P384_SHA384_ASN1_SIGNING, ECDSA_P521_SHA256_ASN1_SIGNING,
    ECDSA_P521_SHA512_ASN1_SIGNING, EcdsaKeyPair, EcdsaSigningAlgorithm, Ed25519KeyPair, KeyPair, RsaKeyPair,
};
use rustls::pki_types::{CertificateDer, DnsName, ServerName, SignatureVerificationAlgorithm, TrustAnchor, UnixTime};
use webpki::{EndEntityCert, Error, KeyUsage, anchor_from_trusted_cert};

use super::{Door, decoded, hex, listed};
use crate::hash::mix;
use crate::tests::unhex;

const NOW: u64 = 1_750_000_000;
const SEQUENCE: u8 = 0x30;
const PAST: (u8, &str) = (23, "200101000000Z");
const FUTURE: (u8, &str) = (24, "20991231235959Z");
const COMMON_NAME: &[u8] = &[0x55, 0x04, 0x03];
const ECDSA_SHA256: &str = "06082a8648ce3d040302";
const ECDSA_SHA384: &str = "06082a8648ce3d040303";
const ECDSA_SHA512: &str = "06082a8648ce3d040304";
const ED25519: &str = "06032b6570";
const RSA_SHA256: &str = "06092a864886f70d01010b0500";
const RSA_SHA256_BARE: &str = "06092a864886f70d01010b";
const RSA_SHA384: &str = "06092a864886f70d01010c0500";
const RSA_SHA512: &str = "06092a864886f70d01010d0500";
const PSS_SHA256: &str = "06092a864886f70d01010a3034a00f300d06096086480165030402010500a11c301a06092a864886f70d010108300d06096086480165030402010500a203020120";
const PSS_SHA384: &str = "06092a864886f70d01010a3034a00f300d06096086480165030402020500a11c301a06092a864886f70d010108300d06096086480165030402020500a203020130";
const PSS_SHA512: &str = "06092a864886f70d01010a3034a00f300d06096086480165030402030500a11c301a06092a864886f70d010108300d06096086480165030402030500a203020140";
const SHA1_RSA: &str = "06092a864886f70d0101050500";
const EC: &str = "06072a8648ce3d0201";

pub(super) enum Key {
    Ecdsa(Vec<(&'static str, EcdsaKeyPair)>),
    Ed25519(Ed25519KeyPair),
    Rsa(RsaKeyPair),
}

pub(super) struct Dice(pub(super) u64);

pub(super) fn tagged(tag: u8, data: &[u8]) -> Vec<u8> {
    let mut written = vec![tag];
    match data.len() {
        short @ 0..=127 => written.push(u8::try_from(short).unwrap()),
        middle @ 128..=255 => written.extend([0x81, u8::try_from(middle).unwrap()]),
        long => {
            written.push(0x82);
            written.extend(u16::try_from(long).unwrap().to_be_bytes());
        }
    }
    written.extend(data);
    written
}

impl Key {
    fn ecdsa(made: &'static EcdsaSigningAlgorithm) -> Self {
        let pkcs8 = EcdsaKeyPair::generate_pkcs8(made, &SystemRandom::new()).unwrap();
        let algorithms: &[(&str, &'static EcdsaSigningAlgorithm)] = match made {
            made if *made == ECDSA_P256_SHA256_ASN1_SIGNING => &[(ECDSA_SHA256, &ECDSA_P256_SHA256_ASN1_SIGNING)],
            made if *made == ECDSA_P384_SHA384_ASN1_SIGNING => &[(ECDSA_SHA384, &ECDSA_P384_SHA384_ASN1_SIGNING)],
            _ => &[(ECDSA_SHA512, &ECDSA_P521_SHA512_ASN1_SIGNING), (ECDSA_SHA256, &ECDSA_P521_SHA256_ASN1_SIGNING)],
        };
        let pairs = algorithms.iter();
        Self::Ecdsa(pairs.map(|&(id, how)| (id, EcdsaKeyPair::from_pkcs8(how, pkcs8.as_ref()).unwrap())).collect())
    }

    pub(super) fn p256() -> Self {
        Self::ecdsa(&ECDSA_P256_SHA256_ASN1_SIGNING)
    }

    pub(super) fn p384() -> Self {
        Self::ecdsa(&ECDSA_P384_SHA384_ASN1_SIGNING)
    }

    pub(super) fn p521() -> Self {
        Self::ecdsa(&ECDSA_P521_SHA512_ASN1_SIGNING)
    }

    pub(super) fn ed25519() -> Self {
        Self::Ed25519(Ed25519KeyPair::generate().unwrap())
    }

    pub(super) fn rsa() -> Self {
        Self::Rsa(RsaKeyPair::generate(KeySize::Rsa2048).unwrap())
    }

    pub(super) fn pkcs8(&self) -> Vec<u8> {
        match self {
            Self::Ecdsa(pairs) => pairs[0].1.to_pkcs8v1().unwrap().as_ref().to_vec(),
            Self::Ed25519(pair) => pair.to_pkcs8v1().unwrap().as_ref().to_vec(),
            Self::Rsa(pair) => {
                let written: Pkcs8V1Der<'static> = pair.as_der().unwrap();
                written.as_ref().to_vec()
            }
        }
    }

    fn spki(&self) -> Vec<u8> {
        let (id, public) = match self {
            Self::Ecdsa(pairs) => {
                let public = pairs[0].1.public_key().as_ref();
                let curve = match public.len() {
                    65 => "06082a8648ce3d030107",
                    97 => "06052b81040022",
                    _ => "06052b81040023",
                };
                (format!("{EC}{curve}"), public)
            }
            Self::Ed25519(pair) => (ED25519.to_owned(), pair.public_key().as_ref()),
            Self::Rsa(pair) => ("06092a864886f70d0101010500".to_owned(), pair.public_key().as_ref()),
        };
        [tagged(SEQUENCE, &unhex(&id)), tagged(3, &[&[0], public].concat())].concat()
    }

    fn algorithms(&self) -> Vec<&'static str> {
        match self {
            Self::Ecdsa(pairs) => pairs.iter().map(|&(id, _)| id).collect(),
            Self::Ed25519(_) => vec![ED25519],
            Self::Rsa(_) => {
                vec![RSA_SHA256, RSA_SHA256_BARE, RSA_SHA384, RSA_SHA512, PSS_SHA256, PSS_SHA384, PSS_SHA512]
            }
        }
    }

    fn sign(&self, algorithm: &str, data: &[u8]) -> Vec<u8> {
        match self {
            Self::Ecdsa(pairs) => {
                let pair = &pairs.iter().find(|&&(id, _)| id == algorithm).unwrap_or(&pairs[0]).1;
                pair.sign(&SystemRandom::new(), data).unwrap().as_ref().to_vec()
            }
            Self::Ed25519(pair) => pair.sign(data).as_ref().to_vec(),
            Self::Rsa(pair) => {
                let padding: &'static dyn signature::RsaEncoding = match algorithm {
                    RSA_SHA384 => &signature::RSA_PKCS1_SHA384,
                    RSA_SHA512 => &signature::RSA_PKCS1_SHA512,
                    PSS_SHA256 => &signature::RSA_PSS_SHA256,
                    PSS_SHA384 => &signature::RSA_PSS_SHA384,
                    PSS_SHA512 => &signature::RSA_PSS_SHA512,
                    _ => &signature::RSA_PKCS1_SHA256,
                };
                let mut signed = vec![0; pair.public_modulus_len()];
                pair.sign(padding, &SystemRandom::new(), data, &mut signed).unwrap();
                signed
            }
        }
    }
}

impl Dice {
    pub(super) fn below(&mut self, most: usize) -> usize {
        let rolled = mix(0, self.0);
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        usize::try_from(rolled % most as u64).unwrap()
    }

    fn once_in(&mut self, turns: usize) -> bool {
        self.below(turns) == 0
    }

    pub(super) fn pick<'a, T>(&mut self, from: &'a [T]) -> &'a T {
        &from[self.below(from.len())]
    }

    pub(super) fn spoil(&mut self, data: &mut Vec<u8>) {
        let at = self.below(data.len());
        match self.below(4) {
            0 => data.truncate(at),
            1 => data.insert(at, 0),
            2 => data[at] ^= 1 << self.below(8),
            _ => data[at] = u8::try_from(self.below(256)).unwrap(),
        }
    }
}

#[derive(Clone)]
pub(super) struct Certificate {
    pub(super) issuer: &'static str,
    pub(super) subject: &'static str,
    pub(super) validity: Vec<u8>,
    pub(super) extensions: Vec<Vec<u8>>,
    version: Option<u8>,
    named: Option<&'static str>,
    trailing: bool,
}

pub(super) fn name_of(common: &str) -> Vec<u8> {
    let named = [tagged(6, COMMON_NAME), tagged(12, common.as_bytes())].concat();
    tagged(0x31, &tagged(SEQUENCE, &named))
}

pub(super) fn past() -> Vec<u8> {
    dates(PAST, (23, "240229120000Z"))
}

fn purpose(last: u8) -> Vec<u8> {
    tagged(6, &[0x2B, 6, 1, 5, 5, 7, 3, last])
}

pub(super) fn for_clients() -> Vec<u8> {
    of_certificates(37, &tagged(SEQUENCE, &purpose(2)))
}

fn name(common: &str) -> Vec<u8> {
    tagged(SEQUENCE, &name_of(common))
}

fn dates(from: (u8, &str), to: (u8, &str)) -> Vec<u8> {
    tagged(SEQUENCE, &[tagged(from.0, from.1.as_bytes()), tagged(to.0, to.1.as_bytes())].concat())
}

fn extension(id: &[u8], critical: Option<u8>, data: &[u8]) -> Vec<u8> {
    let critical = critical.map(|flag| tagged(1, &[flag])).unwrap_or_default();
    tagged(SEQUENCE, &[tagged(6, id), critical, tagged(4, data)].concat())
}

fn of_certificates(last: u8, data: &[u8]) -> Vec<u8> {
    extension(&[0x55, 0x1D, last], Some(0xFF), data)
}

pub(super) fn names(names: &[(u8, &[u8])]) -> Vec<u8> {
    of_certificates(17, &tagged(SEQUENCE, &names.iter().flat_map(|(tag, data)| tagged(*tag, data)).collect::<Vec<_>>()))
}

fn limits(permitted: &[(u8, &[u8])], excluded: &[(u8, &[u8])]) -> Vec<u8> {
    let listed = |tag, limits: &[(u8, &[u8])]| {
        let each: Vec<u8> = limits.iter().flat_map(|(tag, data)| tagged(SEQUENCE, &tagged(*tag, data))).collect();
        if each.is_empty() { each } else { tagged(tag, &each) }
    };
    of_certificates(30, &tagged(SEQUENCE, &[listed(0xA0, permitted), listed(0xA1, excluded)].concat()))
}

fn authority(most: Option<u8>) -> Vec<u8> {
    let most = most.map(|most| tagged(2, &[most])).unwrap_or_default();
    of_certificates(19, &tagged(SEQUENCE, &[tagged(1, &[0xFF]), most].concat()))
}

impl Certificate {
    pub(super) fn issued(issuer: &'static str, subject: &'static str, extensions: Vec<Vec<u8>>) -> Self {
        let validity = dates(PAST, FUTURE);
        Self { issuer, subject, validity, extensions, version: Some(2), named: None, trailing: false }
    }

    pub(super) fn authority(issuer: &'static str, subject: &'static str) -> Self {
        Self::issued(issuer, subject, vec![authority(None)])
    }

    pub(super) fn root(name: &'static str, key: &Key) -> Vec<u8> {
        Self::authority(name, name).signed(key, key)
    }

    fn server(issuer: &'static str) -> Self {
        Self::issued(issuer, "server", vec![names(&NAMES[..1])])
    }

    fn body(&self, spki: &[u8], algorithm: &str) -> Vec<u8> {
        let version = self.version.map(|version| tagged(0xA0, &tagged(2, &[version]))).unwrap_or_default();
        let extensions = if self.extensions.is_empty() {
            Vec::new()
        } else {
            tagged(0xA3, &tagged(SEQUENCE, &self.extensions.concat()))
        };
        let trailing: &[u8] = if self.trailing { &[5, 0] } else { &[] };
        [
            version,
            tagged(2, &[7]),
            tagged(SEQUENCE, &unhex(self.named.unwrap_or(algorithm))),
            name(self.issuer),
            self.validity.clone(),
            name(self.subject),
            tagged(SEQUENCE, spki),
            extensions,
            trailing.to_vec(),
        ]
        .concat()
    }

    pub(super) fn signed(&self, key: &Key, signer: &Key) -> Vec<u8> {
        let algorithm = signer.algorithms()[0];
        wrapped(&self.body(&key.spki(), algorithm), algorithm, signer, 0)
    }
}

fn wrapped(body: &[u8], algorithm: &str, signer: &Key, unused: u8) -> Vec<u8> {
    let body = tagged(SEQUENCE, body);
    let signature = [&[unused][..], &signer.sign(algorithm, &body)].concat();
    tagged(SEQUENCE, &[body, tagged(SEQUENCE, &unhex(algorithm)), tagged(3, &signature)].concat())
}

pub(super) struct Case {
    pub(super) roots: Vec<Vec<u8>>,
    pub(super) chain: Vec<Vec<u8>>,
    pub(super) host: &'static str,
}

impl Case {
    fn of(root: &Certificate, issuer: &Certificate, leaf: &Certificate, host: &'static str) -> Self {
        let keys = keys();
        let chain = vec![leaf.signed(&keys[0], &keys[2]), issuer.signed(&keys[2], &keys[1])];
        Self { roots: vec![root.signed(&keys[1], &keys[1])], chain, host }
    }
}

fn keys() -> &'static [Key] {
    static KEYS: OnceLock<Vec<Key>> = OnceLock::new();
    KEYS.get_or_init(|| {
        vec![
            Key::p256(),
            Key::p256(),
            Key::p256(),
            Key::p384(),
            Key::p521(),
            Key::ed25519(),
            Key::ed25519(),
            Key::rsa(),
        ]
    })
}

const HOSTS: [&str; 8] = [
    "www.example.com",
    "www.example.com",
    "example.com",
    "foo.bar.example.com",
    "WWW.Example.com.",
    "192.0.2.1",
    "2001:db8::1",
    "other.test",
];
const NAMES: [(u8, &[u8]); 21] = [
    (0x82, b"www.example.com"),
    (0x82, b"www.example.com"),
    (0x82, b"example.com"),
    (0x82, b"*.example.com"),
    (0x82, b"*.Example.COM"),
    (0x82, b"foo.bar.example.com"),
    (0x82, b"*.com"),
    (0x82, b"myexample.com"),
    (0x82, b"*.example.com."),
    (0x82, b"-bad.example.com"),
    (0x82, b"www.example.com."),
    (0x82, b""),
    (0x82, b"192.0.2.1"),
    (0x82, b"w\xFFw.example.com"),
    (0x87, &[192, 0, 2, 1]),
    (0x87, &[0x20, 1, 0xD, 0xB8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1]),
    (0x87, &[192, 0, 2]),
    (0x86, b"https://example.com/"),
    (0x81, b"mike@example.com"),
    (0xA4, &[0x30, 0]),
    (0x89, b"?"),
];
const LIMITS: [(u8, &[u8]); 22] = [
    (0x82, b"example.com"),
    (0x82, b"example.com"),
    (0x82, b".example.com"),
    (0x82, b"www.example.com"),
    (0x82, b"a.www.example.com"),
    (0x82, b".www.example.com"),
    (0x82, b"com"),
    (0x82, b""),
    (0x82, b"."),
    (0x82, b"other.test"),
    (0x82, b"*.example.com"),
    (0x82, b"bad-.example.com"),
    (0x87, &[192, 0, 2, 0, 255, 255, 255, 0]),
    (0x87, &[192, 0, 2, 0, 255, 0, 255, 0]),
    (0x87, &[10, 0, 0, 0, 255, 0, 0, 0]),
    (0x87, &[192, 0, 2, 0, 255]),
    (
        0x87,
        &[
            0x20, 1, 0xD, 0xB8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 255, 255, 255, 255, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
            0, 0,
        ],
    ),
    (0x86, b"example.com"),
    (0x81, b"example.com"),
    (0xA4, &[0x30, 0]),
    (0xA0, b"?"),
    (0x8A, b"?"),
];

impl Dice {
    fn validity(&mut self) -> Vec<u8> {
        let odd = [
            past(),
            dates((24, "20500101000000Z"), FUTURE),
            dates(FUTURE, PAST),
            dates((24, "20250615150640Z"), (24, "20250615150640Z")),
            dates((24, "20250615150641Z"), FUTURE),
            dates(PAST, (24, "20250615150639Z")),
            dates((23, "500101000000Z"), FUTURE),
            dates((24, "19691231235959Z"), FUTURE),
            dates((23, "700101000000Z"), FUTURE),
            dates(PAST, (24, "21000229000000Z")),
            dates(PAST, (24, "20991331000000Z")),
            dates(PAST, (24, "20991231240000Z")),
            dates(PAST, (24, "2099123123595Z")),
            dates(PAST, (24, "20991231235959+")),
            dates(PAST, (24, "20991231235959ZZ")),
            dates(PAST, (22, "20991231235959Z")),
            tagged(SEQUENCE, &tagged(23, b"200101000000Z")),
        ];
        self.pick(&odd).clone()
    }

    fn several(&mut self, from: &[(u8, &'static [u8])]) -> Vec<(u8, &'static [u8])> {
        let count = 1 + self.below(3);
        (0..count).map(|_| *self.pick(from)).collect()
    }

    fn purposes(&mut self) -> Vec<u8> {
        let lists = [
            purpose(1),
            purpose(1),
            [purpose(2), purpose(1)].concat(),
            purpose(2),
            tagged(6, &[0x55, 0x1D, 0x25, 0]),
            Vec::new(),
            [purpose(1), vec![5, 0]].concat(),
            [vec![5, 0], purpose(1)].concat(),
        ];
        of_certificates(37, &tagged(SEQUENCE, self.pick(&lists)))
    }

    fn limits(&mut self, from: &[(u8, &'static [u8])]) -> Vec<u8> {
        let permitted = if self.once_in(3) { Vec::new() } else { self.several(from) };
        let excluded = if self.once_in(2) { Vec::new() } else { self.several(from) };
        limits(&permitted, &excluded)
    }

    fn limit(&mut self, turns: usize, certificate: &mut Certificate) {
        if self.once_in(turns) {
            certificate.extensions.push(self.limits(&LIMITS));
        }
    }

    fn odd_extension(&mut self) -> Vec<u8> {
        let odd = [
            of_certificates(15, &[3, 2, 1, 6]),
            of_certificates(15, &[5, 0]),
            of_certificates(31, &tagged(SEQUENCE, &[])),
            of_certificates(31, &[5, 0]),
            of_certificates(35, &[5, 0]),
            extension(&[0x55, 0x1D, 35], None, &[5, 0]),
            extension(&[0x55, 0x1D, 35], Some(0), &[5, 0]),
            extension(&[0x55, 0x1D, 35], Some(1), &[5, 0]),
            extension(&[0x2B, 6, 1], Some(0xFF), &[]),
            extension(&[0x2B, 6, 1], None, &[]),
            extension(&[0x2B, 6, 1, 4, 1, 0xD6, 0x79, 2, 4, 2], None, &tagged(4, &[0])),
            extension(&[0x2B, 6, 1, 4, 1, 0xD6, 0x79, 2, 4, 2], None, &tagged(5, &[0])),
            of_certificates(19, &tagged(SEQUENCE, &[])),
            of_certificates(19, &[SEQUENCE, 0x81, 0]),
            of_certificates(19, &[SEQUENCE, 0x82, 0, 0]),
            of_certificates(19, &[SEQUENCE, 0x83, 0, 0, 0]),
            authority(None),
            of_certificates(19, &tagged(SEQUENCE, &[tagged(1, &[0xFF]), tagged(2, &[0, 0x80])].concat())),
            of_certificates(19, &tagged(SEQUENCE, &[tagged(1, &[0xFF]), tagged(2, &[0, 1])].concat())),
            of_certificates(19, &tagged(SEQUENCE, &[tagged(1, &[0xFF]), tagged(2, &[1]), vec![5, 0]].concat())),
            of_certificates(17, &[tagged(SEQUENCE, &[]), vec![5, 0]].concat()),
            vec![5, 0],
        ];
        self.pick(&odd).clone()
    }

    fn altered(&mut self, certificate: &mut Certificate) {
        if self.once_in(8) {
            certificate.validity = self.validity();
        }
        if self.once_in(6) {
            certificate.extensions.push(self.purposes());
        }
        if self.once_in(12) {
            certificate.extensions.push(self.odd_extension());
        }
        if self.once_in(30) {
            certificate.extensions.clear();
        }
        if self.once_in(30) {
            certificate.version = *self.pick(&[None, Some(0), Some(1), Some(3)]);
        }
        if self.once_in(40) {
            certificate.named = Some(RSA_SHA512);
        }
        if self.once_in(40) {
            certificate.trailing = true;
        }
    }

    fn issue(&mut self, certificate: &Certificate, key: &Key, signer: &Key) -> Vec<u8> {
        let algorithm = if self.once_in(30) {
            *self.pick(&[ECDSA_SHA256, ECDSA_SHA384, ED25519, SHA1_RSA, RSA_SHA256])
        } else {
            *self.pick(&signer.algorithms())
        };
        let mut body = certificate.body(&key.spki(), algorithm);
        if self.once_in(25) {
            self.spoil(&mut body);
        }
        let mut issued = wrapped(&body, algorithm, signer, u8::from(self.once_in(40)));
        if self.once_in(40) {
            self.spoil(&mut issued);
        }
        issued
    }

    pub(super) fn case(&mut self) -> Case {
        const SUBJECTS: [&str; 4] = ["One", "Two", "Three", "Four"];
        let keys = keys();
        let deep = self.below(4);
        let (root, mut signer) = (self.pick(&SUBJECTS), self.pick(keys));
        let mut certificate = Certificate::authority(root, root);
        self.altered(&mut certificate);
        self.limit(5, &mut certificate);
        if self.once_in(12) {
            (certificate.version, certificate.extensions) = (None, Vec::new());
        }
        let mut roots = vec![self.issue(&certificate, signer, signer)];
        let (mut issuer, mut issuers) = (root, Vec::new());
        for left in (0..deep).rev() {
            let (subject, key) = (self.pick(&SUBJECTS), self.pick(keys));
            let mut certificate = Certificate::authority(issuer, subject);
            if self.once_in(4) {
                certificate.extensions = vec![authority(Some(u8::try_from(self.below(left + 2)).unwrap()))];
            }
            self.limit(5, &mut certificate);
            self.altered(&mut certificate);
            let with = if self.once_in(20) { self.pick(keys) } else { signer };
            issuers.insert(0, self.issue(&certificate, key, with));
            (issuer, signer) = (subject, key);
        }
        let mut leaf = Certificate::issued(issuer, "server", vec![names(&self.several(&NAMES))]);
        if self.once_in(3) {
            leaf = Certificate::server(issuer);
        }
        self.altered(&mut leaf);
        if self.once_in(20) {
            leaf.extensions.push(authority(None));
        }
        let key = self.pick(keys);
        let leaf = self.issue(&leaf, key, signer);
        for _ in 0..self.below(3) {
            let (issuer, subject) = (self.pick(&SUBJECTS), self.pick(&SUBJECTS));
            let (key, signer) = (self.pick(keys), self.pick(keys));
            let extra = self.issue(&Certificate::authority(issuer, subject), key, signer);
            let at = self.below(issuers.len() + 1);
            if self.once_in(3) { roots.push(extra) } else { issuers.insert(at, extra) }
        }
        if self.once_in(20) {
            roots.remove(0);
        }
        Case { roots, chain: [vec![leaf], issuers].concat(), host: self.pick(&HOSTS) }
    }

    fn limited(&mut self) -> Case {
        let tag = *self.pick(&[0x82, 0x82, 0x87, 0x86, 0x81, 0xA4]);
        let alike = |from: &[(u8, &'static [u8])]| from.iter().copied().filter(|one| one.0 == tag).collect::<Vec<_>>();
        let (held, limits) = (alike(&NAMES), alike(&LIMITS));
        let mut root = Certificate::authority("One", "One");
        let mut issuer = Certificate::authority("One", "Two");
        self.limit(3, &mut root);
        issuer.extensions.push(self.limits(&limits));
        let named = [self.several(&held), self.several(&NAMES)].concat();
        let leaf = Certificate::issued("Two", "server", vec![names(&named[..named.len() - self.below(2)])]);
        Case::of(&root, &issuer, &leaf, self.pick(&HOSTS))
    }
}

fn fault(error: &Error) -> &'static str {
    match error {
        Error::BadDer => "bad-der",
        Error::BadDerTime => "bad-time",
        Error::CaUsedAsEndEntity => "authority-as-server",
        Error::CertDistrusted => "distrusted",
        Error::CertExpired { .. } => "expired",
        Error::CertNotValidForName(_) => "wrong-name",
        Error::CertNotValidYet { .. } => "not-valid-yet",
        Error::EmptyEkuExtension => "no-purposes",
        Error::EndEntityUsedAsCa => "server-as-authority",
        Error::ExtensionValueInvalid => "repeated-extension",
        Error::InvalidCertValidity => "backward-dates",
        Error::InvalidNetworkMaskConstraint => "bad-mask",
        Error::InvalidSignatureForPublicKey => "bad-signature",
        Error::MalformedDnsIdentifier => "malformed-name",
        Error::MalformedNameConstraint => "malformed-limit",
        Error::MaximumPathDepthExceeded => "chain-too-long",
        Error::MaximumSignatureChecksExceeded => "too-many-signatures",
        Error::NameConstraintViolation => "name-not-allowed",
        Error::PathLenConstraintViolated => "too-many-issuers",
        Error::RequiredEkuNotFoundContext(_) => "wrong-purpose",
        Error::SignatureAlgorithmMismatch => "algorithm-mismatch",
        Error::TrailingData(_) => "trailing-data",
        Error::UnknownIssuer => "unknown-issuer",
        Error::UnsupportedCertVersion => "unsupported-version",
        Error::UnsupportedCriticalExtension => "unknown-critical",
        Error::UnsupportedSignatureAlgorithmContext(_) => "unsupported-signature",
        Error::UnsupportedSignatureAlgorithmForPublicKeyContext(_) => "unsupported-key",
        other => panic!("no name for {other:?}"),
    }
}

fn verdict(case: &Case) -> Result<(), Error> {
    const ML_DSA: &[u8] = &[6, 9, 0x60, 0x86, 0x48, 1, 0x65, 3, 4, 3];
    let algorithms = rustls::crypto::aws_lc_rs::default_provider().signature_verification_algorithms.all;
    let algorithms: Vec<&dyn SignatureVerificationAlgorithm> = algorithms
        .iter()
        .copied()
        .filter(|algorithm| !algorithm.signature_alg_id().as_ref().starts_with(ML_DSA))
        .collect();
    let roots: Vec<CertificateDer<'_>> = case.roots.iter().map(|root| CertificateDer::from(root.as_slice())).collect();
    let anchors: Vec<TrustAnchor<'_>> = roots.iter().filter_map(|root| anchor_from_trusted_cert(root).ok()).collect();
    let chain: Vec<CertificateDer<'_>> = case.chain.iter().map(|one| CertificateDer::from(one.as_slice())).collect();
    let server = EndEntityCert::try_from(&chain[0])?;
    let now = UnixTime::since_unix_epoch(std::time::Duration::from_secs(NOW));
    server.verify_for_usage(&algorithms, &anchors, &chain[1..], now, KeyUsage::server_auth(), None, None)?;
    server.verify_is_valid_for_subject_name(&ServerName::try_from(case.host).unwrap())
}

impl Door {
    fn verdict(&mut self, case: &Case) -> String {
        let host = case.host.parse::<std::net::IpAddr>().map_or_else(
            |_| format!("(host-name \"{}\")", case.host),
            |address| match address {
                std::net::IpAddr::V4(address) => decoded(&address.octets()),
                std::net::IpAddr::V6(address) => decoded(&address.octets()),
            },
        );
        self.inside(&format!(
            "(fault-of (fn () (vouched {} {host} (rooted {}) {NOW})))",
            listed(&case.chain),
            listed(&case.roots)
        ))
    }

    fn agrees(&mut self, case: &Case, named: &str) -> &'static str {
        let wanted = verdict(case).as_ref().map_or_else(fault, |()| "trusted");
        let shown = self.verdict(case);
        let shown = if shown == "false" { "trusted" } else { shown.trim_start_matches(':') };
        let written = |certificates: &[Vec<u8>]| certificates.iter().map(|one| hex(one)).collect::<Vec<_>>().join("\n");
        assert_eq!(
            shown,
            wanted,
            "{named}, {}\nchain:\n{}\nroots:\n{}",
            case.host,
            written(&case.chain),
            written(&case.roots)
        );
        wanted
    }
}

const CASES: u64 = 600;

pub(super) fn first_seed() -> u64 {
    std::env::var("ASHLY_TEST_SEED").map_or(0, |seed| seed.parse().unwrap())
}

#[test]
fn a_chain_is_trusted_or_refused_for_the_fault_rustls_webpki_names() {
    let first = first_seed();
    let threads = thread::available_parallelism().map_or(1, NonZero::get);
    let judged = |from: u64| {
        let mut door = Door::new(&[]);
        let mut seen = BTreeSet::new();
        for seed in (from..first + CASES).step_by(threads) {
            seen.insert(door.agrees(&Dice(seed).case(), &format!("seed {seed}")));
            seen.insert(door.agrees(&Dice(seed).limited(), &format!("limited seed {seed}")));
        }
        seen
    };
    let seen: BTreeSet<&str> = thread::scope(|scope| {
        let judging: Vec<_> = (first..).take(threads).map(|from| scope.spawn(move || judged(from))).collect();
        judging.into_iter().flat_map(|one| one.join().unwrap()).collect()
    });
    assert!(seen.len() > 22, "{seen:?}");
}

#[test]
fn the_first_of_two_equal_faults_is_named_and_a_distrusted_authority_or_a_key_inside_a_key_is_refused() {
    const DISTRUSTED: &str = "301006072a8648ce3d020106052b81040022036200043a7a7862c8c44d324ddd69033a6782c0efeefe4055e68a123fa0371ba3bd9194514ee172a433e3630f02bd188037d9e5149f9b77db94a281df987b2fea888b74bdfe8fda4c1099ee6ca19566fe3ef0e5f6b09a556ccc8ba50561df1b2a441d01";
    let mut door = Door::new(&[]);
    let keys = keys();
    let root = Certificate::root("One", &keys[1]);
    let leaf = Certificate::server("Two").signed(&keys[0], &keys[2]);
    let dated = |validity| Certificate { validity, ..Certificate::authority("One", "Two") }.signed(&keys[2], &keys[1]);
    let (old, early) = (dated(past()), dated(dates((24, "20500101000000Z"), FUTURE)));
    let mut refused = |issuers: &[&Vec<u8>]| {
        let chain = [&leaf].iter().chain(issuers).map(|&one| one.clone()).collect();
        door.agrees(&Case { roots: vec![root.clone()], chain, host: HOSTS[0] }, "two issuers")
    };
    assert_eq!([refused(&[&old, &early]), refused(&[&early, &old])], ["expired", "not-valid-yet"]);
    let algorithm = keys[1].algorithms()[0];
    let held =
        |spki: &[u8]| wrapped(&Certificate::authority("One", "Two").body(spki, algorithm), algorithm, &keys[1], 0);
    assert_eq!(refused(&[&held(&unhex(DISTRUSTED))]), "distrusted");
    let (kind, whole) = (&keys[2].spki()[..21], tagged(SEQUENCE, &keys[2].spki()));
    let inside = [kind, &tagged(3, &[&[0], &whole[..]].concat())].concat();
    assert_eq!(refused(&[&held(&inside)]), "bad-signature");
}

#[test]
fn a_chain_past_six_issuers_or_a_hundred_signature_checks_is_refused() {
    let mut door = Door::new(&[]);
    let keys: Vec<Key> = (0..9).map(|_| Key::ed25519()).collect();
    let subjects = ["Zero", "One", "Two", "Three", "Four", "Five", "Six", "Seven", "Eight"];
    let root = Certificate::root("Zero", &keys[0]);
    let mut issuers: Vec<Vec<u8>> = (1..9)
        .map(|at| Certificate::authority(subjects[at - 1], subjects[at]).signed(&keys[at], &keys[at - 1]))
        .collect();
    issuers.reverse();
    let long = |from: usize| {
        let leaf = Certificate::server(subjects[from]).signed(&keys[0], &keys[from]);
        let chain = [vec![leaf], issuers.clone()].concat();
        Case { roots: vec![root.clone()], chain, host: HOSTS[0] }
    };
    assert_eq!(door.agrees(&long(6), "six issuers"), "trusted");
    assert_eq!(door.agrees(&long(7), "seven issuers"), "chain-too-long");
    let alike = |at: usize| Certificate::authority("One", "One").signed(&keys[at], &keys[(at + 1) % 8]);
    let leaf = Certificate::server("One").signed(&keys[0], &keys[0]);
    let chain = [vec![leaf], (0..8).map(alike).collect()].concat();
    let case = Case { roots: vec![Certificate::root("One", &keys[8])], chain, host: HOSTS[0] };
    assert_eq!(door.agrees(&case, "alike issuers"), "too-many-signatures");
}

#[test]
fn a_limit_is_judged_before_the_ones_after_it_and_too_many_names_or_chains_are_refused() {
    let mut issuer = Certificate::authority("One", "Two");
    issuer.extensions.push(limits(&[(0x86, b"example.com"), (0x8A, b"?")], &[]));
    let leaf = Certificate::issued("Two", "server", vec![names(&[(0x86, b"https://example.com/"), NAMES[0]])]);
    let case = Case::of(&Certificate::authority("One", "One"), &issuer, &leaf, HOSTS[0]);
    let mut door = Door::new(&[]);
    assert_eq!(door.agrees(&case, "limits"), "bad-der");
    for spent in [":too-many-names", ":too-many-paths"] {
        door.inside(&format!("(fn purse () (fn (kind) (if (= kind {spent}) (refute kind) ())))"));
        assert_eq!(door.verdict(&case), spent);
    }
}

#[test]
fn a_host_is_a_name_tls_can_check_when_rustls_takes_it() {
    const PARTS: [&str; 15] = ["a", "b", "x", "0", "1", "0x", "f", "-", ".", ".", "_", "*", "é", "Z", "\u{212A}"];
    let mut door = Door::new(&[]);
    let mut dice = Dice(1);
    let mut hosts: Vec<String> =
        (0..400).map(|_| (0..=dice.below(7)).map(|_| *dice.pick(&PARTS)).collect::<String>()).collect();
    hosts.extend(["a".repeat(63), "a".repeat(64), format!("{}a", "a.".repeat(126)), format!("{}aa", "a.".repeat(126))]);
    let texts: Vec<String> = hosts.iter().map(|host| format!("\"{host}\"")).collect();
    let shown = door.inside(&format!("(map (fn (host) (not (not (host-name host)))) (list {}))", texts.join(" ")));
    let wanted: Vec<String> = hosts.iter().map(|host| DnsName::try_from(host.as_str()).is_ok().to_string()).collect();
    for ((host, shown), wanted) in hosts.iter().zip(shown.trim_matches(['(', ')']).split(' ')).zip(&wanted) {
        assert_eq!(shown, wanted, "{host}");
    }
    assert!(wanted.iter().filter(|wanted| *wanted == "true").count() > 50);
}
