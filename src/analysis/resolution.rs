use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use simplicityhl::error::Span;
use simplicityhl::str::{Identifier, SymbolName};

use crate::langs::simf::{ItemKind, TemplateAst, parse, use_items};

use super::{AnalysisSnapshot, documentation};

/// Finds what `items` declare under a name.
type Find<'a, T> = fn(items: &'a [parse::Item], name: &str) -> Option<T>;

impl AnalysisSnapshot {
    /// Add imported functions under the names visible from this root, including aliases.
    pub fn populate_visible_functions(&mut self, template_ast: &TemplateAst) {
        let Some(source_map) = template_ast.source_map() else {
            return;
        };

        self.populate_sources(source_map);

        let program = template_ast.resolved_program();
        self.populate_call_scopes(program);

        let roots =
            modules(program.items()).filter(|module| unit_id(module.name().as_str()) == Some(0));

        for root in roots {
            self.populate_import_kinds(program, root.items());

            for (local_name, function) in imports(program, root.items()) {
                let Some(source) = self.sources.get(function.span().file_id) else {
                    continue;
                };

                self.functions.insert(
                    local_name.to_string(),
                    function.clone(),
                    documentation(function, &source.text),
                );
            }
        }
    }

    pub(crate) fn resolve_custom_call(
        &self,
        owner: &parse::Function,
        name: &str,
    ) -> Option<&parse::Function> {
        match self.call_scopes.get(owner.span()) {
            Some(scope) => scope.get(name),
            None => self.functions.get_func(name),
        }
    }

    fn populate_import_kinds(&mut self, program: &parse::Program, items: &[parse::Item]) {
        for use_decl in uses(items) {
            let kinds = imported_by(program, use_decl, find_kind)
                .map(|(local_name, kind)| (local_name.to_string(), kind))
                .collect();

            self.import_kinds.insert(use_decl, kinds);
        }

        for module in modules(items) {
            self.populate_import_kinds(program, module.items());
        }
    }

    fn populate_call_scopes(&mut self, program: &parse::Program) {
        for unit in modules(program.items()) {
            collect_call_scopes(program, unit.items(), &mut self.call_scopes);
        }
    }
}

pub fn collect_use_declarations(items: &[parse::Item], declarations: &mut Vec<parse::UseDecl>) {
    for item in items {
        match item {
            parse::Item::Use(use_decl) => declarations.push(use_decl.clone()),
            parse::Item::Module(module) => {
                collect_use_declarations(module.items(), declarations);
            }
            parse::Item::TypeAlias(_)
            | parse::Item::Function(_)
            | parse::Item::EnumDeclaration(_)
            | parse::Item::Ignored => {}
        }
    }
}

fn collect_call_scopes(
    program: &parse::Program,
    items: &[parse::Item],
    call_scopes: &mut HashMap<Span, Arc<HashMap<String, parse::Function>>>,
) {
    let mut bindings = functions(items)
        .map(|function| (function.name().to_string(), function.clone()))
        .collect::<HashMap<_, _>>();
    bindings.extend(
        imports(program, items).map(|(name, function)| (name.to_string(), function.clone())),
    );

    let bindings = Arc::new(bindings);
    for item in items {
        match item {
            parse::Item::Function(function) => {
                call_scopes.insert(*function.span(), Arc::clone(&bindings));
            }
            parse::Item::Module(module) => {
                collect_call_scopes(program, module.items(), call_scopes);
            }
            parse::Item::TypeAlias(_)
            | parse::Item::Use(_)
            | parse::Item::EnumDeclaration(_)
            | parse::Item::Ignored => {}
        }
    }
}

/// Functions imported by the `use` declarations in `items`, under their local names.
fn imports<'a>(
    program: &'a parse::Program,
    items: &'a [parse::Item],
) -> impl Iterator<Item = (&'a SymbolName, &'a parse::Function)> + 'a {
    uses(items).flat_map(move |use_decl| imported_by(program, use_decl, find_function))
}

/// The result of `find` for each name `use_decl` imports, under its local name.
fn imported_by<'a, T: 'a>(
    program: &'a parse::Program,
    use_decl: &'a parse::UseDecl,
    find: Find<'a, T>,
) -> impl Iterator<Item = (&'a SymbolName, T)> + 'a {
    let path = use_decl.path();
    let target = path.get(1).and_then(|segment| unit_id(segment.as_str()));

    use_items(use_decl)
        .iter()
        .filter_map(move |(original, alias)| {
            let item = resolve(
                program,
                target?,
                &path[2..],
                original.as_str(),
                find,
                &mut HashSet::new(),
            )?;
            Some((alias.as_ref().unwrap_or(original), item))
        })
}

type ResolutionKey = (usize, Vec<String>, String);

/// Look `name` up with `find` in one module, following the module's own imports.
fn resolve<'a, T>(
    program: &'a parse::Program,
    file_id: usize,
    module_path: &[Identifier],
    name: &str,
    find: Find<'a, T>,
    visited: &mut HashSet<ResolutionKey>,
) -> Option<T> {
    let key = (
        file_id,
        module_path.iter().map(ToString::to_string).collect(),
        name.to_string(),
    );
    if !visited.insert(key) {
        return None;
    }

    let items = module_items(program, file_id, module_path)?;
    if let Some(item) = find(items, name) {
        return Some(item);
    }

    for use_decl in uses(items) {
        for (original, alias) in use_items(use_decl) {
            if alias.as_ref().unwrap_or(original).as_str() != name {
                continue;
            }

            let path = use_decl.path();
            let target_file_id = unit_id(path.get(1)?.as_str())?;
            if let Some(item) = resolve(
                program,
                target_file_id,
                &path[2..],
                original.as_str(),
                find,
                visited,
            ) {
                return Some(item);
            }
        }
    }

    None
}

fn module_items<'a>(
    program: &'a parse::Program,
    file_id: usize,
    module_path: &[Identifier],
) -> Option<&'a [parse::Item]> {
    let unit_name = format!("unit_{file_id}");
    let unit = modules(program.items()).find(|module| module.name().as_str() == unit_name)?;

    let mut items = unit.items();
    for segment in module_path {
        items = modules(items)
            .find(|module| module.name().as_str() == segment.as_str())?
            .items();
    }

    Some(items)
}

/// The file id of a module the compiler driver named `unit_<id>` when flattening the program.
fn unit_id(name: &str) -> Option<usize> {
    name.strip_prefix("unit_")?.parse().ok()
}

fn find_function<'a>(items: &'a [parse::Item], name: &str) -> Option<&'a parse::Function> {
    functions(items).find(|function| function.name().as_str() == name)
}

fn find_kind(items: &[parse::Item], name: &str) -> Option<ItemKind> {
    items.iter().find_map(|item| {
        let (item_name, kind) = match item {
            parse::Item::Function(function) => (function.name().as_str(), ItemKind::Function),
            parse::Item::TypeAlias(alias) => (alias.name().as_str(), ItemKind::TypeAlias),
            parse::Item::EnumDeclaration(declaration) => {
                (declaration.name().as_str(), ItemKind::Enum)
            }
            parse::Item::Module(module) => (module.name().as_str(), ItemKind::Module),
            parse::Item::Use(_) | parse::Item::Ignored => return None,
        };

        (item_name == name).then_some(kind)
    })
}

fn uses(items: &[parse::Item]) -> impl Iterator<Item = &parse::UseDecl> {
    items.iter().filter_map(|item| match item {
        parse::Item::Use(use_decl) => Some(use_decl),
        _ => None,
    })
}

fn functions(items: &[parse::Item]) -> impl Iterator<Item = &parse::Function> {
    items.iter().filter_map(|item| match item {
        parse::Item::Function(function) => Some(function),
        _ => None,
    })
}

fn modules(items: &[parse::Item]) -> impl Iterator<Item = &parse::Module> {
    items.iter().filter_map(|item| match item {
        parse::Item::Module(module) => Some(module),
        _ => None,
    })
}
