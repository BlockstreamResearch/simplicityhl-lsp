use tower_lsp_server::lsp_types::Position;

use super::*;

#[test]
fn recognizes_input_file_extensions_case_insensitively() {
    for path in [
        "contract.wit",
        "contract.branch.WiT",
        "contract.args",
        "contract.ARGS",
    ] {
        assert!(is_input_file(Path::new(path)), "{path}");
    }
    for path in ["contract.simf", "contract.wit.json", "contract"] {
        assert!(!is_input_file(Path::new(path)), "{path}");
    }
}

#[test]
fn accepts_bare_and_explicit_values_without_a_contract() {
    for text in [
        "{}",
        r#"{"AMOUNT":"42"}"#,
        r#"{"AMOUNT":{"value":"42","type":"u32"}}"#,
        r#"{"ACTION":"Action::Inherit()","AMOUNT":{"value":"42","type":"u32"}}"#,
    ] {
        assert!(diagnostics(text).is_empty(), "{text}");
    }
}

#[test]
fn reports_the_compilers_json_and_input_errors() {
    for (text, expected) in [
        ("[]", "a map with string keys"),
        (r#"{"AMOUNT":42}"#, "a value string or a map"),
        (
            r#"{"AMOUNT":{"value":42,"type":"u32"}}"#,
            "expected a borrowed string",
        ),
        (r#"{"AMOUNT":{"value":"42"}}"#, "missing field `type`"),
        (r#"{"AMOUNT":{"type":"u32"}}"#, "missing field `value`"),
        (
            r#"{"AMOUNT":{"value":"42","type":"UnknownType"}}"#,
            "UnknownType",
        ),
        (
            r#"{"AMOUNT":{"value":"256","type":"u8"}}"#,
            "Integer parsing error",
        ),
        (
            r#"{"AMOUNT":"42","\u0041MOUNT":"43"}"#,
            "Name `AMOUNT` is assigned twice",
        ),
        (r#"{"AMOUNT":]}"#, "JSON syntax error: expected value"),
    ] {
        let diagnostics = diagnostics(text);
        let [diagnostic] = diagnostics.as_slice() else {
            panic!("expected one diagnostic for {text}: {diagnostics:?}");
        };
        assert!(
            diagnostic.message.contains(expected),
            "{}",
            diagnostic.message
        );
        assert_eq!(diagnostic.severity, Some(DiagnosticSeverity::ERROR));
        assert_eq!(diagnostic.source.as_deref(), Some("simplicityhl"));
    }
}

#[test]
fn syntax_diagnostics_use_utf16_columns_and_cover_whole_characters() {
    let after_emoji = &diagnostics("{\n  \"LABEL\": \"😀\", ]\n}")[0];
    assert_eq!(
        after_emoji.range,
        Range::new(Position::new(1, 17), Position::new(1, 18))
    );

    let on_emoji = &diagnostics(r#"{"AMOUNT":😀}"#)[0];
    assert_eq!(
        on_emoji.range,
        Range::new(Position::new(0, 10), Position::new(0, 12))
    );
}

#[test]
fn incomplete_input_points_to_the_end_of_the_document() {
    for (text, position) in [
        ("", Position::new(0, 0)),
        ("{\r\n  \"A\": \"😀\"", Position::new(1, 11)),
        ("{\"A\":\"😀\",\n", Position::new(1, 0)),
    ] {
        let diagnostic = &diagnostics(text)[0];
        assert!(diagnostic.message.starts_with("JSON syntax error: EOF"));
        assert_eq!(diagnostic.range, Range::new(position, position));
    }
}
