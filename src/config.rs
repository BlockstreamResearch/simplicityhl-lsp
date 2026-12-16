use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::Value;
use simplicityhl::ast::{BitcoinJetHinter, CoreJetHinter, ElementsJetHinter, JetHinter};
use simplicityhl::{UnstableFeature, UnstableFeatures};
use smplx_build::TargetKind;

/// The chain a program is checked for, named as `simc --target` names it.
// TODO: move this into a CLI module of the SimplicityHL library.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum Target {
    #[default]
    Elements,
    Bitcoin,
    /// Only the jets every chain has.
    Core,
}

impl Target {
    pub fn jet_hinter(self) -> Box<dyn JetHinter> {
        match self {
            Self::Elements => Box::new(ElementsJetHinter::new()),
            Self::Bitcoin => Box::new(BitcoinJetHinter::new()),
            Self::Core => Box::new(CoreJetHinter::new()),
        }
    }
}

impl From<TargetKind> for Target {
    fn from(target: TargetKind) -> Self {
        match target {
            TargetKind::Elements => Self::Elements,
            TargetKind::Bitcoin => Self::Bitcoin,
        }
    }
}

/// Runtime configuration shared by every editor client.
///
/// VS Code sends this object below the `simplicityhl` key, while other clients
/// commonly send the section itself. [`Settings::from_json`] accepts both forms.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    // TODO: read these from `Simplex.toml` directly; see
    // https://github.com/BlockstreamResearch/smplx/pull/222.
    pub experimental_features: ExperimentalFeatures,
    pub project: ProjectSettings,
    pub formatter: FormatterSettings,
    /// Chain whose jets the program can call. Defaults to `elements`,
    /// like `simc --target` and Simplex.
    /// Used only without a `Simplex.toml`, which sets `[project] target`.
    pub target: Target,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct FormatterSettings {
    /// Explicit `simfmt` binary
    pub path: String,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct ExperimentalFeatures {
    /// Enables `use`, `mod`, `pub`, aliases, and multi-file dependency resolution.
    pub imports: bool,
    /// Enables enum declarations and enum match patterns.
    pub enums: bool,
    /// Enables the `raw_hash::<T>(tuple)` builtin.
    pub raw_hash: bool,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct ProjectSettings {
    pub simplex: SimplexSettings,
    /// Optional source root used when no Simplex manifest is available.
    pub source_directory: String,
    /// Manual import-root mappings. These supplement, and on collision override,
    /// mappings discovered from `Simplex.toml`.
    pub dependencies: BTreeMap<String, ManualDependency>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(default, rename_all = "camelCase")]
pub struct SimplexSettings {
    /// Automatically discover and load the nearest Simplex manifest.
    pub enabled: bool,
    /// Explicit manifest path. Relative values resolve from the containing workspace folder.
    pub manifest_path: String,
}

impl Default for SimplexSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            manifest_path: String::new(),
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(untagged)]
pub enum ManualDependency {
    /// Shorthand: `"std": "../simplicityhl-std/simf"`.
    Path(String),
    /// Full form for context-specific compiler remappings.
    Detailed(ManualDependencyDetails),
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct ManualDependencyDetails {
    pub path: String,
    pub context: String,
}

impl ManualDependency {
    pub fn path(&self) -> &str {
        match self {
            Self::Path(path) => path,
            Self::Detailed(details) => &details.path,
        }
    }

    pub fn context(&self) -> Option<&str> {
        match self {
            Self::Path(_) => None,
            Self::Detailed(details) if details.context.trim().is_empty() => None,
            Self::Detailed(details) => Some(&details.context),
        }
    }
}

impl Settings {
    pub fn from_json(value: Value) -> Result<Self, serde_json::Error> {
        let value = value.get("simplicityhl").cloned().unwrap_or(value);
        serde_json::from_value(value)
    }

    pub fn unstable_features(&self) -> UnstableFeatures {
        let mut enabled = Vec::new();
        if self.experimental_features.imports {
            enabled.push(UnstableFeature::Imports);
        }
        if self.experimental_features.enums {
            enabled.push(UnstableFeature::Enums);
        }
        if self.experimental_features.raw_hash {
            enabled.push(UnstableFeature::RawHash);
        }
        UnstableFeatures::new(enabled)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_keep_experimental_syntax_disabled_and_simplex_detection_enabled() {
        let settings = Settings::default();

        assert!(!settings.experimental_features.imports);
        assert!(!settings.experimental_features.enums);
        assert!(settings.project.simplex.enabled);
        assert_eq!(settings.target, Target::Elements);
    }

    #[test]
    fn empty_wrapped_and_bare_configuration_use_the_same_defaults() {
        for value in [
            serde_json::json!({}),
            serde_json::json!({ "simplicityhl": {} }),
        ] {
            assert_eq!(
                Settings::from_json(value).expect("valid empty settings"),
                Settings::default()
            );
        }
    }

    #[test]
    fn accepts_vscode_wrapped_configuration() {
        let settings = Settings::from_json(serde_json::json!({
            "simplicityhl": {
                "experimentalFeatures": { "imports": true, "enums": false, "raw_hash": false },
                "project": {
                    "simplex": { "enabled": true, "manifestPath": "config/Simplex.toml" },
                    "sourceDirectory": "contracts",
                    "dependencies": {
                        "std": "../std/simf",
                        "math": { "path": "../math/simf", "context": "contracts/lib" }
                    }
                },
                "formatter": { "path": "/opt/simplex/bin/simfmt" },
                "target": "bitcoin"
            }
        }))
        .expect("valid settings");

        assert!(settings.experimental_features.imports);
        assert!(!settings.experimental_features.enums);
        assert_eq!(
            settings.project.simplex.manifest_path,
            "config/Simplex.toml"
        );
        assert_eq!(settings.project.dependencies["std"].path(), "../std/simf");
        assert_eq!(
            settings.project.dependencies["math"].context(),
            Some("contracts/lib")
        );
        assert_eq!(settings.formatter.path, "/opt/simplex/bin/simfmt");
        assert_eq!(settings.target, Target::Bitcoin);
    }

    #[test]
    fn accepts_an_unwrapped_configuration_section() {
        let settings = Settings::from_json(serde_json::json!({
            "experimentalFeatures": { "imports": true, "enums": true, "raw_hash": true },
            "target": "core",
        }))
        .expect("valid settings");

        assert!(settings.experimental_features.imports);
        assert!(settings.experimental_features.enums);
        assert_eq!(settings.target, Target::Core);
    }
}
