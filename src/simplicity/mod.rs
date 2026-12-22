#[cfg(test)]
mod tests;
mod validation;

pub use self::validation::{is_simplicity, validate};
