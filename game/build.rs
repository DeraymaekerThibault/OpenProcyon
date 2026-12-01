//! Records which commit the game was built from (`PROCYON_COMMIT`), for a network match's handshake: two builds of different commits
//! may simulate differently, so they must not play together (#750 N). Empty when the source is not a git checkout.
use std::process::Command;

fn git(args: &[&str]) -> Option<String> {
    let out = Command::new("git").args(args).output().ok().filter(|o| o.status.success())?;
    Some(String::from_utf8(out.stdout).ok()?.trim().to_string()).filter(|s| !s.is_empty())
}

fn main() {
    let commit = git(&["rev-parse", "--short=12", "HEAD"]).unwrap_or_default();
    println!("cargo:rustc-env=PROCYON_COMMIT={commit}");
    // Rebuilt when the checkout moves to another commit (a commit, checkout, reset or rebase writes the HEAD log); the log, not HEAD
    // itself, since HEAD names a branch and stays the same while the branch moves.
    match git(&["rev-parse", "--git-dir"]) {
        Some(dir) => println!("cargo:rerun-if-changed={dir}/logs/HEAD"),
        None => println!("cargo:rerun-if-changed=build.rs"),
    }
}
