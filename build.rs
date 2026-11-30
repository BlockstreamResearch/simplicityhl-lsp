use std::process::Command;

/// Capture the short git commit hash at build time so the server can report it
/// with `--version` when it is built from a source checkout. When the crate is
/// built outside a git repository (for example from a packaged crates.io tarball)
/// the variable is left unset and the version banner omits the hash.
fn main() {
    println!("cargo:rerun-if-changed=build.rs");

    let hash = Command::new("git")
        .args(["rev-parse", "--short", "HEAD"])
        .output()
        .ok()
        .filter(|output| output.status.success())
        .and_then(|output| String::from_utf8(output.stdout).ok())
        .map(|hash| hash.trim().to_string())
        .filter(|hash| !hash.is_empty());

    if let Some(hash) = hash {
        println!("cargo:rustc-env=SIMPLITYHL_LSP_GIT_HASH={hash}");
    }
}