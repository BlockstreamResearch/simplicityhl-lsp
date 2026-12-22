use std::ops::Range;

/// A language whose source the server reads.
pub trait LangProcessor {
    type Token<'src>;
    type Program;
    type Diagnostic;
    type ParsingOptions;

    /// The tokens of `source`, or `None` if it doesn't lex.
    fn lex(source: &str) -> Option<Vec<LexedToken<Self::Token<'_>>>>;

    /// Parse `source`. There is no program if the source has errors.
    fn parse(
        source: &str,
        options: &Self::ParsingOptions,
    ) -> Parsed<Self::Program, Self::Diagnostic>;
}

/// A token and the bytes of the source it was read from.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LexedToken<T> {
    pub token: T,
    pub range: Range<usize>,
}

/// What parsing a source gave.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Parsed<P, D> {
    pub program: Option<P>,
    pub diagnostics: Vec<D>,
}
