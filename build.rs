use std::env;
use std::process::Command;

fn git(arguments: &[&str]) -> Option<String> {
    let output = Command::new("git").args(arguments).output().ok()?;
    let text = String::from_utf8(output.stdout).ok()?;
    output.status.success().then(|| text.trim().to_owned()).filter(|text| !text.is_empty())
}

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed=Cargo.toml");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("openbsd") && env::var_os("CARGO_FEATURE_TLS").is_some() {
        println!("cargo::rustc-link-arg=-Wl,--no-execute-only");
    }
    if env::var_os("CARGO_FEATURE_RUNNER").is_none() {
        return;
    }
    let version = env::var("CARGO_PKG_VERSION").expect("Cargo names the crate's version");
    if let (Some(head), Some(common)) =
        (git(&["rev-parse", "--absolute-git-dir"]), git(&["rev-parse", "--path-format=absolute", "--git-common-dir"]))
    {
        println!("cargo::rerun-if-changed={head}/HEAD");
        println!("cargo::rerun-if-changed={common}/refs");
        println!("cargo::rerun-if-changed={common}/packed-refs");
    }
    let tag = format!("v{version}");
    let tagged = git(&["describe", "--tags", "--exact-match", "--match", &tag, "HEAD"]).is_some();
    let shown = match git(&["rev-parse", "--short", "HEAD"]) {
        Some(hash) if !tagged => format!("{version}-git-{hash}"),
        _ => version,
    };
    println!("cargo::rustc-env=ASHLY_VERSION={shown}");
}
