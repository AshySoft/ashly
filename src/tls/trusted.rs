use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::{env, fs};

use crate::encodings::vector;
use crate::value::Value;

#[derive(Default)]
struct Trusted {
    texts: Vec<String>,
    encoded: Vec<Vec<u8>>,
}

pub(super) fn certificates() -> Value {
    let file = env::var_os("SSL_CERT_FILE").map(PathBuf::from);
    let directories = env::var_os("SSL_CERT_DIR").unwrap_or_default();
    let directories: Vec<PathBuf> =
        env::split_paths(&directories).filter(|directory| !directory.as_os_str().is_empty()).collect();
    let trusted = if file.is_some() || !directories.is_empty() {
        Trusted { texts: texts(file.as_deref(), &directories), ..Trusted::default() }
    } else {
        system()
    };
    #[cfg(test)]
    let trusted = Trusted {
        texts: [trusted.texts, vec![include_str!("../tests/files/tls/authority.pem").to_owned()]].concat(),
        ..trusted
    };
    let encoded = trusted.encoded.iter().map(|certificate| vector(certificate));
    Value::listed([
        Value::listed(trusted.texts.into_iter().map(Value::string)),
        Value::listed(encoded.collect::<Vec<_>>()),
    ])
}

fn texts(file: Option<&Path>, directories: &[impl AsRef<Path>]) -> Vec<String> {
    let mut seen: HashSet<PathBuf> = file.and_then(|file| fs::canonicalize(file).ok()).into_iter().collect();
    let entries = directories.iter().filter_map(|directory| fs::read_dir(directory).ok()).flatten().flatten();
    let entries = entries
        .map(|entry| entry.path())
        .filter(|path| path.is_file() && fs::canonicalize(path).is_ok_and(|whole| seen.insert(whole)));
    let paths = file.map(Path::to_path_buf).into_iter().chain(entries);
    paths.filter_map(|path| fs::read(path).ok()).map(|text| String::from_utf8_lossy(&text).into_owned()).collect()
}

#[cfg(any(windows, target_os = "macos"))]
fn system() -> Trusted {
    Trusted { encoded: crate::calls::trusted_certificates(), ..Trusted::default() }
}

#[cfg(not(any(windows, target_os = "macos")))]
fn system() -> Trusted {
    let (files, directories) = STORE;
    let file = files.iter().map(Path::new).find(|path| path.exists());
    Trusted { texts: texts(file, directories), ..Trusted::default() }
}

#[cfg(not(any(windows, target_os = "macos", target_os = "freebsd", target_os = "netbsd", target_os = "openbsd")))]
const STORE: (&[&str], &[&str]) = (
    &[
        "/etc/ssl/certs/ca-certificates.crt",
        "/etc/pki/ca-trust/extracted/pem/tls-ca-bundle.pem",
        "/etc/pki/tls/certs/ca-bundle.crt",
        "/etc/ssl/ca-bundle.pem",
        "/etc/pki/tls/cacert.pem",
        "/etc/ssl/cert.pem",
        "/opt/etc/ssl/certs/ca-certificates.crt",
        "/etc/ssl/certs/cacert.pem",
    ],
    &["/etc/ssl/certs", "/etc/pki/tls/certs", "/etc/security/certificates"],
);
#[cfg(target_os = "freebsd")]
const STORE: (&[&str], &[&str]) = (&["/usr/local/etc/ssl/cert.pem"], &["/etc/ssl/certs", "/usr/local/share/certs"]);
#[cfg(target_os = "netbsd")]
const STORE: (&[&str], &[&str]) = (&["/etc/openssl/certs/ca-certificates.crt"], &["/etc/openssl/certs"]);
#[cfg(target_os = "openbsd")]
const STORE: (&[&str], &[&str]) = (&["/etc/ssl/cert.pem"], &["/etc/ssl/certs"]);
