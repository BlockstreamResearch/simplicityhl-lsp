use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::Arc;

use tempfile::TempDir;
use tower_lsp_server::UriExt;
use tower_lsp_server::lsp_types::Uri;

use simplicityhl::error::{
    Diagnostic as CompilerDiagnostic, DiagnosticManager, Error as CompilerError,
    Location as CompilerLocation, Span,
};
use simplicityhl::parse::ParseFromStrWithErrors;
use simplicityhl::{UnstableFeatures, parse};
use smplx_build::CONFIG_FILENAME;

use super::sources::UnknownFileKind;
use super::*;

use crate::config::{Settings, Target};
use crate::workspace::WorkspaceState;

fn temp_project(source: &str) -> (TempDir, PathBuf) {
    let temp = TempDir::new().expect("temp dir");
    fs::write(temp.path().join(CONFIG_FILENAME), "").expect("write manifest");
    fs::create_dir(temp.path().join("simf")).expect("create source dir");

    let path = temp.path().join("simf/main.simf");
    fs::write(&path, source).expect("write source");
    (temp, path)
}

fn analyze_in(temp: &TempDir, path: &Path, source: &str, settings: &Settings) -> AnalysisSnapshot {
    AnalysisSnapshot::analyze(source, path, settings, &[temp.path().to_path_buf()])
}

#[test]
fn parse_failure_retains_the_exact_root_source() {
    let temp = tempfile::TempDir::new().unwrap();
    let path = temp.path().join("broken.simf");
    let source = "// 😀\nfn broken() -> u32 ";
    let snapshot = AnalysisSnapshot::analyze(
        source,
        &path,
        &Settings::default(),
        &[temp.path().to_path_buf()],
    );
    let expected_uri = Uri::from_file_path(&path).unwrap();

    assert_eq!(snapshot.text.to_string(), source);
    assert_eq!(snapshot.sources.len(), 1);
    assert_eq!(snapshot.sources[0].uri, expected_uri);
    assert_eq!(snapshot.sources[0].text.to_string(), source);
    assert!(
        snapshot
            .compiler_diagnostics
            .iter()
            .any(|diagnostic| matches!(diagnostic.error(), CompilerError::Syntax { .. }))
    );
}

#[test]
fn renamed_or_deleted_root_updates_analysis_with_a_diagnostic() {
    let temp = tempfile::TempDir::new().unwrap();
    let source_directory = temp.path().join("simf");
    fs::create_dir(&source_directory).unwrap();
    fs::write(temp.path().join(CONFIG_FILENAME), "").unwrap();

    let path = source_directory.join("verifier.simf");
    let renamed = source_directory.join("renamed.simf");
    let source = "fn main() {}\n";
    fs::write(&path, source).unwrap();

    let roots = [temp.path().to_path_buf()];
    let uri = Uri::from_file_path(&path).unwrap();

    let mut workspace = WorkspaceState::default();
    let open = workspace.begin_open(&uri, source, Some(1));
    let initial = AnalysisSnapshot::analyze(source, &path, &Settings::default(), &roots);
    assert!(initial.compiler_diagnostics.is_empty());
    workspace
        .replace_if_current(&uri, initial, open.version, open.generation)
        .expect("initial analysis update");

    fs::rename(&path, &renamed).unwrap();
    let change = workspace
        .begin_change(&uri, source, Some(2))
        .expect("renamed document remains open");
    let missing = AnalysisSnapshot::analyze(source, &path, &Settings::default(), &roots);
    let updates = workspace
        .replace_if_current(&uri, missing, change.version, change.generation)
        .expect("missing source replaces stale analysis");
    let published = updates
        .iter()
        .find(|update| update.uri == uri)
        .expect("root diagnostic update");

    assert_eq!(published.version, Some(2));
    assert!(published.diagnostics.iter().any(|diagnostic| {
        diagnostic
            .message
            .contains("Failed to find library target path")
            && diagnostic.message.contains("verifier.simf")
    }));

    let current = workspace.get(&uri).expect("current missing-file snapshot");
    assert_eq!(current.text.to_string(), source);
    assert_eq!(current.sources[0].uri, uri);

    let moved = AnalysisSnapshot::analyze(source, &renamed, &Settings::default(), &roots);
    assert!(moved.compiler_diagnostics.is_empty());

    fs::remove_file(&renamed).unwrap();
    let deleted = AnalysisSnapshot::analyze(source, &renamed, &Settings::default(), &roots);
    assert!(deleted.compiler_diagnostics.iter().any(|diagnostic| {
        matches!(
            diagnostic.error(),
            CompilerError::CannotParse { msg }
                if msg.contains("Failed to find library target path")
                    && msg.contains("renamed.simf")
        )
    }));
}

#[test]
fn transiently_missing_dependency_source_is_a_root_diagnostic() {
    let temp = tempfile::TempDir::new().unwrap();
    let root = temp.path();
    fs::create_dir_all(root.join("simf")).unwrap();
    fs::create_dir_all(root.join("vendor/library/simf")).unwrap();

    fs::write(
        root.join("Simplex.toml"),
        "[build]\nunstable_features = ['imports']\n[dependencies]\nlibrary = { path = 'vendor/library' }\n",
    )
    .unwrap();
    fs::write(root.join("vendor/library/Simplex.toml"), "").unwrap();
    fs::write(
        root.join("vendor/library/simf/ops.simf"),
        "pub fn verify() {}\n",
    )
    .unwrap();

    let path = root.join("simf/main.simf");
    let source = "use library::ops::verify;\nfn main() { verify(); }\n";
    fs::write(&path, source).unwrap();

    let settings = Settings::default();
    let roots = [root.to_path_buf()];

    let initial = AnalysisSnapshot::analyze(source, &path, &settings, &roots);
    assert!(initial.compiler_diagnostics.is_empty());

    let dependency_source = root.join("vendor/library/simf");
    fs::rename(&dependency_source, root.join("vendor/library/simf.moved")).unwrap();

    let missing = AnalysisSnapshot::analyze(source, &path, &settings, &roots);
    assert_eq!(missing.text.to_string(), source);
    assert_eq!(missing.sources[0].uri, Uri::from_file_path(&path).unwrap());

    let messages = missing
        .compiler_diagnostics
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>();
    assert!(
        missing.compiler_diagnostics.iter().any(|diagnostic| {
            matches!(
                diagnostic.error(),
                CompilerError::CannotParse { msg }
                    if msg.contains("Unable to resolve")
                        && msg.contains("library")
                        && msg.contains("simf")
            )
        }),
        "unexpected diagnostics: {messages:?}"
    );
}

#[test]
fn known_scope_does_not_fall_back_to_root_visible_functions() {
    let source = "fn target() {}\nfn owner() { target(); }\n";
    let mut diagnostics = DiagnosticManager::new();
    let program = parse::Program::parse_from_str_with_errors(
        0,
        source,
        &UnstableFeatures::none(),
        &mut diagnostics,
    )
    .expect("valid program");
    let path = std::env::temp_dir().join("module-scope-test.simf");
    let mut snapshot = AnalysisSnapshot::from_program(&program, source, &path);
    let owner = snapshot
        .functions
        .get_func("owner")
        .expect("owner function")
        .clone();

    assert!(snapshot.resolve_custom_call(&owner, "target").is_some());
    snapshot
        .call_scopes
        .insert(*owner.span(), Arc::new(HashMap::new()));
    assert!(snapshot.resolve_custom_call(&owner, "target").is_none());
}

#[test]
fn valid_program_collects_functions() {
    let source = "fn add(a: u32, b: u32) -> u32 { let (_, sum): (bool, u32) = jet::add_32(a, b); sum }\nfn main() {}";
    let (temp, path) = temp_project(source);
    let snapshot = analyze_in(&temp, &path, source, &Settings::default());

    assert!(
        snapshot.compiler_diagnostics.is_empty(),
        "unexpected diagnostics: {:?}",
        snapshot.compiler_diagnostics
    );
    assert_eq!(snapshot.functions.iter().count(), 2);
}

#[test]
fn library_without_main_keeps_definition_metadata() {
    let source = "fn helper() {}\nfn caller() { helper() }\n";
    let (temp, path) = temp_project(source);
    let snapshot = analyze_in(&temp, &path, source, &Settings::default());

    assert!(snapshot.compiler_diagnostics.is_empty());

    let call_start = source.rfind("helper").expect("helper call");
    let call = snapshot
        .find_related_call(Span::new(0, call_start + 1..call_start + 1))
        .expect("helper call should remain navigable");
    let function = snapshot
        .functions
        .get_func(&call.name().to_string())
        .expect("helper definition");

    assert_eq!(function.name().as_str(), "helper");
    assert_eq!(function.span().file_id, 0);
    assert_eq!(snapshot.sources[0].uri, Uri::from_file_path(path).unwrap());
}

#[test]
fn nested_main_does_not_conflict_with_the_synthetic_entry_point() {
    let source = "mod nested { fn main() {} }\n";
    let (temp, path) = temp_project(source);
    fs::write(
        temp.path().join(CONFIG_FILENAME),
        "[build]\nunstable_features = ['imports']\n",
    )
    .unwrap();
    let snapshot = analyze_in(&temp, &path, source, &Settings::default());

    assert!(!snapshot.compiler_diagnostics.iter().any(|diagnostic| {
        matches!(
            diagnostic.error(),
            CompilerError::FunctionRedefined { name } if name.as_str() == "main"
        )
    }));

    let expected = CompilerError::MainOutOfEntryFile.to_string();
    assert!(snapshot.compiler_diagnostics.iter().any(|diagnostic| {
        matches!(diagnostic.error(), CompilerError::CannotParse { msg } if msg == &expected)
    }));
}

#[test]
fn enum_analysis_respects_the_manifest_features() {
    let source = "enum Choice { Yes, No, }\nfn main() {}\n";
    let (temp, path) = temp_project(source);
    let disabled = analyze_in(&temp, &path, source, &Settings::default());
    assert!(disabled.compiler_diagnostics.iter().any(|diagnostic| {
        matches!(
            diagnostic.error(),
            CompilerError::UnstableFeature {
                feature: simplicityhl::UnstableFeature::Enums
            }
        )
    }));

    fs::write(
        temp.path().join(CONFIG_FILENAME),
        "[build]\nunstable_features = ['enums']\n",
    )
    .unwrap();
    let enabled = analyze_in(&temp, &path, source, &Settings::default());
    assert!(enabled.compiler_diagnostics.is_empty());
}

#[test]
fn file_without_a_manifest_enables_every_unstable_feature() {
    let temp = TempDir::new().unwrap();
    let source = "enum Choice { Yes, No, }\nfn main() {}\n";
    let path = temp.path().join("main.simf");
    fs::write(&path, source).unwrap();

    let snapshot = analyze_in(&temp, &path, source, &Settings::default());

    assert!(snapshot.compiler_diagnostics.is_empty());
}

#[test]
fn dependency_file_uses_its_own_manifest() {
    let (temp, _) = temp_project("fn main() {}\n");
    fs::write(
        temp.path().join(CONFIG_FILENAME),
        "[build]\nunstable_features = ['imports']\n[dependencies]\nfacade = { path = 'facade' }\n",
    )
    .unwrap();
    fs::create_dir_all(temp.path().join("facade/simf")).unwrap();
    fs::write(temp.path().join("facade").join(CONFIG_FILENAME), "").unwrap();

    // Like `simplex build` in `facade`: the root's `imports` doesn't apply.
    let source = "pub use crate::ops::hash;\n";
    let path = temp.path().join("facade/simf/smth.simf");
    let snapshot = analyze_in(&temp, &path, source, &Settings::default());

    assert!(snapshot.compiler_diagnostics.iter().any(|diagnostic| {
        matches!(
            diagnostic.error(),
            CompilerError::UnstableFeature {
                feature: simplicityhl::UnstableFeature::Imports
            }
        )
    }));
}

#[test]
fn missing_dependency_keeps_the_manifest_target() {
    let source = "fn main() {}\n";
    let (temp, path) = temp_project(source);
    fs::write(
        temp.path().join(CONFIG_FILENAME),
        "[project]\ntarget = 'bitcoin'\n[dependencies]\nmath = { path = 'missing' }\n",
    )
    .unwrap();

    let snapshot = analyze_in(&temp, &path, source, &Settings::default());

    assert_eq!(snapshot.target, Target::Bitcoin);
    assert!(!snapshot.compiler_diagnostics.is_empty());
}

#[test]
fn manifest_target_overrides_the_setting() {
    let source = "fn main() { let _: u64 = jet::current_value(); }\n";
    let (temp, path) = temp_project(source);
    fs::write(
        temp.path().join(CONFIG_FILENAME),
        "[project]\ntarget = 'bitcoin'\n",
    )
    .unwrap();
    let settings = Settings::from_json(serde_json::json!({ "target": "elements" })).unwrap();
    let snapshot = analyze_in(&temp, &path, source, &settings);

    assert_eq!(snapshot.target, Target::Bitcoin);
    assert!(
        snapshot.compiler_diagnostics.is_empty(),
        "unexpected diagnostics: {:?}",
        snapshot.compiler_diagnostics
    );
}

#[test]
fn invalid_ast_is_reported_without_discarding_the_snapshot() {
    let source = "fn add(a: u32, b: u32) -> u32 {}\nfn main() {}";
    let (temp, path) = temp_project(source);
    let snapshot = analyze_in(&temp, &path, source, &Settings::default());

    assert!(snapshot.compiler_diagnostics.iter().any(|diagnostic| {
        diagnostic
            .to_string()
            .contains("Expected expression of type `u32`, found type `()`")
    }));
    assert!(snapshot.functions.get_func("add").is_some());
}

#[test]
fn manifest_dependency_and_custom_source_directory_are_resolved() {
    let temp = TempDir::new().unwrap();
    let root = temp.path();
    let write = |path: PathBuf, source: &str| {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, source).unwrap();
    };
    write(
        root.join("Simplex.toml"),
        "[build]\nsrc_dir = 'contracts'\nunstable_features = ['imports']\n[dependencies]\nmath = { path = 'vendor/math' }\n",
    );
    write(root.join("vendor/math/Simplex.toml"), "");
    write(
        root.join("vendor/math/simf/ops.simf"),
        "pub fn double(a: u32) -> u32 { let (_, n): (bool, u32) = jet::add_32(a, a); n }\n",
    );

    let source = "use math::ops::double;\nfn main() { let _: u32 = double(2); }\n";
    let path = root.join("contracts/main.simf");
    write(path.clone(), source);

    let settings = Settings::default();
    let snapshot = AnalysisSnapshot::analyze(source, &path, &settings, &[root.to_path_buf()]);
    assert!(
        snapshot.compiler_diagnostics.is_empty(),
        "unexpected diagnostics: {:?}",
        snapshot.compiler_diagnostics
    );
    assert!(snapshot.functions.get_func("double").is_some());
}

#[test]
fn duplicate_imported_mains_point_to_distinct_direct_and_transitive_uses() {
    let temp = TempDir::new().unwrap();
    let root = temp.path();
    fs::write(
        root.join("Simplex.toml"),
        "[build]\nunstable_features = ['imports']\n",
    )
    .unwrap();
    fs::create_dir(root.join("simf")).unwrap();
    fs::write(
        root.join("simf/first.simf"),
        "pub fn first() {}\nfn main() {}\n",
    )
    .unwrap();
    fs::write(
        root.join("simf/facade.simf"),
        "pub use crate::leaf::second;\n",
    )
    .unwrap();
    fs::write(
        root.join("simf/leaf.simf"),
        "pub fn second() {}\nfn main() {}\n",
    )
    .unwrap();

    let first_import = "use crate::first::first;";
    let second_import = "use crate::facade::second;";
    let source = format!("{first_import}\n{second_import}\nfn main() {{}}\n");
    let path = root.join("simf/main.simf");

    fs::write(&path, &source).unwrap();
    let settings = Settings::default();

    let snapshot = AnalysisSnapshot::analyze(&source, &path, &settings, &[root.to_path_buf()]);
    let diagnostic = snapshot
        .compiler_diagnostics
        .iter()
        .find(|diagnostic| {
            matches!(
                diagnostic.error(),
                CompilerError::FunctionRedefined { name } if name.as_str() == "main"
            )
        })
        .expect("duplicate main diagnostic");
    let CompilerLocation::Code(span) = diagnostic.location() else {
        panic!("duplicate main should point to source code");
    };

    assert_eq!(span.to_slice(&source), Some(first_import));
    assert!(diagnostic.secondary().iter().any(|label| {
        label.span.to_slice(&source) == Some(second_import)
            && label.message.contains("Another imported `main`")
    }));
}

#[test]
fn missing_configured_manifest_is_an_analysis_diagnostic() {
    let source = "fn main() {}\n";
    let (temp, path) = temp_project(source);

    let mut settings = Settings::default();
    settings.project.simplex.manifest_path = "nowhere/Simplex.toml".to_string();
    let snapshot = analyze_in(&temp, &path, source, &settings);

    assert!(snapshot.compiler_diagnostics.iter().any(|diagnostic| {
        diagnostic
            .to_string()
            .contains("Simplex manifest was not found")
    }));
}

fn invalid_program_on_parsing() -> &'static str {
    "fn add(a: u32, b: u32) -> u32 "
}

fn parse_program(
    source: &str,
    path: &Path,
    settings: &Settings,
    workspace_roots: &[PathBuf],
) -> (Vec<CompilerDiagnostic>, Option<AnalysisSnapshot>) {
    let snapshot = AnalysisSnapshot::analyze(source, path, settings, workspace_roots);
    let mut syntax_diagnostics = DiagnosticManager::new();

    let parsed = parse::Program::parse_from_str_with_errors(
        0,
        source,
        &settings.compiler_options(None).unstable_features(),
        &mut syntax_diagnostics,
    )
    .is_some();

    let diagnostics = snapshot.compiler_diagnostics.clone();

    (diagnostics, parsed.then_some(snapshot))
}

#[test]
fn duplicate_imported_main_points_to_the_import() {
    let temp = TempDir::new().expect("temp dir");
    let root = temp.path();
    fs::write(
        root.join("Simplex.toml"),
        "[build]\nunstable_features = ['imports']\n",
    )
    .expect("write manifest");
    fs::create_dir(root.join("simf")).expect("create source dir");
    fs::write(
        root.join("simf/library.simf"),
        "pub fn helper() {}\nfn main() {}\n",
    )
    .expect("write imported module");

    let import = "use crate::library::helper;";
    let source = format!("{import}\nfn main() {{}}\n");
    let path = root.join("simf/main.simf");
    fs::write(&path, &source).expect("write entry file");
    let settings = Settings::default();

    let (errors, _) = parse_program(&source, &path, &settings, &[root.to_path_buf()]);
    let duplicate_main = errors
        .iter()
        .find(|error| {
            matches!(
                error.error(),
                CompilerError::FunctionRedefined { name } if name.as_str() == "main"
            )
        })
        .expect("duplicate main diagnostic");

    let CompilerLocation::Code(span) = duplicate_main.location() else {
        panic!("duplicate main should point to source code");
    };
    assert_eq!(span.to_slice(&source), Some(import));
}

#[test]
fn test_parse_program_invalid_parse() {
    let (temp, path) = temp_project(invalid_program_on_parsing());
    let (err, doc) = parse_program(
        invalid_program_on_parsing(),
        &path,
        &Settings::default(),
        &[temp.path().to_path_buf()],
    );
    match err
        .first()
        .expect("program should produce an error")
        .error()
        .clone()
    {
        CompilerError::Syntax { .. } => {}
        _ => panic!("Expected `Syntax` error"),
    }

    assert!(doc.is_none(), "Expected no document to return");
}

fn invalid_program_on_ast() -> &'static str {
    "fn add(a: u32, b: u32) -> u32 {}
     fn main() {}"
}

#[test]
#[ignore = "TODO we need to also create a file with a path so that could work"]
fn test_parse_program_invalid_ast() {
    let (temp, path) = temp_project(invalid_program_on_ast());
    let (err, doc) = parse_program(
        invalid_program_on_ast(),
        &path,
        &Settings::default(),
        &[temp.path().to_path_buf()],
    );
    assert!(
        err.first()
            .expect("program should produce an error")
            .to_string()
            .contains("Expected expression of type `u32`, found type `()`"),
        "Expected error on return type"
    );
    assert!(doc.is_some(), "Expected problem in AST build, not parse");
}

#[test]
fn file_kind_comes_from_the_extension_case_insensitively() {
    use FileKind::{Arguments, Program, Simplicity, Witness};

    for (path, kind) in [
        ("contract.simf", Some(Program)),
        ("contract.wit", Some(Witness)),
        ("contract.args", Some(Arguments)),
        ("contract.simpl", Some(Simplicity)),
        ("contract.SIMPL", Some(Simplicity)),
        ("contract.simpl.json", None),
        ("simpl", None),
    ] {
        assert_eq!(FileKind::try_from(Path::new(path)).ok(), kind, "{path}");
    }
}

#[test]
fn file_kind_parses_from_an_extension_and_a_uri() {
    let uri = Uri::from_str("file:///dir/P2PK.WIT").unwrap();
    let untitled = "untitled:Untitled-1".parse::<Uri>().expect("URI");

    assert_eq!("args".parse(), Ok(FileKind::Arguments));
    assert_eq!(".args".parse::<FileKind>(), Err(UnknownFileKind));

    assert_eq!(FileKind::try_from(&uri), Ok(FileKind::Witness));
    assert_eq!(FileKind::try_from(&untitled), Err(UnknownFileKind));
}
