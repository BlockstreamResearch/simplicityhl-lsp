use std::collections::HashMap;

use simplicityhl::error::Span;
use simplicityhl::parse;

/// The kind of item an imported name stands for.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ItemKind {
    Function,
    TypeAlias,
    Enum,
    Module,
}

/// The kinds of names each `use` declaration imports, by its span and the local name.
#[derive(Debug, Default)]
pub struct ImportKinds(HashMap<Span, HashMap<String, ItemKind>>);

impl ImportKinds {
    pub fn insert(&mut self, use_decl: &parse::UseDecl, kinds: HashMap<String, ItemKind>) {
        self.0.insert(*use_decl.span(), kinds);
    }

    /// The kind of item `use_decl` imports as `local_name`, or `None` if that wasn't resolved.
    pub fn get(&self, use_decl: &parse::UseDecl, local_name: &str) -> Option<ItemKind> {
        self.0.get(use_decl.span())?.get(local_name).copied()
    }
}

pub fn use_items(use_decl: &parse::UseDecl) -> &[parse::AliasedSymbolName] {
    match use_decl.items() {
        parse::UseItems::Single(item) => std::slice::from_ref(item),
        parse::UseItems::List(items) => items,
    }
}
