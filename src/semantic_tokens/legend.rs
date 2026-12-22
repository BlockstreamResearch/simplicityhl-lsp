use tower_lsp_server::lsp_types::{SemanticTokenModifier, SemanticTokenType, SemanticTokensLegend};

const TOKEN_TYPES: [TokenType; 6] = [
    TokenType::Function,
    TokenType::Parameter,
    TokenType::Variable,
    TokenType::Type,
    TokenType::Keyword,
    TokenType::Namespace,
];

const TOKEN_MODIFIERS: [SemanticTokenModifier; 2] = [
    SemanticTokenModifier::DECLARATION,
    SemanticTokenModifier::DEFINITION,
];

/// The kind of name a token marks. Each value is the type's position in [`TOKEN_TYPES`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TokenType {
    Function = 0,
    Parameter = 1,
    Variable = 2,
    Type = 3,
    Keyword = 4,
    Namespace = 5,
}

impl From<TokenType> for SemanticTokenType {
    fn from(token_type: TokenType) -> Self {
        match token_type {
            TokenType::Function => Self::FUNCTION,
            TokenType::Parameter => Self::PARAMETER,
            TokenType::Variable => Self::VARIABLE,
            TokenType::Type => Self::TYPE,
            TokenType::Keyword => Self::KEYWORD,
            TokenType::Namespace => Self::NAMESPACE,
        }
    }
}

/// A set of token modifiers. Bit `n` of each value stands for position `n` in
/// [`TOKEN_MODIFIERS`].
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TokenModifiers {
    None = 0b00,
    DeclarationAndDefinition = 0b11,
}

pub fn legend() -> SemanticTokensLegend {
    SemanticTokensLegend {
        token_types: TOKEN_TYPES.map(SemanticTokenType::from).to_vec(),
        token_modifiers: TOKEN_MODIFIERS.to_vec(),
    }
}
