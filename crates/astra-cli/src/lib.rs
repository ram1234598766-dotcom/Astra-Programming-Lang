//! Shared command pipeline for the Astra CLI.
use astra_diagnostics::{Diagnostic, SourceFile};
use astra_sema::{check, check_project};
use astra_syntax::ast::{
    Block, EnumPayload, Expr, FieldDecl, Function, FunctionSignature, GenericParameter, Item,
    Module, Parameter, Pattern, Statement, StringPart, TypeKind, TypeSyntax,
};
use astra_syntax::parse;
use astra_vm::{Vm, compile};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

pub struct PreparedProgram {
    pub vm: Vm,
    pub ir: astra_ir::Program,
    pub source: SourceFile,
}

struct LoadedModule {
    module: Module,
    canonical_functions: Vec<(String, String)>,
    canonical_nominal_types: Vec<(String, String)>,
}

/// A VM-ready set of named source test blocks.
pub struct PreparedTests {
    pub vm: Vm,
    pub tests: Vec<(String, String)>,
    pub source: SourceFile,
}

/// Parse and type-check a module, then compile each `test` block as an isolated VM function.
///
/// # Errors
/// Returns front-end, semantic, or IR diagnostics before any test is executed.
pub fn prepare_tests(source_name: &str, source: &str) -> Result<PreparedTests, Vec<Diagnostic>> {
    let parsed = parse(source);
    if !parsed.diagnostics.is_empty() {
        return Err(parsed.diagnostics);
    }
    let loaded = load_module(source_name, &parsed.module)?;
    let mut test_module = loaded.module;
    let canonical_functions = loaded.canonical_functions;
    let canonical_nominal_types = loaded.canonical_nominal_types;
    let mut tests = Vec::new();
    for item in &mut test_module.items {
        if let astra_syntax::ast::Item::Test(test) = item {
            let index = tests.len();
            let function_name = format!("__astra_test_{index}");
            tests.push((test.label.clone(), function_name.clone()));
            *item = astra_syntax::ast::Item::Function(astra_syntax::ast::Function {
                is_public: false,
                name: function_name,
                generics: Vec::new(),
                parameters: Vec::new(),
                return_type: None,
                uses: Vec::new(),
                body: test.body.clone(),
                span: test.span,
            });
        }
    }

    let lowered = astra_ir::lower_with_canonical_symbols(
        &test_module,
        &canonical_functions,
        &canonical_nominal_types,
    );
    if !lowered.diagnostics.is_empty() {
        return Err(lowered.diagnostics);
    }
    Ok(PreparedTests {
        vm: Vm::new(compile(&lowered.program)),
        tests,
        source: SourceFile::new(source_name, source),
    })
}

/// Parse, type-check, lower, and compile a source module for VM execution.
///
/// # Errors
/// Returns all front-end, semantic, or IR-lowering diagnostics that prevent execution.
pub fn prepare(source_name: &str, source: &str) -> Result<PreparedProgram, Vec<Diagnostic>> {
    let parsed = parse(source);
    let mut diagnostics = parsed.diagnostics;
    if !diagnostics.is_empty() {
        return Err(diagnostics);
    }
    let loaded = load_module(source_name, &parsed.module)?;
    let module = loaded.module;
    let canonical_functions = loaded.canonical_functions;
    let canonical_nominal_types = loaded.canonical_nominal_types;
    let lowered = astra_ir::lower_with_canonical_symbols(
        &module,
        &canonical_functions,
        &canonical_nominal_types,
    );
    diagnostics.extend(lowered.diagnostics);
    if !diagnostics.is_empty() {
        return Err(diagnostics);
    }
    let ir = lowered.program;
    let vm = Vm::new(compile(&ir));
    Ok(PreparedProgram {
        vm,
        ir,
        source: SourceFile::new(source_name, source),
    })
}

const STD_PRELUDE: &str = include_str!("../stdlib/prelude.astra");
const STD_TEXT: &str = include_str!("../stdlib/text.astra");
const STD_CSV: &str = include_str!("../stdlib/csv.astra");
const STD_JSON: &str = include_str!("../stdlib/json.astra");
const STD_MATH: &str = include_str!("../stdlib/math.astra");

fn standard_module_source(name: &str) -> Option<&'static str> {
    match name {
        "std.prelude" => Some(STD_PRELUDE),
        "std.text" => Some(STD_TEXT),
        "std.csv" => Some(STD_CSV),
        "std.json" => Some(STD_JSON),
        "std.math" => Some(STD_MATH),
        _ => None,
    }
}

fn read_regular_project_file(path: &Path) -> Result<String, String> {
    let metadata = std::fs::symlink_metadata(path).map_err(|error| error.to_string())?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err("path is not a regular file".to_owned());
    }
    std::fs::read_to_string(path).map_err(|error| error.to_string())
}
#[allow(clippy::too_many_lines)] // Keep package-lock validation and the standard-module merge ordering visible.
fn load_module(source_name: &str, root: &Module) -> Result<LoadedModule, Vec<Diagnostic>> {
    let mut modules = BTreeMap::from([("main".to_owned(), root.clone())]);
    let mut imported = Vec::new();
    let mut canonical_functions = Vec::new();
    let mut canonical_nominal_types = Vec::new();
    let mut package_type_renames = BTreeMap::<String, BTreeMap<String, String>>::new();
    let mut qualified_type_renames = BTreeMap::<String, String>::new();
    let mut package_function_renames = BTreeMap::<String, BTreeMap<String, String>>::new();
    let mut qualified_function_renames = BTreeMap::<String, String>::new();
    let mut reserved_function_names = BTreeSet::new();
    for item in &root.items {
        match item {
            Item::Function(function) => {
                reserved_function_names.insert(function.name.clone());
            }
            Item::Extern(declaration) => {
                reserved_function_names.extend(
                    declaration
                        .functions
                        .iter()
                        .map(|function| function.name.clone()),
                );
            }
            _ => {}
        }
    }
    let mut seen = BTreeSet::new();
    let mut reserved_nominal_names = root
        .items
        .iter()
        .filter_map(|item| match item {
            Item::Type(declaration) => Some(declaration.name.clone()),
            Item::Enum(declaration) => Some(declaration.name.clone()),
            _ => None,
        })
        .collect::<BTreeSet<_>>();

    for item in &root.items {
        let Item::Use(declaration) = item else {
            continue;
        };
        if declaration.python_library.is_some() || declaration.module_path.is_empty() {
            continue;
        }
        let module_name = declaration.module_path.join(".");
        if !module_name.starts_with("std.") {
            let Some(project_root) = Path::new(source_name).parent() else {
                continue;
            };
            if source_name.starts_with('<') {
                return Err(vec![Diagnostic::error(
                    "E4012",
                    "package imports require a file-backed project with astra.toml and astra.lock",
                    declaration.span,
                )]);
            }
            let manifest_source = read_regular_project_file(&project_root.join("astra.toml"))
                .map_err(|error| {
                    vec![Diagnostic::error(
                        "E4012",
                        format!("cannot read astra.toml for package import: {error}"),
                        declaration.span,
                    )]
                })?;
            let lock_source =
                read_regular_project_file(&project_root.join("astra.lock")).map_err(|error| {
                    vec![Diagnostic::error(
                        "E4012",
                        format!("cannot read astra.lock for package import: {error}"),
                        declaration.span,
                    )]
                })?;
            let manifest = astra_pkg::Manifest::parse(&manifest_source).map_err(|error| {
                vec![Diagnostic::error(
                    "E4012",
                    error.to_string(),
                    declaration.span,
                )]
            })?;
            let lock = astra_pkg::Lockfile::parse(&lock_source).map_err(|error| {
                vec![Diagnostic::error(
                    "E4012",
                    error.to_string(),
                    declaration.span,
                )]
            })?;
            let package_alias = declaration.module_path.first().cloned().unwrap_or_default();
            let Some(dependency) = manifest.dependencies.get(&package_alias) else {
                return Err(vec![Diagnostic::error(
                    "E4013",
                    format!("'{package_alias}' is not a direct dependency in astra.toml"),
                    declaration.span,
                )]);
            };
            let Some(package) = lock
                .packages
                .iter()
                .find(|package| package.alias == package_alias)
            else {
                return Err(vec![Diagnostic::error(
                    "E4014",
                    format!(
                        "dependency '{package_alias}' is missing from astra.lock; run astra package update"
                    ),
                    declaration.span,
                )]);
            };
            let requirement = semver::VersionReq::parse(&dependency.version).map_err(|error| {
                vec![Diagnostic::error(
                    "E4014",
                    format!("invalid version requirement for '{package_alias}': {error}"),
                    declaration.span,
                )]
            })?;
            let locked_version = semver::Version::parse(&package.version).map_err(|error| {
                vec![Diagnostic::error(
                    "E4014",
                    format!("invalid locked version for '{package_alias}': {error}"),
                    declaration.span,
                )]
            })?;
            let canonical_source =
                astra_pkg::validate_git_source(&dependency.git).map_err(|error| {
                    vec![Diagnostic::error(
                        "E4014",
                        error.to_string(),
                        declaration.span,
                    )]
                })?;
            if dependency
                .package
                .as_deref()
                .is_some_and(|name| name != package.name)
                || package.source != canonical_source
                || !requirement.matches(&locked_version)
            {
                return Err(vec![Diagnostic::error(
                    "E4014",
                    format!(
                        "locked package '{}' does not satisfy dependency '{package_alias}'",
                        package.name
                    ),
                    declaration.span,
                )]);
            }
            if !package
                .required_capabilities
                .is_subset(&package.approved_capabilities)
            {
                return Err(vec![Diagnostic::error(
                    "E4015",
                    format!(
                        "package '{package_alias}' has unapproved capabilities; run astra package audit"
                    ),
                    declaration.span,
                )]);
            }
            if !package.dependencies.is_empty() {
                return Err(vec![Diagnostic::error(
                    "E4016",
                    format!(
                        "package '{package_alias}' has transitive dependencies; package-local dependency linking is not yet supported"
                    ),
                    declaration.span,
                )]);
            }
            let install_root = project_root
                .join(".astra")
                .join("packages")
                .join(&package_alias);
            for directory in [
                project_root.join(".astra"),
                project_root.join(".astra/packages"),
                install_root.clone(),
            ] {
                let metadata = std::fs::symlink_metadata(&directory).map_err(|error| {
                    vec![Diagnostic::error(
                        "E4017",
                        format!(
                            "package install directory '{}' is unavailable: {error}",
                            directory.display()
                        ),
                        declaration.span,
                    )]
                })?;
                if metadata.file_type().is_symlink() || !metadata.is_dir() {
                    return Err(vec![Diagnostic::error(
                        "E4017",
                        format!(
                            "package install directory '{}' is not a real directory",
                            directory.display()
                        ),
                        declaration.span,
                    )]);
                }
            }
            astra_pkg::verify_installed_package(&install_root, &package.tree_sha256)
                .map_err(|error| vec![Diagnostic::error("E4017", format!("package '{package_alias}' is not installed or its contents changed: {error}"), declaration.span)])?;
            if declaration.module_path.len() != 1 {
                return Err(vec![Diagnostic::error(
                    "E4018",
                    "the initial package linker supports the package root module only",
                    declaration.span,
                )]);
            }
            let package_manifest_path = install_root.join("astra.toml");
            let package_manifest_source =
                std::fs::read_to_string(&package_manifest_path).map_err(|error| {
                    vec![Diagnostic::error(
                        "E4019",
                        format!(
                            "cannot read installed package manifest '{}': {error}",
                            package_manifest_path.display()
                        ),
                        declaration.span,
                    )]
                })?;
            let package_manifest =
                astra_pkg::Manifest::parse(&package_manifest_source).map_err(|error| {
                    vec![Diagnostic::error(
                        "E4019",
                        error.to_string(),
                        declaration.span,
                    )]
                })?;
            let declared_capabilities = package_manifest
                .package
                .capabilities
                .required
                .iter()
                .cloned()
                .collect::<BTreeSet<_>>();
            if package_manifest.package.name != package.name
                || package_manifest.package.version != package.version
                || declared_capabilities != package.required_capabilities
                || !package_manifest.dependencies.is_empty()
            {
                return Err(vec![Diagnostic::error(
                    "E4019",
                    format!(
                        "installed package '{package_alias}' metadata does not match its lock entry or uses unsupported transitive dependencies"
                    ),
                    declaration.span,
                )]);
            }
            let source_path = install_root.join("src").join("lib.astra");
            let package_source = std::fs::read_to_string(&source_path).map_err(|error| {
                vec![Diagnostic::error(
                    "E4019",
                    format!(
                        "cannot read package module '{}': {error}",
                        source_path.display()
                    ),
                    declaration.span,
                )]
            })?;
            let parsed = parse(&package_source);
            if !parsed.diagnostics.is_empty() {
                return Err(parsed.diagnostics);
            }
            let has_public_exports = parsed.module.items.iter().any(|item| match item {
                Item::Function(function) => function.is_public,
                Item::Type(declaration) => declaration.is_public,
                Item::Enum(declaration) => declaration.is_public,
                _ => false,
            });
            let unsupported_item = parsed
                .module
                .items
                .iter()
                .any(|item| !matches!(item, Item::Type(_) | Item::Enum(_) | Item::Function(_)));
            if !has_public_exports || unsupported_item {
                return Err(vec![Diagnostic::error(
                    "E4020",
                    format!(
                        "package '{package_alias}' must export at least one function, record, or enum from src/lib.astra; traits, impls, constants, extern blocks, and nested imports are not yet supported"
                    ),
                    declaration.span,
                )]);
            }
            let default_alias = declaration.module_path.last().cloned().unwrap_or_default();
            let alias = declaration.alias.clone().unwrap_or(default_alias);
            let mut function_renames = BTreeMap::new();
            for function in parsed.module.items.iter().filter_map(|item| match item {
                Item::Function(function) => Some(function),
                _ => None,
            }) {
                let linked_name = format!("{alias}_{}", function.name);
                if !reserved_function_names.insert(linked_name.clone()) {
                    return Err(vec![Diagnostic::error(
                        "E4022",
                        format!(
                            "package function '{alias}.{}' collides with local function '{linked_name}'",
                            function.name
                        ),
                        declaration.span,
                    )]);
                }
                function_renames.insert(function.name.clone(), linked_name.clone());
                canonical_functions.push((
                    linked_name.clone(),
                    format!(
                        "pkg:{}@{}::lib::{}",
                        package.name, locked_version.major, function.name
                    ),
                ));
                if function.is_public {
                    qualified_function_renames
                        .insert(format!("{alias}.{}", function.name), linked_name);
                }
            }
            if !function_renames.is_empty() {
                package_function_renames.insert(alias.clone(), function_renames);
            }
            let mut type_renames = BTreeMap::new();
            for item in &parsed.module.items {
                let local_name = match item {
                    Item::Type(declaration) => declaration.name.as_str(),
                    Item::Enum(declaration) => declaration.name.as_str(),
                    _ => continue,
                };
                let mut linked_name = format!("__astra_pkg_{alias}_{local_name}");
                while reserved_nominal_names.contains(&linked_name) {
                    linked_name.push('_');
                }
                reserved_nominal_names.insert(linked_name.clone());
                type_renames.insert(local_name.to_owned(), linked_name.clone());
                qualified_type_renames.insert(format!("{alias}.{local_name}"), linked_name.clone());
                canonical_nominal_types.push((
                    linked_name,
                    format!(
                        "pkg:{}@{}::lib::{}",
                        package.name, locked_version.major, local_name
                    ),
                ));
            }
            if !type_renames.is_empty() {
                package_type_renames.insert(alias.clone(), type_renames);
            }
            if !seen.insert(module_name.clone()) {
                return Err(vec![Diagnostic::error(
                    "E4021",
                    format!(
                        "package module {module_name} is imported more than once; use one source alias per package module"
                    ),
                    declaration.span,
                )]);
            }
            modules.insert(package_alias, parsed.module.clone());
            imported.push((alias, parsed.module));
            continue;
        }
        let Some(source) = standard_module_source(&module_name) else {
            return Err(vec![Diagnostic::error(
                "E4010",
                format!("unknown standard-library module '{module_name}'"),
                declaration.span,
            )]);
        };
        let default_alias = declaration.module_path.last().cloned().unwrap_or_default();
        let alias = declaration
            .alias
            .clone()
            .unwrap_or_else(|| default_alias.clone());
        if alias != default_alias {
            return Err(vec![Diagnostic::error(
                "E4011",
                "standard-library module aliases must use the module's final path segment",
                declaration.span,
            )]);
        }
        if !seen.insert(module_name.clone()) {
            continue;
        }
        let parsed = parse(source);
        if !parsed.diagnostics.is_empty() {
            return Err(parsed.diagnostics);
        }
        modules.insert(module_name.clone(), parsed.module.clone());
        imported.push((alias, parsed.module));
    }

    if imported.is_empty() {
        let checked = check(root);
        if checked.has_errors() {
            return Err(checked.diagnostics);
        }
        return Ok(LoadedModule {
            module: root.clone(),
            canonical_functions,
            canonical_nominal_types,
        });
    }

    let checked = check_project(&modules);
    let mut diagnostics = checked.diagnostics;
    for result in checked.modules.values() {
        if result.has_errors() {
            diagnostics.extend(result.diagnostics.clone());
        }
    }
    if !diagnostics.is_empty() {
        return Err(diagnostics);
    }

    let mut combined = root.clone();
    rewrite_package_function_calls(&mut combined, &BTreeMap::new(), &qualified_function_renames);
    rename_module_types(&mut combined, &BTreeMap::new(), &qualified_type_renames);
    combined.items.retain(|item| !matches!(item, Item::Use(_)));
    for (alias, mut module) in imported {
        if let Some(functions) = package_function_renames.get(&alias) {
            rewrite_package_function_calls(&mut module, functions, &BTreeMap::new());
        }
        if let Some(renames) = package_type_renames.get(&alias) {
            rename_module_types(&mut module, renames, &BTreeMap::new());
        }
        for mut item in module.items.drain(..) {
            if let Item::Function(function) = &mut item {
                if let Some(linked_name) = package_function_renames
                    .get(&alias)
                    .and_then(|renames| renames.get(&function.name))
                {
                    function.name.clone_from(linked_name);
                } else {
                    function.name = format!("{alias}_{}", function.name);
                }
            }
            if let Item::Extern(declaration) = &mut item {
                declaration.span = root.span;
                for function in &mut declaration.functions {
                    function.name = format!("{alias}_{}", function.name);
                    function.span = root.span;
                }
            }
            combined.items.push(item);
        }
    }
    Ok(LoadedModule {
        module: combined,
        canonical_functions,
        canonical_nominal_types,
    })
}
fn rewrite_package_function_calls(
    module: &mut Module,
    local_functions: &BTreeMap<String, String>,
    qualified_functions: &BTreeMap<String, String>,
) {
    for item in &mut module.items {
        match item {
            Item::Function(function) => {
                let mut shadowed = BTreeSet::new();
                for parameter in &mut function.parameters {
                    if let Some(default) = &mut parameter.default {
                        rewrite_calls_expr(
                            default,
                            local_functions,
                            qualified_functions,
                            &shadowed,
                        );
                    }
                    shadowed.insert(parameter.name.clone());
                }
                rewrite_calls_block(
                    &mut function.body,
                    local_functions,
                    qualified_functions,
                    &shadowed,
                );
            }
            Item::Constant(constant) => rewrite_calls_expr(
                &mut constant.value,
                local_functions,
                qualified_functions,
                &BTreeSet::new(),
            ),
            Item::Type(declaration) => {
                for field in &mut declaration.fields {
                    if let Some(default) = &mut field.default {
                        rewrite_calls_expr(
                            default,
                            local_functions,
                            qualified_functions,
                            &BTreeSet::new(),
                        );
                    }
                }
            }
            Item::Enum(declaration) => {
                for variant in &mut declaration.variants {
                    for payload in &mut variant.payload {
                        if let EnumPayload::Named(field) = payload {
                            if let Some(default) = &mut field.default {
                                rewrite_calls_expr(
                                    default,
                                    local_functions,
                                    qualified_functions,
                                    &BTreeSet::new(),
                                );
                            }
                        }
                    }
                }
            }
            Item::Impl(declaration) => {
                for method in &mut declaration.methods {
                    let mut shadowed = BTreeSet::new();
                    for parameter in &method.parameters {
                        shadowed.insert(parameter.name.clone());
                    }
                    rewrite_calls_block(
                        &mut method.body,
                        local_functions,
                        qualified_functions,
                        &shadowed,
                    );
                }
            }
            Item::Test(test) => rewrite_calls_block(
                &mut test.body,
                local_functions,
                qualified_functions,
                &BTreeSet::new(),
            ),
            Item::Trait(_) | Item::Extern(_) | Item::Use(_) => {}
        }
    }
}

fn rewrite_calls_block(
    block: &mut Block,
    local_functions: &BTreeMap<String, String>,
    qualified_functions: &BTreeMap<String, String>,
    inherited: &BTreeSet<String>,
) {
    let mut shadowed = inherited.clone();
    for statement in &mut block.statements {
        match statement {
            Statement::Let { name, value, .. } => {
                rewrite_calls_expr(value, local_functions, qualified_functions, &shadowed);
                shadowed.insert(name.clone());
            }
            Statement::Return { value, .. } => {
                if let Some(value) = value {
                    rewrite_calls_expr(value, local_functions, qualified_functions, &shadowed);
                }
            }
            Statement::Fail { value, .. }
            | Statement::Defer { value, .. }
            | Statement::Expression { value, .. } => {
                rewrite_calls_expr(value, local_functions, qualified_functions, &shadowed);
            }
            Statement::Assert { condition, .. } => {
                rewrite_calls_expr(condition, local_functions, qualified_functions, &shadowed);
            }
            Statement::Assignment { target, value, .. } => {
                rewrite_calls_expr(target, local_functions, qualified_functions, &shadowed);
                rewrite_calls_expr(value, local_functions, qualified_functions, &shadowed);
            }
            Statement::For {
                binding,
                iterable,
                body,
                ..
            } => {
                rewrite_calls_expr(iterable, local_functions, qualified_functions, &shadowed);
                let mut nested = shadowed.clone();
                nested.insert(binding.clone());
                rewrite_calls_block(body, local_functions, qualified_functions, &nested);
            }
            Statement::While {
                condition, body, ..
            } => {
                rewrite_calls_expr(condition, local_functions, qualified_functions, &shadowed);
                rewrite_calls_block(body, local_functions, qualified_functions, &shadowed);
            }
            Statement::Scope { body, .. } => {
                rewrite_calls_block(body, local_functions, qualified_functions, &shadowed);
            }
            Statement::Break { .. } | Statement::Continue { .. } => {}
        }
    }
    if let Some(tail) = &mut block.tail {
        rewrite_calls_expr(tail, local_functions, qualified_functions, &shadowed);
    }
}

fn collect_pattern_bindings(pattern: &Pattern, output: &mut BTreeSet<String>) {
    match pattern {
        Pattern::Binding { name, .. } => {
            output.insert(name.clone());
        }
        Pattern::Variant { arguments, .. }
        | Pattern::Tuple {
            items: arguments, ..
        } => {
            for argument in arguments {
                collect_pattern_bindings(argument, output);
            }
        }
        Pattern::Wildcard { .. }
        | Pattern::Integer { .. }
        | Pattern::Float { .. }
        | Pattern::String { .. }
        | Pattern::Boolean { .. }
        | Pattern::None { .. } => {}
    }
}

#[allow(clippy::too_many_lines)] // Keep call rewriting exhaustive and shadow-aware.
fn rewrite_calls_expr(
    expression: &mut Expr,
    local_functions: &BTreeMap<String, String>,
    qualified_functions: &BTreeMap<String, String>,
    shadowed: &BTreeSet<String>,
) {
    match expression {
        Expr::InterpolatedString { parts, .. } => {
            for part in parts {
                if let StringPart::Expression(value) = part {
                    rewrite_calls_expr(value, local_functions, qualified_functions, shadowed);
                }
            }
        }
        Expr::List { items, .. } | Expr::Tuple { items, .. } => {
            for item in items {
                rewrite_calls_expr(item, local_functions, qualified_functions, shadowed);
            }
        }
        Expr::Map { entries, .. } => {
            for (key, value) in entries {
                rewrite_calls_expr(key, local_functions, qualified_functions, shadowed);
                rewrite_calls_expr(value, local_functions, qualified_functions, shadowed);
            }
        }
        Expr::Group { value, .. }
        | Expr::Unary { value, .. }
        | Expr::Not { value, .. }
        | Expr::Propagate { value, .. } => {
            rewrite_calls_expr(value, local_functions, qualified_functions, shadowed);
        }
        Expr::Binary { left, right, .. } => {
            rewrite_calls_expr(left, local_functions, qualified_functions, shadowed);
            rewrite_calls_expr(right, local_functions, qualified_functions, shadowed);
        }
        Expr::Call {
            callee, arguments, ..
        } => {
            let linked_name = match callee.as_ref() {
                Expr::Name { value, .. } if !shadowed.contains(value) => {
                    local_functions.get(value).cloned()
                }
                Expr::Member { base, name, .. } => {
                    if let Expr::Name { value, .. } = base.as_ref() {
                        if shadowed.contains(value) {
                            None
                        } else {
                            qualified_functions.get(&format!("{value}.{name}")).cloned()
                        }
                    } else {
                        None
                    }
                }
                _ => None,
            };
            if let Some(linked_name) = linked_name {
                let span = callee.span();
                **callee = Expr::Name {
                    value: linked_name,
                    span,
                };
            }
            rewrite_calls_expr(callee, local_functions, qualified_functions, shadowed);
            for argument in arguments {
                rewrite_calls_expr(
                    &mut argument.value,
                    local_functions,
                    qualified_functions,
                    shadowed,
                );
            }
        }
        Expr::Member { base, .. } => {
            rewrite_calls_expr(base, local_functions, qualified_functions, shadowed);
        }
        Expr::Index { base, index, .. } => {
            rewrite_calls_expr(base, local_functions, qualified_functions, shadowed);
            rewrite_calls_expr(index, local_functions, qualified_functions, shadowed);
        }
        Expr::Catch {
            value,
            binding,
            handler,
            ..
        } => {
            rewrite_calls_expr(value, local_functions, qualified_functions, shadowed);
            let mut nested = shadowed.clone();
            nested.insert(binding.clone());
            rewrite_calls_block(handler, local_functions, qualified_functions, &nested);
        }
        Expr::Lambda {
            parameters, body, ..
        } => {
            let mut nested = shadowed.clone();
            for parameter in parameters {
                nested.insert(parameter.name.clone());
            }
            rewrite_calls_expr(body, local_functions, qualified_functions, &nested);
        }
        Expr::If {
            condition,
            then_block,
            else_branch,
            ..
        } => {
            rewrite_calls_expr(condition, local_functions, qualified_functions, shadowed);
            rewrite_calls_block(then_block, local_functions, qualified_functions, shadowed);
            if let Some(branch) = else_branch {
                rewrite_calls_expr(branch, local_functions, qualified_functions, shadowed);
            }
        }
        Expr::Match { subject, arms, .. } => {
            rewrite_calls_expr(subject, local_functions, qualified_functions, shadowed);
            for arm in arms {
                let mut nested = shadowed.clone();
                collect_pattern_bindings(&arm.pattern, &mut nested);
                if let Some(guard) = &mut arm.guard {
                    rewrite_calls_expr(guard, local_functions, qualified_functions, &nested);
                }
                rewrite_calls_expr(
                    &mut arm.value,
                    local_functions,
                    qualified_functions,
                    &nested,
                );
            }
        }
        Expr::Parallel { limit, tasks, .. } => {
            if let Some(limit) = limit {
                rewrite_calls_expr(limit, local_functions, qualified_functions, shadowed);
            }
            for task in tasks {
                rewrite_calls_expr(task, local_functions, qualified_functions, shadowed);
            }
        }
        Expr::ParallelFor {
            limit,
            binding,
            iterable,
            body,
            ..
        } => {
            if let Some(limit) = limit {
                rewrite_calls_expr(limit, local_functions, qualified_functions, shadowed);
            }
            rewrite_calls_expr(iterable, local_functions, qualified_functions, shadowed);
            let mut nested = shadowed.clone();
            nested.insert(binding.clone());
            rewrite_calls_block(body, local_functions, qualified_functions, &nested);
        }
        Expr::Unsafe { body, .. } | Expr::Comptime { body, .. } | Expr::Block(body) => {
            rewrite_calls_block(body, local_functions, qualified_functions, shadowed);
        }
        Expr::Name { .. }
        | Expr::Integer { .. }
        | Expr::Float { .. }
        | Expr::String { .. }
        | Expr::Boolean { .. }
        | Expr::None { .. } => {}
    }
}
fn rename_module_types(
    module: &mut Module,
    local_names: &BTreeMap<String, String>,
    qualified_names: &BTreeMap<String, String>,
) {
    for item in &mut module.items {
        match item {
            Item::Function(function) => {
                rename_function_types(function, local_names, qualified_names);
            }
            Item::Constant(constant) => {
                if let Some(annotation) = &mut constant.annotation {
                    rename_type_syntax(annotation, local_names, qualified_names);
                }
                rename_expr_types(&mut constant.value, local_names, qualified_names);
            }
            Item::Type(declaration) => {
                if let Some(linked) = local_names.get(&declaration.name) {
                    declaration.name.clone_from(linked);
                }
                rename_generic_types(&mut declaration.generics, local_names, qualified_names);
                for field in &mut declaration.fields {
                    rename_field_types(field, local_names, qualified_names);
                }
            }
            Item::Enum(declaration) => {
                if let Some(linked) = local_names.get(&declaration.name) {
                    declaration.name.clone_from(linked);
                }
                rename_generic_types(&mut declaration.generics, local_names, qualified_names);
                for variant in &mut declaration.variants {
                    for payload in &mut variant.payload {
                        match payload {
                            EnumPayload::Named(field) => {
                                rename_field_types(field, local_names, qualified_names);
                            }
                            EnumPayload::Positional(ty) => {
                                rename_type_syntax(ty, local_names, qualified_names);
                            }
                        }
                    }
                }
            }
            Item::Trait(declaration) => {
                rename_generic_types(&mut declaration.generics, local_names, qualified_names);
                for signature in &mut declaration.functions {
                    rename_signature_types(signature, local_names, qualified_names);
                }
            }
            Item::Impl(declaration) => {
                rename_generic_types(&mut declaration.generics, local_names, qualified_names);
                for argument in &mut declaration.trait_arguments {
                    rename_type_syntax(argument, local_names, qualified_names);
                }
                rename_type_syntax(&mut declaration.target, local_names, qualified_names);
                for method in &mut declaration.methods {
                    rename_function_types(method, local_names, qualified_names);
                }
            }
            Item::Extern(declaration) => {
                for function in &mut declaration.functions {
                    for parameter in &mut function.parameters {
                        rename_type_syntax(&mut parameter.ty, local_names, qualified_names);
                    }
                    if let Some(result) = &mut function.return_type {
                        rename_type_syntax(result, local_names, qualified_names);
                    }
                }
            }
            Item::Test(test) => rename_block_types(&mut test.body, local_names, qualified_names),
            Item::Use(_) => {}
        }
    }
}

fn rename_generic_types(
    generics: &mut [GenericParameter],
    local_names: &BTreeMap<String, String>,
    qualified_names: &BTreeMap<String, String>,
) {
    for generic in generics {
        for bound in &mut generic.bounds {
            for argument in &mut bound.arguments {
                rename_type_syntax(argument, local_names, qualified_names);
            }
        }
    }
}

fn rename_signature_types(
    signature: &mut FunctionSignature,
    local_names: &BTreeMap<String, String>,
    qualified_names: &BTreeMap<String, String>,
) {
    rename_generic_types(&mut signature.generics, local_names, qualified_names);
    for parameter in &mut signature.parameters {
        rename_parameter_types(parameter, local_names, qualified_names);
    }
    if let Some(result) = &mut signature.return_type {
        rename_type_syntax(result, local_names, qualified_names);
    }
}

fn rename_function_types(
    function: &mut Function,
    local_names: &BTreeMap<String, String>,
    qualified_names: &BTreeMap<String, String>,
) {
    rename_generic_types(&mut function.generics, local_names, qualified_names);
    for parameter in &mut function.parameters {
        rename_parameter_types(parameter, local_names, qualified_names);
    }
    if let Some(result) = &mut function.return_type {
        rename_type_syntax(result, local_names, qualified_names);
    }
    rename_block_types(&mut function.body, local_names, qualified_names);
}

fn rename_parameter_types(
    parameter: &mut Parameter,
    local_names: &BTreeMap<String, String>,
    qualified_names: &BTreeMap<String, String>,
) {
    rename_type_syntax(&mut parameter.ty, local_names, qualified_names);
    if let Some(default) = &mut parameter.default {
        rename_expr_types(default, local_names, qualified_names);
    }
}

fn rename_field_types(
    field: &mut FieldDecl,
    local_names: &BTreeMap<String, String>,
    qualified_names: &BTreeMap<String, String>,
) {
    rename_type_syntax(&mut field.ty, local_names, qualified_names);
    if let Some(default) = &mut field.default {
        rename_expr_types(default, local_names, qualified_names);
    }
}

fn rename_type_syntax(
    ty: &mut TypeSyntax,
    local_names: &BTreeMap<String, String>,
    qualified_names: &BTreeMap<String, String>,
) {
    match &mut ty.kind {
        TypeKind::Named { name, arguments } => {
            if let Some(linked) = local_names.get(name).or_else(|| qualified_names.get(name)) {
                name.clone_from(linked);
            }
            for argument in arguments {
                rename_type_syntax(argument, local_names, qualified_names);
            }
        }
        TypeKind::DynamicTrait { name } => {
            if let Some(linked) = local_names.get(name).or_else(|| qualified_names.get(name)) {
                name.clone_from(linked);
            }
        }
        TypeKind::Tuple(items) => {
            for item in items {
                rename_type_syntax(item, local_names, qualified_names);
            }
        }
        TypeKind::Function {
            parameters, result, ..
        } => {
            for parameter in parameters {
                rename_type_syntax(parameter, local_names, qualified_names);
            }
            rename_type_syntax(result, local_names, qualified_names);
        }
    }
}

fn rename_block_types(
    block: &mut Block,
    local_names: &BTreeMap<String, String>,
    qualified_names: &BTreeMap<String, String>,
) {
    for statement in &mut block.statements {
        match statement {
            Statement::Let {
                annotation, value, ..
            } => {
                if let Some(annotation) = annotation {
                    rename_type_syntax(annotation, local_names, qualified_names);
                }
                rename_expr_types(value, local_names, qualified_names);
            }
            Statement::Return { value, .. } => {
                if let Some(value) = value {
                    rename_expr_types(value, local_names, qualified_names);
                }
            }
            Statement::Fail { value, .. }
            | Statement::Defer { value, .. }
            | Statement::Expression { value, .. } => {
                rename_expr_types(value, local_names, qualified_names);
            }
            Statement::Assert { condition, .. } => {
                rename_expr_types(condition, local_names, qualified_names);
            }
            Statement::Assignment { target, value, .. } => {
                rename_expr_types(target, local_names, qualified_names);
                rename_expr_types(value, local_names, qualified_names);
            }
            Statement::For { iterable, body, .. } => {
                rename_expr_types(iterable, local_names, qualified_names);
                rename_block_types(body, local_names, qualified_names);
            }
            Statement::While {
                condition, body, ..
            } => {
                rename_expr_types(condition, local_names, qualified_names);
                rename_block_types(body, local_names, qualified_names);
            }
            Statement::Scope { body, .. } => {
                rename_block_types(body, local_names, qualified_names);
            }
            Statement::Break { .. } | Statement::Continue { .. } => {}
        }
    }
    if let Some(tail) = &mut block.tail {
        rename_expr_types(tail, local_names, qualified_names);
    }
}

fn rename_pattern_types(pattern: &mut Pattern) {
    match pattern {
        Pattern::Variant { arguments, .. }
        | Pattern::Tuple {
            items: arguments, ..
        } => {
            for argument in arguments {
                rename_pattern_types(argument);
            }
        }
        Pattern::Wildcard { .. }
        | Pattern::Binding { .. }
        | Pattern::Integer { .. }
        | Pattern::Float { .. }
        | Pattern::String { .. }
        | Pattern::Boolean { .. }
        | Pattern::None { .. } => {}
    }
}

#[allow(clippy::too_many_lines)] // Keep the exhaustive AST expression visitor explicit.
fn rename_expr_types(
    expression: &mut Expr,
    local_names: &BTreeMap<String, String>,
    qualified_names: &BTreeMap<String, String>,
) {
    match expression {
        Expr::InterpolatedString { parts, .. } => {
            for part in parts {
                if let StringPart::Expression(value) = part {
                    rename_expr_types(value, local_names, qualified_names);
                }
            }
        }
        Expr::List { items, .. } | Expr::Tuple { items, .. } => {
            for item in items {
                rename_expr_types(item, local_names, qualified_names);
            }
        }
        Expr::Map { entries, .. } => {
            for (key, value) in entries {
                rename_expr_types(key, local_names, qualified_names);
                rename_expr_types(value, local_names, qualified_names);
            }
        }
        Expr::Group { value, .. }
        | Expr::Unary { value, .. }
        | Expr::Not { value, .. }
        | Expr::Propagate { value, .. } => {
            rename_expr_types(value, local_names, qualified_names);
        }
        Expr::Binary { left, right, .. } => {
            rename_expr_types(left, local_names, qualified_names);
            rename_expr_types(right, local_names, qualified_names);
        }
        Expr::Call {
            callee, arguments, ..
        } => {
            if let Expr::Name { value, .. } = callee.as_mut() {
                if let Some(linked) = local_names.get(value) {
                    value.clone_from(linked);
                }
            }
            rename_expr_types(callee, local_names, qualified_names);
            for argument in arguments {
                rename_expr_types(&mut argument.value, local_names, qualified_names);
            }
        }
        Expr::Member { base, name, span } => {
            rename_expr_types(base, local_names, qualified_names);
            let qualified_replacement = if let Expr::Name { value, .. } = base.as_ref() {
                qualified_names.get(&format!("{value}.{name}")).cloned()
            } else {
                None
            };
            if let Some(linked) = qualified_replacement {
                *expression = Expr::Name {
                    value: linked,
                    span: *span,
                };
                return;
            }
            if let Expr::Name { value, .. } = base.as_mut() {
                if let Some(linked) = local_names.get(value) {
                    value.clone_from(linked);
                }
            }
        }
        Expr::Index { base, index, .. } => {
            rename_expr_types(base, local_names, qualified_names);
            rename_expr_types(index, local_names, qualified_names);
        }
        Expr::Catch { value, handler, .. } => {
            rename_expr_types(value, local_names, qualified_names);
            rename_block_types(handler, local_names, qualified_names);
        }
        Expr::Lambda {
            parameters, body, ..
        } => {
            for parameter in parameters {
                if let Some(ty) = &mut parameter.ty {
                    rename_type_syntax(ty, local_names, qualified_names);
                }
            }
            rename_expr_types(body, local_names, qualified_names);
        }
        Expr::If {
            condition,
            then_block,
            else_branch,
            ..
        } => {
            rename_expr_types(condition, local_names, qualified_names);
            rename_block_types(then_block, local_names, qualified_names);
            if let Some(branch) = else_branch {
                rename_expr_types(branch, local_names, qualified_names);
            }
        }
        Expr::Match { subject, arms, .. } => {
            rename_expr_types(subject, local_names, qualified_names);
            for arm in arms {
                rename_pattern_types(&mut arm.pattern);
                if let Some(guard) = &mut arm.guard {
                    rename_expr_types(guard, local_names, qualified_names);
                }
                rename_expr_types(&mut arm.value, local_names, qualified_names);
            }
        }
        Expr::Parallel { limit, tasks, .. } => {
            if let Some(limit) = limit {
                rename_expr_types(limit, local_names, qualified_names);
            }
            for task in tasks {
                rename_expr_types(task, local_names, qualified_names);
            }
        }
        Expr::ParallelFor {
            limit,
            iterable,
            body,
            ..
        } => {
            if let Some(limit) = limit {
                rename_expr_types(limit, local_names, qualified_names);
            }
            rename_expr_types(iterable, local_names, qualified_names);
            rename_block_types(body, local_names, qualified_names);
        }
        Expr::Unsafe { body, .. } | Expr::Comptime { body, .. } | Expr::Block(body) => {
            rename_block_types(body, local_names, qualified_names);
        }
        Expr::Name { .. }
        | Expr::Integer { .. }
        | Expr::Float { .. }
        | Expr::String { .. }
        | Expr::Boolean { .. }
        | Expr::None { .. } => {}
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use astra_vm::Value;

    #[test]
    fn complete_pipeline_runs_a_proof_program() {
        let prepared = prepare("proof.astra", "fn main() -> Int { let x = 40\n x + 2 }").unwrap();
        assert_eq!(prepared.vm.run("main", vec![]).unwrap(), Value::Int(42));
    }

    #[test]
    fn semantic_errors_stop_before_vm_execution() {
        let result = prepare("bad.astra", "fn main() -> Int { true + 1 }");
        assert!(result.is_err());
    }

    #[test]
    fn test_blocks_compile_and_execute_independently() {
        let source = "fn add(a: Int, b: Int) -> Int { a + b }\ntest \"addition\" { assert add(20, 22) == 42 }\ntest \"boolean\" { assert true }";
        let prepared = prepare_tests("tests.astra", source).unwrap();
        assert_eq!(prepared.tests.len(), 2);
        for (_, function) in &prepared.tests {
            prepared.vm.run(function, vec![]).unwrap();
        }
    }

    #[test]
    fn test_block_compilation_preserves_assertion_failures() {
        let source = "test \"failing assertion\" { assert false }";
        let prepared = prepare_tests("tests.astra", source).unwrap();
        let error = prepared
            .vm
            .run(&prepared.tests[0].1, vec![])
            .expect_err("test block should fail");
        assert_eq!(error.0, "assertion failed");
    }

    #[test]
    fn standard_text_module_exports_every_intrinsic() {
        let std_text = parse(STD_TEXT);
        let app = parse("use std.text\nfn main() -> Bool { text.includes(\"Astra\", \"A\") }");
        assert!(
            std_text.diagnostics.is_empty(),
            "{:?}",
            std_text.diagnostics
        );
        assert!(matches!(
            std_text.module.items.first(),
            Some(Item::Extern(declaration)) if declaration.is_public
        ));
        let modules = BTreeMap::from([
            ("main".to_owned(), app.module),
            ("std.text".to_owned(), std_text.module),
        ]);
        let checked = check_project(&modules);
        assert!(
            !checked.modules["main"].has_errors(),
            "{:?}",
            checked.modules["main"].diagnostics
        );
    }
    #[test]
    fn prelude_output_requires_io_write_capability() {
        let source = "use std.prelude\npub fn main() { prelude.println(\"hello\") }";
        let Err(diagnostics) = prepare("stdlib-io.astra", source) else {
            panic!("prelude output must require io.write");
        };
        assert!(
            diagnostics
                .iter()
                .any(|diagnostic| diagnostic.message.contains("io.write"))
        );
    }
    #[test]
    fn standard_text_module_is_importable_and_executes() {
        let source = "use std.text\nfn main() -> Str { text.trim(\"  Astra  \") }";
        let prepared = prepare("stdlib.astra", source).unwrap();
        assert_eq!(
            prepared.vm.run("main", vec![]).unwrap(),
            Value::Str("Astra".to_owned())
        );
    }

    #[test]
    fn standard_csv_json_math_and_text_modules_work_together() {
        let source = r#"use std.csv
use std.json
use std.math
use std.text
fn main() -> Int {
    let rows = csv.parse("name,score\nAda,10\nGrace,20")
    let canonical_json = json.parse("[3,1,2]")
    let serialized_json = json.stringify(canonical_json)
    let joined = text.join(text.split("a,b,c", ","), ",")
    assert csv.stringify(rows) == "name,score\nAda,10\nGrace,20"
    assert text.includes(csv.stringify(rows), "Ada")
    assert json.is_valid(canonical_json)
    assert serialized_json == canonical_json
    assert canonical_json == "[3,1,2]"
    assert math.abs(-42) == 42
    assert math.min(4, 9) == 4
    assert math.max(4, 9) == 9
    assert math.clamp(12, 0, 10) == 10
    assert text.to_int("42") == 42
    assert text.from_int(42) == "42"
    assert text.len("hello") == 5
    assert joined == "a,b,c"
    0
}"#;
        let prepared = prepare("stdlib-data.astra", source).unwrap();
        assert_eq!(prepared.vm.run("main", vec![]).unwrap(), Value::Int(0));
    }

    #[test]
    fn csv_round_trips_quoted_commas_and_embedded_newlines() {
        let source = r#"use std.csv
fn main() -> Str {
    let rows = csv.parse("name,notes\nAda,\"hello, world\"\nGrace,\"line1\nline2\"")
    csv.stringify(rows)
}"#;
        let prepared = prepare("csv.astra", source).unwrap();
        assert_eq!(
            prepared.vm.run("main", vec![]).unwrap(),
            Value::Str("name,notes\nAda,\"hello, world\"\nGrace,\"line1\nline2\"".to_owned())
        );
    }

    #[test]
    fn malformed_csv_and_json_return_runtime_errors() {
        let csv_source = r#"use std.csv
fn main() -> Int { let rows = csv.parse("name,\"unterminated") 0 }"#;
        let csv = prepare("bad.csv.astra", csv_source).unwrap();
        assert!(
            csv.vm
                .run("main", vec![])
                .unwrap_err()
                .0
                .contains("unterminated")
        );

        let json_source = r#"use std.json
fn main() -> Str { json.parse("not-json") }"#;
        let json = prepare("bad.json.astra", json_source).unwrap();
        assert!(
            json.vm
                .run("main", vec![])
                .unwrap_err()
                .0
                .contains("could not parse JSON")
        );
    }

    #[test]
    fn stdlib_imports_are_available_inside_test_blocks() {
        let source = "use std.math\ntest \"absolute value\" { assert math.abs(-42) == 42 }";
        let prepared = prepare_tests("stdlib-tests.astra", source).unwrap();
        prepared.vm.run(&prepared.tests[0].1, vec![]).unwrap();
    }

    #[test]
    fn standard_module_calls_work_inside_closures() {
        let source = "use std.text\nfn main() -> Str { let trim = (value: Str) => text.trim(value)\n trim(\"  Astra  \") }";
        let prepared = prepare("stdlib-closure.astra", source).unwrap();
        assert_eq!(
            prepared.vm.run("main", vec![]).unwrap(),
            Value::Str("Astra".to_owned())
        );
    }

    #[test]
    fn prelude_print_builtin_executes() {
        let source = "use std.prelude\nfn main() -> Int uses io.write { prelude.print(\"Astra output\")\n 0 }";
        let prepared = prepare("prelude.astra", source).unwrap();
        assert_eq!(prepared.vm.run("main", vec![]).unwrap(), Value::Int(0));
    }
    #[test]
    fn locked_package_root_function_is_verified_and_linked() {
        use astra_pkg::TreeEntry;
        use std::time::{SystemTime, UNIX_EPOCH};

        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root =
            std::env::temp_dir().join(format!("astra-package-link-{}-{nonce}", std::process::id()));
        let install = root.join(".astra/packages/calc");
        std::fs::create_dir_all(install.join("src")).unwrap();
        let package_source = b"pub fn answer() -> Int { 42 }";
        let package_manifest = b"[package]\nname = \"calc\"\nversion = \"1.0.0\"\n";
        std::fs::write(install.join("src/lib.astra"), package_source).unwrap();
        std::fs::write(install.join("astra.toml"), package_manifest).unwrap();
        let hash = astra_pkg::canonical_tree_sha256(&[
            TreeEntry {
                path: "astra.toml".to_owned(),
                mode: 0o100_644,
                bytes: package_manifest.to_vec(),
            },
            TreeEntry {
                path: "src/lib.astra".to_owned(),
                mode: 0o100_644,
                bytes: package_source.to_vec(),
            },
        ])
        .unwrap();
        std::fs::write(root.join("astra.toml"), "[package]\nname = \"sample-app\"\nversion = \"0.1.0\"\n\n[dependencies.calc]\ngit = \"https://github.com/example/calc.git\"\nversion = \"^1.0\"\n").unwrap();
        std::fs::write(root.join("astra.lock"), format!("lock_version = 1\n\n[[packages]]\nname = \"calc\"\nalias = \"calc\"\nversion = \"1.0.0\"\nsource = \"https://github.com/example/calc.git\"\ntag = \"v1.0.0\"\ncommit = \"{}\"\ntree_sha256 = \"{}\"\n", "a".repeat(40), hash)).unwrap();
        let source_path = root.join("main.astra");
        let source = "use calc as arithmetic\nfn main() -> Int { arithmetic.answer() }";
        let prepared = prepare(source_path.to_str().unwrap(), source).unwrap();
        assert_eq!(prepared.vm.run("main", vec![]).unwrap(), Value::Int(42));
        let canonical = prepared.ir.functions["arithmetic_answer"]
            .canonical_id
            .as_deref();
        assert_eq!(canonical, Some("pkg:calc@1::lib::answer"));
        let renamed = prepare(
            source_path.to_str().unwrap(),
            "use calc as math\nfn main() -> Int { math.answer() }",
        )
        .unwrap();
        assert_eq!(renamed.vm.run("main", vec![]).unwrap(), Value::Int(42));
        assert_eq!(
            renamed.ir.functions["math_answer"].canonical_id.as_deref(),
            canonical
        );
        let canonical = prepared.ir.functions["arithmetic_answer"]
            .canonical_id
            .as_deref();
        assert_eq!(canonical, Some("pkg:calc@1::lib::answer"));
        let renamed = prepare(
            source_path.to_str().unwrap(),
            "use calc as math\nfn main() -> Int { math.answer() }",
        )
        .unwrap();
        assert_eq!(renamed.vm.run("main", vec![]).unwrap(), Value::Int(42));
        assert_eq!(
            renamed.ir.functions["math_answer"].canonical_id.as_deref(),
            canonical
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn locked_package_public_records_and_enums_link_with_canonical_runtime_ids() {
        use astra_pkg::TreeEntry;
        use std::time::{SystemTime, UNIX_EPOCH};

        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "astra-package-types-{}-{nonce}",
            std::process::id()
        ));
        let install = root.join(".astra/packages/calc");
        std::fs::create_dir_all(install.join("src")).unwrap();
        let package_source = b"pub type Point { x: Int }\npub enum Status { Ready(Point), Failed }\nfn double(value: Int) -> Int { value * 2 }\npub fn make_point() -> Point { Point(x: double(21)) }\npub fn double_point(point: Point) -> Int { point.x * 2 }";
        let package_manifest = b"[package]\nname = \"calc\"\nversion = \"1.0.0\"\n";
        std::fs::write(install.join("src/lib.astra"), package_source).unwrap();
        std::fs::write(install.join("astra.toml"), package_manifest).unwrap();
        let hash = astra_pkg::canonical_tree_sha256(&[
            TreeEntry {
                path: "astra.toml".to_owned(),
                mode: 0o100_644,
                bytes: package_manifest.to_vec(),
            },
            TreeEntry {
                path: "src/lib.astra".to_owned(),
                mode: 0o100_644,
                bytes: package_source.to_vec(),
            },
        ])
        .unwrap();
        std::fs::write(
            root.join("astra.toml"),
            "[package]\nname = \"sample-app\"\nversion = \"0.1.0\"\n\n[dependencies.calc]\ngit = \"https://github.com/example/calc.git\"\nversion = \"^1.0\"\n",
        )
        .unwrap();
        std::fs::write(
            root.join("astra.lock"),
            format!(
                "lock_version = 1\n\n[[packages]]\nname = \"calc\"\nalias = \"calc\"\nversion = \"1.0.0\"\nsource = \"https://github.com/example/calc.git\"\ntag = \"v1.0.0\"\ncommit = \"{}\"\ntree_sha256 = \"{}\"\n",
                "a".repeat(40),
                hash
            ),
        )
        .unwrap();

        let source_path = root.join("main.astra");
        let source = r"
type __astra_pkg_geometry_Point { y: Int }
use calc as geometry
fn main() -> Int {
    let point: geometry.Point = geometry.Point(x: 42)
    let generated: geometry.Point = geometry.make_point()
    let doubled: Int = geometry.double_point(generated)
    let status: geometry.Status = geometry.Status.Ready(point)
    match status {
        Ready(value) => value.x + doubled,
        Failed => 0,
    }
}
";
        let prepared = prepare(source_path.to_str().unwrap(), source).unwrap();
        assert_eq!(prepared.vm.run("main", vec![]).unwrap(), Value::Int(126));
        assert_eq!(
            prepared
                .ir
                .canonical_nominal_types
                .get("__astra_pkg_geometry_Point_"),
            Some(&"pkg:calc@1::lib::Point".to_owned())
        );
        assert_eq!(
            prepared
                .ir
                .canonical_nominal_types
                .get("__astra_pkg_geometry_Status"),
            Some(&"pkg:calc@1::lib::Status".to_owned())
        );
        assert_eq!(
            prepared.ir.functions["geometry_make_point"]
                .canonical_id
                .as_deref(),
            Some("pkg:calc@1::lib::make_point")
        );
        assert_eq!(
            prepared.ir.functions["geometry_double_point"]
                .canonical_id
                .as_deref(),
            Some("pkg:calc@1::lib::double_point")
        );
        assert_eq!(
            prepared.ir.functions["geometry_double"]
                .canonical_id
                .as_deref(),
            Some("pkg:calc@1::lib::double")
        );
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn locked_package_linker_rejects_tampered_installs() {
        use astra_pkg::TreeEntry;
        use std::time::{SystemTime, UNIX_EPOCH};

        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!(
            "astra-package-tamper-{}-{nonce}",
            std::process::id()
        ));
        let install = root.join(".astra/packages/calc");
        std::fs::create_dir_all(install.join("src")).unwrap();
        let package_source = b"pub fn answer() -> Int { 42 }";
        let package_manifest = b"[package]\nname = \"calc\"\nversion = \"1.0.0\"\n";
        let hash = astra_pkg::canonical_tree_sha256(&[
            TreeEntry {
                path: "astra.toml".to_owned(),
                mode: 0o100_644,
                bytes: package_manifest.to_vec(),
            },
            TreeEntry {
                path: "src/lib.astra".to_owned(),
                mode: 0o100_644,
                bytes: package_source.to_vec(),
            },
        ])
        .unwrap();
        std::fs::write(install.join("astra.toml"), package_manifest).unwrap();
        std::fs::write(
            install.join("src/lib.astra"),
            b"pub fn answer() -> Int { 99 }",
        )
        .unwrap();
        std::fs::write(root.join("astra.toml"), "[package]\nname = \"sample-app\"\nversion = \"0.1.0\"\n\n[dependencies.calc]\ngit = \"https://github.com/example/calc.git\"\nversion = \"^1.0\"\n").unwrap();
        std::fs::write(root.join("astra.lock"), format!("lock_version = 1\n\n[[packages]]\nname = \"calc\"\nalias = \"calc\"\nversion = \"1.0.0\"\nsource = \"https://github.com/example/calc.git\"\ntag = \"v1.0.0\"\ncommit = \"{}\"\ntree_sha256 = \"{}\"\n", "a".repeat(40), hash)).unwrap();
        let source_path = root.join("main.astra");
        let Err(error) = prepare(
            source_path.to_str().unwrap(),
            "use calc\nfn main() -> Int { calc.answer() }",
        ) else {
            panic!("tampered package must be rejected");
        };
        assert!(
            error
                .iter()
                .any(|diagnostic| diagnostic.message.contains("contents changed"))
        );
        std::fs::remove_dir_all(root).unwrap();
    }
}
