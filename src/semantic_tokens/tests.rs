use tower_lsp_server::lsp_types::{Position, SemanticToken};

use simplicityhl::UnstableFeatures;

use crate::analysis::AnalysisSnapshot;
use crate::langs::LangProcessor;
use crate::langs::simf::Simf;
use crate::text::position_to_offset;

use super::*;

fn snapshot(source: &str) -> AnalysisSnapshot {
    let parsed = Simf::parse(source, &UnstableFeatures::all());
    let program = parsed
        .program
        .unwrap_or_else(|| panic!("source should parse: {:?}", parsed.diagnostics));

    AnalysisSnapshot::from_program(
        &program,
        source,
        &std::env::temp_dir().join("semantic_tokens.simf"),
    )
}

/// Every token of `snapshot` in order, as `<text>: <type>[.<modifier>...]`.
fn describe(snapshot: &AnalysisSnapshot) -> Vec<String> {
    let mut start = Position::default();

    tokens(snapshot)
        .iter()
        .map(|token| {
            if token.delta_line > 0 {
                start = Position::new(start.line + token.delta_line, 0);
            }
            start.character += token.delta_start;

            describe_token(token, start, snapshot)
        })
        .collect()
}

fn describe_token(token: &SemanticToken, start: Position, snapshot: &AnalysisSnapshot) -> String {
    let end = Position::new(start.line, start.character + token.length);
    let [start, end] =
        [start, end].map(|position| position_to_offset(position, &snapshot.text).unwrap());
    let text = snapshot.text.byte_slice(start..end);

    let legend = legend();
    let modifiers = legend
        .token_modifiers
        .iter()
        .enumerate()
        .filter(|(bit, _)| token.token_modifiers_bitset & (1 << bit) != 0)
        .map(|(_, modifier)| modifier.as_str());
    let kind = std::iter::once(legend.token_types[token.token_type as usize].as_str())
        .chain(modifiers)
        .collect::<Vec<_>>()
        .join(".");

    format!("{text}: {kind}")
}

#[test]
fn splits_generic_callable_components() {
    let source = "\
fn consume_budget(acc: u32, item: u32) -> u32 { acc }
fn main() { /* 😀 keeps UTF-16 columns honest */ array_fold::<consume_budget, 320>(0, true); }
";
    let described = describe(&snapshot(source));

    assert_eq!(
        described,
        [
            "consume_budget: function.declaration.definition",
            "main: function.declaration.definition",
            "array_fold: function",
            "consume_budget: function",
        ]
    );
}

#[test]
fn bounds_each_builtin_to_its_identifier() {
    let source = "\
fn step() {}
fn main() {
    fold::<step, 2>(0, 0);
    for_while::<step>(0);
    unwrap_left::<u32>(0);
    <u32>::into(0);
    jet::add_32(0, 0);
    assert!(true);
}
";
    let described = describe(&snapshot(source));

    assert_eq!(
        described,
        [
            "step: function.declaration.definition",
            "main: function.declaration.definition",
            "fold: function",
            "step: function",
            "for_while: function",
            "step: function",
            "unwrap_left: function",
            "into: function",
            "jet: namespace",
            "add_32: function",
            "assert!: function",
        ]
    );
}
