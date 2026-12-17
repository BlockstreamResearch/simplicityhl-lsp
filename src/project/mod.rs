mod collector;
mod context;
mod error;
mod lookup;
mod manifest;
mod paths;
#[cfg(test)]
mod tests;

pub use self::context::{DependencyMapping, ProjectContext};
pub use self::error::ProjectError;

use self::paths::{canonicalize, resolve_existing, to_canon};
