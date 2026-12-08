use clap::Parser;

#[derive(Debug, Parser)]
#[command(
    about = "SimplicityHL language server for editor diagnostics, completions, and code navigation.",
    version = env!("SIMPLICITYHL_LSP_VERSION"),
    after_help = "Run simplicityhl-lsp with no arguments to start the language server over STDIO.",
)]
struct Cli {}

#[tokio::main]
async fn main() {
    env_logger::init();

    let _ = Cli::parse();

    simplicityhl_lsp::run_stdio().await;
}
