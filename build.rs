use std::path::Path;
use std::process::Command;

fn main() {
    let mut version = env!("CARGO_PKG_VERSION").to_string();

    // Only a git checkout gets the commit; a crates.io package has no `.git`.
    if Path::new(".git/HEAD").exists() {
        println!("cargo:rerun-if-changed=.git/HEAD");

        // Git appends to the HEAD reflog on every commit, checkout and reset.
        if Path::new(".git/logs/HEAD").exists() {
            println!("cargo:rerun-if-changed=.git/logs/HEAD");
        }

        version.push_str(&commit_info().unwrap_or_default());
    }

    println!("cargo:rustc-env=SIMPLICITYHL_LSP_VERSION={version}");
}

/// Hash and date of the last commit, as ` (<hash> <date>)`, if git can read them.
fn commit_info() -> Option<String> {
    let output = Command::new("git")
        .args(["log", "-1", "--date=short", "--format=%H %cd"])
        .output()
        .ok()?;

    let stdout = String::from_utf8(output.status.success().then_some(output.stdout)?).ok()?;
    let (hash, date) = stdout.trim().split_once(' ')?;

    Some(format!(" ({} {date})", hash.get(..10)?))
}
