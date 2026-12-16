use std::collections::HashMap;

use simplicityhl::parse::Function;

use crate::config::Target;

pub mod builtin;
pub(crate) mod imports;
pub mod jet;
pub mod tokens;
pub mod type_cast;
pub mod types;

use tower_lsp_server::lsp_types::{
    CompletionItem, CompletionItemKind, Documentation, InsertTextFormat, MarkupContent, MarkupKind,
};

use tokens::parse;
use tokens::CompletionType;

/// Build and provide [`CompletionItem`] for jets and builtin functions.
#[derive(Debug)]
pub struct CompletionProvider {
    /// All jets completions of each target.
    jets: HashMap<Target, Vec<CompletionItem>>,

    /// All builtin functions completions.
    builtin: Vec<CompletionItem>,

    /// Modules completions.
    modules: Vec<CompletionItem>,

    /// Default Type cast completions.
    type_casts: Vec<CompletionItem>,
}

impl CompletionProvider {
    /// Create new [`CompletionProvider`] with evaluated jets and builtins completions.
    pub fn new() -> Self {
        let from_template = |template: &types::FunctionTemplate| {
            template_to_completion(template, template.get_insert_text(template.args.iter()))
        };
        let jets_completion = [Target::Elements, Target::Bitcoin, Target::Core]
            .into_iter()
            .map(|target| {
                let jets = jet::get_jets_completions(target);
                (target, jets.iter().map(from_template).collect())
            })
            .collect();
        let builtin_completion = builtin::get_builtin_functions()
            .iter()
            .map(from_template)
            .collect();

        let modules_completion = [
            ("jet", "Module which contains jets"),
            ("param", "Module which contains parameters"),
            ("witness", "Module which contains witnesses"),
        ]
        .iter()
        .map(|(module, detail)| module_to_completion(module, detail))
        .collect();

        let type_casts_completion = type_cast::TYPE_CASTS
            .iter()
            .map(|(to, from)| type_cast_completion(to, from))
            .collect();

        Self {
            jets: jets_completion,
            builtin: builtin_completion,
            modules: modules_completion,
            type_casts: type_casts_completion,
        }
    }

    /// Get generic functions completions.
    pub fn get_function_completions(functions: &[(&Function, &str)]) -> Vec<CompletionItem> {
        functions
            .iter()
            .map(|(func, doc)| {
                let template = function_to_template(func, doc);
                let names = func
                    .params()
                    .iter()
                    .map(simplicityhl::parse::FunctionParam::identifier);
                template_to_completion(&template, template.get_insert_text(names))
            })
            .collect()
    }

    /// Return completions based on line and functions provided.
    pub fn process_completions(
        &self,
        target: Target,
        prefix: &str,
        functions: &[(&Function, &str)],
    ) -> Option<Vec<CompletionItem>> {
        match parse(prefix)? {
            CompletionType::Jet => self.jets.get(&target).cloned(),

            CompletionType::Assignment(type_name) => {
                Some(type_cast::TYPE_CASTS.get(type_name.as_str()).map_or_else(
                    || self.type_casts.clone(),
                    |from| vec![type_cast_completion(&type_name, from)],
                ))
            }

            CompletionType::ClosingType => Some(vec![CompletionItem {
                label: "into".to_string(),
                kind: Some(CompletionItemKind::FUNCTION),
                detail: Some("Cast into type".to_string()),
                documentation: None,
                insert_text: Some("into(${1:type})".to_string()),
                insert_text_format: Some(InsertTextFormat::SNIPPET),
                ..Default::default()
            }]),

            CompletionType::NonCompletionSymbol => None,

            CompletionType::Identifier(_) | CompletionType::OtherSymbol => {
                let mut completions = CompletionProvider::get_function_completions(functions);

                completions.extend_from_slice(&self.builtin);
                completions.extend_from_slice(&self.modules);

                Some(completions)
            }
        }
    }
}

/// Convert [`simplicityhl::parse::Function`] to [`types::FunctionTemplate`].
pub fn function_to_template(func: &Function, doc: &str) -> types::FunctionTemplate {
    types::FunctionTemplate::simple(
        func.name().to_string(),
        func.params().iter().map(|item| format!("{item}")).collect(),
        match func.ret() {
            Some(ret) => format!("{ret}"),
            None => "()".to_string(),
        },
        doc,
    )
}

/// Convert [`types::FunctionTemplate`] to [`CompletionItem`].
fn template_to_completion(func: &types::FunctionTemplate, insert_text: String) -> CompletionItem {
    CompletionItem {
        label: func.display_name.clone(),
        // Because `into` has different structure, completion with CompletionItemKind::FUNCTION
        // have strange visual effects, so we use CompletionItemKind::SNIPPET
        kind: Some(if func.display_name == "into" {
            CompletionItemKind::SNIPPET
        } else {
            CompletionItemKind::FUNCTION
        }),
        detail: Some(func.get_signature()),
        documentation: Some(Documentation::MarkupContent(MarkupContent {
            kind: MarkupKind::Markdown,
            value: func.description.clone(),
        })),
        insert_text: Some(insert_text),
        insert_text_format: Some(InsertTextFormat::SNIPPET),
        ..Default::default()
    }
}

/// Convert module name to [`CompletionItem`].
fn module_to_completion(module: &str, detail: &str) -> CompletionItem {
    CompletionItem {
        label: module.to_string(),
        kind: Some(CompletionItemKind::MODULE),
        detail: Some(detail.to_string()),
        documentation: None,
        insert_text: Some(module.to_string()),
        insert_text_format: Some(InsertTextFormat::PLAIN_TEXT),
        ..Default::default()
    }
}

/// Completion for `<from>::into(…)`, casting into `to`.
fn type_cast_completion(to: &str, from: &str) -> CompletionItem {
    CompletionItem {
        label: format!("{to} <- {from}"),
        kind: Some(CompletionItemKind::FUNCTION),
        detail: Some(format!("Cast into type `{to}`")),
        documentation: None,
        insert_text: Some(format!("{from}>::into(${{1:{from}}})")),
        insert_text_format: Some(InsertTextFormat::SNIPPET),
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::CompletionProvider;
    use simplicityhl::error::DiagnosticManager;
    use simplicityhl::parse::{Item, ParseFromStrWithErrors, Program};
    use simplicityhl::UnstableFeatures;

    use crate::config::Target;

    #[test]
    fn jet_completions_follow_the_target() {
        let provider = CompletionProvider::new();
        let jets = |target| -> Vec<String> {
            let items = provider.process_completions(target, "jet::", &[]);
            items.unwrap().into_iter().map(|item| item.label).collect()
        };

        let elements = jets(Target::Elements);
        let bitcoin = jets(Target::Bitcoin);
        let core = jets(Target::Core);

        assert!(elements.contains(&"current_amount".into()));
        assert!(!elements.contains(&"current_value".into()));

        assert!(bitcoin.contains(&"current_value".into()));
        assert!(!bitcoin.contains(&"current_amount".into()));

        assert!(core.contains(&"add_32".into()));
        assert!(!core.contains(&"current_value".into()));
    }

    #[test]
    fn jet_completions_skip_disabled_jets() {
        for target in [Target::Elements, Target::Bitcoin, Target::Core] {
            let items = CompletionProvider::new().process_completions(target, "jet::", &[]);

            assert!(!items.unwrap().iter().any(|item| item.label == "verify"));
            assert!(super::jet::template(target, "check_sig_verify").is_none());
        }
    }

    #[test]
    fn user_function_completion_inserts_argument_names_and_displays_types() {
        let program = Program::parse_from_str_with_errors(
            0,
            "fn transfer(amount: u32, fee: u32) -> u32 { amount }",
            &UnstableFeatures::none(),
            &mut DiagnosticManager::new(),
        )
        .expect("valid function");
        let [Item::Function(function)] = program.items() else {
            panic!("expected a single function");
        };

        let items = CompletionProvider::get_function_completions(&[(function, "")]);
        assert_eq!(
            items[0].detail.as_deref(),
            Some("fn(amount: u32, fee: u32) -> u32")
        );
        assert_eq!(
            items[0].insert_text.as_deref(),
            Some("transfer(${1:amount}, ${2:fee})")
        );
    }
}
