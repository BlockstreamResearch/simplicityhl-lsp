use std::borrow::Cow;
use std::path::PathBuf;
use std::sync::Arc;

use tokio::sync::RwLock;
use tower_lsp_server::lsp_types::{WorkspaceFolder, WorkspaceFoldersChangeEvent};
use tower_lsp_server::{Client, UriExt};

use crate::completion::CompletionProvider;
use crate::config::Settings;
use crate::workspace::WorkspaceState;

use super::transaction::DiagnosticTransaction;

/// Client-supplied configuration, kept separate from the document cache so a
/// settings change does not need the document lock.
#[derive(Debug, Default)]
pub(super) struct ServerConfig {
    pub(super) settings: Settings,
    pub(super) workspace_roots: Vec<PathBuf>,
    pub(super) watched_files_registration: bool,
}

impl ServerConfig {
    /// Apply a workspace-folder change, keeping each root at most once.
    pub(super) fn apply_folder_change(&mut self, event: WorkspaceFoldersChangeEvent) {
        let removed = folder_paths(event.removed).collect::<Vec<_>>();
        self.workspace_roots.retain(|root| !removed.contains(root));

        for path in folder_paths(event.added) {
            if !self.workspace_roots.contains(&path) {
                self.workspace_roots.push(path);
            }
        }
    }
}

fn folder_paths(folders: Vec<WorkspaceFolder>) -> impl Iterator<Item = PathBuf> {
    folders
        .into_iter()
        .filter_map(|folder| folder.uri.to_file_path().map(Cow::into_owned))
}

/// State shared by every LSP handler for the whole session, plus the
/// `client` used to send messages back to the editor.
#[derive(Debug)]
pub struct Backend {
    pub(super) client: Client,
    pub(super) workspace: Arc<RwLock<WorkspaceState>>,
    pub(super) diagnostic_transaction: DiagnosticTransaction,
    pub(super) config: Arc<RwLock<ServerConfig>>,
    pub(super) completion_provider: CompletionProvider,
}

impl Backend {
    pub fn new(client: Client) -> Self {
        Self {
            client,
            workspace: Arc::new(RwLock::new(WorkspaceState::default())),
            diagnostic_transaction: DiagnosticTransaction::default(),
            config: Arc::new(RwLock::new(ServerConfig::default())),
            completion_provider: CompletionProvider::new(),
        }
    }
}
