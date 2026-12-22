use std::fs;

use tempfile::TempDir;
use tower_lsp_server::lsp_types::{Position, SemanticToken};

use simplicityhl::UnstableFeatures;

use crate::analysis::AnalysisSnapshot;
use crate::config::Settings;
use crate::langs::LangProcessor;
use crate::langs::simf::Simf;
use crate::semantic_tokens::TokenType::{
    Enum, EnumMember, Function, Namespace, Parameter, Type, Variable,
};
use crate::semantic_tokens::{TOKEN_TYPES, TokenModifiers, TokenType};
use crate::text::position_to_offset;

use super::*;

fn snapshot(source: &str) -> AnalysisSnapshot {
    let parsed = Simf::parse(source, &UnstableFeatures::all());
    let program = parsed
        .program
        .unwrap_or_else(|| panic!("source should parse: {:?}", parsed.diagnostics));

    AnalysisSnapshot::from_program(
        &program,
        source,
        &std::env::temp_dir().join("semantic_tokens.simf"),
    )
}

/// Analyze `main.simf` with `source`, next to `lib.simf` with `library`.
fn analyze_with_library(source: &str, library: &str) -> AnalysisSnapshot {
    let project = TempDir::new().unwrap();
    let directory = project.path().join("simf");
    let path = directory.join("main.simf");

    fs::create_dir(&directory).unwrap();
    fs::write(
        project.path().join("Simplex.toml"),
        "[build]\nunstable_features = ['imports', 'enums']\n",
    )
    .unwrap();
    fs::write(directory.join("lib.simf"), library).unwrap();
    fs::write(&path, source).unwrap();

    AnalysisSnapshot::analyze(
        source,
        &path,
        &Settings::default(),
        &[project.path().to_path_buf()],
    )
}

/// Every token of `snapshot` in order, with its text in `source`.
fn describe<'a>(
    snapshot: &AnalysisSnapshot,
    source: &'a str,
) -> Vec<(&'a str, TokenType, TokenModifiers)> {
    let program = snapshot.program.as_ref().expect("source parsed");
    let mut start = Position::default();

    tokens(program, &snapshot.text, &snapshot.import_kinds)
        .iter()
        .map(|token| {
            if token.delta_line > 0 {
                start = Position::new(start.line + token.delta_line, 0);
            }
            start.character += token.delta_start;

            let end = Position::new(start.line, start.character + token.length);
            let [start, end] =
                [start, end].map(|position| position_to_offset(position, &snapshot.text).unwrap());

            (
                &source[start..end],
                TOKEN_TYPES[token.token_type as usize],
                modifiers(token),
            )
        })
        .collect()
}

fn modifiers(token: &SemanticToken) -> TokenModifiers {
    [
        TokenModifiers::None,
        TokenModifiers::Declaration,
        TokenModifiers::DeclarationAndDefinition,
        TokenModifiers::Readonly,
    ]
    .into_iter()
    .find(|modifiers| *modifiers as u32 == token.token_modifiers_bitset)
    .expect("known set of modifiers")
}

#[test]
fn splits_generic_callable_components() {
    let source = "\
fn consume_budget(acc: u32, item: u32) -> u32 { acc }
fn main() { /* 😀 keeps UTF-16 columns honest */ array_fold::<consume_budget, 320>(0, true); }
";
    let described = describe(&snapshot(source), source);

    assert_eq!(
        described,
        [
            (
                "consume_budget",
                Function,
                TokenModifiers::DeclarationAndDefinition
            ),
            ("acc", Parameter, TokenModifiers::Declaration),
            ("item", Parameter, TokenModifiers::Declaration),
            ("acc", Parameter, TokenModifiers::None),
            ("main", Function, TokenModifiers::DeclarationAndDefinition),
            ("array_fold", Function, TokenModifiers::None),
            ("consume_budget", Function, TokenModifiers::None),
        ]
    );
}

#[test]
fn bounds_each_builtin_to_its_identifier() {
    let source = "\
fn step() {}
fn main() {
    fold::<step, 2>(0, 0);
    for_while::<step>(0);
    unwrap_left::<u32>(0);
    <u32>::into(0);
    jet::add_32(0, 0);
    assert!(true);
}
";
    let described = describe(&snapshot(source), source);

    assert_eq!(
        described,
        [
            ("step", Function, TokenModifiers::DeclarationAndDefinition),
            ("main", Function, TokenModifiers::DeclarationAndDefinition),
            ("fold", Function, TokenModifiers::None),
            ("step", Function, TokenModifiers::None),
            ("for_while", Function, TokenModifiers::None),
            ("step", Function, TokenModifiers::None),
            ("unwrap_left", Function, TokenModifiers::None),
            ("into", Function, TokenModifiers::None),
            ("jet", Namespace, TokenModifiers::None),
            ("add_32", Function, TokenModifiers::None),
            ("assert!", Function, TokenModifiers::None),
        ]
    );
}

#[test]
fn marks_names_by_what_they_name() {
    let source = "\
type Amount = u64;
fn add_fee(amount: Amount, fee: Amount) -> Amount {
    let (carry, total): (bool, u64) = jet::add_64(amount, fee);
    assert!(jet::eq_1(<bool>::into(carry), 0));
    total
}
fn main() {
    let total: Amount = add_fee(witness::AMOUNT, param::FEE);
}
";
    let described = describe(&snapshot(source), source);

    assert_eq!(
        described,
        [
            ("Amount", Type, TokenModifiers::Declaration),
            (
                "add_fee",
                Function,
                TokenModifiers::DeclarationAndDefinition
            ),
            ("amount", Parameter, TokenModifiers::Declaration),
            ("Amount", Type, TokenModifiers::None),
            ("fee", Parameter, TokenModifiers::Declaration),
            ("Amount", Type, TokenModifiers::None),
            ("Amount", Type, TokenModifiers::None),
            ("carry", Variable, TokenModifiers::Declaration),
            ("total", Variable, TokenModifiers::Declaration),
            ("jet", Namespace, TokenModifiers::None),
            ("add_64", Function, TokenModifiers::None),
            ("amount", Parameter, TokenModifiers::None),
            ("fee", Parameter, TokenModifiers::None),
            ("assert!", Function, TokenModifiers::None),
            ("jet", Namespace, TokenModifiers::None),
            ("eq_1", Function, TokenModifiers::None),
            ("into", Function, TokenModifiers::None),
            ("carry", Variable, TokenModifiers::None),
            ("total", Variable, TokenModifiers::None),
            ("main", Function, TokenModifiers::DeclarationAndDefinition),
            ("total", Variable, TokenModifiers::Declaration),
            ("Amount", Type, TokenModifiers::None),
            ("add_fee", Function, TokenModifiers::None),
            ("AMOUNT", Variable, TokenModifiers::Readonly),
            ("FEE", Variable, TokenModifiers::Readonly),
        ]
    );
}

#[test]
fn marks_enums_and_their_variants() {
    let source = "\
enum Action { Refresh(Key, u8), Cold }
type Key = u256;
fn main() {
    let action: Action = Action::Refresh(0, 1);
    match action {
        Action::Cold => (),
        Action::Refresh(key: Key, count: u8) => use_key(key),
    }
}
";
    let described = describe(&snapshot(source), source);

    assert_eq!(
        described,
        [
            ("Action", Enum, TokenModifiers::Declaration),
            ("Refresh", EnumMember, TokenModifiers::Declaration),
            ("Key", Type, TokenModifiers::None),
            ("Cold", EnumMember, TokenModifiers::Declaration),
            ("Key", Type, TokenModifiers::Declaration),
            ("main", Function, TokenModifiers::DeclarationAndDefinition),
            ("action", Variable, TokenModifiers::Declaration),
            ("Action", Enum, TokenModifiers::None),
            ("Action", Enum, TokenModifiers::None),
            ("Refresh", EnumMember, TokenModifiers::None),
            ("action", Variable, TokenModifiers::None),
            ("Action", Enum, TokenModifiers::None),
            ("Cold", EnumMember, TokenModifiers::None),
            ("Action", Enum, TokenModifiers::None),
            ("Refresh", EnumMember, TokenModifiers::None),
            ("key", Variable, TokenModifiers::Declaration),
            ("Key", Type, TokenModifiers::None),
            ("count", Variable, TokenModifiers::Declaration),
            ("use_key", Function, TokenModifiers::None),
            ("key", Variable, TokenModifiers::None),
        ]
    );
}

/// A name takes the kind of the innermost binding at that point.
#[test]
fn follows_shadowing_and_block_scopes() {
    let source = "\
fn f(a: u32) -> u32 {
    let a: u32 = { let a: u32 = a; a };
    a
}
fn g(a: u32) -> u32 {
    let b: u32 = { let a: u32 = 1; a };
    a
}
";
    let described = describe(&snapshot(source), source);
    let uses = described
        .into_iter()
        .filter(|(_, _, modifiers)| *modifiers == TokenModifiers::None)
        .collect::<Vec<_>>();

    assert_eq!(
        uses,
        [
            ("a", Parameter, TokenModifiers::None),
            ("a", Variable, TokenModifiers::None),
            ("a", Variable, TokenModifiers::None),
            ("a", Variable, TokenModifiers::None),
            ("a", Parameter, TokenModifiers::None),
        ]
    );
}

/// The parse tree always puts `Left` and `None` first, whatever the source order.
#[test]
fn marks_match_arms_written_in_any_order() {
    let source = "\
fn main() {
    match witness::PICK {
        Right(Right: u32) => Right,
        Left((x, _): (u32, u8)) => x,
    }
}
";
    let described = describe(&snapshot(source), source);

    assert_eq!(
        described,
        [
            ("main", Function, TokenModifiers::DeclarationAndDefinition),
            ("PICK", Variable, TokenModifiers::Readonly),
            ("Right", Variable, TokenModifiers::Declaration),
            ("Right", Variable, TokenModifiers::None),
            ("x", Variable, TokenModifiers::Declaration),
            ("x", Variable, TokenModifiers::None),
        ]
    );
}

#[test]
fn modules_do_not_see_the_types_around_them() {
    let source = "\
type Outer = u32;
mod inner {
    type Inner = u32;
    fn f(a: Inner, b: Outer) {}
}
fn g(a: Inner, b: Outer) {}
";
    let described = describe(&snapshot(source), source);

    assert_eq!(
        described,
        [
            ("Outer", Type, TokenModifiers::Declaration),
            ("inner", Namespace, TokenModifiers::Declaration),
            ("Inner", Type, TokenModifiers::Declaration),
            ("f", Function, TokenModifiers::DeclarationAndDefinition),
            ("a", Parameter, TokenModifiers::Declaration),
            ("Inner", Type, TokenModifiers::None),
            ("b", Parameter, TokenModifiers::Declaration),
            ("g", Function, TokenModifiers::DeclarationAndDefinition),
            ("a", Parameter, TokenModifiers::Declaration),
            ("b", Parameter, TokenModifiers::Declaration),
            ("Outer", Type, TokenModifiers::None),
        ]
    );
}

#[test]
fn leaves_unresolved_names_to_the_grammar() {
    let source = "fn main() { let a: Missing = b; let c: u8 = Missing::Variant; }";
    let described = describe(&snapshot(source), source);

    assert_eq!(
        described,
        [
            ("main", Function, TokenModifiers::DeclarationAndDefinition),
            ("a", Variable, TokenModifiers::Declaration),
            ("c", Variable, TokenModifiers::Declaration),
        ]
    );
}

#[test]
fn skips_the_compiler_version_directive() {
    let source = "simc \">=0.1\";\nfn main() { let a: u8 = 1; }";
    let described = describe(&snapshot(source), source);

    assert_eq!(
        described,
        [
            ("main", Function, TokenModifiers::DeclarationAndDefinition),
            ("a", Variable, TokenModifiers::Declaration),
        ]
    );
}

#[test]
fn marks_imported_names_by_what_they_name() {
    let library = "\
pub mod math { pub fn add() {} pub type Sum = u64; }
pub use crate::lib::math::add;
";
    let source = "\
use crate::lib::{add as plus, math};
use crate::lib::math::Sum;
pub enum Action { Cold }
mod inner {
    use crate::Action;
    fn f(action: Action) {}
}
fn main() {
    let sum: Sum = 1;
    plus();
}
";
    let snapshot = analyze_with_library(source, library);
    let described = describe(&snapshot, source);

    assert!(snapshot.compiler_diagnostics.is_empty());
    assert_eq!(
        described,
        [
            ("lib", Namespace, TokenModifiers::None),
            ("add", Function, TokenModifiers::None),
            ("plus", Function, TokenModifiers::Declaration),
            ("math", Namespace, TokenModifiers::None),
            ("lib", Namespace, TokenModifiers::None),
            ("math", Namespace, TokenModifiers::None),
            ("Sum", Type, TokenModifiers::None),
            ("Action", Enum, TokenModifiers::Declaration),
            ("Cold", EnumMember, TokenModifiers::Declaration),
            ("inner", Namespace, TokenModifiers::Declaration),
            ("Action", Enum, TokenModifiers::None),
            ("f", Function, TokenModifiers::DeclarationAndDefinition),
            ("action", Parameter, TokenModifiers::Declaration),
            ("Action", Enum, TokenModifiers::None),
            ("main", Function, TokenModifiers::DeclarationAndDefinition),
            ("sum", Variable, TokenModifiers::Declaration),
            ("Sum", Type, TokenModifiers::None),
            ("plus", Function, TokenModifiers::None),
        ]
    );
}

/// While the program has a type error, the compiler doesn't say what an import names.
#[test]
fn keeps_other_names_while_an_import_is_unresolved() {
    let library = "pub type Sum = u64;";
    let source = "\
use crate::lib::Sum;
fn main() { let sum: Sum = true; }
";
    let snapshot = analyze_with_library(source, library);
    let described = describe(&snapshot, source);

    assert_eq!(
        described,
        [
            ("lib", Namespace, TokenModifiers::None),
            ("main", Function, TokenModifiers::DeclarationAndDefinition),
            ("sum", Variable, TokenModifiers::Declaration),
            ("Sum", Type, TokenModifiers::None),
        ]
    );
}
