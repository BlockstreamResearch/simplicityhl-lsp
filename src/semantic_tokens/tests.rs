use tower_lsp_server::lsp_types::SemanticTokenModifier;

use super::*;

#[test]
fn token_types_are_their_legend_positions() {
    for (position, token_type) in TOKEN_TYPES.into_iter().enumerate() {
        assert_eq!(token_type as usize, position, "{token_type:?}");
    }
}

#[test]
fn token_modifiers_are_their_legend_bits() {
    let legend = legend().token_modifiers;
    let bit = |modifier| 1 << legend.iter().position(|item| *item == modifier).unwrap();

    let declaration = bit(SemanticTokenModifier::DECLARATION);
    let definition = bit(SemanticTokenModifier::DEFINITION);
    let readonly = bit(SemanticTokenModifier::READONLY);

    assert_eq!(TokenModifiers::None as u32, 0);
    assert_eq!(TokenModifiers::Declaration as u32, declaration);
    assert_eq!(
        TokenModifiers::DeclarationAndDefinition as u32,
        declaration | definition
    );
    assert_eq!(TokenModifiers::Readonly as u32, readonly);
}
