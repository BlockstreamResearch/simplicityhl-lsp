use simplicityhl::parse;

pub fn use_items(use_decl: &parse::UseDecl) -> &[parse::AliasedSymbolName] {
    match use_decl.items() {
        parse::UseItems::Single(item) => std::slice::from_ref(item),
        parse::UseItems::List(items) => items,
    }
}
