use tower_lsp_server::{LspService, Server};

use super::Backend;

/// Serve the `SimplicityHL` language server over the process standard streams.
pub async fn run_stdio() {
    let (service, socket) = LspService::new(Backend::new);
    Server::new(tokio::io::stdin(), tokio::io::stdout(), socket)
        .serve(service)
        .await;
}
