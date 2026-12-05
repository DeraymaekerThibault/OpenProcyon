//! Records which commit the game was built from (`PROCYON_COMMIT`), for a network match's handshake: two builds of different commits
//! may simulate differently, so they must not play together (#750 N). Empty for a release build: `PROCYON_RELEASE=v<version>` (set by
//! `.github/workflows/release.yml` for a pushed tag) builds a release, which carries its version alone so every player of one release
//! matches (#833 phase D). The tag must name this crate's version. `source` when the source is not a git checkout (a source archive):
//! such a build cannot tell which commit it is, so it must never pass for a release (`hello::build_of`).
use std::process::Command;

fn git(args: &[&str]) -> Option<String> {
    let out = Command::new("git").args(args).output().ok().filter(|o| o.status.success())?;
    Some(String::from_utf8(out.stdout).ok()?.trim().to_string()).filter(|s| !s.is_empty())
}

fn main() {
    println!("cargo:rerun-if-env-changed=PROCYON_RELEASE");
    let release = std::env::var("PROCYON_RELEASE").unwrap_or_default();
    if !release.is_empty() {
        let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_default();
        assert!(release == format!("v{version}"), "PROCYON_RELEASE={release} is not this crate's version tag v{version}");
        println!("cargo:rustc-env=PROCYON_COMMIT=");
        return;
    }
    let commit = git(&["rev-parse", "--short=12", "HEAD"]).unwrap_or_else(|| "source".into());
    println!("cargo:rustc-env=PROCYON_COMMIT={commit}");
    // Rebuilt when the checkout moves to another commit (a commit, checkout, reset or rebase writes the HEAD log); the log, not HEAD
    // itself, since HEAD names a branch and stays the same while the branch moves.
    match git(&["rev-parse", "--git-dir"]) {
        Some(dir) => println!("cargo:rerun-if-changed={dir}/logs/HEAD"),
        None => println!("cargo:rerun-if-changed=build.rs"),
    }
}
