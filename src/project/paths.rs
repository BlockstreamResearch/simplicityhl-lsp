use std::fs;
use std::path::{Path, PathBuf};

use simplicityhl::source::CanonPath;

use super::ProjectError;

pub(super) fn resolve_existing(base: &Path, path: &str) -> Result<PathBuf, ProjectError> {
    let path = PathBuf::from(path);
    let resolved = if path.is_absolute() {
        path
    } else {
        base.join(path)
    };
    canonicalize(&resolved)
}

pub(super) fn canonicalize(path: &Path) -> Result<PathBuf, ProjectError> {
    fs::canonicalize(path).map_err(|source| ProjectError::Canonicalize {
        path: path.to_path_buf(),
        source,
    })
}

pub(super) fn canonicalize_existing_ancestor(path: &Path) -> Result<PathBuf, ProjectError> {
    let mut current = path;
    loop {
        match canonicalize(current) {
            Ok(path) => return Ok(path),
            Err(_error) if current.parent().is_some() => {
                current = current.parent().expect("checked above");
            }
            Err(error) => return Err(error),
        }
    }
}

pub(super) fn to_canon(path: &Path) -> Result<CanonPath, ProjectError> {
    CanonPath::canonicalize(path).map_err(ProjectError::Compiler)
}
