mod entry_point;
mod resolution;
mod snapshot;
mod sources;
#[cfg(test)]
mod tests;

pub use self::snapshot::AnalysisSnapshot;
pub use self::sources::Functions;

use self::snapshot::documentation;
