use std::collections::HashMap;
use std::ops::Range;

use miniscript::iter::TreeLike;
use ropey::Rope;

use simplicityhl::either::Either;
use simplicityhl::pattern::Pattern;
use simplicityhl::str::Identifier;
use simplicityhl::types::AliasedType;

use crate::langs::LexedToken;
use crate::langs::simf::parse::{self, CallName, SingleExpressionInner};
use crate::langs::simf::{ImportKinds, ItemKind, Token, use_items};
use crate::semantic_tokens::{RawToken, TokenModifiers, TokenType};

/// Length of `jet` in `jet::add_32`, which the lexer reads as one token.
const JET_NAMESPACE_LEN: usize = "jet".len();

/// Length of `jet::` in `jet::add_32`. The jet's name starts right after it.
const JET_PREFIX_LEN: usize = "jet::".len();

/// Names in scope, and what each one names.
type Scope<'a> = HashMap<&'a str, TokenType>;

/// Walks the parse tree and the lexer's tokens together, in source order: the tree knows what
/// a name stands for, but only the tokens know where it is.
// TODO: Remove the token cursor once SimplicityHL's parse tree has the spans of names.
pub struct NameCollector<'a> {
    text: &'a Rope,
    import_kinds: &'a ImportKinds,
    tokens: &'a [LexedToken<Token<'a>>],
    /// Index of the next token to read.
    next: usize,
    /// Type aliases and enums of the current module.
    types: Scope<'a>,
    /// Variables of the current function, one scope per open block.
    variables: Vec<Scope<'a>>,
    names: Vec<RawToken>,
}

impl<'a> NameCollector<'a> {
    /// A token for every name in `program` that resolves.
    pub fn collect(
        text: &'a Rope,
        program: &'a parse::Program,
        import_kinds: &'a ImportKinds,
        tokens: &'a [LexedToken<Token<'a>>],
    ) -> Vec<RawToken> {
        let mut collector = Self {
            text,
            import_kinds,
            tokens,
            next: 0,
            types: Scope::new(),
            variables: Vec::new(),
            names: Vec::new(),
        };
        collector.module_items(program.items());

        collector.names
    }

    /// The items of one module. It doesn't see the names of the module around it.
    fn module_items(&mut self, items: &'a [parse::Item]) {
        let outer_types =
            std::mem::replace(&mut self.types, declared_types(self.import_kinds, items));

        for item in items {
            self.item(item);
        }

        self.types = outer_types;
    }

    fn item(&mut self, item: &'a parse::Item) {
        if let Some(span) = item.span() {
            self.seek(span.start);
        }

        match item {
            parse::Item::TypeAlias(alias) => {
                self.name(
                    alias.name().as_str(),
                    TokenType::Type,
                    TokenModifiers::Declaration,
                );
                self.aliases_in(alias.ty());
            }
            parse::Item::Function(function) => self.function(function),
            parse::Item::EnumDeclaration(declaration) => self.enum_declaration(declaration),
            parse::Item::Module(module) => {
                let name = module.name().as_str();
                self.name(name, TokenType::Namespace, TokenModifiers::Declaration);
                self.module_items(module.items());
            }
            parse::Item::Use(use_decl) => self.use_declaration(use_decl),
            parse::Item::Ignored => {}
        }
    }

    fn enum_declaration(&mut self, declaration: &'a parse::EnumDeclaration) {
        let name = declaration.name().as_str();
        self.name(name, TokenType::Enum, TokenModifiers::Declaration);

        for variant in declaration.variants() {
            self.seek(variant.span().start);

            let name = variant.name().as_str();
            self.name(name, TokenType::EnumMember, TokenModifiers::Declaration);

            for ty in variant.payload() {
                self.aliases_in(ty);
            }
        }
    }

    fn use_declaration(&mut self, use_decl: &parse::UseDecl) {
        // `crate` is a keyword, which `name` doesn't match.
        for segment in use_decl.path() {
            self.name(segment.as_str(), TokenType::Namespace, TokenModifiers::None);
        }

        for (original, alias) in use_items(use_decl) {
            let local_name = alias.as_ref().unwrap_or(original).as_str();

            let Some(kind) = self.import_kinds.get(use_decl, local_name) else {
                continue;
            };
            let kind = match kind {
                ItemKind::Function => TokenType::Function,
                ItemKind::TypeAlias => TokenType::Type,
                ItemKind::Enum => TokenType::Enum,
                ItemKind::Module => TokenType::Namespace,
            };

            self.name(original.as_str(), kind, TokenModifiers::None);

            if alias.is_some() {
                self.name(local_name, kind, TokenModifiers::Declaration);
            }
        }
    }

    fn function(&mut self, function: &'a parse::Function) {
        let name = function.name().as_str();
        self.name(
            name,
            TokenType::Function,
            TokenModifiers::DeclarationAndDefinition,
        );

        let mut parameters = Scope::new();
        for parameter in function.params() {
            self.seek(parameter.span().start);
            let name = parameter.identifier().as_str();
            self.name(name, TokenType::Parameter, TokenModifiers::Declaration);
            self.aliases_in(parameter.ty());
            parameters.insert(name, TokenType::Parameter);
        }

        if let Some(ty) = function.ret() {
            self.aliases_in(ty);
        }

        self.variables.push(parameters);
        self.expression(function.body());
        self.variables.pop();
    }

    fn expression(&mut self, expression: &'a parse::Expression) {
        match expression.inner() {
            parse::ExpressionInner::Single(single) => self.single_expression(single),
            parse::ExpressionInner::Block(statements, value) => {
                self.variables.push(Scope::new());

                for statement in statements.iter() {
                    self.statement(statement);
                }

                if let Some(value) = value {
                    self.expression(value);
                }

                self.variables.pop();
            }
        }
    }

    fn statement(&mut self, statement: &'a parse::Statement) {
        match statement {
            parse::Statement::Assignment(assignment) => {
                self.seek(assignment.span().start);
                let bindings = self.binding(assignment.pattern(), assignment.ty());

                // The value can't see the new bindings: in `let a: u32 = a;` the last `a` is
                // an earlier one.
                self.expression(assignment.expression());

                if let Some(block) = self.variables.last_mut() {
                    block.extend(bindings);
                }
            }
            parse::Statement::Expression(expression) => self.expression(expression),
        }
    }

    fn single_expression(&mut self, single: &'a parse::SingleExpression) {
        self.seek(single.span().start);

        match single.inner() {
            SingleExpressionInner::Witness(_) => self.input("witness::"),
            SingleExpressionInner::Parameter(_) => self.input("param::"),
            SingleExpressionInner::Variable(identifier) => self.variable(identifier.as_str()),
            SingleExpressionInner::Call(call) => self.call(call),
            SingleExpressionInner::Match(match_) => self.binary_match(match_),
            SingleExpressionInner::EnumMatch(match_) => self.enum_match(match_),
            SingleExpressionInner::EnumConstruction(construction) => {
                self.enum_variant(construction.enum_path(), construction.variant());
                self.expressions(construction.args());
            }
            SingleExpressionInner::Either(Either::Left(inner) | Either::Right(inner))
            | SingleExpressionInner::Option(Some(inner))
            | SingleExpressionInner::Expression(inner) => self.expression(inner),
            SingleExpressionInner::Tuple(elements)
            | SingleExpressionInner::Array(elements)
            | SingleExpressionInner::List(elements) => self.expressions(elements),
            SingleExpressionInner::Option(None)
            | SingleExpressionInner::Boolean(_)
            | SingleExpressionInner::Decimal(_)
            | SingleExpressionInner::Binary(_)
            | SingleExpressionInner::Hexadecimal(_) => {}
        }
    }

    fn expressions(&mut self, expressions: &'a [parse::Expression]) {
        for expression in expressions {
            self.expression(expression);
        }
    }

    fn call(&mut self, call: &'a parse::Call) {
        match call.name() {
            CallName::Jet(_) => self.jet(),
            CallName::Assert | CallName::Panic | CallName::Debug => self.macro_name(),
            CallName::Custom(name) => self.callee(name.as_str()),
            CallName::Unwrap => self.callee("unwrap"),
            CallName::UnwrapLeft(ty) => self.generic_callee("unwrap_left", ty),
            CallName::UnwrapRight(ty) => self.generic_callee("unwrap_right", ty),
            CallName::IsNone(ty) => self.generic_callee("is_none", ty),
            CallName::RawHash(ty) => self.generic_callee("raw_hash", ty),
            CallName::TypeCast(ty) => {
                self.aliases_in(ty);
                self.callee("into");
            }
            CallName::Fold(callback, _) => {
                self.callee("fold");
                self.callee(callback.as_str());
            }
            CallName::ArrayFold(callback, _) => {
                self.callee("array_fold");
                self.callee(callback.as_str());
            }
            CallName::ForWhile(callback) => {
                self.callee("for_while");
                self.callee(callback.as_str());
            }
        }

        self.expressions(call.args());
    }

    fn binary_match(&mut self, match_: &'a parse::Match) {
        self.expression(match_.scrutinee());

        // The parser may have swapped the arms, so each one is found by its span.
        for arm in [match_.left(), match_.right()] {
            // Skip `Left`, `Right` or `Some`.
            self.seek(arm.span().start + 1);
            let bindings = arm
                .pattern()
                .as_typed_pattern()
                .map(|(pattern, ty)| self.binding(pattern, ty))
                .unwrap_or_default();

            self.arm_body(bindings, arm.expression());
        }
    }

    fn enum_match(&mut self, match_: &'a parse::EnumMatch) {
        self.expression(match_.scrutinee());

        for arm in match_.arms() {
            self.seek(arm.span().start);
            self.enum_variant(arm.enum_path(), arm.variant());

            let mut bindings = Scope::new();
            for (pattern, ty) in arm.bindings() {
                bindings.extend(self.binding(pattern, ty));
            }

            self.arm_body(bindings, arm.expression());
        }
    }

    fn arm_body(&mut self, bindings: Scope<'a>, body: &'a parse::Expression) {
        self.variables.push(bindings);

        self.expression(body);

        self.variables.pop();
    }

    /// The names bound by `pattern: ty`, which the caller adds to the scope they belong to.
    fn binding(&mut self, pattern: &'a Pattern, ty: &'a AliasedType) -> Scope<'a> {
        let mut bindings = Scope::new();

        for identifier in pattern.identifiers() {
            let name = identifier.as_str();
            self.name(name, TokenType::Variable, TokenModifiers::Declaration);
            bindings.insert(name, TokenType::Variable);
        }

        self.aliases_in(ty);

        bindings
    }

    fn variable(&mut self, name: &str) {
        let kind = self
            .variables
            .iter()
            .rev()
            .find_map(|scope| scope.get(name));

        if let Some(kind) = kind.copied() {
            self.name(name, kind, TokenModifiers::None);
        }
    }

    /// `Enum::Variant`. Only one identifier can name an enum, so a longer path doesn't resolve.
    fn enum_variant(&mut self, path: &[Identifier], variant: &Identifier) {
        let [name] = path else {
            return;
        };

        let Some(kind) = self.types.get(name.as_str()).copied() else {
            return;
        };

        self.name(name.as_str(), kind, TokenModifiers::None);
        self.name(
            variant.as_str(),
            TokenType::EnumMember,
            TokenModifiers::None,
        );
    }

    /// The type aliases and enums `ty` mentions. Built-in types keep the grammar's colour.
    fn aliases_in(&mut self, ty: &AliasedType) {
        for alias in ty.pre_order_iter().filter_map(AliasedType::as_alias) {
            if let Some(kind) = self.types.get(alias.as_str()).copied() {
                self.name(alias.as_str(), kind, TokenModifiers::None);
            }
        }
    }

    fn generic_callee(&mut self, name: &str, ty: &AliasedType) {
        self.callee(name);
        self.aliases_in(ty);
    }

    fn callee(&mut self, name: &str) {
        self.name(name, TokenType::Function, TokenModifiers::None);
    }

    /// `jet::add_32`, which the lexer reads as one token.
    fn jet(&mut self) {
        if let Some(LexedToken { token, range }) = self.tokens.get(self.next)
            && let Token::Jet(_) = token
        {
            let namespace = range.start..range.start + JET_NAMESPACE_LEN;
            let name = range.start + JET_PREFIX_LEN..range.end;

            self.push(namespace, TokenType::Namespace, TokenModifiers::None);
            self.push(name, TokenType::Function, TokenModifiers::None);
        }
    }

    /// `assert!`, `panic!` or `dbg!`, which the lexer reads as one token.
    fn macro_name(&mut self) {
        if let Some(LexedToken { token, range }) = self.tokens.get(self.next)
            && let Token::Macro(_) = token
        {
            self.push(range.clone(), TokenType::Function, TokenModifiers::None);
        }
    }

    /// The name after `witness::` or `param::`, which the lexer reads as one token.
    fn input(&mut self, prefix: &str) {
        if let Some(LexedToken { token, range }) = self.tokens.get(self.next)
            && let Token::Witness(_) | Token::Param(_) = token
        {
            let name = range.start + prefix.len()..range.end;
            self.push(name, TokenType::Variable, TokenModifiers::Readonly);
        }
    }

    /// Mark the next identifier called `name`.
    fn name(&mut self, name: &str, kind: TokenType, modifiers: TokenModifiers) {
        let ahead = &self.tokens[self.next..];

        let Some(offset) = ahead
            .iter()
            .position(|lexed| matches!(lexed.token, Token::Ident(ident) if ident == name))
        else {
            return;
        };

        self.push(ahead[offset].range.clone(), kind, modifiers);

        self.next += offset + 1;
    }

    fn push(&mut self, bytes: Range<usize>, kind: TokenType, modifiers: TokenModifiers) {
        let token = RawToken::from_bytes(bytes, self.text, kind, modifiers);

        self.names.extend(token);
    }

    /// Move to the first token at or after the byte `offset`.
    fn seek(&mut self, offset: usize) {
        self.next = self
            .tokens
            .partition_point(|lexed| lexed.range.start < offset);
    }
}

/// The type aliases and enums that `items` declare or import.
fn declared_types<'a>(import_kinds: &ImportKinds, items: &'a [parse::Item]) -> Scope<'a> {
    let mut types = Scope::new();
    for item in items {
        match item {
            parse::Item::TypeAlias(alias) => {
                types.insert(alias.name().as_str(), TokenType::Type);
            }
            parse::Item::EnumDeclaration(declaration) => {
                types.insert(declaration.name().as_str(), TokenType::Enum);
            }
            // Only looked up where a type is expected, so an import that is something else, or
            // isn't resolved, can count as a type.
            parse::Item::Use(use_decl) => {
                for (original, alias) in use_items(use_decl) {
                    let name = alias.as_ref().unwrap_or(original).as_str();
                    let kind = match import_kinds.get(use_decl, name) {
                        Some(ItemKind::Enum) => TokenType::Enum,
                        _ => TokenType::Type,
                    };
                    types.insert(name, kind);
                }
            }
            parse::Item::Function(_) | parse::Item::Module(_) | parse::Item::Ignored => {}
        }
    }

    types
}
