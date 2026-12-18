use tower_lsp_server::lsp_types::Diagnostic;

use crate::analysis::FileKind;

/// Diagnostics for a `.simpl` document. A draft: it reports nothing yet.
// TODO: parse with `simplicity::human_encoding::Forest::parse` for the document's target.
pub fn validate(_text: &str) -> Vec<Diagnostic> {
    Vec::new()
}

/// Whether `file`, a `Uri`, a `Path` or a [`FileKind`], is a `.simpl` file.
pub fn is_simplicity<T>(file: T) -> bool
where
    FileKind: TryFrom<T>,
{
    matches!(FileKind::try_from(file), Ok(FileKind::Simplicity))
}
