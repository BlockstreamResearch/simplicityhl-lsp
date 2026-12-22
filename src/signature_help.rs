use tower_lsp_server::lsp_types::{
    self, MarkupContent, MarkupKind, ParameterInformation, ParameterLabel, Position, SignatureHelp,
    SignatureInformation,
};

use crate::analysis::{AnalysisSnapshot, Functions};
use crate::completion;
use crate::error::LspError;
use crate::langs::LangProcessor;
use crate::langs::simf::parse::CallName;
use crate::langs::simf::{Simf, Token};
use crate::text::position_to_offset;

pub fn at(
    snapshot: &AnalysisSnapshot,
    functions: &Functions,
    position: Position,
) -> Result<Option<SignatureHelp>, LspError> {
    let line_index = usize::try_from(position.line)?;
    let source_line = snapshot
        .text
        .get_line(line_index)
        .ok_or_else(|| LspError::Internal("Line not found".to_string()))?;
    if usize::try_from(position.character)?
        > source_line.chars().map(char::len_utf16).sum::<usize>()
    {
        return Ok(None);
    }

    let cursor = position_to_offset(position, &snapshot.text)?;
    let before_cursor = snapshot
        .text
        .get_byte_slice(..cursor)
        .ok_or_else(|| LspError::Internal("Cursor is outside the document".to_string()))?;
    let Some((function_name, active_parameter)) = call_context(&before_cursor.to_string()) else {
        return Ok(None);
    };

    let signature = if let Some(jet_name) = function_name.strip_prefix("jet::") {
        completion::jet::template(snapshot.target, jet_name)
            .as_ref()
            .map(signature_information)
    } else if let Some((function, documentation)) = functions.get(&function_name) {
        Some(signature_information(&completion::function_to_template(
            function,
            documentation,
        )))
    } else {
        builtin_signature(&function_name)
    };

    Ok(signature.map(|signature| SignatureHelp {
        signatures: vec![signature],
        active_signature: Some(0),
        active_parameter: Some(active_parameter),
    }))
}

/// Find the innermost call left open at the end of `text`, and its active argument.
///
/// The search may cross lines, but not the start of the statement or block it ends in, so an
/// unclosed `(` of an earlier statement doesn't count.
fn call_context(text: &str) -> Option<(String, u32)> {
    // The lexer gives up on an unknown character at the very end of its input.
    let text = format!("{text}\n");
    let tokens: Vec<Token> = Simf::lex(&text)?
        .into_iter()
        .map(|lexed| lexed.token)
        .collect();

    let mut parenthesis_depth = 0;
    let mut bracket_depth = 0;
    let mut angle_depth = 0;
    let mut brace_depth = 0;
    let mut comma_count = 0;
    for (index, token) in tokens.iter().enumerate().rev() {
        match token {
            Token::RParen => parenthesis_depth += 1,
            Token::LParen if parenthesis_depth > 0 => parenthesis_depth -= 1,
            Token::LParen => {
                return function_name(&tokens[..index]).map(|name| (name, comma_count));
            }
            Token::RBracket => bracket_depth += 1,
            Token::LBracket if bracket_depth > 0 => bracket_depth -= 1,
            Token::RAngle => angle_depth += 1,
            Token::LAngle if angle_depth > 0 => angle_depth -= 1,
            Token::RBrace => brace_depth += 1,
            Token::LBrace if brace_depth > 0 => brace_depth -= 1,
            // The start of the statement or item the cursor is in.
            Token::LBrace
            | Token::Semi
            | Token::Let
            | Token::Fn
            | Token::Type
            | Token::Const
            | Token::Use
            | Token::Mod
            | Token::Enum
            | Token::Pub
                if brace_depth == 0 =>
            {
                return None;
            }
            Token::Comma
                if parenthesis_depth == 0
                    && bracket_depth == 0
                    && angle_depth == 0
                    && brace_depth == 0 =>
            {
                comma_count += 1;
            }
            _ => {}
        }
    }
    None
}

/// The name of the function called by `tokens`, which end before its `(`, without generic
/// arguments.
fn function_name(tokens: &[Token]) -> Option<String> {
    match without_generic_arguments(tokens)?.last()? {
        Token::Ident(name) | Token::Macro(name) => Some((*name).to_string()),
        Token::Jet(name) => Some(format!("jet::{name}")),
        _ => None,
    }
}

/// `tokens` without the generic arguments they end with, if any, and the `::` before them, as
/// in `fold::<f, 2>`.
fn without_generic_arguments<'a, 'src>(tokens: &'a [Token<'src>]) -> Option<&'a [Token<'src>]> {
    let [.., Token::RAngle] = tokens else {
        return Some(tokens);
    };

    let mut depth = 0;
    let open = tokens.iter().rposition(|token| {
        depth += match token {
            Token::RAngle => 1,
            Token::LAngle => -1,
            _ => 0,
        };
        depth == 0
    })?;

    let before = &tokens[..open];
    Some(before.strip_suffix(&[Token::DoubleColon]).unwrap_or(before))
}

fn signature_information(template: &completion::types::FunctionTemplate) -> SignatureInformation {
    SignatureInformation {
        label: format!(
            "fn {}({}) -> {}",
            template.display_name,
            template.args.join(", "),
            template.return_type
        ),
        documentation: (!template.description.is_empty()).then(|| {
            lsp_types::Documentation::MarkupContent(MarkupContent {
                kind: MarkupKind::Markdown,
                value: template.description.clone(),
            })
        }),
        parameters: Some(
            template
                .args
                .iter()
                .cloned()
                .map(|label| ParameterInformation {
                    label: ParameterLabel::Simple(label),
                    documentation: None,
                })
                .collect(),
        ),
        active_parameter: None,
    }
}

fn builtin_signature(name: &str) -> Option<SignatureInformation> {
    use simplicityhl::str::AliasName;
    use simplicityhl::types::AliasedType;

    let generic = AliasedType::from(AliasName::from_str_unchecked("T"));
    let call = match name {
        "unwrap_left" => CallName::UnwrapLeft(generic.clone()),
        "unwrap_right" => CallName::UnwrapRight(generic.clone()),
        "unwrap" => CallName::Unwrap,
        "is_none" => CallName::IsNone(generic),
        "assert!" => CallName::Assert,
        "panic!" => CallName::Panic,
        "dbg!" => CallName::Debug,
        _ => return None,
    };
    completion::builtin::match_callname(&call)
        .as_ref()
        .map(signature_information)
}

#[cfg(test)]
mod tests {
    use tower_lsp_server::UriExt;

    use super::*;

    fn assert_call_contexts(cases: &[(&str, Option<(&str, u32)>)]) {
        for (text, expected) in cases {
            assert_eq!(
                call_context(text),
                expected.map(|(name, index)| (name.to_string(), index)),
                "{text:?}"
            );
        }
    }

    #[test]
    fn extracts_callable_names() {
        assert_call_contexts(&[
            ("foo(", Some(("foo", 0))),
            ("my_func(", Some(("my_func", 0))),
            ("jet::add_32(", Some(("jet::add_32", 0))),
            ("fold::<f, 8>(", Some(("fold", 0))),
            ("unwrap_left::<u8>(", Some(("unwrap_left", 0))),
            ("<u32>::into(", Some(("into", 0))),
            ("assert!(", Some(("assert!", 0))),
            ("let x = foo(", Some(("foo", 0))),
            ("é; fold::<f, 8>(", Some(("fold", 0))),
            ("(", None),
        ]);
    }

    #[test]
    fn finds_nested_call_context_and_active_parameter() {
        assert_call_contexts(&[
            ("foo(", Some(("foo", 0))),
            ("foo(a, ", Some(("foo", 1))),
            ("foo(a, b, ", Some(("foo", 2))),
            ("outer(inner(x), ", Some(("outer", 1))),
            ("outer(inner(x, ", Some(("inner", 1))),
            ("foo((a, b), [c, d], fold::<f, 2>(e), ", Some(("foo", 3))),
            ("jet::add_32(a, ", Some(("jet::add_32", 1))),
            ("add(é, ", Some(("add", 1))),
            ("sum(日本, ", Some(("sum", 1))),
            ("f(éé", Some(("f", 0))),
            ("let x = 5", None),
        ]);
    }

    #[test]
    fn finds_calls_split_across_lines() {
        assert_call_contexts(&[
            ("let x: u32 = add(\n", Some(("add", 0))),
            ("let x: u32 = add(\n    1,\n    ", Some(("add", 1))),
            (
                "let x: u32 = add( // first (\n    1, // second, third\n",
                Some(("add", 1)),
            ),
            ("let x: u32 = add(\n    1, /* ( */\n", Some(("add", 1))),
            (
                "add(1, {\n    let y: u32 = 2;\n    y\n}, ",
                Some(("add", 2)),
            ),
            ("match x {\n    Left(a) => add(a, ", Some(("add", 1))),
            (
                "add(match x {\n    Left(a) => a,\n    Right(b) => b,\n}, ",
                Some(("add", 1)),
            ),
            ("unwrap_left::<Either<u8, u16>>(", Some(("unwrap_left", 0))),
            ("add(1, /", Some(("add", 1))),
            ("add(1, x.", Some(("add", 1))),
        ]);
    }

    #[test]
    fn ignores_calls_left_open_by_earlier_statements() {
        assert_call_contexts(&[
            (
                "let a: u32 = jet::add_32(1,  // unfinished\nlet b: u32 = 5;\n",
                None,
            ),
            ("let a: u32 = add(1, 2);\n", None),
            ("add(1,\nfn main() {\n    ", None),
            ("add(1, {\n    ", None),
            ("// add(1,\n", None),
            ("let a: u32 = add(1,\nlet b: u32 = ", None),
            ("let a: u32 = add(1,\nfn bar() -> u32 ", None),
            ("add(1,\ntype T = u32", None),
            ("let a: u32 = add(1, // 2,\n", Some(("add", 1))),
        ]);
    }

    #[test]
    fn signature_help_finds_a_call_on_an_earlier_line() {
        let source =
            "fn main() {\n    let x: u32 = jet::add_32(\n        1,\n        \n    );\n}\n";
        let snapshot = AnalysisSnapshot::new(
            tower_lsp_server::lsp_types::Uri::from_file_path(
                std::env::temp_dir().join("signature.simf"),
            )
            .unwrap(),
            ropey::Rope::from_str(source),
        );
        let help = at(&snapshot, &snapshot.functions, Position::new(3, 8))
            .expect("valid cursor")
            .expect("jet signature");

        assert_eq!(help.active_parameter, Some(1));
        assert!(help.signatures[0].label.starts_with("fn add_32("));
    }

    #[test]
    fn utf16_cursor_selects_the_exact_line_prefix() {
        let source = "😀 jet::add_32(1, ";
        let snapshot = AnalysisSnapshot::new(
            tower_lsp_server::lsp_types::Uri::from_file_path(
                std::env::temp_dir().join("signature.simf"),
            )
            .unwrap(),
            ropey::Rope::from_str(source),
        );
        let help = at(&snapshot, &snapshot.functions, Position::new(0, 18))
            .expect("valid UTF-16 cursor")
            .expect("jet signature");

        assert_eq!(help.active_parameter, Some(1));
        assert!(help.signatures[0].label.starts_with("fn add_32("));
        assert!(at(&snapshot, &snapshot.functions, Position::new(0, 1)).is_err());
        assert!(
            at(&snapshot, &snapshot.functions, Position::new(0, 19))
                .unwrap()
                .is_none()
        );
    }
}
