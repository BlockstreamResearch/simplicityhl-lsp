use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ropey::Rope;
use tower_lsp_server::UriExt;
use tower_lsp_server::lsp_types::Uri;

use simplicityhl::error::{Diagnostic as CompilerDiagnostic, Error as CompilerError, Span};
use simplicityhl::source::CanonSourceFile;
use simplicityhl::{AbiMeta, UnstableFeature};

use crate::config::{CompilerOptions, Settings, Target};
use crate::langs;
use crate::langs::LangProcessor;
use crate::langs::simf::{ImportKinds, use_items};
use crate::project::ProjectContext;
use crate::text::{get_comments_from_lines, offset_to_position};

use super::entry_point;
use super::resolution::collect_use_declarations;
use super::sources::{Functions, SourceSet};

/// Immutable result of analyzing one open root document.
#[derive(Debug)]
pub struct AnalysisSnapshot {
    /// Names visible at the root's top level.
    pub functions: Functions,
    /// The root's parse tree, or `None` if it doesn't parse. Then [`Self::functions`] is empty.
    pub program: Option<langs::simf::parse::Program>,
    /// Whether the compiler returned the resolved program. If not, [`Self::functions`] has only
    /// the root's own functions.
    resolved: bool,
    pub use_declarations: Vec<langs::simf::parse::UseDecl>,
    /// Maps a span's `file_id` to the URI and text of the file it belongs to.
    pub sources: SourceSet,
    /// The root file's text this snapshot was analyzed from;
    /// positions are converted against it.
    pub text: Rope,
    /// Compiler errors and warnings, for the root and the files it imports.
    pub compiler_diagnostics: Vec<CompilerDiagnostic>,
    /// Types of the program's witnesses and parameters, or `None` if it does not compile.
    pub abi: Option<AbiMeta>,
    /// Chain whose jets the program was checked against.
    pub target: Target,
    /// Calls are resolved in the scope where they're written (see `resolve_custom_call`)
    pub(super) call_scopes: HashMap<Span, Arc<HashMap<String, langs::simf::parse::Function>>>,
    /// The kinds of names each `use` declaration of the root imports.
    pub import_kinds: ImportKinds,
}

impl AnalysisSnapshot {
    pub fn new(uri: Uri, text: Rope) -> Self {
        Self {
            functions: Functions::default(),
            program: None,
            resolved: false,
            use_declarations: Vec::new(),
            sources: SourceSet::root(uri, text.clone()),
            text,
            compiler_diagnostics: Vec::new(),
            abi: None,
            target: Target::default(),
            call_scopes: HashMap::new(),
            import_kinds: ImportKinds::default(),
        }
    }

    pub fn from_program(program: &langs::simf::parse::Program, text: &str, path: &Path) -> Self {
        let text = Rope::from_str(text);
        let uri = Uri::from_file_path(path).expect("source path produces a valid file URI");
        let mut analysis = Self::new(uri, text);
        analysis.program = Some(program.clone());

        collect_use_declarations(program.items(), &mut analysis.use_declarations);
        for function in program.items().iter().filter_map(|item| match item {
            langs::simf::parse::Item::Function(function) => Some(function),
            _ => None,
        }) {
            let documentation = documentation(function, &analysis.text);
            analysis
                .functions
                .insert(function.name().to_string(), function.clone(), documentation);
        }

        analysis
    }

    /// Parse, resolve, and type-check one root using the same project context as the compiler.
    /// A snapshot is returned even when parsing fails so editor features retain the latest text.
    pub fn analyze(
        text: &str,
        path: &Path,
        settings: &Settings,
        workspace_roots: &[PathBuf],
    ) -> Self {
        let project = ProjectContext::discover(path, &settings.project, workspace_roots);
        let options = match &project {
            Ok(project) => settings.compiler_options(Some(project)),
            // Without the project, its features are unknown: allow them all,
            // so the project error is reported instead of a feature error.
            Err(_) => CompilerOptions {
                target: ProjectContext::target(path, &settings.project, workspace_roots)
                    .unwrap_or(settings.target),
                unstable_features: UnstableFeature::ALL.to_vec(),
            },
        };
        let unstable_features = options.unstable_features();
        let shared_text: Arc<str> = Arc::from(text);
        let source_file = simplicityhl::source::SourceFile::new(path, Arc::clone(&shared_text));
        let root_uri = Uri::from_file_path(path).expect("source path produces a valid file URI");

        let parsed = langs::simf::Simf::parse(&shared_text, &unstable_features);
        let Some(program) = parsed.program else {
            let mut snapshot = Self::new(root_uri, Rope::from_str(text));
            snapshot.target = options.target;
            snapshot.compiler_diagnostics = parsed.diagnostics;

            return snapshot;
        };

        let mut snapshot = Self::from_program(&program, shared_text.as_ref(), path);
        snapshot.target = options.target;
        let dependencies = match project.and_then(|project| project.dependency_map(path)) {
            Ok(dependencies) => dependencies,
            Err(error) => return snapshot.stopped(parsed.diagnostics, error.to_string()),
        };
        let canonical_source: CanonSourceFile = match source_file.try_into() {
            Ok(source) => source,
            Err(error) => return snapshot.stopped(parsed.diagnostics, error),
        };

        // The compiler requires an entry point, while editors also analyze library files.
        // Add a synthetic main only to the compiler input; all user spans remain unchanged.
        let analysis_source = entry_point::compiler_source(&program, &canonical_source);

        snapshot.compiler_diagnostics =
            match langs::simf::analyze(analysis_source, &dependencies, &options) {
                Ok(template_ast) => {
                    snapshot.resolved = true;
                    snapshot.populate_visible_functions(&template_ast);
                    snapshot.abi = template_ast.generate_abi_meta().ok();

                    template_ast.diagnostics().diagnostics().to_vec()
                }
                Err(diagnostics) => {
                    if let Some(source_map) = diagnostics.sources() {
                        snapshot.populate_sources(source_map);
                    }
                    entry_point::remap_imported_main_diagnostics(
                        &diagnostics,
                        &program,
                        &canonical_source,
                        &dependencies,
                        &unstable_features,
                    )
                }
            };

        snapshot
    }

    /// The functions to offer while typing: [`Self::functions`], plus what the `previous`
    /// result of this method knew that the compiler didn't report this time:
    /// - if the root didn't parse, all of `previous`;
    /// - if it parsed but its imports weren't resolved, as on a type error, the imported
    ///   functions of `previous` that a `use` declaration still names.
    ///
    /// The spans of functions taken from `previous` may not match the current text.
    // TODO: Remove once SimplicityHL returns the parse tree of a file with syntax errors (#6),
    // and the imported functions of a file that fails to type check.
    pub(crate) fn functions_for_typing(&self, previous: Option<Functions>) -> Functions {
        let Some(mut previous) = previous else {
            return self.functions.clone();
        };
        if self.program.is_none() {
            return previous;
        }

        let mut functions = self.functions.clone();
        if !self.resolved {
            let imported_names = self
                .use_declarations
                .iter()
                .flat_map(use_items)
                .map(|(original, alias)| alias.as_ref().unwrap_or(original).as_str())
                .collect::<HashSet<_>>();
            previous.retain(|name, function| {
                function.span().file_id != 0 && imported_names.contains(name)
            });
            functions.extend_missing(previous);
        }
        functions
    }

    /// End an analysis that stopped before type checking, with `message` at the top of the file.
    fn stopped(mut self, mut diagnostics: Vec<CompilerDiagnostic>, message: String) -> Self {
        diagnostics.push(CompilerDiagnostic::new(
            CompilerError::CannotParse { msg: message },
            Span::new(0, 0..0),
        ));

        self.compiler_diagnostics = diagnostics;

        self
    }
}

/// The doc comments above `function` in `text`.
pub fn documentation(function: &langs::simf::parse::Function, text: &Rope) -> String {
    let start_line = offset_to_position(function.span().start, text)
        .unwrap_or_default()
        .line;
    get_comments_from_lines(start_line, text)
}
