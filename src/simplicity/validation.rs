use ropey::Rope;
use tower_lsp_server::lsp_types::{Diagnostic, DiagnosticSeverity, Range};

use simplicityhl::simplicity::human_encoding::{Error, Forest, Position};
use simplicityhl::simplicity::jet::{Bitcoin, Core, Elements};

use crate::analysis::FileKind;
use crate::config::Target;
use crate::text::offset_to_position;

/// Parse and type-check a `.simpl` document with the jets of `target`.
pub fn validate(text: &str, target: Target) -> Vec<Diagnostic> {
    let parsed = match target {
        Target::Elements => Forest::parse::<Elements>(text),
        Target::Bitcoin => Forest::parse::<Bitcoin>(text),
        Target::Core => Forest::parse::<Core>(text),
    };

    let Err(errors) = parsed else {
        return Vec::new();
    };

    let rope = Rope::from_str(text);

    errors
        .iter_with_positions()
        .map(|(position, error)| diagnostic(&rope, position, error))
        .collect()
}

/// Whether `file`, a `Uri`, a `Path` or a [`FileKind`], is a `.simpl` file.
pub fn is_simplicity<T>(file: T) -> bool
where
    FileKind: TryFrom<T>,
{
    matches!(FileKind::try_from(file), Ok(FileKind::Simplicity))
}

/// `error` at the token at `position`, or at the document start if it has none.
fn diagnostic(rope: &Rope, position: Option<Position>, error: &Error) -> Diagnostic {
    let range = position
        .and_then(|position| token_range(rope, position))
        .unwrap_or_default();

    Diagnostic {
        range,
        severity: Some(DiagnosticSeverity::ERROR),
        source: Some("simplicity".to_string()),
        message: error.to_string(),
        ..Diagnostic::default()
    }
}

/// Range of the token that starts at `position`. [`Position`] has only a start, so the token
/// is taken to end at the next whitespace on its line.
fn token_range(rope: &Rope, position: Position) -> Option<Range> {
    let line = position.line().checked_sub(1)?;
    let column = position.column().checked_sub(1)?;

    let start_char = rope.try_line_to_char(line).ok()? + column;
    let token_length = rope
        .get_chars_at(start_char)?
        .take_while(|character| !character.is_whitespace())
        .count();

    let start = rope.try_char_to_byte(start_char).ok()?;
    let end = rope.try_char_to_byte(start_char + token_length).ok()?;

    Some(Range::new(
        offset_to_position(start, rope).ok()?,
        offset_to_position(end, rope).ok()?,
    ))
}
