use std::path::Path;

use tower_lsp_server::lsp_types::{DiagnosticSeverity, Position, Range};

use super::*;

#[test]
fn validates_witness_shape_and_required_fields() {
    let cases = [
        ("[]", "expected a map with string keys"),
        (
            r#"{"amount": 1}"#,
            r#"expected a value string or a map with "value" and "type" fields"#,
        ),
        (r#"{"amount":{"type":"u32"}}"#, "missing field `value`"),
        (r#"{"amount":{"value":"1"}}"#, "missing field `type`"),
    ];

    for (text, expected) in cases {
        let message = &validate(text)[0].message;
        assert!(message.contains(expected), "{message}");
    }
    assert!(validate(r#"{"amount":{"value":"1","type":"u32"}}"#).is_empty());
}

#[test]
fn key_diagnostics_use_utf16_columns() {
    let text = r#"{"😀":{"value":1,"type":"u32"},"amount":{"value":1}}"#;
    let diagnostic = validate(text)
        .into_iter()
        .find(|item| item.message.contains("found '😀'"))
        .expect("invalid name diagnostic");

    assert_eq!(
        diagnostic.range,
        Range::new(Position::new(0, 4), Position::new(0, 5))
    );
}

#[test]
fn key_diagnostics_point_to_top_level_escaped_keys() {
    let text = r#"{"first":{"value":"1","type":"u32"},"a\"😀":{"value":1}}"#;
    let key_end = text.rfind(r#"":{"#).expect("top-level key");
    let expected_column = text[..key_end].encode_utf16().count();
    let diagnostic = validate(text)
        .into_iter()
        .find(|item| item.message.contains(r#"found '"'"#))
        .expect("invalid name diagnostic");

    assert_eq!(
        diagnostic.range,
        Range::new(
            Position::new(0, u32::try_from(expected_column).unwrap()),
            Position::new(0, u32::try_from(expected_column + 1).unwrap()),
        )
    );
}

#[test]
fn duplicate_decoded_keys_point_past_the_second_member() {
    let text = r#"{"\u0061":{"value":"1","type":"u32"},"a":{"value":"1","type":"u32"}}"#;
    let member_end = text.rfind('}').expect("end of the second member");
    let expected_column = text[..member_end].encode_utf16().count();
    let diagnostic = validate(text)
        .into_iter()
        .find(|item| item.message.contains("Name `a` is assigned twice"))
        .expect("duplicate name diagnostic");

    assert_eq!(
        diagnostic.range,
        Range::new(
            Position::new(0, u32::try_from(expected_column).unwrap()),
            Position::new(0, u32::try_from(expected_column + 1).unwrap()),
        )
    );
}

#[test]
fn syntax_diagnostics_use_utf16_columns_and_json_lines() {
    let diagnostic = &validate("{\n  \"LABEL\": \"😀\", ]\n}")[0];

    assert!(diagnostic.message.starts_with("JSON syntax error:"));
    assert_eq!(
        diagnostic.range,
        Range::new(Position::new(1, 17), Position::new(1, 18))
    );
}

#[test]
fn recognizes_witness_file_extensions_case_insensitively() {
    for path in [
        "contract.wit",
        "contract.branch.WiT",
        "contract.args",
        "contract.ARGS",
    ] {
        assert!(is_witness_file(Path::new(path)), "{path}");
    }

    for path in ["contract.simf", "contract.wit.json", "contract"] {
        assert!(!is_witness_file(Path::new(path)), "{path}");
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
        assert!(validate(text).is_empty(), "{text}");
    }
}

#[test]
fn reports_invalid_values_and_types() {
    let cases = [
        (
            r#"{"amount":{"value":1,"type":"u32"}}"#,
            "expected a borrowed string",
        ),
        (
            r#"{"amount":{"value":"1","type":"UnknownType"}}"#,
            "UnknownType",
        ),
        (
            r#"{"amount":{"value":"256","type":"u8"}}"#,
            "Integer parsing error",
        ),
    ];

    for (text, expected) in cases {
        let diagnostics = validate(text);
        assert_eq!(diagnostics.len(), 1, "{text}: {diagnostics:?}");

        let diagnostic = &diagnostics[0];
        assert!(
            diagnostic
                .message
                .starts_with("Invalid SimplicityHL input:"),
            "{}",
            diagnostic.message
        );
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
fn syntax_diagnostics_cover_whole_characters() {
    let diagnostic = &validate(r#"{"amount":😀}"#)[0];

    assert_eq!(
        diagnostic.range,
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
        let diagnostic = &validate(text)[0];

        assert!(diagnostic.message.starts_with("JSON syntax error: EOF"));
        assert_eq!(diagnostic.range, Range::new(position, position));
    }
}
