mod support;

use std::fs;

use serde_json::{Value, json};
use tempfile::TempDir;

use support::{LspProcess, file_uri};

#[test]
fn initialize_response_matches_the_public_protocol_fixture() {
    let root = TempDir::new().expect("workspace");
    let root_uri = file_uri(root.path());
    let expected: Value = serde_json::from_str(include_str!("fixtures/initialize_result.json"))
        .expect("initialize fixture");
    let mut server = LspProcess::spawn();

    let response = server.initialize(&root_uri, &json!({}));

    assert_eq!(response.get("result"), Some(&expected));
    assert!(response.get("error").is_none());
    server.shutdown();
}

#[test]
fn witness_diagnostics_follow_document_versions_over_stdio() {
    let root = TempDir::new().expect("workspace");
    let root_uri = file_uri(root.path());
    let witness_uri = file_uri(&root.path().join("contract.wit"));
    let mut server = LspProcess::spawn();
    server.initialize(&root_uri, &json!({}));

    server.notify(
        "textDocument/didOpen",
        &json!({
            "textDocument": {
                "uri": witness_uri,
                "languageId": "simplicityhl-witness",
                "version": 1,
                "text": r#"{"amount":{"value":"1"}}"#
            }
        }),
    );
    let invalid = server.diagnostics(&witness_uri, 1);
    assert!(
        invalid["params"]["diagnostics"]
            .as_array()
            .is_some_and(|items| items.iter().any(|item| item["message"]
                .as_str()
                .is_some_and(|message| message.contains("missing field `type`"))))
    );

    server.notify(
        "textDocument/didChange",
        &json!({
            "textDocument": { "uri": witness_uri, "version": 2 },
            "contentChanges": [{ "text": r#"{"amount":{"value":"1","type":"u32"}}"# }]
        }),
    );
    let valid = server.diagnostics(&witness_uri, 2);
    assert_eq!(valid["params"]["diagnostics"], json!([]));
    server.shutdown();
}

#[test]
fn argument_diagnostics_follow_document_versions_over_stdio() {
    let root = TempDir::new().expect("workspace");
    let root_uri = file_uri(root.path());
    let arguments_uri = file_uri(&root.path().join("contract.args"));

    let mut server = LspProcess::spawn();
    server.initialize(&root_uri, &json!({}));

    server.notify(
        "textDocument/didOpen",
        &json!({
            "textDocument": {
                "uri": arguments_uri,
                "languageId": "simplicityhl-arguments",
                "version": 1,
                "text": r#"{"LIMIT":"42","LIMIT":"43"}"#
            }
        }),
    );

    let invalid = server.diagnostics(&arguments_uri, 1);
    let diagnostics = invalid["params"]["diagnostics"]
        .as_array()
        .expect("diagnostic array");

    assert_eq!(diagnostics.len(), 1, "{invalid}");
    assert_eq!(diagnostics[0]["severity"], 1);
    assert_eq!(diagnostics[0]["source"], "simplicityhl");
    assert!(
        diagnostics[0]["message"]
            .as_str()
            .is_some_and(|message| message.contains("Name `LIMIT` is assigned twice"))
    );

    server.notify(
        "textDocument/didChange",
        &json!({
            "textDocument": { "uri": arguments_uri, "version": 2 },
            "contentChanges": [{ "text": r#"{"LIMIT":"42"}"# }]
        }),
    );

    let valid = server.diagnostics(&arguments_uri, 2);
    assert_eq!(valid["params"]["diagnostics"], json!([]));
    server.shutdown();
}

#[test]
fn witness_diagnostics_follow_the_program_over_stdio() {
    let program = |ty: &str| format!("fn main() {{ let a: {ty} = witness::A; }}");
    let root = TempDir::new().expect("workspace");
    let program_path = root.path().join("contract.simf");

    fs::write(&program_path, program("u32")).expect("write program");

    let program_uri = file_uri(&program_path);
    let witness_uri = file_uri(&root.path().join("contract.wit"));

    let mut server = LspProcess::spawn();
    server.initialize(&file_uri(root.path()), &json!({}));

    let open = |uri: &str, text: &str| json!({ "textDocument": { "uri": uri, "languageId": "", "version": 1, "text": text } });
    let expect_mismatches = |server: &mut LspProcess, count: usize| {
        let published = server.diagnostics(&witness_uri, 1);
        let items = published["params"]["diagnostics"].as_array();
        assert_eq!(items.map(Vec::len), Some(count), "{published}");
    };

    // The program is not open, so its declarations come from the disk.
    let witness = r#"{"A":{"value":"1","type":"u16"}}"#;
    server.notify("textDocument/didOpen", &open(&witness_uri, witness));
    expect_mismatches(&mut server, 1);

    // Unsaved edits of the program update the diagnostics of its open files.
    server.notify("textDocument/didOpen", &open(&program_uri, &program("u16")));
    expect_mismatches(&mut server, 0);

    // Closing the program discards the edits, so the version on disk applies again.
    server.notify(
        "textDocument/didClose",
        &json!({ "textDocument": { "uri": program_uri } }),
    );
    expect_mismatches(&mut server, 1);

    server.shutdown();
}

#[test]
fn incomplete_import_completion_survives_parse_failure_and_respects_the_feature_gate() {
    let root = TempDir::new().expect("workspace");
    fs::create_dir_all(root.path().join("simf")).expect("root source directory");
    fs::create_dir_all(root.path().join("deps/merkle/simf")).expect("dependency source directory");
    fs::write(root.path().join("deps/merkle/Simplex.toml"), "").expect("dependency manifest");
    let dependency = root.path().join("deps/merkle/simf/tree.simf");
    fs::write(&dependency, "pub fn root() {}\n").expect("dependency source");
    let dependency = fs::canonicalize(dependency).expect("canonical dependency source");
    let source = "/* 😀 */ use merkle::";
    let root_path = root.path().join("simf/main.simf");
    fs::write(&root_path, source).expect("root source");
    let root_uri = file_uri(root.path());
    let document_uri = file_uri(&root_path);
    let position = source.encode_utf16().count();

    let request_completion = |features: &str| {
        fs::write(
            root.path().join("Simplex.toml"),
            format!("[build]\nunstable_features = [{features}]\n[dependencies]\nmerkle = {{ path = 'deps/merkle' }}\n"),
        )
        .expect("root manifest");
        let mut server = LspProcess::spawn();
        server.initialize(&root_uri, &json!({}));
        server.notify(
            "textDocument/didOpen",
            &json!({
                "textDocument": {
                    "uri": document_uri,
                    "languageId": "simplicityhl",
                    "version": 1,
                    "text": source
                }
            }),
        );
        let _diagnostics = server.diagnostics(&document_uri, 1);
        let response = server.request(
            2,
            "textDocument/completion",
            &json!({
                "textDocument": { "uri": document_uri },
                "position": { "line": 0, "character": position }
            }),
        );
        server.shutdown();
        response
    };

    let disabled = request_completion("");

    assert!(disabled["error"].is_null(), "{disabled}");
    assert!(disabled["result"].is_null(), "{disabled}");

    let enabled = request_completion("'imports'");

    assert_eq!(
        enabled["result"],
        json!([{
            "label": "tree",
            "kind": 9,
            "detail": format!("Module file `{}`", dependency.display())
        }])
    );
    assert!(enabled["error"].is_null(), "{enabled}");
}

fn text_document_position(uri: &str, line: u32, character: u32) -> Value {
    json!({
        "textDocument": { "uri": uri },
        "position": { "line": line, "character": character }
    })
}

/// Labels offered by completion at a position.
fn completion_labels(server: &mut LspProcess, uri: &str, line: u32, character: u32) -> Vec<String> {
    let position = text_document_position(uri, line, character);
    let completion = server.request(2, "textDocument/completion", &position);
    completion["result"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| item["label"].as_str().map(str::to_string))
        .collect()
}

/// The label of the signature that signature help shows at a position.
fn signature_label(
    server: &mut LspProcess,
    uri: &str,
    line: u32,
    character: u32,
) -> Option<String> {
    let position = text_document_position(uri, line, character);
    let signature = server.request(3, "textDocument/signatureHelp", &position);
    signature["result"]["signatures"][0]["label"]
        .as_str()
        .map(str::to_string)
}

#[test]
fn completion_and_signature_help_keep_functions_while_the_file_does_not_parse() {
    let root = TempDir::new().expect("workspace");
    let source_dir = root.path().join("simf");
    fs::create_dir(&source_dir).expect("source directory");
    fs::write(
        root.path().join("Simplex.toml"),
        "[build]\nunstable_features = ['imports']\n",
    )
    .expect("manifest");
    fs::write(
        source_dir.join("math.simf"),
        "pub fn double(a: u32) -> u32 { a }\n",
    )
    .expect("library source");

    let source = |line: &str| {
        format!(
            "use crate::math::double;\nfn add(a: u32, b: u32) -> u32 {{ a }}\nfn main() {{\n{line}\n    let x: u32 = 1;\n}}\n"
        )
    };
    let path = source_dir.join("main.simf");
    fs::write(&path, source("")).expect("source");

    let mut server = LspProcess::spawn();
    server.initialize(&file_uri(root.path()), &json!({}));
    let uri = file_uri(&path);
    server.notify(
        "textDocument/didOpen",
        &json!({
            "textDocument": {
                "uri": uri,
                "languageId": "simplicityhl",
                "version": 1,
                "text": source("")
            }
        }),
    );
    let opened = server.diagnostics(&uri, 1);
    assert_eq!(opened["params"]["diagnostics"], json!([]));

    let add = "fn add(a: u32, b: u32) -> u32";
    let double = "fn double(a: u32) -> u32";
    let cases = [
        ("    ad", 6, None),
        ("    add(1, ", 11, Some(add)),
        ("    double(", 11, Some(double)),
    ];
    for (version, (line, character, signature)) in (2..).zip(cases) {
        server.notify(
            "textDocument/didChange",
            &json!({
                "textDocument": { "uri": uri, "version": version },
                "contentChanges": [{ "text": source(line) }]
            }),
        );
        let broken = server.diagnostics(&uri, version);
        assert_ne!(broken["params"]["diagnostics"], json!([]), "{line}");

        let label = signature_label(&mut server, &uri, 3, character);
        assert_eq!(label.as_deref(), signature, "{line}");

        // The start of the next line, where an identifier may be typed.
        let labels = completion_labels(&mut server, &uri, 4, 4);
        for name in ["add", "double"] {
            assert!(
                labels.iter().any(|label| label == name),
                "{name} after {line}: {labels:?}"
            );
        }
    }
    server.shutdown();
}

#[cfg(unix)]
#[test]
fn formatting_replaces_the_unsaved_buffer_with_simfmt_output() {
    let root = TempDir::new().expect("workspace");
    let simfmt = root.path().join("simfmt");
    let written = std::process::Command::new("sh")
        .args([
            "-c",
            r#"printf '#!/bin/sh\nsed "s/(){/() {/"\n' > "$0" && chmod 755 "$0""#,
        ])
        .arg(&simfmt)
        .status()
        .expect("fake simfmt");
    assert!(written.success());
    let document_uri = file_uri(&root.path().join("main.simf"));

    // Multi-byte text on the last line checks the edit ends at the UTF-16 document end.
    let source = "fn main(){}\n// 😀";
    let mut server = LspProcess::spawn();
    server.initialize(
        &file_uri(root.path()),
        &json!({ "simplicityhl": { "formatter": { "path": simfmt } } }),
    );
    server.notify(
        "textDocument/didOpen",
        &json!({
            "textDocument": {
                "uri": document_uri,
                "languageId": "simplicityhl",
                "version": 1,
                "text": source
            }
        }),
    );

    let response = server.request(
        2,
        "textDocument/formatting",
        &json!({
            "textDocument": { "uri": document_uri },
            "options": { "tabSize": 4, "insertSpaces": true }
        }),
    );

    assert_eq!(
        response["result"],
        json!([{
            "range": {
                "start": { "line": 0, "character": 0 },
                "end": { "line": 1, "character": 5 }
            },
            "newText": "fn main() {}\n// 😀"
        }]),
        "{response}"
    );
    server.shutdown();
}

#[test]
fn saving_a_file_reanalyzes_the_open_files_that_import_it() {
    let root = TempDir::new().expect("workspace");
    let source_dir = root.path().join("simf");
    fs::create_dir(&source_dir).expect("source directory");
    fs::write(
        root.path().join("Simplex.toml"),
        "[build]\nunstable_features = ['imports']\n",
    )
    .expect("manifest");
    let library = source_dir.join("b.simf");
    let one_parameter = "pub fn check(x: u32) -> u32 { x }\n";
    let two_parameters = "pub fn check(x: u32, y: u32) -> u32 { x }\n";
    fs::write(&library, one_parameter).expect("library source");
    let main = source_dir.join("a.simf");
    let main_text = "use crate::b::check;\nfn main() { let y: u32 = check(1); }\n";
    fs::write(&main, main_text).expect("source");

    // No watched-file events: the client didn't offer them, as for files outside the
    // workspace folders.
    let mut server = LspProcess::spawn();
    server.initialize(&file_uri(root.path()), &json!({}));
    let (main_uri, library_uri) = (file_uri(&main), file_uri(&library));
    for (uri, text) in [(&main_uri, main_text), (&library_uri, one_parameter)] {
        server.notify(
            "textDocument/didOpen",
            &json!({
                "textDocument": {
                    "uri": uri,
                    "languageId": "simplicityhl",
                    "version": 1,
                    "text": text
                }
            }),
        );
    }
    let opened = server.diagnostics(&main_uri, 1);
    assert_eq!(opened["params"]["diagnostics"], json!([]));

    let save_library = |server: &mut LspProcess, version: i32, text: &str| {
        fs::write(&library, text).expect("library source");
        server.notify(
            "textDocument/didChange",
            &json!({
                "textDocument": { "uri": library_uri, "version": version },
                "contentChanges": [{ "text": text }]
            }),
        );
        server.notify(
            "textDocument/didSave",
            &json!({ "textDocument": { "uri": library_uri }, "text": text }),
        );
        server.diagnostics(&main_uri, 1)["params"]["diagnostics"].clone()
    };

    let broken = save_library(&mut server, 2, two_parameters);
    assert!(
        broken.as_array().is_some_and(|items| !items.is_empty()),
        "{broken}"
    );
    let fixed = save_library(&mut server, 3, one_parameter);
    assert_eq!(fixed, json!([]));
    server.shutdown();
}

fn assert_diagnostics_use_opened_uri(root: &TempDir, document_uri: &str) {
    let root_uri = file_uri(root.path());
    let source = "fn main() -> u32 { false }\n";
    let mut server = LspProcess::spawn();
    server.initialize(&root_uri, &json!({}));
    server.notify(
        "textDocument/didOpen",
        &json!({
            "textDocument": {
                "uri": document_uri,
                "languageId": "simplicityhl",
                "version": 1,
                "text": source
            }
        }),
    );
    let diagnostics = server.diagnostics(document_uri, 1);
    assert_eq!(diagnostics["params"]["uri"], document_uri);
    assert!(
        diagnostics["params"]["diagnostics"]
            .as_array()
            .is_some_and(|items| !items.is_empty()),
        "{diagnostics}"
    );
    server.shutdown();
}

#[test]
fn diagnostics_preserve_a_dot_segment_editor_uri() {
    let root = TempDir::new().expect("workspace");
    fs::create_dir_all(root.path().join("simf")).expect("source directory");
    fs::write(root.path().join("Simplex.toml"), "").expect("manifest");
    fs::write(
        root.path().join("simf/main.simf"),
        "fn main() -> u32 { false }\n",
    )
    .expect("source");
    let document_uri = format!("{}/simf/../simf/main.simf", file_uri(root.path()));

    assert_diagnostics_use_opened_uri(&root, &document_uri);
}

#[cfg(unix)]
#[test]
fn diagnostics_preserve_a_symlink_editor_uri() {
    let root = TempDir::new().expect("workspace");
    fs::create_dir_all(root.path().join("simf")).expect("source directory");
    fs::write(root.path().join("Simplex.toml"), "").expect("manifest");
    let source_path = root.path().join("simf/main.simf");
    fs::write(&source_path, "fn main() -> u32 { false }\n").expect("source");
    let alias_path = root.path().join("main-link.simf");
    std::os::unix::fs::symlink(source_path, &alias_path).expect("source symlink");
    let document_uri = file_uri(&alias_path);

    assert_diagnostics_use_opened_uri(&root, &document_uri);
}

#[test]
fn definition_resolves_imports_and_calls_across_non_crate_reexports_over_stdio() {
    let root = TempDir::new().expect("workspace");
    fs::create_dir_all(root.path().join("simf")).expect("root source directory");
    fs::create_dir_all(root.path().join("deps/merkle/simf")).expect("dependency source directory");
    fs::create_dir_all(root.path().join("deps/facade/simf")).expect("facade source directory");
    fs::create_dir_all(root.path().join("deps/leaf/simf")).expect("leaf source directory");
    fs::write(
        root.path().join("Simplex.toml"),
        "[build]\nunstable_features = ['imports']\n[dependencies]\nmerkle = { path = 'deps/merkle' }\nfacade = { path = 'deps/facade' }\n",
    )
    .expect("root manifest");
    fs::write(root.path().join("deps/merkle/Simplex.toml"), "").expect("dependency manifest");
    fs::write(
        root.path().join("deps/facade/Simplex.toml"),
        "[dependencies]\nleaf = { path = '../leaf' }\n",
    )
    .expect("facade manifest");
    fs::write(root.path().join("deps/leaf/Simplex.toml"), "").expect("leaf manifest");
    let merkle = root.path().join("deps/merkle/simf/build_root.simf");
    let leaf = root.path().join("deps/leaf/simf/ops.simf");
    fs::write(&merkle, "pub fn get_root() {}\npub fn hash() {}\n").expect("merkle source");
    fs::write(
        root.path().join("deps/facade/simf/smth.simf"),
        "pub use leaf::ops::hash;\n",
    )
    .expect("facade source");
    fs::write(&leaf, "pub fn hash() {}\n").expect("leaf source");
    let source = "use merkle::build_root::{get_root, hash as and_hash};\nuse facade::smth::hash as or_hash;\nfn main() { get_root(); and_hash(); or_hash(); }\n";
    let root_path = root.path().join("simf/main.simf");
    fs::write(&root_path, source).expect("root source");
    let root_uri = file_uri(root.path());
    let document_uri = file_uri(&root_path);
    let merkle_uri = file_uri(&fs::canonicalize(merkle).expect("canonical merkle source"));
    let leaf_uri = file_uri(&fs::canonicalize(leaf).expect("canonical leaf source"));
    let mut server = LspProcess::spawn();
    server.initialize(&root_uri, &json!({}));
    server.notify(
        "textDocument/didOpen",
        &json!({
            "textDocument": {
                "uri": document_uri,
                "languageId": "simplicityhl",
                "version": 1,
                "text": source
            }
        }),
    );
    let diagnostics = server.diagnostics(&document_uri, 1);
    assert_eq!(diagnostics["params"]["diagnostics"], json!([]));

    let lines = source.lines().collect::<Vec<_>>();
    let merkle_root = json!({
        "uri": merkle_uri,
        "range": {
            "start": { "line": 0, "character": 0 },
            "end": { "line": 0, "character": 20 }
        }
    });
    let merkle_hash = json!({
        "uri": merkle_uri,
        "range": {
            "start": { "line": 1, "character": 0 },
            "end": { "line": 1, "character": 16 }
        }
    });
    let leaf_hash = json!({
        "uri": leaf_uri,
        "range": {
            "start": { "line": 0, "character": 0 },
            "end": { "line": 0, "character": 16 }
        }
    });
    let cases = [
        ("original import", 0, "get_root", &merkle_root),
        ("aliased original import", 0, "hash as", &merkle_hash),
        ("import alias", 0, "and_hash", &merkle_hash),
        ("transitive original import", 1, "hash as", &leaf_hash),
        ("transitive import alias", 1, "or_hash", &leaf_hash),
        ("original call", 2, "get_root", &merkle_root),
        ("aliased call", 2, "and_hash", &merkle_hash),
        ("transitive reexport call", 2, "or_hash", &leaf_hash),
    ];
    for (index, (label, line, needle, expected)) in cases.into_iter().enumerate() {
        let character = lines[line].find(needle).expect("definition token");
        let response = server.request(
            i32::try_from(index).expect("request id") + 2,
            "textDocument/definition",
            &json!({
                "textDocument": { "uri": document_uri },
                "position": { "line": line, "character": character + 1 }
            }),
        );
        assert_eq!(&response["result"], expected, "{label}");
        assert!(response["error"].is_null(), "{label}: {response}");
    }
    server.shutdown();
}

#[test]
fn references_on_a_built_in_list_each_call_once_from_every_open_file() {
    const MATH: &str = "\
pub fn add() {
    let a: u32 = 1;
    let b: u32 = <u32>::into(a);
}
";
    // Imports `add` twice, so its analysis holds the `into` call in `add` twice.
    const MAIN: &str = "\
use crate::math::{add as plus, add as plus2};

fn main() {
    plus();
    plus2();

    let c: u32 = 2;
    let d: u32 = <u32>::into(c);
}
";
    const OTHER: &str = "\
fn other() {
    let e: u32 = 3;
    let f: u32 = <u32>::into(e);
}
";

    let root = TempDir::new().expect("workspace");
    let root_path = root.path().canonicalize().expect("canonical workspace");
    let source_dir = root_path.join("simf");
    fs::create_dir(&source_dir).expect("source directory");
    fs::write(
        root_path.join("Simplex.toml"),
        "[build]\nunstable_features = ['imports']\n",
    )
    .expect("manifest");
    for (name, text) in [
        ("math.simf", MATH),
        ("main.simf", MAIN),
        ("other.simf", OTHER),
    ] {
        fs::write(source_dir.join(name), text).expect("source");
    }
    let uri = |name: &str| file_uri(&source_dir.join(name));

    // `math.simf` stays closed: `main.simf` reads it from disk.
    let mut server = LspProcess::spawn();
    server.initialize(&file_uri(&root_path), &json!({}));
    for (name, text) in [("main.simf", MAIN), ("other.simf", OTHER)] {
        server.notify(
            "textDocument/didOpen",
            &json!({
                "textDocument": {
                    "uri": uri(name),
                    "languageId": "simplicityhl",
                    "version": 1,
                    "text": text
                }
            }),
        );
        server.diagnostics(&uri(name), 1);
    }

    let response = server.request(
        2,
        "textDocument/references",
        &json!({
            "textDocument": { "uri": uri("main.simf") },
            "position": { "line": 7, "character": 25 },
            "context": { "includeDeclaration": false }
        }),
    );

    let mut found = response["result"]
        .as_array()
        .expect("locations")
        .iter()
        .map(|location| location["uri"].as_str().expect("uri").to_string())
        .collect::<Vec<_>>();
    found.sort_unstable();
    let mut expected = ["math.simf", "main.simf", "other.simf"].map(uri).to_vec();
    expected.sort_unstable();
    assert_eq!(found, expected, "{response}");
    server.shutdown();
}

#[test]
fn target_setting_change_reanalyzes_open_documents_and_switches_jet_docs() {
    let root = TempDir::new().expect("workspace");
    fs::create_dir_all(root.path().join("simf")).expect("source directory");

    let source = "fn main() {\n    assert!(jet::le_64(1000, jet::current_value()));\n}\n";
    let path = root.path().join("simf/main.simf");
    fs::write(&path, source).expect("source");

    let document_uri = file_uri(&path);
    let mut server = LspProcess::spawn();
    server.initialize(&file_uri(root.path()), &json!({}));

    server.notify(
        "textDocument/didOpen",
        &json!({
            "textDocument": {
                "uri": document_uri,
                "languageId": "simplicityhl",
                "version": 1,
                "text": source
            }
        }),
    );
    let elements = server.diagnostics(&document_uri, 1);

    assert!(
        elements["params"]["diagnostics"][0]["message"]
            .as_str()
            .is_some_and(|message| message.contains("Jet `current_value` does not exist")),
        "{elements}"
    );

    server.notify(
        "workspace/didChangeConfiguration",
        &json!({ "settings": { "simplicityhl": { "target": "bitcoin" } } }),
    );
    let bitcoin = server.diagnostics(&document_uri, 1);

    assert_eq!(bitcoin["params"]["diagnostics"], json!([]));

    let hover = server.request(
        2,
        "textDocument/hover",
        &json!({
            "textDocument": { "uri": document_uri },
            "position": { "line": 1, "character": 36 }
        }),
    );
    let contents = hover
        .pointer("/result/contents/value")
        .and_then(Value::as_str);

    assert!(
        contents.is_some_and(|text| text.contains("fn current_value() -> u64")),
        "{hover}"
    );

    server.shutdown();
}
