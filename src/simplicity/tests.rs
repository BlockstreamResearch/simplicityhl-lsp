use std::path::Path;

use tower_lsp_server::lsp_types::{Diagnostic, Position, Range, SemanticTokenType};

use crate::config::Target;
use crate::semantic_tokens::type_index;

use super::*;

const PROGRAM: &str = "
    wit1 := witness : 1 -> 2^32
    wit2 := witness : 1 -> 2^32

    wits_are_equal := comp (pair wit1 wit2) jet_eq_32 : 1 -> 2
    main := comp wits_are_equal jet_verify            : 1 -> 1
";

fn range(line: u32, start: u32, end: u32) -> Range {
    Range::new(Position::new(line, start), Position::new(line, end))
}

fn ranges_and_messages(diagnostics: &[Diagnostic]) -> Vec<(Range, &str)> {
    diagnostics
        .iter()
        .map(|diagnostic| (diagnostic.range, diagnostic.message.as_str()))
        .collect()
}

#[test]
fn recognizes_simpl_files() {
    assert!(is_simplicity(Path::new("p2pk.simpl")));
    assert!(is_simplicity(Path::new("P2PK.SIMPL")));

    assert!(!is_simplicity(Path::new("p2pk.simf")));
    assert!(!is_simplicity(Path::new("simpl")));
}

#[test]
fn accepts_valid_program() {
    let diagnostics = validate(PROGRAM, Target::Core);

    assert_eq!(diagnostics, Vec::new());
}

#[test]
fn checks_jets_of_target() {
    let text = "\n  main := comp jet_current_index unit";

    let elements = validate(text, Target::Elements);
    let core = validate(text, Target::Core);

    assert_eq!(elements, Vec::new());

    assert_eq!(
        ranges_and_messages(&core),
        [(range(1, 15, 32), "unknown jet `jet_current_index`")]
    );
}

#[test]
fn reports_errors_at_their_tokens() {
    let text = "main := comp undefined unit\nother := missing";

    let diagnostics = validate(text, Target::Core);

    assert_eq!(
        ranges_and_messages(&diagnostics),
        [
            (
                range(0, 13, 22),
                "name `undefined` is referred to but does not exist"
            ),
            (
                range(1, 0, 5),
                "name `missing` is referred to but does not exist"
            ),
        ]
    );
}

#[test]
fn reports_errors_without_position_at_document_start() {
    let diagnostics = validate("main := ((", Target::Core);

    assert_eq!(
        ranges_and_messages(&diagnostics),
        [(Range::default(), "could not parse")]
    );
}

#[test]
fn highlights_combinators_jets_types_and_names() {
    let keyword = type_index(&SemanticTokenType::KEYWORD);
    let function = type_index(&SemanticTokenType::FUNCTION);
    let variable = type_index(&SemanticTokenType::VARIABLE);
    let ty = type_index(&SemanticTokenType::TYPE);

    let tokens = tokens("-- comment\nmain := comp jet_verify iden : 1 -> 1");

    let decoded: Vec<_> = tokens
        .iter()
        .map(|token| {
            (
                token.delta_line,
                token.delta_start,
                token.length,
                token.token_type,
            )
        })
        .collect();

    assert_eq!(
        decoded,
        [
            (1, 0, 4, variable),
            (0, 8, 4, keyword),
            (0, 5, 10, function),
            (0, 11, 4, keyword),
            (0, 7, 1, ty),
            (0, 5, 1, ty),
        ]
    );
}

#[test]
fn highlights_nothing_when_lexing_fails() {
    let tokens = tokens("main := comp @ unit\nnext := iden");

    assert_eq!(tokens, Vec::new());
}
