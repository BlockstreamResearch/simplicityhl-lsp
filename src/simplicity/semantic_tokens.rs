use std::ops;

use ropey::Rope;
use tower_lsp_server::lsp_types::{Range, SemanticToken, SemanticTokenType};

use simplicityhl::simplicity::human_encoding::Token;
use simplicityhl::simplicity::logos::Logos;

use crate::semantic_tokens::{RawToken, encode, range_token, type_index};
use crate::text::offset_to_position;

/// Lex input text to receive `SemanticToken`, or none if any of it fails to lex, as for `.simf`.
pub fn tokens(text: &str) -> Vec<SemanticToken> {
    let lexed = Token::lexer(text)
        .spanned()
        .map(|(token, span)| token.map(|token| (token, span)))
        .collect::<Result<Vec<_>, ()>>();

    let Ok(lexed) = lexed else {
        return Vec::new();
    };

    let rope = Rope::from_str(text);
    let mut raw_tokens = Vec::with_capacity(lexed.len());

    for (token, span) in lexed {
        if let Some(raw) = raw_token(&rope, &token, span) {
            raw_tokens.push(raw);
        }
    }

    encode(raw_tokens)
}

/// The legend type of `token`, or `None` if the editor's grammar colours it.
fn token_type(token: &Token) -> Option<SemanticTokenType> {
    let token_type = match token {
        Token::Const
        | Token::AssertL
        | Token::AssertR
        | Token::Fail
        | Token::Disconnect
        | Token::Case
        | Token::Comp
        | Token::Pair
        | Token::InjL
        | Token::InjR
        | Token::Take
        | Token::Drop
        | Token::Unit
        | Token::Iden
        | Token::Witness => SemanticTokenType::KEYWORD,
        Token::Jet(_) => SemanticTokenType::FUNCTION,
        Token::One | Token::Two | Token::TwoExp(_) => SemanticTokenType::TYPE,
        Token::Symbol(_) => SemanticTokenType::VARIABLE,
        _ => return None,
    };

    Some(token_type)
}

fn raw_token(rope: &Rope, token: &Token, span: ops::Range<usize>) -> Option<RawToken> {
    let token_type = type_index(&token_type(token)?);
    let start = offset_to_position(span.start, rope).ok()?;
    let end = offset_to_position(span.end, rope).ok()?;

    range_token(Range::new(start, end), token_type, 0)
}
