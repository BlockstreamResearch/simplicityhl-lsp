use std::ops::Range;

/// A language whose source the server reads.
pub trait LangProcessor {
    type Token<'src>;

    /// The tokens of `source`, or `None` if it doesn't lex.
    fn lex(source: &str) -> Option<Vec<LexedToken<Self::Token<'_>>>>;
}

/// A token and the bytes of the source it was read from.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LexedToken<T> {
    pub token: T,
    pub range: Range<usize>,
}
