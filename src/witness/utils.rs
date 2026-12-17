use std::collections::HashMap;
use std::ops;

use ropey::Rope;
use serde_json::value::RawValue;
use tower_lsp_server::lsp_types::Range;

use crate::text::offset_to_position;

/// Byte span of each top-level key in `text`, by the name it assigns.
///
/// `serde_json` finds the top-level values, so nested `value` and `type` fields and braces
/// inside strings are never mistaken for keys. The key is the `"NAME"` right before the
/// value's `:`; a key written with escapes, like `"\u0041"`, is not found.
pub fn key_spans(text: &str) -> HashMap<String, ops::Range<usize>> {
    let Ok(members) = serde_json::from_str::<HashMap<String, &RawValue>>(text) else {
        return HashMap::default();
    };

    members
        .into_iter()
        .filter_map(|(name, value)| {
            let value_start = value.get().as_ptr().addr() - text.as_ptr().addr();
            let before = text[..value_start].trim_end().strip_suffix(':')?.trim_end();
            let key = format!("\"{name}\"");

            before
                .ends_with(&key)
                .then(|| (name, before.len() - key.len()..before.len()))
        })
        .collect()
}

/// Range of the key `name`, or of the opening brace if the document does not assign it.
pub fn name_range(
    text: &str,
    name: &str,
    keys: &HashMap<String, ops::Range<usize>>,
    rope: &Rope,
) -> Range {
    let span = keys.get(name).cloned().unwrap_or_else(|| {
        let brace = text.find('{').unwrap_or_default();
        brace..brace + 1
    });

    byte_range(rope, span)
}

pub fn error_range(text: &str, error: &serde_json::Error) -> Range {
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

fn byte_range(rope: &Rope, span: ops::Range<usize>) -> Range {
    Range::new(
        offset_to_position(span.start, rope).unwrap_or_default(),
        offset_to_position(span.end, rope).unwrap_or_default(),
    )
}

/// Convert the position of a JSON error into a byte offset in `text`.
///
/// `serde_json` only treats `\n` as a line break, and both its line and its byte column are
/// 1-based. Either can be reported as 0, hence the saturating subtraction.
fn json_error_offset(text: &str, error: &serde_json::Error) -> usize {
    const SERDE_OFFSET: usize = 1;

    if error.is_eof() {
        return text.len();
    }

    let line_number = error.line().saturating_sub(SERDE_OFFSET);
    let byte_column = error.column().saturating_sub(SERDE_OFFSET);
    let line_start: usize = text
        .split_inclusive('\n')
        .take(line_number)
        .map(str::len)
        .sum();

    let mut offset = (line_start + byte_column).min(text.len());
    while !text.is_char_boundary(offset) {
        offset -= SERDE_OFFSET;
    }
    offset
}
