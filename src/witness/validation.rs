use std::collections::HashMap;
use std::path::Path;

use ropey::Rope;
use tower_lsp_server::lsp_types::{Diagnostic, DiagnosticSeverity, Uri};

use simplicityhl::error::DiagnosticManager;
use simplicityhl::{
    AbiMeta, Arguments, Parameters, ResolvedType, TemplateProgramWitness, UnresolvedValues,
    WitnessTypes, WitnessValues,
};

use super::utils::{error_range, key_spans, name_range};

const WITNESS_EXT: &str = "wit";
const ARGS_EXT: &str = "args";
const PROGRAM_EXT: &str = "simf";

/// In our context witness files are arguments with `.args` extension and witness with `.wit`.
pub fn is_witness_file(path: &Path) -> bool {
    WitnessFileKind::from_path(path).is_some()
}

/// What a witness file holds values for, told by its extension.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WitnessFileKind {
    /// `.wit`: values for the program's `witness::` names.
    Witness,
    /// `.args`: values for the program's `param::` names.
    Arguments,
}

impl WitnessFileKind {
    /// The kind of the file at `path`, or `None` if it is not a witness file.
    pub fn from_path(path: &Path) -> Option<Self> {
        Self::from_extension(path.extension()?.to_str()?)
    }

    fn from_extension(extension: &str) -> Option<Self> {
        if extension.eq_ignore_ascii_case(WITNESS_EXT) {
            Some(Self::Witness)
        } else if extension.eq_ignore_ascii_case(ARGS_EXT) {
            Some(Self::Arguments)
        } else {
            None
        }
    }

    /// Names and types that `program` declares for this kind of file.
    fn declared(self, program: &AbiMeta) -> &HashMap<TemplateProgramWitness, ResolvedType> {
        match self {
            Self::Witness => program.witness_types.as_ref(),
            Self::Arguments => program.param_types.as_ref(),
        }
    }

    /// Run the checks the compiler runs before it satisfies (`.wit`) or instantiates (`.args`)
    /// a program and return their error messages; empty if the values pass. Ignores names
    /// that are not declared.
    fn resolve_and_check(
        self,
        values: UnresolvedValues,
        declared: HashMap<TemplateProgramWitness, ResolvedType>,
    ) -> Vec<String> {
        let mut diagnostics = DiagnosticManager::new();

        let resolved = match self {
            Self::Witness => {
                let declared = WitnessTypes::from(declared);
                values
                    .resolve::<WitnessValues, _>(&declared)
                    .map(|witness| witness.is_consistent(&declared, &mut diagnostics))
            }
            Self::Arguments => {
                let declared = Parameters::from(declared);
                values
                    .resolve::<Arguments, _>(&declared)
                    .map(|arguments| arguments.is_consistent(&declared, &mut diagnostics))
            }
        };

        // Return error after failed `UnresolvedValues::resolve`.
        if let Err(error) = resolved {
            return vec![error];
        }

        // Return diagnostic error after `is_consistent` analysis.
        diagnostics
            .diagnostics()
            .iter()
            .map(|diagnostic| diagnostic.error().to_string())
            .collect()
    }
}

/// The program a witness or arguments file belongs to: the file next to it with the same
/// name and the `.simf` extension, so `p2pk.wit` and `p2pk.args` belong to `p2pk.simf`.
///
/// Only the extension of the editor's URI is replaced, so the result is encoded the way the
/// editor encodes the program's own URI and can be looked up among the open documents.
/// `None` if `uri` is not a witness or arguments file.
pub fn program_uri(uri: &Uri) -> Option<Uri> {
    let (base, extension) = uri.as_str().rsplit_once('.')?;
    if base.ends_with('/') || WitnessFileKind::from_extension(extension).is_none() {
        return None;
    }

    format!("{base}.{PROGRAM_EXT}").parse().ok()
}

/// Validate a witness or arguments (`.wit` or `.args`) document and return diagnostics in LSP coordinates.
pub fn validate(text: &str) -> Vec<Diagnostic> {
    let Err(error) = serde_json::from_str::<UnresolvedValues>(text) else {
        return Vec::new();
    };

    let context = if error.is_data() {
        "Invalid SimplicityHL input"
    } else {
        "JSON syntax error"
    };

    vec![Diagnostic {
        range: error_range(text, &error),
        severity: Some(DiagnosticSeverity::ERROR),
        source: Some("simplicityhl".to_string()),
        message: format!("{context}: {error}"),
        ..Diagnostic::default()
    }]
}

/// Check a document that passed [`validate`] against the names and types its program declares.
///
/// The compiler's errors carry no position in the file, and resolving stops at the first bad
/// value. Checking names separately reports all of them, each at its own key.
pub fn validate_against_program(text: &str, path: &Path, program: &AbiMeta) -> Vec<Diagnostic> {
    let Some(kind) = WitnessFileKind::from_path(path) else {
        return Vec::new();
    };

    let Ok(values) = serde_json::from_str::<UnresolvedValues>(text) else {
        return Vec::new();
    };

    let mut declared = kind.declared(program).iter().collect::<Vec<_>>();
    declared.sort_unstable_by_key(|(name, _)| *name);

    let rope = Rope::from_str(text);
    let keys = key_spans(text);

    declared
        .into_iter()
        .flat_map(|(name, ty)| {
            let declared = HashMap::from([(name.clone(), ty.clone())]);
            let name_range = name_range(text, name.as_str(), &keys, &rope);

            kind.resolve_and_check(values.clone(), declared)
                .into_iter()
                .map(move |message| Diagnostic {
                    range: name_range,
                    severity: Some(DiagnosticSeverity::ERROR),
                    source: Some("simplicityhl".to_string()),
                    message,
                    ..Diagnostic::default()
                })
        })
        .collect()
}
