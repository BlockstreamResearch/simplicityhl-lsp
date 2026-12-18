use std::collections::HashMap;
use std::path::Path;

use ropey::Rope;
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

impl WitnessFileKind {
    /// The kind of the file at `path`, or `None` if it is not a witness file.
    pub fn from_path(path: impl AsRef<Path>) -> Option<Self> {
        Self::try_from(FileKind::try_from(path.as_ref()).ok()?).ok()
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

impl TryFrom<FileKind> for WitnessFileKind {
    type Error = FileKind;

    fn try_from(kind: FileKind) -> Result<Self, Self::Error> {
        match kind {
            FileKind::Witness => Ok(Self::Witness),
            FileKind::Arguments => Ok(Self::Arguments),
            FileKind::Program | FileKind::Simplicity => Err(kind),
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
    WitnessFileKind::from_path(path)?;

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
