use std::fs;
use std::path::Path;
use tempfile::TempDir;

use smplx_build::{ArtifactsResolver, CONFIG_FILENAME};

use simplicityhl::UnstableFeature;

use crate::config::{
    ManualDependency, ManualDependencyDetails, ProjectSettings, SimplexSettings, Target,
};

use super::*;

fn write(path: &Path, source: &str) {
    fs::create_dir_all(path.parent().expect("test file has a parent")).unwrap();
    fs::write(path, source).unwrap();
}

#[test]
fn discovers_manifest_and_recursive_path_dependencies() {
    let temp = TempDir::new().unwrap();
    let root = temp.path();
    write(
        &root.join(CONFIG_FILENAME),
        "[build]\nsrc_dir = 'contracts'\n[dependencies]\nmerkle = { path = 'vendor/merkle' }\n",
    );
    write(&root.join("contracts/main.simf"), "fn main() {}\n");
    write(
        &root.join("vendor/merkle/Simplex.toml"),
        "[dependencies]\nmath = { path = '../math' }\n",
    );
    write(
        &root.join("vendor/merkle/simf/root.simf"),
        "use math::ops::add;\npub fn root() { add(); }\n",
    );
    write(&root.join("vendor/math/Simplex.toml"), "");
    write(&root.join("vendor/math/simf/ops.simf"), "pub fn add() {}\n");

    let context = ProjectContext::discover(
        &root.join("contracts/main.simf"),
        &ProjectSettings::default(),
        &[root.to_path_buf()],
    )
    .unwrap();

    assert_eq!(
        context.source_root,
        fs::canonicalize(root.join("contracts")).unwrap()
    );
    assert_eq!(context.dependencies.len(), 2);
    assert_eq!(
        context.import_root(&root.join("contracts/main.simf"), "merkle"),
        Some(
            fs::canonicalize(root.join("vendor/merkle/simf"))
                .unwrap()
                .as_path()
        )
    );
    assert_eq!(
        context.import_root(&root.join("vendor/merkle/simf/root.simf"), "math"),
        Some(
            fs::canonicalize(root.join("vendor/math/simf"))
                .unwrap()
                .as_path()
        )
    );
    assert_eq!(
        context.dependency_aliases(&root.join("contracts/main.simf")),
        vec!["merkle"]
    );
    assert_eq!(
        context.dependency_aliases(&root.join("vendor/merkle/simf/root.simf")),
        vec!["math"]
    );
}

#[test]
fn dependency_removed_after_discovery_is_reported() {
    let temp = TempDir::new().unwrap();
    let root = temp.path();
    let document = root.join("simf/main.simf");
    let dependency_source = root.join("vendor/library/simf");
    write(
        &root.join(CONFIG_FILENAME),
        "[dependencies]\nlibrary = { path = 'vendor/library' }\n",
    );
    write(&document, "fn main() {}\n");
    write(&root.join("vendor/library/Simplex.toml"), "");
    write(&dependency_source.join("ops.simf"), "pub fn verify() {}\n");

    let context = ProjectContext::discover(
        &document,
        &ProjectSettings::default(),
        &[root.to_path_buf()],
    )
    .unwrap();
    fs::rename(&dependency_source, root.join("vendor/library/simf.moved")).unwrap();

    let error = context.dependency_map(&document).unwrap_err();
    let ProjectError::Compiler(message) = error else {
        panic!("expected compiler dependency-map error, got {error}");
    };
    assert!(message.contains("Failed to find library target path"));
    assert!(message.contains("simf"));
}

#[test]
fn resolves_simplex_git_install_directory_exactly() {
    let temp = TempDir::new().unwrap();
    let root = temp.path();
    let url = "https://github.com/BlockstreamResearch/simplicityhl-std";
    let installed = root
        .join("deps")
        .join(ArtifactsResolver::generate_hashed_repo_path(url, None, None).unwrap());
    write(
        &root.join(CONFIG_FILENAME),
        &format!("[dependencies]\nstd = {{ git = '{url}' }}\n"),
    );
    write(&root.join("simf/main.simf"), "fn main() {}\n");
    write(&installed.join(CONFIG_FILENAME), "");
    write(&installed.join("simf/lib.simf"), "pub fn helper() {}\n");

    let context = ProjectContext::discover(
        &root.join("simf/main.simf"),
        &ProjectSettings::default(),
        &[root.to_path_buf()],
    )
    .unwrap();

    assert_eq!(
        context.import_root(&root.join("simf/main.simf"), "std"),
        Some(fs::canonicalize(installed.join("simf")).unwrap().as_path())
    );
}

#[test]
fn dependency_source_outside_its_package_is_rejected() {
    let temp = TempDir::new().unwrap();
    let root = temp.path();
    write(
        &root.join(CONFIG_FILENAME),
        "[dependencies]\nmath = { path = 'vendor/math' }\n",
    );
    write(&root.join("simf/main.simf"), "fn main() {}\n");
    write(
        &root.join("vendor/math/Simplex.toml"),
        "[build]\nsrc_dir = '../shared'\n",
    );
    write(&root.join("vendor/shared/ops.simf"), "pub fn add() {}\n");

    let error = ProjectContext::discover(
        &root.join("simf/main.simf"),
        &ProjectSettings::default(),
        &[root.to_path_buf()],
    )
    .unwrap_err();

    let ProjectError::DependencySourceOutsidePackage { name, .. } = error else {
        panic!("expected a dependency source error, got {error}");
    };
    assert_eq!(name, "math");
}

#[test]
fn invalid_manifest_is_reported_with_its_path() {
    let temp = TempDir::new().unwrap();
    let root = temp.path();
    let manifest = root.join(CONFIG_FILENAME);
    write(
        &manifest,
        "[project]\ntarget = 'bitcoin'\n[dependencies]\nstd = { git = 'https://example.com/std', rev = 'deadbeef', tag = 'v1' }\n",
    );
    write(&root.join("simf/main.simf"), "fn main() {}\n");
    let document = root.join("simf/main.simf");
    let roots = [root.to_path_buf()];

    let error =
        ProjectContext::discover(&document, &ProjectSettings::default(), &roots).unwrap_err();

    let ProjectError::Manifest { path, .. } = error else {
        panic!("expected a manifest error, got {error}");
    };
    assert_eq!(path, manifest);

    let target = ProjectContext::target(&document, &ProjectSettings::default(), &roots);

    assert_eq!(target, Some(Target::Bitcoin));
}

#[test]
fn manual_mapping_overrides_manifest_mapping() {
    let temp = TempDir::new().unwrap();
    let root = temp.path();
    write(
        &root.join(CONFIG_FILENAME),
        "[project]\ntarget = 'bitcoin'\n[dependencies]\nmath = { path = 'old_math' }\n",
    );
    write(&root.join("simf/main.simf"), "fn main() {}\n");
    write(
        &root.join("old_math/Simplex.toml"),
        "[build]\nunstable_features = ['enums']\n[lib]\ntargets = ['elements']\n",
    );
    write(&root.join("old_math/simf/old.simf"), "pub fn old() {}\n");
    write(&root.join("new_math/new.simf"), "pub fn new() {}\n");

    let mut settings = ProjectSettings {
        simplex: SimplexSettings::default(),
        ..ProjectSettings::default()
    };
    settings.dependencies.insert(
        "math".to_string(),
        ManualDependency::Detailed(ManualDependencyDetails {
            path: "new_math".to_string(),
            context: "simf".to_string(),
        }),
    );

    let context = ProjectContext::discover(
        &root.join("simf/main.simf"),
        &settings,
        &[root.to_path_buf()],
    )
    .unwrap();

    assert_eq!(
        context.import_root(&root.join("simf/main.simf"), "math"),
        Some(fs::canonicalize(root.join("new_math")).unwrap().as_path())
    );

    let options = context.compiler_options.unwrap();

    assert_eq!(options.target, Target::Bitcoin);
    assert_eq!(options.unstable_features, Vec::new());
}

#[test]
fn source_override_is_used_as_the_dependency_context() {
    let temp = TempDir::new().unwrap();
    let root = temp.path();
    write(
        &root.join(CONFIG_FILENAME),
        "[dependencies]\nmath = { path = 'math' }\n",
    );
    write(&root.join("contracts/main.simf"), "fn main() {}\n");
    write(&root.join("math/Simplex.toml"), "");
    write(&root.join("math/simf/math.simf"), "pub fn add() {}\n");
    let settings = ProjectSettings {
        source_directory: "contracts".to_string(),
        ..ProjectSettings::default()
    };

    let context = ProjectContext::discover(
        &root.join("contracts/main.simf"),
        &settings,
        &[root.to_path_buf()],
    )
    .unwrap();

    assert_eq!(
        context.dependencies[0].context,
        fs::canonicalize(root.join("contracts")).unwrap()
    );
}

#[test]
fn compiler_options_merge_the_features_of_every_dependency() {
    let temp = TempDir::new().unwrap();
    let root = temp.path();
    write(
        &root.join(CONFIG_FILENAME),
        "[project]\ntarget = 'bitcoin'\n[build]\nunstable_features = ['imports']\n[dependencies]\nmath = { path = 'math' }\n",
    );
    write(&root.join("simf/main.simf"), "fn main() {}\n");
    write(
        &root.join("math/Simplex.toml"),
        "[build]\nunstable_features = ['enums']\n",
    );
    write(&root.join("math/simf/ops.simf"), "pub fn add() {}\n");

    let context = ProjectContext::discover(
        &root.join("simf/main.simf"),
        &ProjectSettings::default(),
        &[root.to_path_buf()],
    )
    .unwrap();

    let options = context.compiler_options.unwrap();

    assert_eq!(options.target, Target::Bitcoin);
    assert_eq!(
        options.unstable_features,
        [UnstableFeature::Imports, UnstableFeature::Enums]
    );
}

#[test]
fn dependency_without_the_project_target_is_rejected() {
    let temp = TempDir::new().unwrap();
    let root = temp.path();
    write(
        &root.join(CONFIG_FILENAME),
        "[project]\ntarget = 'bitcoin'\n[dependencies]\nmath = { path = 'math' }\n",
    );
    write(&root.join("simf/main.simf"), "fn main() {}\n");
    write(
        &root.join("math/Simplex.toml"),
        "[lib]\ntargets = ['elements']\n",
    );
    write(&root.join("math/simf/ops.simf"), "pub fn add() {}\n");

    let error = ProjectContext::discover(
        &root.join("simf/main.simf"),
        &ProjectSettings::default(),
        &[root.to_path_buf()],
    )
    .unwrap_err();

    assert_eq!(
        error.to_string(),
        "Dependency 'math' doesn't support the project's target `bitcoin`, only: elements"
    );
}

#[test]
fn reports_a_missing_explicit_manifest() {
    let temp = TempDir::new().unwrap();
    write(&temp.path().join("simf/main.simf"), "fn main() {}\n");
    let mut settings = ProjectSettings::default();
    settings.simplex.manifest_path = "missing.toml".to_string();

    let error = ProjectContext::discover(
        &temp.path().join("simf/main.simf"),
        &settings,
        &[temp.path().to_path_buf()],
    )
    .unwrap_err();

    assert!(matches!(error, ProjectError::MissingConfiguredManifest(_)));
}
