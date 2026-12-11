use std::str::FromStr;

use crate::completion::types;
use crate::config::Target;

use simplicityhl::docs::jet::JetInfo;
use simplicityhl::jet::{self, JetHL};
use simplicityhl::simplicity::jet::{Bitcoin, Core, Elements};

// TODO: SimplicityHL implements `JetInfo` only for `Elements`, so Bitcoin and Core jets
// have no description. Use `jet.documentation()` for them once it will be implemented.

/// Convert all enabled jets of `target` to [`types::FunctionTemplate`].
pub fn get_jets_completions(target: Target) -> Vec<types::FunctionTemplate> {
    match target {
        Target::Elements => Elements::ALL.into_iter().filter_map(documented).collect(),
        Target::Bitcoin => Bitcoin::ALL
            .iter()
            .filter_map(|jet| jet_to_template(jet, ""))
            .collect(),
        Target::Core => Core::ALL
            .iter()
            .filter_map(|jet| jet_to_template(jet, ""))
            .collect(),
    }
}

/// The template of the jet `name`, if `target` has it enabled.
pub fn template(target: Target, name: &str) -> Option<types::FunctionTemplate> {
    match target {
        Target::Elements => documented(Elements::from_str(name).ok()?),
        Target::Bitcoin => jet_to_template(&Bitcoin::from_str(name).ok()?, ""),
        Target::Core => jet_to_template(&Core::from_str(name).ok()?, ""),
    }
}

fn documented(jet: Elements) -> Option<types::FunctionTemplate> {
    jet_to_template(&jet, jet.documentation())
}

/// `None` for a disabled jet, which the compiler rejects.
fn jet_to_template(jet: &dyn JetHL, documentation: &str) -> Option<types::FunctionTemplate> {
    if jet.is_disabled() {
        return None;
    }

    Some(types::FunctionTemplate::simple(
        jet.to_string(),
        jet::source_type(jet)
            .iter()
            .map(|item| format!("{item}"))
            .collect::<Vec<String>>(),
        jet::target_type(jet).to_string().as_str(),
        documentation,
    ))
}
