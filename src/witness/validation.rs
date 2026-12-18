use std::collections::HashMap;
use std::path::Path;

use ropey::Rope;
use tower_lsp_server::lsp_types::{Diagnostic, DiagnosticSeverity, Range, Uri};

use simplicityhl::error::DiagnosticManager;
use simplicityhl::{
    AbiMeta, Arguments, Parameters, ResolvedType, TemplateProgramWitness, UnresolvedValues,
    WitnessTypes, WitnessValues,
};

use super::ranges::{error_range, key_spans, name_range};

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

    /// Error messages of the compiler's checks on `values`, for the `declared` names only.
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

        if let Err(error) = resolved {
            return vec![error];
        }

        diagnostics
            .diagnostics()
            .iter()
            .map(|diagnostic| diagnostic.error().to_string())
            .collect()
    }
}

/// The `.simf` program next to a witness or arguments file: `p2pk.wit` belongs to `p2pk.simf`.
/// Only the extension changes, so the URI matches the program's open document.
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
/// Each name is checked on its own, so every bad value is reported at its key.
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
            let range = name_range(text, name.as_str(), &keys, &rope);

            check_name(kind, &values, name, ty, range)
        })
        .collect()
}

/// Diagnostics at `range` for the value of the declared `name`.
fn check_name(
    kind: WitnessFileKind,
    values: &UnresolvedValues,
    name: &TemplateProgramWitness,
    ty: &ResolvedType,
    range: Range,
) -> Vec<Diagnostic> {
    let declared = HashMap::from([(name.clone(), ty.clone())]);

    kind.resolve_and_check(values.clone(), declared)
        .into_iter()
        .map(|message| Diagnostic {
            range,
            severity: Some(DiagnosticSeverity::ERROR),
            source: Some("simplicityhl".to_string()),
            message,
            ..Diagnostic::default()
        })
        .collect()
}
