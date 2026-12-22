mod analysis;
mod completion;
mod config;
mod error;
mod format;
mod hover;
mod langs;
mod navigation;
mod project;
mod semantic_tokens;
mod server;
mod signature_help;
mod text;
mod witness;
mod workspace;

pub use server::run_stdio;
