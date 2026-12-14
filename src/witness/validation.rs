use std::path::Path;

use ropey::Rope;
use tower_lsp_server::lsp_types::{Diagnostic, DiagnosticSeverity, Range};

use simplicityhl::UnresolvedValues;

use crate::text::offset_to_position;

const WITNESS_EXT: &str = "wit";
const ARGS_EXT: &str = "args";

/// In our context witness files are arguments with `.args` extension and witness with `.wit`.
pub fn is_witness_file(path: &Path) -> bool {
    path.extension().is_some_and(|ext| {
        ext.eq_ignore_ascii_case(WITNESS_EXT) || ext.eq_ignore_ascii_case(ARGS_EXT)
    })
}

/// Validate a witness or arguments (`.wit` or `.args`) document and return diagnostics in LSP coordinates.
pub fn validate(text: &str) -> Vec<Diagnostic> {
    let Err(error) = serde_json::from_str::<UnresolvedValues>(text) else {
        return Vec::new();
    };

    let context = if error.is_data() {
        "Invalid SimplicityHL input"
    } else {
        "JSON syntax error"
    };

    vec![Diagnostic {
        range: error_range(text, &error),
        severity: Some(DiagnosticSeverity::ERROR),
        source: Some("simplicityhl".to_string()),
        message: format!("{context}: {error}"),
        ..Diagnostic::default()
    }]
}

fn error_range(text: &str, error: &serde_json::Error) -> Range {
    let offset = json_error_offset(text, error);
    let rope = Rope::from_str(text);

    let start = offset_to_position(offset, &rope).unwrap_or_default();
    let end = text[offset..]
        .chars()
        .next()
        .filter(|character| !matches!(character, '\r' | '\n'))
        .and_then(|character| offset_to_position(offset + character.len_utf8(), &rope).ok())
        .filter(|end| end.line == start.line)
        .unwrap_or(start);

    Range::new(start, end)
}

/// Convert the position of a JSON error into a byte offset in `text`.
///
/// `serde_json` only treats `\n` as a line break, and both its line and its byte column are
/// 1-based. Either can be reported as 0, hence the saturating subtraction.
fn json_error_offset(text: &str, error: &serde_json::Error) -> usize {
    if error.is_eof() {
        return text.len();
    }

    let line_number = error.line().saturating_sub(1);
    let byte_column = error.column().saturating_sub(1);
    let line_start: usize = text
        .split_inclusive('\n')
        .take(line_number)
        .map(str::len)
        .sum();

    let mut offset = (line_start + byte_column).min(text.len());
    while !text.is_char_boundary(offset) {
        offset -= 1;
    }
    offset
}
