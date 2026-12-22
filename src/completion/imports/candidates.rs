use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use ropey::Rope;
use tower_lsp_server::lsp_types::{
    CompletionItem, CompletionItemKind, Documentation, MarkupContent, MarkupKind,
};

use simplicityhl::UnstableFeatures;
use simplicityhl::error::DiagnosticManager;
use simplicityhl::parse::{self, ParseFromStrWithErrors, Visibility};

use crate::analysis::FileKind;
use crate::completion;
use crate::project::ProjectContext;
use crate::text::{get_comments_from_lines, offset_to_position};

use super::context::{ImportCompletionContext, Query, is_identifier};

#[derive(Clone, Debug)]
struct Candidate {
    name: String,
    kind: CompletionItemKind,
    detail: String,
    documentation: Option<Documentation>,
}

impl Candidate {
    fn plain(name: impl Into<String>, kind: CompletionItemKind, detail: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            kind,
            detail: detail.into(),
            documentation: None,
        }
    }
}

/// Complete the module path or item list described by `context`.
pub(crate) fn complete_import(
    context: &ImportCompletionContext,
    source: &str,
    current_path: &Path,
    project: &ProjectContext,
    features: &UnstableFeatures,
) -> Vec<CompletionItem> {
    let candidates = match &context.query {
        Query::Roots => root_candidates(project, current_path),
        Query::Path(segments) => {
            let Some((root_alias, relative_segments)) = segments.split_first() else {
                return Vec::new();
            };
            let Some(root) = project.import_root(current_path, root_alias) else {
                return Vec::new();
            };

            let source_before_use = source.get(..context.use_start).unwrap_or_default();
            let mut candidates = candidates_at(
                root,
                relative_segments,
                current_path,
                source_before_use,
                features,
            );

            // Top-level items in the current file are already in scope, but its inline modules
            // are useful path segments. Parse only the complete text before the unfinished use.
            if root_alias == "crate" && relative_segments.is_empty() {
                candidates.extend(parse_inline_module_candidates(source_before_use, features));
            }
            candidates
        }
        Query::Suppressed => Vec::new(),
    };

    to_completion_items(candidates, &context.partial, &context.already_imported)
}

fn root_candidates(project: &ProjectContext, current_path: &Path) -> Vec<Candidate> {
    let mut candidates = vec![Candidate::plain(
        "crate",
        CompletionItemKind::MODULE,
        "Current package",
    )];
    candidates.extend(
        project
            .dependency_aliases(current_path)
            .into_iter()
            .map(|alias| {
                let detail = project.import_root(current_path, alias).map_or_else(
                    || "Project dependency".to_string(),
                    |path| format!("Project dependency `{}`", path.display()),
                );
                Candidate::plain(alias, CompletionItemKind::MODULE, detail)
            }),
    );
    candidates
}

fn to_completion_items(
    candidates: Vec<Candidate>,
    partial: &str,
    already_imported: &BTreeSet<String>,
) -> Vec<CompletionItem> {
    let mut unique = BTreeMap::new();
    for candidate in candidates {
        if candidate.name.starts_with(partial) && !already_imported.contains(&candidate.name) {
            unique.insert(
                (candidate.name.clone(), candidate.detail.clone()),
                candidate,
            );
        }
    }

    unique
        .into_values()
        .map(|candidate| CompletionItem {
            label: candidate.name,
            kind: Some(candidate.kind),
            detail: Some(candidate.detail),
            documentation: candidate.documentation,
            ..CompletionItem::default()
        })
        .collect()
}

fn candidates_at(
    root: &Path,
    segments: &[String],
    current_path: &Path,
    source_before_use: &str,
    features: &UnstableFeatures,
) -> Vec<Candidate> {
    let mut cursor = root.to_path_buf();
    for (index, segment) in segments.iter().enumerate() {
        let directory = cursor.join(segment);
        if directory.is_dir() {
            cursor = directory;
            continue;
        }

        let file = cursor.join(format!("{segment}.{}", FileKind::Program.extension()));
        if file.is_file() {
            return parse_file_candidates(&file, &segments[index + 1..], features);
        }

        // If filesystem routing never left the package root, `crate::` may instead be
        // navigating inline modules in the current source file.
        if cursor == root {
            return parse_source_candidates(source_before_use, &segments[index..], features);
        }
        return Vec::new();
    }

    list_directory(&cursor, current_path)
}

fn list_directory(directory: &Path, current_path: &Path) -> Vec<Candidate> {
    let Ok(entries) = fs::read_dir(directory) else {
        return Vec::new();
    };
    let canonical_current = canonical(current_path);

    entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| canonical(path) != canonical_current)
        .filter_map(|path| module_candidate(&path))
        .collect()
}

/// A directory or `.simf` file whose name can be a `use` path segment.
fn module_candidate(path: &Path) -> Option<Candidate> {
    let (name, kind) = if path.is_dir() {
        (path.file_name()?, "directory")
    } else if path
        .extension()
        .is_some_and(|extension| extension == FileKind::Program.extension())
    {
        (path.file_stem()?, "file")
    } else {
        return None;
    };
    let name = name.to_str().filter(|name| is_identifier(name))?;

    Some(Candidate::plain(
        name,
        CompletionItemKind::MODULE,
        format!("Module {kind} `{}`", path.display()),
    ))
}

fn canonical(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

fn parse_file_candidates(
    path: &Path,
    inline_segments: &[String],
    features: &UnstableFeatures,
) -> Vec<Candidate> {
    let Ok(source) = fs::read_to_string(path) else {
        return Vec::new();
    };

    parse_source_candidates(&source, inline_segments, features)
}

fn parse_program(source: &str, features: &UnstableFeatures) -> Option<parse::Program> {
    let mut diagnostics = DiagnosticManager::new();
    parse::Program::parse_from_str_with_errors(0, source, features, &mut diagnostics)
}

fn parse_source_candidates(
    source: &str,
    inline_segments: &[String],
    features: &UnstableFeatures,
) -> Vec<Candidate> {
    let Some(program) = parse_program(source, features) else {
        return Vec::new();
    };

    candidates_from_items(program.items(), source, inline_segments)
}

fn parse_inline_module_candidates(source: &str, features: &UnstableFeatures) -> Vec<Candidate> {
    let Some(program) = parse_program(source, features) else {
        return Vec::new();
    };

    program
        .items()
        .iter()
        .filter_map(|item| match item {
            parse::Item::Module(module) => Some(Candidate::plain(
                module.name().to_string(),
                CompletionItemKind::MODULE,
                "Inline module",
            )),
            _ => None,
        })
        .collect()
}

fn candidates_from_items(
    items: &[parse::Item],
    source: &str,
    inline_segments: &[String],
) -> Vec<Candidate> {
    if let Some((segment, rest)) = inline_segments.split_first() {
        return items
            .iter()
            .find_map(|item| match item {
                parse::Item::Module(module) if module.name().as_str() == segment => Some(module),
                _ => None,
            })
            .map(|module| candidates_from_items(module.items(), source, rest))
            .unwrap_or_default();
    }

    let rope = Rope::from_str(source);
    items
        .iter()
        .flat_map(|item| item_candidates(item, &rope))
        .collect()
}

/// The names a `pub` item makes importable.
fn item_candidates(item: &parse::Item, rope: &Rope) -> Vec<Candidate> {
    let public = |visibility: &Visibility| matches!(visibility, Visibility::Public);

    match item {
        parse::Item::Function(function) if public(function.visibility()) => {
            vec![function_candidate(function, rope)]
        }
        parse::Item::TypeAlias(alias) if public(alias.visibility()) => vec![Candidate::plain(
            alias.name().to_string(),
            CompletionItemKind::TYPE_PARAMETER,
            format!("type {} = {}", alias.name(), alias.ty()),
        )],
        parse::Item::EnumDeclaration(declaration) if public(declaration.visibility()) => {
            vec![Candidate::plain(
                declaration.name().to_string(),
                CompletionItemKind::ENUM,
                format!("enum {}", declaration.name()),
            )]
        }
        parse::Item::Module(module) if public(module.visibility()) => vec![Candidate::plain(
            module.name().to_string(),
            CompletionItemKind::MODULE,
            "Public inline module",
        )],
        parse::Item::Use(use_decl) if public(use_decl.visibility()) => {
            let items = match use_decl.items() {
                parse::UseItems::Single(item) => std::slice::from_ref(item),
                parse::UseItems::List(items) => items.as_slice(),
            };
            items
                .iter()
                .map(|(original, alias)| {
                    Candidate::plain(
                        alias.as_ref().unwrap_or(original).to_string(),
                        CompletionItemKind::REFERENCE,
                        "Public re-export",
                    )
                })
                .collect()
        }
        parse::Item::TypeAlias(_)
        | parse::Item::Function(_)
        | parse::Item::Use(_)
        | parse::Item::EnumDeclaration(_)
        | parse::Item::Module(_)
        | parse::Item::Ignored => Vec::new(),
    }
}

/// A function with its signature and the doc comments above it.
fn function_candidate(function: &parse::Function, rope: &Rope) -> Candidate {
    let start_line = offset_to_position(function.span().start, rope)
        .unwrap_or_default()
        .line;
    let documentation = get_comments_from_lines(start_line, rope);
    let template = completion::function_to_template(function, &documentation);

    Candidate {
        name: function.name().to_string(),
        kind: CompletionItemKind::FUNCTION,
        detail: template.get_signature(),
        documentation: (!documentation.is_empty()).then_some(Documentation::MarkupContent(
            MarkupContent {
                kind: MarkupKind::Markdown,
                value: documentation,
            },
        )),
    }
}
