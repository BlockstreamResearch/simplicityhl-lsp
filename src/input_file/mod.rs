#[cfg(test)]
mod tests;

use std::path::Path;

use ropey::Rope;
use simplicityhl::UnresolvedValues;
use tower_lsp_server::lsp_types::{Diagnostic, DiagnosticSeverity, Range};

use crate::text::offset_to_position;

pub(crate) fn is_input_file(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("wit") || ext.eq_ignore_ascii_case("args"))
}

/// Parse a witness or argument file without resolving its values against a contract.
pub(crate) fn diagnostics(text: &str) -> Vec<Diagnostic> {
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
    let offset = if error.is_eof() {
        text.len()
    } else {
        // Serde counts lines at LF and reports a one-based byte column.
        let mut lines = text.split_inclusive('\n');
        let line_start = lines
            .by_ref()
            .take(error.line().saturating_sub(1))
            .map(str::len)
            .sum::<usize>();
        let line = lines.next().unwrap_or_default();
        let mut offset = line_start + error.column().saturating_sub(1).min(line.len());
        while !text.is_char_boundary(offset) {
            offset -= 1;
        }
        offset
    };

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
