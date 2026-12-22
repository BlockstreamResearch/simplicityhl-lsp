mod entry_point;
mod resolution;
mod snapshot;
mod sources;
#[cfg(test)]
mod tests;

pub use self::snapshot::AnalysisSnapshot;
pub use self::sources::Functions;

pub(crate) use self::resolution::use_items;
pub(crate) use self::sources::FileKind;

use self::snapshot::documentation;
