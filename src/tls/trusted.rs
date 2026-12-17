use std::env;
use std::path::{Path, PathBuf};

use crate::calls::{self, Kind};
use crate::encodings::vector;
use crate::hash::HashSet;
use crate::value::Value;

#[derive(Default)]
struct Trusted {
    texts: Vec<String>,
    encoded: Vec<Vec<u8>>,
}

pub(super) fn certificates() -> Value {
    let file = calls::variable("SSL_CERT_FILE").map(PathBuf::from);
    let directories = calls::variable("SSL_CERT_DIR").unwrap_or_default();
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
    let mut seen: HashSet<PathBuf> = file.and_then(|file| calls::canonical(file).ok()).into_iter().collect();
    let entries = directories.iter().map(AsRef::as_ref).flat_map(|directory| {
        let names = calls::names(directory).ok().into_iter().flatten().flatten();
        names.map(move |name| directory.join(name))
    });
    let entries = entries.filter(|path| {
        calls::stat(path).is_ok_and(|stat| stat.kind == Kind::File)
            && calls::canonical(path).is_ok_and(|whole| seen.insert(whole))
    });
    let paths = file.map(Path::to_path_buf).into_iter().chain(entries);
    let texts = paths.filter_map(|path| calls::contents(&path).ok());
    texts.map(|text| String::from_utf8_lossy(&text).into_owned()).collect()
}

#[cfg(any(windows, target_os = "macos"))]
fn system() -> Trusted {
    Trusted { encoded: calls::trusted_certificates(), ..Trusted::default() }
}

#[cfg(not(any(windows, target_os = "macos")))]
fn system() -> Trusted {
    let (files, directories) = STORE;
    let file = files.iter().map(Path::new).find(|path| calls::stat(path).is_ok());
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
