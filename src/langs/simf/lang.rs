use simplicityhl::UnstableFeatures;
use simplicityhl::error::{Diagnostic, DiagnosticManager};
use simplicityhl::lexer::{self, Token};
use simplicityhl::parse;

use crate::langs::{LangProcessor, LexedToken, Parsed};

/// `SimplicityHL`, the language of `.simf` files.
pub struct Simf;

impl LangProcessor for Simf {
    type Token<'src> = Token<'src>;
    type Program = parse::Program;
    type Diagnostic = Diagnostic;
    type ParsingOptions = UnstableFeatures;

    fn lex(source: &str) -> Option<Vec<LexedToken<Token<'_>>>> {
        let (tokens, _) = lexer::lex(0, source, 0);

        let tokens = tokens?.into_iter().map(|(token, span)| LexedToken {
            token,
            range: span.start..span.end,
        });

        Some(tokens.collect())
    }

    fn parse(source: &str, options: &UnstableFeatures) -> Parsed<parse::Program, Diagnostic> {
        use simplicityhl::parse::ParseFromStrWithErrors;

        let mut diagnostics = DiagnosticManager::new();
        let program =
            parse::Program::parse_from_str_with_errors(0, source, options, &mut diagnostics);

        Parsed {
            program,
            diagnostics: diagnostics.diagnostics().to_vec(),
        }
    }
}
