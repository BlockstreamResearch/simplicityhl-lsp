use std::str::FromStr;

use crate::completion::types;
use crate::config::Target;

use simplicityhl::docs::jet::JetInfo;
use simplicityhl::jet::{self, JetHL};
use simplicityhl::simplicity::jet::{Bitcoin, Core, Elements};

// TODO: SimplicityHL implements `JetInfo` only for `Elements`, so Bitcoin and Core jets
// have no description. Use `jet.documentation()` for them once it will be implemented.

/// Convert all jets of `target` to [`types::FunctionTemplate`].
pub fn get_jets_completions(target: Target) -> Vec<types::FunctionTemplate> {
    match target {
        Target::Elements => Elements::ALL.into_iter().map(documented).collect(),
        Target::Bitcoin => Bitcoin::ALL
            .iter()
            .map(|jet| jet_to_template(jet, ""))
            .collect(),
        Target::Core => Core::ALL
            .iter()
            .map(|jet| jet_to_template(jet, ""))
            .collect(),
    }
}

/// The template of the jet `name`, if `target` has it.
pub fn template(target: Target, name: &str) -> Option<types::FunctionTemplate> {
    match target {
        Target::Elements => Elements::from_str(name).ok().map(documented),
        Target::Bitcoin => Bitcoin::from_str(name)
            .ok()
            .map(|jet| jet_to_template(&jet, "")),
        Target::Core => Core::from_str(name)
            .ok()
            .map(|jet| jet_to_template(&jet, "")),
    }
}

fn documented(jet: Elements) -> types::FunctionTemplate {
    jet_to_template(&jet, jet.documentation())
}

fn jet_to_template(jet: &dyn JetHL, documentation: &str) -> types::FunctionTemplate {
    types::FunctionTemplate::simple(
        jet.to_string(),
        jet::source_type(jet)
            .iter()
            .map(|item| format!("{item}"))
            .collect::<Vec<String>>(),
        jet::target_type(jet).to_string().as_str(),
        documentation,
    )
}
