use std::ops;

use ropey::Rope;
use tower_lsp_server::lsp_types::{Position, Range, SemanticToken};

use crate::text::offset_to_position;

use super::legend::{TokenModifiers, TokenType};

/// A [`SemanticToken`] at an absolute position, before [`encode`].
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RawToken {
    pub start: Position,
    pub length: u32,
    pub token_type: TokenType,
    pub token_modifiers_bitset: TokenModifiers,
}

impl RawToken {
    /// A token for `bytes` of `text` if they are non-empty and on one line.
    pub fn from_bytes(
        bytes: ops::Range<usize>,
        text: &Rope,
        token_type: TokenType,
        token_modifiers_bitset: TokenModifiers,
    ) -> Option<Self> {
        let start = offset_to_position(bytes.start, text).ok()?;
        let end = offset_to_position(bytes.end, text).ok()?;

        Self::from_range(Range::new(start, end), token_type, token_modifiers_bitset)
    }

    /// A token for `range` if it is non-empty and on one line.
    pub fn from_range(
        range: Range,
        token_type: TokenType,
        token_modifiers_bitset: TokenModifiers,
    ) -> Option<Self> {
        let Range { start, end } = range;

        (start.line == end.line && start.character < end.character).then(|| Self {
            start,
            length: end.character - start.character,
            token_type,
            token_modifiers_bitset,
        })
    }
}

/// Sort the tokens and make each position relative to the previous token: `delta_line` lines down,
/// then `delta_start` columns from its start on the same line, or from column 0 on a new line.
pub fn encode(mut tokens: Vec<RawToken>) -> Vec<SemanticToken> {
    tokens.sort_unstable_by_key(|token| token.start);
    tokens.dedup();

    let mut previous = Position::default();
    tokens
        .into_iter()
        .map(|token| {
            let delta_line = token.start.line - previous.line;
            let delta_start = if delta_line == 0 {
                token.start.character - previous.character
            } else {
                token.start.character
            };
            previous = token.start;

            SemanticToken {
                delta_line,
                delta_start,
                length: token.length,
                token_type: token.token_type as u32,
                token_modifiers_bitset: token.token_modifiers_bitset as u32,
            }
        })
        .collect()
}
