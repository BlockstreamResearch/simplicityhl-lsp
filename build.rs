use std::env;
use std::path::Path;
use std::process::Command;

fn main() {
    let mut version = env!("CARGO_PKG_VERSION").to_string();

    // Only check .git/HEAD dirty status if it exists - doing so when
    // building dependent crates may lead to false positives and rebuilds
    if Path::new(".git/HEAD").exists() {
        println!("cargo:rerun-if-changed=.git/HEAD");

        // Git appends to the HEAD reflog on every commit, checkout and reset.
        if Path::new(".git/logs/HEAD").exists() {
            println!("cargo:rerun-if-changed=.git/logs/HEAD");
        }

        version.push_str(&commit_info());
    }

    println!("cargo:rustc-env=SIMPLICITYHL_LSP_VERSION={version}");
}

// Try to get hash and date of the last commit on a best effort basis. If anything goes wrong
// (git not installed or if this is not a git repository) just return an empty string.
fn commit_info() -> String {
    match (commit_hash(), commit_date()) {
        (Some(hash), Some(date)) => format!(" ({hash} {date})"),
        _ => String::new(),
    }
}

fn commit_hash() -> Option<String> {
    let output = Command::new("git")
        .args(["rev-parse", "HEAD"])
        .output()
        .ok()?;

    let mut stdout = output.status.success().then_some(output.stdout)?;
    stdout.truncate(10);

    String::from_utf8(stdout).ok()
}

fn commit_date() -> Option<String> {
    let output = Command::new("git")
        .args(["log", "-1", "--date=short", "--pretty=format:%cd"])
        .output()
        .ok()?;
    let stdout = output.status.success().then_some(output.stdout)?;

    String::from_utf8(stdout).ok()
}
