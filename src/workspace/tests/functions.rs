use tower_lsp_server::lsp_types::Uri;

use crate::workspace::WorkspaceState;

use super::{Project, finish, open};

/// Sorted names from `functions_for_typing`.
fn typing_names(state: &WorkspaceState, uri: &Uri) -> Vec<String> {
    let mut names = state
        .functions_for_typing(uri)
        .expect("root analysis")
        .iter()
        .map(|function| function.name().to_string())
        .collect::<Vec<_>>();
    names.sort_unstable();
    names
}

#[test]
fn unparsed_text_keeps_the_last_known_functions_for_typing_only() {
    let project = Project::new();
    let file = project.file("main.simf", "fn add() {}\nfn main() {}\n");
    let mut state = WorkspaceState::default();
    open(&mut state, &project, &file, &file.source, 1);

    // Two broken versions in a row, as when typing.
    for text in ["fn add() {}\nfn main() { a", "fn add() {}\nfn main() { ad"] {
        let ticket = state.begin_change(&file.uri, text, None).expect("open");
        finish(&mut state, &project, &ticket).expect("current ticket");

        assert_eq!(typing_names(&state, &file.uri), ["add", "main"]);
        // Navigation, hover and the outline read these, and their spans would be stale.
        let snapshot = state.get(&file.uri).expect("root analysis");
        assert_eq!(snapshot.functions.iter().count(), 0);
    }
}

#[test]
fn functions_deleted_while_the_file_did_not_parse_are_gone_once_it_parses() {
    let project = Project::new();
    let file = project.file("main.simf", "fn add() {}\nfn main() {}\n");
    let mut state = WorkspaceState::default();
    open(&mut state, &project, &file, &file.source, 1);

    let ticket = state
        .begin_change(&file.uri, "fn main() { a", Some(2))
        .expect("open");
    finish(&mut state, &project, &ticket).expect("current ticket");
    assert_eq!(typing_names(&state, &file.uri), ["add", "main"]);

    let ticket = state
        .begin_change(&file.uri, "fn main() {}\n", Some(3))
        .expect("open");
    finish(&mut state, &project, &ticket).expect("current ticket");
    assert_eq!(typing_names(&state, &file.uri), ["main"]);
}

#[test]
fn a_file_that_parses_without_functions_keeps_none() {
    let project = Project::new();
    let file = project.file("main.simf", "fn add() {}\nfn main() {}\n");
    let mut state = WorkspaceState::default();
    open(&mut state, &project, &file, &file.source, 1);

    let ticket = state.begin_change(&file.uri, "", Some(2)).expect("open");
    finish(&mut state, &project, &ticket).expect("current ticket");

    assert!(typing_names(&state, &file.uri).is_empty());
}

#[test]
fn a_type_error_keeps_the_imported_functions_its_use_declarations_name() {
    let project = Project::new();
    project.file(
        "math.simf",
        "pub fn double(a: u32) -> u32 { a }\npub fn triple(a: u32) -> u32 { a }\n",
    );
    let header = "use crate::math::{double as d, triple};\n";
    let source = format!("{header}fn main() {{}}\n");
    let file = project.file("main.simf", &source);
    let mut state = WorkspaceState::default();
    open(&mut state, &project, &file, &source, 1);
    assert_eq!(
        typing_names(&state, &file.uri),
        ["double", "main", "triple"]
    );

    let steps = [
        (
            format!("{header}fn main() {{\n    d\n}}\n"),
            ["double", "main", "triple"].as_slice(),
        ),
        (
            format!("{header}fn main() {{\n    d(\n}}\n"),
            &["double", "main", "triple"],
        ),
        (
            format!("{header}fn main() {{\n    d\n}}\n"),
            &["double", "main", "triple"],
        ),
        ("fn main() {\n    d\n}\n".to_string(), &["main"]),
    ];
    for (version, (text, expected)) in (2..).zip(steps) {
        let ticket = state
            .begin_change(&file.uri, &text, Some(version))
            .expect("open");
        finish(&mut state, &project, &ticket).expect("current ticket");
        assert_eq!(typing_names(&state, &file.uri), expected, "{text:?}");
    }
}

#[test]
fn a_type_error_does_not_keep_an_own_function_that_shares_a_name_with_a_use() {
    let project = Project::new();
    project.file("types.simf", "pub type foo = u32;\n");
    let source = "use crate::types::foo;\nfn foo() {}\nfn main() {\n    foo();\n}\n";
    let file = project.file("main.simf", source);
    let mut state = WorkspaceState::default();
    open(&mut state, &project, &file, source, 1);
    assert_eq!(typing_names(&state, &file.uri), ["foo", "main"]);

    let text = "use crate::types::foo;\nfn bar() {}\nfn main() {\n    foo();\n}\n";
    let ticket = state.begin_change(&file.uri, text, Some(2)).expect("open");
    finish(&mut state, &project, &ticket).expect("current ticket");
    assert_eq!(typing_names(&state, &file.uri), ["bar", "main"]);
}

#[test]
fn an_import_that_resolves_to_something_else_drops_the_old_function() {
    let project = Project::new();
    let math = project.file("math.simf", "pub fn double(a: u32) -> u32 { a }\n");
    let source = "use crate::math::double;\nfn main() {}\n";
    let file = project.file("main.simf", source);
    let mut state = WorkspaceState::default();
    open(&mut state, &project, &file, source, 1);
    assert_eq!(typing_names(&state, &file.uri), ["double", "main"]);

    std::fs::write(&math.path, "pub type double = u32;\n").expect("library source");
    let ticket = state
        .begin_change(&file.uri, source, Some(2))
        .expect("open");
    finish(&mut state, &project, &ticket).expect("current ticket");

    let snapshot = state.get(&file.uri).expect("root analysis");
    assert!(
        snapshot.compiler_diagnostics.is_empty(),
        "{:?}",
        snapshot.compiler_diagnostics
    );
    assert_eq!(typing_names(&state, &file.uri), ["main"]);
}

#[test]
fn closing_a_file_forgets_its_functions() {
    let project = Project::new();
    let file = project.file("main.simf", "fn add() {}\nfn main() {}\n");
    let mut state = WorkspaceState::default();
    open(&mut state, &project, &file, &file.source, 1);

    let generation = state.begin_close(&file.uri).expect("open document");
    state
        .remove_if_current(&file.uri, generation)
        .expect("current close");
    open(&mut state, &project, &file, "fn main() { a", 1);

    assert!(typing_names(&state, &file.uri).is_empty());
}
