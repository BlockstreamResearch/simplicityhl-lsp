use simplicityhl::lexer::{self, Token};

use crate::langs::{LangProcessor, LexedToken};

/// `SimplicityHL`, the language of `.simf` files.
pub struct Simf;

impl LangProcessor for Simf {
    type Token<'src> = Token<'src>;

    fn lex(source: &str) -> Option<Vec<LexedToken<Token<'_>>>> {
        let (tokens, _) = lexer::lex(0, source, 0);

        let tokens = tokens?.into_iter().map(|(token, span)| LexedToken {
            token,
            range: span.start..span.end,
        });

        Some(tokens.collect())
    }
}
