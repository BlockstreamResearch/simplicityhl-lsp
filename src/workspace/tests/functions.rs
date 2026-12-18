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
