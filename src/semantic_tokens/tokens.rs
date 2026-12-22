use std::borrow::Cow;
use std::ops::Range;

use miniscript::iter::TreeLike;
use tower_lsp_server::lsp_types::SemanticToken;

use crate::analysis::AnalysisSnapshot;
use crate::langs::simf::{Simf, Token, parse};
use crate::langs::{LangProcessor, LexedToken};

use super::legend::{TokenModifiers, TokenType};
use super::raw_token::{RawToken, encode};

const ROOT_FILE_ID: usize = 0;

/// Length of `jet` in `jet::add_32`, which the lexer reads as one token.
const JET_NAMESPACE_LEN: usize = "jet".len();

/// Length of `jet::` in `jet::add_32`. The jet's name starts right after it.
const JET_PREFIX_LEN: usize = "jet::".len();

pub fn tokens(snapshot: &AnalysisSnapshot) -> Vec<SemanticToken> {
    let source = Cow::from(&snapshot.text);
    let lexer_tokens = Simf::lex(&source).unwrap_or_default();
    let mut raw_tokens = Vec::new();

    let root_fn_iter = snapshot
        .functions
        .iter()
        .filter(|function| function.span().file_id == ROOT_FILE_ID);

    for function in root_fn_iter {
        raw_tokens.extend(
            snapshot
                .find_function_name_range(function)
                .ok()
                .and_then(|range| {
                    RawToken::from_range(
                        range,
                        TokenType::Function,
                        TokenModifiers::DeclarationAndDefinition,
                    )
                }),
        );

        for expression in parse::ExprTree::Expression(function.body()).pre_order_iter() {
            let parse::ExprTree::Call(call) = expression else {
                continue;
            };

            raw_tokens.extend(call_spans(call, &lexer_tokens).into_iter().filter_map(
                |(bytes, token_type)| {
                    RawToken::from_bytes(bytes, &snapshot.text, token_type, TokenModifiers::None)
                },
            ));
        }
    }

    encode(raw_tokens)
}

fn call_spans(
    call: &parse::Call,
    tokens: &[LexedToken<Token<'_>>],
) -> Vec<(Range<usize>, TokenType)> {
    let call_start = call.span().start;
    let token_at_start = tokens.iter().find(|lexed| lexed.range.start == call_start);

    let find_ident = |name: &str, must_start_call: bool| {
        tokens
            .iter()
            .find(|LexedToken { token, range }| {
                (!must_start_call || range.start == call_start)
                    && range.start >= call_start
                    && range.end <= call.span().end
                    && matches!(token, Token::Ident(value) if *value == name)
            })
            .map(|lexed| lexed.range.clone())
    };

    let function = TokenType::Function;
    let (callable, callable_starts_call, callback) = match call.name() {
        parse::CallName::Jet(_) => {
            return token_at_start
                .filter(|lexed| matches!(lexed.token, Token::Jet(_)))
                .map(|LexedToken { range, .. }| {
                    vec![
                        (
                            range.start..range.start + JET_NAMESPACE_LEN,
                            TokenType::Namespace,
                        ),
                        (range.start + JET_PREFIX_LEN..range.end, function),
                    ]
                })
                .unwrap_or_default();
        }
        parse::CallName::Assert | parse::CallName::Panic | parse::CallName::Debug => {
            return token_at_start
                .filter(|lexed| matches!(lexed.token, Token::Macro(_)))
                .map(|lexed| vec![(lexed.range.clone(), function)])
                .unwrap_or_default();
        }
        parse::CallName::Custom(name) => (name.as_str(), true, None),
        parse::CallName::Fold(name, _) => ("fold", true, Some(name.as_str())),
        parse::CallName::ArrayFold(name, _) => ("array_fold", true, Some(name.as_str())),
        parse::CallName::ForWhile(name) => ("for_while", true, Some(name.as_str())),
        parse::CallName::RawHash(_) => ("raw_hash", true, None),
        parse::CallName::UnwrapLeft(_) => ("unwrap_left", true, None),
        parse::CallName::UnwrapRight(_) => ("unwrap_right", true, None),
        parse::CallName::Unwrap => ("unwrap", true, None),
        parse::CallName::IsNone(_) => ("is_none", true, None),
        parse::CallName::TypeCast(_) => ("into", false, None),
    };
    [
        find_ident(callable, callable_starts_call),
        callback.and_then(|name| find_ident(name, false)),
    ]
    .into_iter()
    .flatten()
    .map(|range| (range, function))
    .collect()
}
