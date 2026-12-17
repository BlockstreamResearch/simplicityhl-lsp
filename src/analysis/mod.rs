mod entry_point;
mod resolution;
mod snapshot;
mod sources;
#[cfg(test)]
mod tests;

pub(crate) use self::resolution::use_items;
pub use self::snapshot::AnalysisSnapshot;
use self::snapshot::documentation;
