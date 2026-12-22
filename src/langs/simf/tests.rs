use simplicityhl::UnstableFeatures;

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

#[test]
fn parse_returns_the_program_of_valid_source() {
    let parsed = Simf::parse("fn main() {}", &UnstableFeatures::none());

    assert!(parsed.program.is_some());
}

#[test]
fn parse_returns_only_diagnostics_for_broken_source() {
    let parsed = Simf::parse("fn main() {", &UnstableFeatures::none());

    assert!(parsed.program.is_none());
    assert!(!parsed.diagnostics.is_empty());
}
