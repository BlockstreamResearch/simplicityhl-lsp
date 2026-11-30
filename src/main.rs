#[tokio::main]
async fn main() {
    // Handle informational flags before the server starts, so they print and
    // exit cleanly without touching stdio or logging (see issue #27).
    for arg in std::env::args().skip(1) {
        match arg.as_str() {
            "--version" | "-V" => {
                println!("{}", version_banner());
                return;
            }
            "--help" | "-h" => {
                println!("{}", help_text());
                return;
            }
            other => {
                eprintln!("simplicityhl-lsp: unrecognized argument '{other}'");
                eprintln!("{}", help_text());
                std::process::exit(2);
            }
        }
    }

    env_logger::init();
    simplicityhl_lsp::run_stdio().await;
}

/// Build the single-line version banner reported by `--version`, e.g.
/// `simplicityhl-lsp 0.9.1 (abc123def)`. The commit hash is included when the
/// crate was built from a source checkout that could report its git revision at
/// build time (see `build.rs`); otherwise it is omitted.
fn version_banner() -> String {
    let version = env!("CARGO_PKG_VERSION");
    match option_env!("SIMPLITYHL_LSP_GIT_HASH") {
        Some(hash) if !hash.is_empty() => format!("simplicityhl-lsp {version} ({hash})"),
        _ => format!("simplicityhl-lsp {version}"),
    }
}

/// Usage text printed by `--help`.
fn help_text() -> String {
    format!(
        "simplicityhl-lsp {}\n\
         \n\
         Language Server Protocol (LSP) server for SimplicityHL.\n\
         \n\
         USAGE:\n    simplicityhl-lsp [OPTIONS]\n\
         \n\
         With no options the server speaks LSP over stdin/stdout.\n\
         \n\
         OPTIONS:\n    \
         -V, --version    Print version information and exit\n    \
         -h, --help       Print this help and exit",
        env!("CARGO_PKG_VERSION")
    )
}