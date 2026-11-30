use std::process::Command;

/// `--version` (and `-V`) must print a one-line banner that starts with the
/// binary name and the crate version, then exit successfully without starting
/// the server. See issue #27.
#[test]
fn version_flag_prints_name_and_version() {
    for flag in ["--version", "-V"] {
        let output = Command::new(env!("CARGO_BIN_EXE_simplicityhl-lsp"))
            .arg(flag)
            .output()
            .expect("run language server with version flag");

        assert!(
            output.status.success(),
            "`{flag}` exited with {}",
            output.status
        );

        let stdout = String::from_utf8(output.stdout).expect("version output is utf-8");
        let first_line = stdout.lines().next().unwrap_or_default();

        assert!(
            first_line.starts_with(&format!("simplicityhl-lsp {}", env!("CARGO_PKG_VERSION"))),
            "`{flag}` first line was {first_line:?}, expected it to start with the binary name and version"
        );
    }
}

/// `--help` (and `-h`) must print usage text and exit successfully.
#[test]
fn help_flag_prints_usage() {
    for flag in ["--help", "-h"] {
        let output = Command::new(env!("CARGO_BIN_EXE_simplicityhl-lsp"))
            .arg(flag)
            .output()
            .expect("run language server with help flag");

        assert!(output.status.success(), "`{flag}` exited with {}", output.status);

        let stdout = String::from_utf8(output.stdout).expect("help output is utf-8");
        assert!(
            stdout.contains("USAGE:") && stdout.contains("--version"),
            "`{flag}` output missing usage details: {stdout:?}"
        );
    }
}

/// An unrecognized argument must fail with a non-zero exit code so callers can
/// tell it apart from a successful informational flag.
#[test]
fn unknown_flag_exits_with_error() {
    let output = Command::new(env!("CARGO_BIN_EXE_simplicityhl-lsp"))
        .arg("--not-a-real-flag")
        .output()
        .expect("run language server with unknown flag");

    assert!(
        !output.status.success(),
        "unknown flag should exit non-zero, got {}",
        output.status
    );
}