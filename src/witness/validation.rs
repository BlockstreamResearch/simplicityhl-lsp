use std::collections::HashMap;
use std::path::Path;

use ropey::Rope;
use thiserror::Error;
use tower_lsp_server::lsp_types::{Diagnostic, DiagnosticSeverity, Range, Uri};

use simplicityhl::error::DiagnosticManager;
use simplicityhl::{
    AbiMeta, Arguments, Parameters, ResolvedType, TemplateProgramWitness, UnresolvedValues,
    WitnessTypes, WitnessValues,
};

use crate::analysis::FileKind;

use super::ranges::{error_range, key_spans, name_range};

/// What a witness file holds values for, told by its extension.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WitnessFileKind {
    /// `.wit`: values for the program's `witness::` names.
    Witness,
    /// `.args`: values for the program's `param::` names.
    Arguments,
}

/// The file is not a [`WitnessFileKind`].
#[derive(Debug, Error, PartialEq, Eq)]
#[error("not a `.wit` or `.args` file")]
pub struct NotWitnessFile;

impl WitnessFileKind {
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

impl TryFrom<&Path> for WitnessFileKind {
    type Error = NotWitnessFile;

    fn try_from(path: &Path) -> Result<Self, Self::Error> {
        match FileKind::try_from(path) {
            Ok(FileKind::Witness) => Ok(Self::Witness),
            Ok(FileKind::Arguments) => Ok(Self::Arguments),
            Ok(FileKind::Program | FileKind::Simplicity) | Err(_) => Err(NotWitnessFile),
        }
    }
}

/// Whether `file`, a [`Uri`], a [`Path`] or a [`FileKind`], is a witness or arguments file.
pub fn is_witness<T>(file: T) -> bool
where
    FileKind: TryFrom<T>,
{
    matches!(
        FileKind::try_from(file),
        Ok(FileKind::Witness | FileKind::Arguments)
    )
}

/// The `.simf` program next to a witness or arguments file: `p2pk.wit` belongs to `p2pk.simf`.
/// Only the extension changes, so the URI matches the program's open document.
pub fn program_uri(uri: &Uri) -> Option<Uri> {
    let path = Path::new(uri.as_str());
    WitnessFileKind::try_from(path).ok()?;

    let program = path.with_extension(FileKind::Program.extension());

    program.to_str()?.parse().ok()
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
    let Ok(kind) = WitnessFileKind::try_from(path) else {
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
