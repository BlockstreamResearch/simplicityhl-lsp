use tower_lsp_server::lsp_types::Position;

use crate::navigation::ReferenceTarget;
use crate::workspace::WorkspaceState;

use super::{Project, identity, store};

#[test]
fn references_exclude_unrelated_same_named_functions() {
    let project = Project::new();
    let source = "fn helper() {}\nfn main() { helper(); }\n";
    let first = project.file("first.simf", source);
    let second = project.file("second.simf", source);
    let mut state = WorkspaceState::default();
    store(&mut state, &project, &first, source, Some(1));
    store(&mut state, &project, &second, source, Some(1));

    let references = state.find_references_to(&identity(&state, &first.uri, "helper"));

    assert_eq!(references.len(), 1);
    assert_eq!(references[0].uri, first.uri);
    assert_ne!(references[0].uri, second.uri);
}

#[test]
fn references_follow_aliases_to_one_definition_across_roots() {
    let project = Project::new();
    project.file("shared.simf", "pub fn target() {}\n");
    let first = project.file(
        "first.simf",
        "use crate::shared::target as alpha;\nfn main() { alpha(); }\n",
    );
    let second = project.file(
        "second.simf",
        "use crate::shared::target as beta;\nfn main() { beta(); }\n",
    );
    let mut state = WorkspaceState::default();
    store(&mut state, &project, &first, &first.source, Some(1));
    store(&mut state, &project, &second, &second.source, Some(1));

    let references = state.find_references_to(&identity(&state, &first.uri, "alpha"));

    assert_eq!(references.len(), 2);
    assert_eq!(references[0].uri, first.uri);
    assert_eq!(references[1].uri, second.uri);
}

#[test]
fn references_deduplicate_shared_dependency_locations() {
    let project = Project::new();
    let shared = project.file(
        "shared.simf",
        "pub fn target() {}\npub fn invoke() { target(); }\n",
    );
    let source = "use crate::shared::{target, invoke};\nfn main() { target(); invoke(); }\n";
    let first = project.file("first.simf", source);
    let second = project.file("second.simf", source);
    let mut state = WorkspaceState::default();
    store(&mut state, &project, &first, source, Some(1));
    store(&mut state, &project, &second, source, Some(1));

    let references = state.find_references_to(&identity(&state, &first.uri, "target"));

    assert_eq!(references.len(), 3);
    assert_eq!(
        references
            .iter()
            .filter(|location| location.uri == shared.uri)
            .count(),
        1
    );
    assert!(references.iter().any(|location| location.uri == first.uri));
    assert!(references.iter().any(|location| location.uri == second.uri));
}

#[test]
fn dependency_references_use_the_owning_module_scope() {
    let project = Project::new();
    project.file("a.simf", "pub fn target() {}\n");
    let second_dependency = project.file(
        "b.simf",
        "pub fn target() {}\npub fn wrapper() { target(); }\n",
    );
    let root = project.file(
        "main.simf",
        "use crate::a::target;\nuse crate::b::wrapper;\nfn main() { target(); wrapper(); }\n",
    );
    let mut state = WorkspaceState::default();
    store(&mut state, &project, &root, &root.source, Some(1));

    let references = state.find_references_to(&identity(&state, &root.uri, "target"));

    assert_eq!(references.len(), 1);
    assert_eq!(references[0].uri, root.uri);
    assert!(
        !references
            .iter()
            .any(|location| location.uri == second_dependency.uri)
    );
}

#[test]
fn built_in_references_list_each_call_once_from_every_open_file() {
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

    let project = Project::new();
    let math = project.file("math.simf", MATH);
    let main = project.file("main.simf", MAIN);
    let other = project.file("other.simf", OTHER);

    let mut state = WorkspaceState::default();
    store(&mut state, &project, &main, MAIN, Some(1));
    store(&mut state, &project, &other, OTHER, Some(1));

    let snapshot = state.get(&main.uri).expect("root analysis");
    let Some(ReferenceTarget::Name(into)) = snapshot
        .reference_target(Position::new(7, 25))
        .expect("valid position")
    else {
        panic!("`into` is a built-in call");
    };
    let references = state.find_calls_named(into);

    let files = references
        .iter()
        .map(|location| &location.uri)
        .collect::<Vec<_>>();
    let mut expected = vec![&math.uri, &main.uri, &other.uri];
    expected.sort_unstable_by_key(|uri| uri.as_str());
    assert_eq!(files, expected);
}
