use crate::langs::{LangProcessor, LexedToken};

use super::*;

#[test]
fn lexed_tokens_have_byte_ranges() {
    let tokens = Simf::lex("/* π */ fn f").expect("source lexes");

    assert_eq!(
        tokens,
        [
            LexedToken {
                token: Token::Fn,
                range: 9..11,
            },
            LexedToken {
                token: Token::Ident("f"),
                range: 12..13,
            },
        ]
    );
}
