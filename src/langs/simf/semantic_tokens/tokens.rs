use std::borrow::Cow;

use ropey::Rope;
use tower_lsp_server::lsp_types::SemanticToken;

use crate::langs::LangProcessor;
use crate::langs::simf::{ImportKinds, Simf, parse};
use crate::semantic_tokens::encode;

use super::names::NameCollector;

/// A token for every name of `program` that resolves. `text` is the source it was parsed from.
pub fn tokens(
    program: &parse::Program,
    text: &Rope,
    import_kinds: &ImportKinds,
) -> Vec<SemanticToken> {
    let source = Cow::from(text);
    let lexer_tokens = Simf::lex(&source).unwrap_or_default();

    encode(NameCollector::collect(
        text,
        program,
        import_kinds,
        &lexer_tokens,
    ))
}
