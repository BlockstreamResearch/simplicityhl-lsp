mod lang;
#[cfg(test)]
mod tests;

pub use simplicityhl::lexer::{Token, is_keyword};
pub use simplicityhl::{TemplateAst, parse};

pub use self::lang::{Simf, analyze};
