use std::path::Path;

use tower_lsp_server::lsp_types::{Diagnostic, DiagnosticSeverity, Position, Range};

use simplicityhl::ast::ElementsJetHinter;

use crate::langs::simf::TemplateAst;

use super::validation::WitnessFileKind;
use super::*;

const PROGRAM: &str = "fn main() {
    assert!(jet::eq_32(param::LIMIT, witness::A));
    assert!(jet::eq_16(param::SMALL, witness::B));
}";

/// Diagnostics for `text`, read as the file at `path`, checked against `program`.
fn check_against_program(text: &str, path: &str, program: &str) -> Vec<Diagnostic> {
    let abi = TemplateAst::new(program, Box::new(ElementsJetHinter::new()))
        .expect("program compiles")
        .generate_abi_meta()
        .expect("ABI");
    validate_against_program(text, Path::new(path), &abi)
}

fn range(line: u32, start: u32, end: u32) -> Range {
    Range::new(Position::new(line, start), Position::new(line, end))
}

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
fn file_kind_comes_from_the_extension_case_insensitively() {
    use WitnessFileKind::{Arguments, Witness};

    for (path, kind) in [
        ("contract.wit", Some(Witness)),
        ("contract.args.WiT", Some(Witness)),
        ("contract.args", Some(Arguments)),
        ("contract.wit.ARGS", Some(Arguments)),
        ("contract.simf", None),
        ("contract.wit.json", None),
        ("contract", None),
    ] {
        let path = Path::new(path);
        assert_eq!(WitnessFileKind::from_path(path), kind, "{path:?}");
        assert_eq!(is_witness_file(path), kind.is_some(), "{path:?}");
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

#[test]
fn programs_are_matched_by_file_name() {
    for (uri, program) in [
        ("file:///dir/p2pk.args", Some("file:///dir/p2pk.simf")),
        ("file:///dir/p2pk.WIT", Some("file:///dir/p2pk.simf")),
        (
            "file:///v1.0/last_will.inherit.wit",
            Some("file:///v1.0/last_will.inherit.simf"),
        ),
        // The editor's encoding is kept, so the result matches its URI for the program.
        (
            "file:///c%3A/my%20dir/p2pk.wit",
            Some("file:///c%3A/my%20dir/p2pk.simf"),
        ),
        // Only witness and arguments files belong to a program.
        ("file:///dir/p2pk.simf", None),
        ("file:///v1.0/contract", None),
        ("file:///dir/.wit", None),
    ] {
        let program_of = program_uri(&uri.parse().expect("valid URI"));

        assert_eq!(
            program_of.as_ref().map(|uri| uri.as_str()),
            program,
            "{uri}"
        );
    }
}

#[test]
fn arguments_and_witnesses_are_checked_against_their_own_declarations() {
    let arguments = r#"{"LIMIT":"1","SMALL":{"value":"2","type":"u16"}}"#;
    let witness = r#"{"A":"1","B":{"value":"2","type":"u16"}}"#;

    for (text, path, expected) in [
        (arguments, "p.args", &[][..]),
        (witness, "p.wit", &[]),
        (
            witness,
            "p.args",
            &[
                "Parameter `LIMIT` is missing an argument",
                "Parameter `SMALL` is missing an argument",
            ],
        ),
        (
            arguments,
            "p.wit",
            &["Missing witness for `A`", "Missing witness for `B`"],
        ),
    ] {
        let messages: Vec<_> = check_against_program(text, path, PROGRAM)
            .into_iter()
            .map(|diagnostic| diagnostic.message)
            .collect();

        assert_eq!(messages, expected, "{path}: {text}");
    }
}

#[test]
fn every_mismatch_is_reported_at_its_key() {
    // `"A"` is also a value, a brace sits inside a string, and the emoji is wider in UTF-8
    // than in UTF-16.
    let text = "{\"B\":{\"value\":\"1\",\"type\":\"u32\"},\n\"NOTE\":\"{😀\",\"ALSO\":\"A\",\"A\":\"true\"}";
    let diagnostics = check_against_program(text, "p.wit", PROGRAM);
    let [a, b] = diagnostics.as_slice() else {
        panic!("expected two diagnostics: {diagnostics:?}");
    };

    assert!(
        a.message.starts_with("`A` is declared as `u32`:"),
        "{}",
        a.message
    );
    assert_eq!(
        b.message,
        "Witness `B` was declared with type `u16` but its assigned value is of type `u32`"
    );
    assert_eq!((a.range, b.range), (range(1, 24, 27), range(0, 1, 4)));
}

#[test]
fn missing_names_are_reported_at_the_opening_brace() {
    let diagnostics = check_against_program("\n {\"A\":\"1\"}", "p.wit", PROGRAM);
    let [missing] = diagnostics.as_slice() else {
        panic!("expected one diagnostic: {diagnostics:?}");
    };

    assert_eq!(missing.message, "Missing witness for `B`");
    assert_eq!(missing.range, range(1, 1, 2));
}

#[test]
fn fields_of_typed_values_are_not_mistaken_for_names() {
    let program = "fn main() { let a: u32 = witness::A; let b: u32 = witness::value; }";
    let text = "{\"A\":{\"value\":\"1\",\"type\":\"u32\"},\n\"value\":\"true\"}";

    let diagnostics = check_against_program(text, "p.wit", program);
    let [value] = diagnostics.as_slice() else {
        panic!("expected one diagnostic: {diagnostics:?}");
    };

    assert_eq!(value.range, range(1, 0, 7));
}
