//! Initial semantic analysis: declaration indexing, primitive type checking,
//! lexical bindings, function calls, and direct capability validation.

use astra_diagnostics::{Diagnostic, Span};
use astra_syntax::{
    BinaryOperator, Expr, Module, Statement, TypeSyntax,
    ast::{self, Item, Pattern, TypeKind},
};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Type {
    Error,
    Int,
    Float,
    Bool,
    Str,
    None,
    Byte,
    Bytes,
    I32,
    U32,
    U64,
    F32,
    List(Box<Type>),
    Map(Box<Type>, Box<Type>),
    Set(Box<Type>),
    Shared(Box<Type>),
    Weak(Box<Type>),
    Tuple(Vec<Type>),
    Named(String, Vec<Type>),
    Optional(Box<Type>),
    Fallible(Box<Type>),
    Function {
        parameters: Vec<Type>,
        inout_parameters: Vec<bool>,
        result: Box<Type>,
        uses: BTreeSet<String>,
        unsafe_call: bool,
        generic_parameters: Vec<String>,
        generic_bounds: BTreeMap<String, Vec<ast::TraitBound>>,
    },
    DynamicTrait(String),
}
impl Type {
    /// Return a stable, source-like name for diagnostics and interactive tooling.
    #[must_use]
    pub fn display_name(&self) -> String {
        match self {
            Self::Error => "<error>".into(),
            Self::Int => "Int".into(),
            Self::Float => "Float".into(),
            Self::Bool => "Bool".into(),
            Self::Str => "Str".into(),
            Self::None => "none".into(),
            Self::Byte => "Byte".into(),
            Self::Bytes => "Bytes".into(),
            Self::I32 => "I32".into(),
            Self::U32 => "U32".into(),
            Self::U64 => "U64".into(),
            Self::F32 => "F32".into(),
            Self::List(t) => format!("List<{}>", t.display_name()),
            Self::Map(k, v) => format!("Map<{}, {}>", k.display_name(), v.display_name()),
            Self::Set(t) => format!("Set<{}>", t.display_name()),
            Self::Shared(t) => format!("Shared<{}>", t.display_name()),
            Self::Weak(t) => format!("Weak<{}>", t.display_name()),
            Self::Tuple(v) => format!(
                "({})",
                v.iter()
                    .map(Self::display_name)
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            Self::Named(n, _) => n.clone(),
            Self::Optional(t) => format!("{} | none", t.display_name()),
            Self::Fallible(t) => format!("{}!", t.display_name()),
            Self::DynamicTrait(n) => format!("dyn {n}"),
            Self::Function {
                parameters,
                result,
                unsafe_call,
                ..
            } => format!(
                "{}fn({}) -> {}",
                if *unsafe_call { "unsafe " } else { "" },
                parameters
                    .iter()
                    .map(Self::display_name)
                    .collect::<Vec<_>>()
                    .join(", "),
                result.display_name()
            ),
        }
    }

    /// Backwards-compatible shorthand used by existing diagnostics and tests.
    #[must_use]
    pub fn show(&self) -> String {
        self.display_name()
    }
}
#[derive(Clone, Debug, Default)]
pub struct CheckResult {
    pub diagnostics: Vec<Diagnostic>,
    pub function_types: BTreeMap<String, Type>,
}
impl CheckResult {
    #[must_use]
    pub fn has_errors(&self) -> bool {
        self.diagnostics
            .iter()
            .any(|d| d.severity == astra_diagnostics::Severity::Error)
    }
}
#[derive(Clone)]
struct FunctionInfo {
    ty: Type,
    unsafe_call: bool,
    inout_parameters: Vec<bool>,
    uses: BTreeSet<String>,
    generic_parameters: BTreeSet<String>,
    generic_bounds: BTreeMap<String, Vec<ast::TraitBound>>,
}
#[derive(Clone)]
struct Binding {
    ty: Type,
    mutable: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct MethodSignature {
    ty: Type,
    inout_parameters: Vec<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ResolvedTraitBound {
    name: String,
    arguments: Vec<Type>,
}

#[derive(Clone, Debug)]
struct ImplMethodInfo {
    target: Type,
    impl_generics: BTreeSet<String>,
    impl_bounds: BTreeMap<String, Vec<ast::TraitBound>>,
    trait_name: Option<String>,
    trait_arguments: Vec<Type>,
    signature: MethodSignature,
}

#[derive(Clone, Debug, Default)]
struct ImportedRecords {
    types: BTreeSet<String>,
    enum_variants: BTreeMap<String, BTreeSet<String>>,
    enum_payloads: BTreeMap<String, EnumVariantInfo>,
    record_fields: BTreeMap<String, BTreeMap<String, Type>>,
    record_generics: BTreeMap<String, Vec<String>>,
    nominal_generics: BTreeMap<String, Vec<String>>,
    record_required_fields: BTreeMap<String, BTreeSet<String>>,
    trait_methods: BTreeMap<String, BTreeMap<String, MethodSignature>>,
    trait_generics: BTreeMap<String, Vec<String>>,
    trait_implementations: BTreeSet<String>,
    trait_implementation_details: Vec<(String, Type, Vec<Type>)>,
    impl_methods: BTreeMap<String, BTreeMap<String, Vec<ImplMethodInfo>>>,
    object_safe_traits: BTreeSet<String>,
}

fn qualify_type_names(
    ty: &Type,
    local_types: &BTreeSet<String>,
    alias: &str,
    generic_parameters: &BTreeSet<String>,
) -> Type {
    match ty {
        Type::Named(name, arguments) => Type::Named(
            if local_types.contains(name) && !generic_parameters.contains(name) {
                format!("{alias}.{name}")
            } else {
                name.clone()
            },
            arguments
                .iter()
                .map(|argument| {
                    qualify_type_names(argument, local_types, alias, generic_parameters)
                })
                .collect(),
        ),
        Type::List(inner) => Type::List(Box::new(qualify_type_names(
            inner,
            local_types,
            alias,
            generic_parameters,
        ))),
        Type::Map(key, value) => Type::Map(
            Box::new(qualify_type_names(
                key,
                local_types,
                alias,
                generic_parameters,
            )),
            Box::new(qualify_type_names(
                value,
                local_types,
                alias,
                generic_parameters,
            )),
        ),
        Type::Tuple(items) => Type::Tuple(
            items
                .iter()
                .map(|item| qualify_type_names(item, local_types, alias, generic_parameters))
                .collect(),
        ),
        Type::Optional(inner) => Type::Optional(Box::new(qualify_type_names(
            inner,
            local_types,
            alias,
            generic_parameters,
        ))),
        Type::Fallible(inner) => Type::Fallible(Box::new(qualify_type_names(
            inner,
            local_types,
            alias,
            generic_parameters,
        ))),
        Type::DynamicTrait(name) if local_types.contains(name) => {
            Type::DynamicTrait(format!("{alias}.{name}"))
        }
        Type::Function {
            parameters,
            inout_parameters,
            result,
            uses,
            unsafe_call,
            generic_parameters: function_generics,
            generic_bounds,
        } => {
            let mut nested_generics = generic_parameters.clone();
            nested_generics.extend(function_generics.iter().cloned());
            Type::Function {
                parameters: parameters
                    .iter()
                    .map(|parameter| {
                        qualify_type_names(parameter, local_types, alias, &nested_generics)
                    })
                    .collect(),
                inout_parameters: inout_parameters.clone(),
                result: Box::new(qualify_type_names(
                    result,
                    local_types,
                    alias,
                    &nested_generics,
                )),
                uses: uses.clone(),
                unsafe_call: *unsafe_call,
                generic_parameters: function_generics.clone(),
                generic_bounds: generic_bounds.clone(),
            }
        }
        other => other.clone(),
    }
}

fn qualify_type_syntax(
    ty: &ast::TypeSyntax,
    local_types: &BTreeSet<String>,
    alias: &str,
    generic_parameters: &BTreeSet<String>,
) -> ast::TypeSyntax {
    let kind = match &ty.kind {
        ast::TypeKind::Named { name, arguments } => ast::TypeKind::Named {
            name: if local_types.contains(name) && !generic_parameters.contains(name) {
                format!("{alias}.{name}")
            } else {
                name.clone()
            },
            arguments: arguments
                .iter()
                .map(|argument| {
                    qualify_type_syntax(argument, local_types, alias, generic_parameters)
                })
                .collect(),
        },
        ast::TypeKind::DynamicTrait { name } => ast::TypeKind::DynamicTrait {
            name: if local_types.contains(name) {
                format!("{alias}.{name}")
            } else {
                name.clone()
            },
        },
        ast::TypeKind::Tuple(items) => ast::TypeKind::Tuple(
            items
                .iter()
                .map(|item| qualify_type_syntax(item, local_types, alias, generic_parameters))
                .collect(),
        ),
        ast::TypeKind::Function {
            parameters,
            inout_parameters,
            result,
            uses,
        } => ast::TypeKind::Function {
            parameters: parameters
                .iter()
                .map(|parameter| {
                    qualify_type_syntax(parameter, local_types, alias, generic_parameters)
                })
                .collect(),
            inout_parameters: inout_parameters.clone(),
            result: Box::new(qualify_type_syntax(
                result,
                local_types,
                alias,
                generic_parameters,
            )),
            uses: uses.clone(),
        },
    };
    ast::TypeSyntax {
        kind,
        optional: ty.optional,
        fallible: ty.fallible,
        span: Span::default(),
    }
}

fn qualify_trait_bounds(
    bounds: &[ast::TraitBound],
    local_types: &BTreeSet<String>,
    alias: &str,
    generic_parameters: &BTreeSet<String>,
) -> Vec<ast::TraitBound> {
    bounds
        .iter()
        .map(|bound| ast::TraitBound {
            name: if local_types.contains(&bound.name) {
                format!("{alias}.{}", bound.name)
            } else {
                bound.name.clone()
            },
            arguments: bound
                .arguments
                .iter()
                .map(|argument| {
                    qualify_type_syntax(argument, local_types, alias, generic_parameters)
                })
                .collect(),
            span: Span::default(),
        })
        .collect()
}

fn qualify_bound_map(
    bounds: &BTreeMap<String, Vec<ast::TraitBound>>,
    local_types: &BTreeSet<String>,
    alias: &str,
    generic_parameters: &BTreeSet<String>,
) -> BTreeMap<String, Vec<ast::TraitBound>> {
    bounds
        .iter()
        .map(|(parameter, bounds)| {
            (
                parameter.clone(),
                qualify_trait_bounds(bounds, local_types, alias, generic_parameters),
            )
        })
        .collect()
}

fn qualify_method_signature(
    signature: &MethodSignature,
    local_types: &BTreeSet<String>,
    alias: &str,
    generic_parameters: &BTreeSet<String>,
) -> MethodSignature {
    let mut qualified = signature.clone();
    qualified.ty = qualify_type_names(&signature.ty, local_types, alias, generic_parameters);
    if let Type::Function {
        generic_parameters: method_generics,
        generic_bounds,
        ..
    } = &mut qualified.ty
    {
        let mut all_generics = generic_parameters.clone();
        all_generics.extend(method_generics.iter().cloned());
        for bounds in generic_bounds.values_mut() {
            *bounds = qualify_trait_bounds(bounds, local_types, alias, &all_generics);
        }
    }
    qualified
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn import_module_symbols(
    alias: &str,
    target: &str,
    exports: &BTreeMap<String, BTreeMap<String, FunctionInfo>>,
    record_exports: &BTreeMap<String, ImportedRecords>,
    local_type_names: &BTreeMap<String, BTreeSet<String>>,
    imported_functions: &mut BTreeMap<(String, String), FunctionInfo>,
    imported_aliases: &mut BTreeSet<String>,
    imported_records: &mut ImportedRecords,
) {
    imported_aliases.insert(alias.to_owned());
    let source_types = local_type_names.get(target).cloned().unwrap_or_default();
    if let Some(public_functions) = exports.get(target) {
        for (name, info) in public_functions {
            let mut imported_info = info.clone();
            imported_info.ty =
                qualify_type_names(&info.ty, &source_types, alias, &info.generic_parameters);
            imported_functions.insert((alias.to_owned(), name.clone()), imported_info);
        }
    }
    let Some(records) = record_exports.get(target) else {
        return;
    };
    for name in &records.types {
        let qualified_name = format!("{alias}.{name}");
        imported_records.types.insert(qualified_name.clone());
        let generic_names = records
            .nominal_generics
            .get(name)
            .cloned()
            .unwrap_or_default();
        let generic_set = generic_names.iter().cloned().collect::<BTreeSet<_>>();
        if let Some(variants) = records.enum_variants.get(name) {
            imported_records
                .enum_variants
                .insert(qualified_name.clone(), variants.clone());
        }
        if let Some(payloads) = records.enum_payloads.get(name) {
            imported_records.enum_payloads.insert(
                qualified_name.clone(),
                payloads
                    .iter()
                    .map(|(variant, payload)| {
                        (
                            variant.clone(),
                            payload
                                .iter()
                                .map(|(field, ty)| {
                                    (
                                        field.clone(),
                                        qualify_type_names(ty, &source_types, alias, &generic_set),
                                    )
                                })
                                .collect(),
                        )
                    })
                    .collect(),
            );
        }
        if let Some(methods) = records.trait_methods.get(name) {
            imported_records.trait_methods.insert(
                qualified_name.clone(),
                methods
                    .iter()
                    .map(|(method_name, signature)| {
                        (
                            method_name.clone(),
                            qualify_method_signature(signature, &source_types, alias, &generic_set),
                        )
                    })
                    .collect(),
            );
        }
        if let Some(generics) = records.trait_generics.get(name) {
            imported_records
                .trait_generics
                .insert(qualified_name.clone(), generics.clone());
        }
        if let Some(methods) = records.impl_methods.get(name) {
            for (method_name, candidates) in methods {
                for candidate in candidates {
                    let mut exported = candidate.clone();
                    exported.target = qualify_type_names(
                        &candidate.target,
                        &source_types,
                        alias,
                        &candidate.impl_generics,
                    );
                    exported.impl_bounds = qualify_bound_map(
                        &candidate.impl_bounds,
                        &source_types,
                        alias,
                        &candidate.impl_generics,
                    );
                    exported.trait_name = candidate.trait_name.as_ref().map(|trait_name| {
                        if source_types.contains(trait_name) {
                            format!("{alias}.{trait_name}")
                        } else {
                            trait_name.clone()
                        }
                    });
                    exported.trait_arguments = candidate
                        .trait_arguments
                        .iter()
                        .map(|argument| {
                            qualify_type_names(
                                argument,
                                &source_types,
                                alias,
                                &candidate.impl_generics,
                            )
                        })
                        .collect();
                    exported.signature = qualify_method_signature(
                        &candidate.signature,
                        &source_types,
                        alias,
                        &candidate.impl_generics,
                    );
                    if let Some(trait_name) = &exported.trait_name {
                        imported_records.trait_implementations.insert(format!(
                            "{trait_name}|{:?}|{:?}",
                            exported.target, exported.trait_arguments
                        ));
                    }
                    imported_records
                        .impl_methods
                        .entry(qualified_name.clone())
                        .or_default()
                        .entry(method_name.clone())
                        .or_default()
                        .push(exported);
                }
            }
        }
        if records.object_safe_traits.contains(name) {
            imported_records
                .object_safe_traits
                .insert(qualified_name.clone());
        }
        if let Some(fields) = records.record_fields.get(name) {
            imported_records.record_fields.insert(
                qualified_name.clone(),
                fields
                    .iter()
                    .map(|(field_name, field_type)| {
                        (
                            field_name.clone(),
                            qualify_type_names(field_type, &source_types, alias, &generic_set),
                        )
                    })
                    .collect(),
            );
        }
        imported_records
            .record_generics
            .insert(qualified_name.clone(), generic_names.clone());
        imported_records
            .nominal_generics
            .insert(qualified_name.clone(), generic_names);
        if let Some(required) = records.record_required_fields.get(name) {
            imported_records
                .record_required_fields
                .insert(qualified_name, required.clone());
        }
    }
    for (trait_name, target_type, arguments) in &records.trait_implementation_details {
        let qualified_trait = if source_types.contains(trait_name) {
            format!("{alias}.{trait_name}")
        } else {
            trait_name.clone()
        };
        let qualified_target =
            qualify_type_names(target_type, &source_types, alias, &BTreeSet::new());
        let qualified_arguments = arguments
            .iter()
            .map(|argument| qualify_type_names(argument, &source_types, alias, &BTreeSet::new()))
            .collect::<Vec<_>>();
        imported_records.trait_implementations.insert(format!(
            "{qualified_trait}|{qualified_target:?}|{qualified_arguments:?}"
        ));
    }
}

fn rename_method_bound_type(
    ty: &ast::TypeSyntax,
    names: &BTreeMap<String, String>,
) -> ast::TypeSyntax {
    let kind = match &ty.kind {
        ast::TypeKind::Named { name, arguments } => ast::TypeKind::Named {
            name: names.get(name).cloned().unwrap_or_else(|| name.clone()),
            arguments: arguments
                .iter()
                .map(|argument| rename_method_bound_type(argument, names))
                .collect(),
        },
        ast::TypeKind::DynamicTrait { name } => ast::TypeKind::DynamicTrait { name: name.clone() },
        ast::TypeKind::Tuple(elements) => ast::TypeKind::Tuple(
            elements
                .iter()
                .map(|element| rename_method_bound_type(element, names))
                .collect(),
        ),
        ast::TypeKind::Function {
            parameters,
            inout_parameters,
            result,
            uses,
        } => ast::TypeKind::Function {
            parameters: parameters
                .iter()
                .map(|parameter| rename_method_bound_type(parameter, names))
                .collect(),
            inout_parameters: inout_parameters.clone(),
            result: Box::new(rename_method_bound_type(result, names)),
            uses: uses.clone(),
        },
    };
    ast::TypeSyntax {
        kind,
        optional: ty.optional,
        fallible: ty.fallible,
        span: Span::default(),
    }
}

fn primitive_type_name(ty: &Type) -> &'static str {
    match ty {
        Type::Error => "<error>",
        Type::Int => "Int",
        Type::Float => "Float",
        Type::Bool => "Bool",
        Type::Str => "Str",
        Type::None => "None",
        Type::Byte => "Byte",
        Type::Bytes => "Bytes",
        Type::I32 => "I32",
        Type::U32 => "U32",
        Type::U64 => "U64",
        Type::F32 => "F32",
        _ => unreachable!(),
    }
}

fn type_to_syntax(ty: &Type) -> ast::TypeSyntax {
    let (kind, optional, fallible) = match ty {
        Type::List(inner) => (
            ast::TypeKind::Named {
                name: "List".into(),
                arguments: vec![type_to_syntax(inner)],
            },
            false,
            false,
        ),
        Type::Map(key, value) => (
            ast::TypeKind::Named {
                name: "Map".into(),
                arguments: vec![type_to_syntax(key), type_to_syntax(value)],
            },
            false,
            false,
        ),
        Type::Set(element) => (
            ast::TypeKind::Named {
                name: "Set".into(),
                arguments: vec![type_to_syntax(element)],
            },
            false,
            false,
        ),
        Type::Tuple(items) => (
            ast::TypeKind::Tuple(items.iter().map(type_to_syntax).collect()),
            false,
            false,
        ),
        Type::Named(name, arguments) => (
            ast::TypeKind::Named {
                name: name.clone(),
                arguments: arguments.iter().map(type_to_syntax).collect(),
            },
            false,
            false,
        ),
        Type::DynamicTrait(name) => (
            ast::TypeKind::DynamicTrait { name: name.clone() },
            false,
            false,
        ),
        Type::Optional(inner) => {
            return ast::TypeSyntax {
                optional: true,
                ..type_to_syntax(inner)
            };
        }
        Type::Fallible(inner) => {
            return ast::TypeSyntax {
                fallible: true,
                ..type_to_syntax(inner)
            };
        }
        Type::Function {
            parameters,
            inout_parameters,
            result,
            uses,
            ..
        } => (
            ast::TypeKind::Function {
                parameters: parameters.iter().map(type_to_syntax).collect(),
                inout_parameters: inout_parameters.clone(),
                result: Box::new(type_to_syntax(result)),
                uses: uses.iter().cloned().collect(),
            },
            false,
            false,
        ),
        other => (
            ast::TypeKind::Named {
                name: primitive_type_name(other).into(),
                arguments: Vec::new(),
            },
            false,
            false,
        ),
    };
    ast::TypeSyntax {
        kind,
        optional,
        fallible,
        span: Span::default(),
    }
}

fn substitute_bound_type_syntax(
    ty: &ast::TypeSyntax,
    substitutions: &BTreeMap<String, Type>,
) -> ast::TypeSyntax {
    if let ast::TypeKind::Named { name, arguments } = &ty.kind {
        if arguments.is_empty() {
            if let Some(replacement) = substitutions.get(name) {
                return type_to_syntax(replacement);
            }
        }
    }
    let kind = match &ty.kind {
        ast::TypeKind::Named { name, arguments } => ast::TypeKind::Named {
            name: name.clone(),
            arguments: arguments
                .iter()
                .map(|argument| substitute_bound_type_syntax(argument, substitutions))
                .collect(),
        },
        ast::TypeKind::DynamicTrait { name } => ast::TypeKind::DynamicTrait { name: name.clone() },
        ast::TypeKind::Tuple(items) => ast::TypeKind::Tuple(
            items
                .iter()
                .map(|item| substitute_bound_type_syntax(item, substitutions))
                .collect(),
        ),
        ast::TypeKind::Function {
            parameters,
            inout_parameters,
            result,
            uses,
        } => ast::TypeKind::Function {
            parameters: parameters
                .iter()
                .map(|parameter| substitute_bound_type_syntax(parameter, substitutions))
                .collect(),
            inout_parameters: inout_parameters.clone(),
            result: Box::new(substitute_bound_type_syntax(result, substitutions)),
            uses: uses.clone(),
        },
    };
    ast::TypeSyntax {
        kind,
        optional: ty.optional,
        fallible: ty.fallible,
        span: Span::default(),
    }
}

fn type_syntax_identity(ty: &ast::TypeSyntax) -> String {
    let inner = match &ty.kind {
        ast::TypeKind::Named { name, arguments } => {
            if arguments.is_empty() {
                name.clone()
            } else {
                format!(
                    "{}<{}>",
                    name,
                    arguments
                        .iter()
                        .map(type_syntax_identity)
                        .collect::<Vec<_>>()
                        .join(",")
                )
            }
        }
        ast::TypeKind::DynamicTrait { name } => format!("dyn {name}"),
        ast::TypeKind::Tuple(elements) => format!(
            "({})",
            elements
                .iter()
                .map(type_syntax_identity)
                .collect::<Vec<_>>()
                .join(",")
        ),
        ast::TypeKind::Function {
            parameters,
            inout_parameters,
            result,
            uses,
        } => format!(
            "fn({})->{} uses {}",
            parameters
                .iter()
                .zip(inout_parameters)
                .map(|(parameter, inout)| {
                    format!(
                        "{}{}",
                        if *inout { "inout " } else { "" },
                        type_syntax_identity(parameter)
                    )
                })
                .collect::<Vec<_>>()
                .join(","),
            type_syntax_identity(result),
            uses.join(",")
        ),
    };
    format!(
        "{}{}{}",
        inner,
        if ty.optional { "?" } else { "" },
        if ty.fallible { "!" } else { "" }
    )
}

type EnumPayloadInfo = Vec<(Option<String>, Type)>;
type EnumVariantInfo = BTreeMap<String, EnumPayloadInfo>;

#[must_use]
pub fn check(module: &Module) -> CheckResult {
    Checker::new(module).run()
}

/// Results for a set of named source modules checked together.
#[derive(Clone, Debug, Default)]
pub struct ProjectCheckResult {
    pub modules: BTreeMap<String, CheckResult>,
    pub diagnostics: Vec<Diagnostic>,
}

/// Check a project module set and resolve public functions imported through module aliases.
/// Module names and import paths use dot-separated canonical names.
fn collect_import_cycles(
    module_name: &str,
    graph: &BTreeMap<String, Vec<(String, Span)>>,
    active: &mut Vec<String>,
    complete: &mut BTreeSet<String>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    if complete.contains(module_name) {
        return;
    }
    active.push(module_name.to_owned());
    if let Some(imports) = graph.get(module_name) {
        for (target, span) in imports {
            if let Some(cycle_start) = active.iter().position(|name| name == target) {
                let mut cycle = active[cycle_start..].to_vec();
                cycle.push(target.clone());
                diagnostics.push(Diagnostic::error(
                    "E2143",
                    format!("circular module import: {}", cycle.join(" -> ")),
                    *span,
                ));
            } else if graph.contains_key(target) && !complete.contains(target) {
                collect_import_cycles(target, graph, active, complete, diagnostics);
            }
        }
    }
    active.pop();
    complete.insert(module_name.to_owned());
}

#[must_use]
#[allow(clippy::too_many_lines)]
pub fn check_project(modules: &BTreeMap<String, Module>) -> ProjectCheckResult {
    let mut import_graph = BTreeMap::<String, Vec<(String, Span)>>::new();
    for (module_name, module) in modules {
        let imports = module
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Use(declaration)
                    if declaration.python_library.is_none()
                        && !declaration.module_path.is_empty() =>
                {
                    Some((declaration.module_path.join("."), declaration.span))
                }
                _ => None,
            })
            .collect();
        import_graph.insert(module_name.clone(), imports);
    }

    let mut public_reexports = BTreeMap::<String, Vec<(String, String)>>::new();
    for (module_name, module) in modules {
        for item in &module.items {
            let Item::Use(declaration) = item else {
                continue;
            };
            if !declaration.is_public
                || declaration.python_library.is_some()
                || declaration.module_path.is_empty()
            {
                continue;
            }
            let target = declaration.module_path.join(".");
            let alias = declaration
                .alias
                .clone()
                .or_else(|| declaration.module_path.last().cloned())
                .unwrap_or_default();
            public_reexports
                .entry(module_name.clone())
                .or_default()
                .push((target, alias));
        }
    }

    let mut exports = BTreeMap::<String, BTreeMap<String, FunctionInfo>>::new();
    let mut record_exports = BTreeMap::<String, ImportedRecords>::new();
    let mut local_type_names = BTreeMap::<String, BTreeSet<String>>::new();
    for (module_name, module) in modules {
        let mut indexer = Checker::new(module);
        indexer.index();
        local_type_names.insert(module_name.clone(), indexer.types.clone());
        let mut public_records = ImportedRecords::default();
        for item in &module.items {
            if let Item::Type(record) = item {
                if record.is_public {
                    public_records.types.insert(record.name.clone());
                    if let Some(fields) = indexer.record_fields.get(&record.name) {
                        public_records
                            .record_fields
                            .insert(record.name.clone(), fields.clone());
                    }
                    if let Some(generics) = indexer.record_generics.get(&record.name) {
                        public_records
                            .record_generics
                            .insert(record.name.clone(), generics.clone());
                    }
                    if let Some(generics) = indexer.nominal_generics.get(&record.name) {
                        public_records
                            .nominal_generics
                            .insert(record.name.clone(), generics.clone());
                    }
                    if let Some(required) = indexer.record_required_fields.get(&record.name) {
                        public_records
                            .record_required_fields
                            .insert(record.name.clone(), required.clone());
                    }
                }
            } else if let Item::Enum(enumeration) = item {
                if enumeration.is_public {
                    public_records.types.insert(enumeration.name.clone());
                    if let Some(variants) = indexer.enum_variants.get(&enumeration.name) {
                        public_records
                            .enum_variants
                            .insert(enumeration.name.clone(), variants.clone());
                    }
                    if let Some(payloads) = indexer.enum_payloads.get(&enumeration.name) {
                        public_records
                            .enum_payloads
                            .insert(enumeration.name.clone(), payloads.clone());
                    }
                    if let Some(generics) = indexer.nominal_generics.get(&enumeration.name) {
                        public_records
                            .nominal_generics
                            .insert(enumeration.name.clone(), generics.clone());
                    }
                }
            } else if let Item::Trait(declaration) = item {
                if declaration.is_public {
                    public_records.types.insert(declaration.name.clone());
                    if let Some(methods) = indexer.trait_methods.get(&declaration.name) {
                        public_records
                            .trait_methods
                            .insert(declaration.name.clone(), methods.clone());
                    }
                    if let Some(generics) = indexer.trait_generics.get(&declaration.name) {
                        public_records
                            .trait_generics
                            .insert(declaration.name.clone(), generics.clone());
                        public_records
                            .nominal_generics
                            .insert(declaration.name.clone(), generics.clone());
                    }
                    if trait_object_safety_issue(declaration).is_none() {
                        public_records
                            .object_safe_traits
                            .insert(declaration.name.clone());
                    }
                }
            }
        }
        for item in &module.items {
            let Item::Impl(implementation) = item else {
                continue;
            };
            if !implementation.is_public {
                continue;
            }
            let impl_generics = implementation
                .generics
                .iter()
                .map(|parameter| parameter.name.clone())
                .collect::<BTreeSet<_>>();
            let previous_generics = indexer.generic_types.clone();
            indexer.generic_types.extend(impl_generics.iter().cloned());
            let target_type = indexer.ty(&implementation.target);
            let trait_arguments = implementation
                .trait_arguments
                .iter()
                .map(|argument| indexer.ty(argument))
                .collect::<Vec<_>>();
            indexer.generic_types = previous_generics;
            let Type::Named(target_name, _) = &target_type else {
                continue;
            };
            let qualified_target = target_type.clone();
            let Type::Named(qualified_target_name, _) = &qualified_target else {
                continue;
            };
            if let Some(methods) = indexer.impl_methods.get(target_name) {
                for method in &implementation.methods {
                    let Some(candidates) = methods.get(&method.name) else {
                        continue;
                    };
                    for candidate in candidates
                        .iter()
                        .filter(|candidate| candidate.trait_name == implementation.trait_name)
                    {
                        let mut exported = candidate.clone();
                        exported.target = qualified_target.clone();
                        exported.impl_bounds = candidate.impl_bounds.clone();
                        exported.trait_name.clone_from(&candidate.trait_name);
                        exported.signature = candidate.signature.clone();
                        public_records
                            .impl_methods
                            .entry(qualified_target_name.clone())
                            .or_default()
                            .entry(method.name.clone())
                            .or_default()
                            .push(exported);
                    }
                }
            }
            if let Some(trait_name) = &implementation.trait_name {
                public_records
                    .trait_implementations
                    .insert(format!("{trait_name}|{target_type:?}|{trait_arguments:?}"));
                public_records.trait_implementation_details.push((
                    trait_name.clone(),
                    target_type.clone(),
                    trait_arguments.clone(),
                ));
            }
        }
        record_exports.insert(module_name.clone(), public_records);
        let mut public_functions = BTreeMap::new();
        for item in &module.items {
            match item {
                Item::Function(function) if function.is_public => {
                    if let Some(info) = indexer.functions.get(&function.name) {
                        public_functions.insert(function.name.clone(), info.clone());
                    }
                }
                Item::Extern(declaration) if declaration.is_public => {
                    for function in &declaration.functions {
                        if let Some(info) = indexer.functions.get(&function.name) {
                            public_functions.insert(function.name.clone(), info.clone());
                        }
                    }
                }
                _ => {}
            }
        }
        exports.insert(module_name.clone(), public_functions);
    }

    let mut results = ProjectCheckResult::default();
    let mut complete = BTreeSet::new();
    for module_name in modules.keys() {
        collect_import_cycles(
            module_name,
            &import_graph,
            &mut Vec::new(),
            &mut complete,
            &mut results.diagnostics,
        );
    }
    for (module_name, module) in modules {
        let mut imported_functions = BTreeMap::new();
        let mut imported_aliases = BTreeSet::new();
        let mut imported_records = ImportedRecords::default();
        let mut aliases = BTreeMap::<String, String>::new();
        for item in &module.items {
            let Item::Use(declaration) = item else {
                continue;
            };
            if declaration.python_library.is_some() || declaration.module_path.is_empty() {
                continue;
            }
            let target = declaration.module_path.join(".");
            let alias = declaration
                .alias
                .clone()
                .or_else(|| declaration.module_path.last().cloned())
                .unwrap_or_default();
            if aliases.insert(alias.clone(), target.clone()).is_some() {
                results.diagnostics.push(Diagnostic::error(
                    "E2141",
                    format!("duplicate module import alias {alias}"),
                    declaration.span,
                ));
                continue;
            }
            if !modules.contains_key(&target) {
                results.diagnostics.push(Diagnostic::error(
                    "E2140",
                    format!("imported module {target} was not provided to project checking"),
                    declaration.span,
                ));
                continue;
            }
            import_module_symbols(
                &alias,
                &target,
                &exports,
                &record_exports,
                &local_type_names,
                &mut imported_functions,
                &mut imported_aliases,
                &mut imported_records,
            );
            let mut reexport_frontier = vec![(
                alias.clone(),
                target.clone(),
                BTreeSet::from([target.clone()]),
            )];
            let mut visited_reexports = BTreeSet::new();
            while let Some((parent_alias, parent_target, ancestors)) = reexport_frontier.pop() {
                let Some(reexports) = public_reexports.get(&parent_target) else {
                    continue;
                };
                for (reexport_target, reexport_alias) in reexports {
                    if !modules.contains_key(reexport_target) || ancestors.contains(reexport_target)
                    {
                        continue;
                    }
                    let nested_alias = format!("{parent_alias}.{reexport_alias}");
                    if !visited_reexports.insert((nested_alias.clone(), reexport_target.clone())) {
                        continue;
                    }
                    if imported_aliases.contains(&nested_alias) {
                        results.diagnostics.push(Diagnostic::error(
                            "E2141",
                            format!("duplicate module import alias {nested_alias}"),
                            declaration.span,
                        ));
                        continue;
                    }
                    import_module_symbols(
                        &nested_alias,
                        reexport_target,
                        &exports,
                        &record_exports,
                        &local_type_names,
                        &mut imported_functions,
                        &mut imported_aliases,
                        &mut imported_records,
                    );
                    let mut next_ancestors = ancestors.clone();
                    next_ancestors.insert(reexport_target.clone());
                    reexport_frontier.push((nested_alias, reexport_target.clone(), next_ancestors));
                }
            }
        }
        let checker = Checker::new_with_imported_records(
            module,
            imported_functions,
            imported_aliases,
            imported_records,
        );
        results.modules.insert(module_name.clone(), checker.run());
    }
    results
}

struct Checker<'a> {
    module: &'a Module,
    diagnostics: Vec<Diagnostic>,
    functions: BTreeMap<String, FunctionInfo>,
    imported_functions: BTreeMap<(String, String), FunctionInfo>,
    imported_aliases: BTreeSet<String>,
    types: BTreeSet<String>,
    enum_variants: BTreeMap<String, BTreeSet<String>>,
    enum_payloads: BTreeMap<String, EnumVariantInfo>,
    record_fields: BTreeMap<String, BTreeMap<String, Type>>,
    record_generics: BTreeMap<String, Vec<String>>,
    nominal_generics: BTreeMap<String, Vec<String>>,
    record_required_fields: BTreeMap<String, BTreeSet<String>>,
    trait_methods: BTreeMap<String, BTreeMap<String, MethodSignature>>,
    trait_generics: BTreeMap<String, Vec<String>>,
    trait_implementations: BTreeSet<String>,
    impl_methods: BTreeMap<String, BTreeMap<String, Vec<ImplMethodInfo>>>,
    object_safe_traits: BTreeSet<String>,
    generic_types: BTreeSet<String>,
    active_generic_bounds: BTreeMap<String, BTreeSet<String>>,
    active_generic_traits: BTreeMap<String, Vec<ResolvedTraitBound>>,
    scopes: Vec<BTreeMap<String, Binding>>,
    lambda_scope_depths: Vec<usize>,
    lambda_return_collectors: Vec<Vec<Type>>,
    active_uses: BTreeSet<String>,
    unsafe_depth: usize,
    effect_collectors: Vec<BTreeSet<String>>,
    self_type: Option<Type>,
    return_type: Type,
    expected_call_result: Option<Type>,
    loop_depth: usize,
    infer_private_effects: bool,
    suppress_diagnostics: bool,
}
impl<'a> Checker<'a> {
    fn new(module: &'a Module) -> Self {
        Self::new_with_imports(module, BTreeMap::new(), BTreeSet::new())
    }

    fn new_with_imports(
        module: &'a Module,
        imported_functions: BTreeMap<(String, String), FunctionInfo>,
        imported_aliases: BTreeSet<String>,
    ) -> Self {
        Self::new_with_imported_records(
            module,
            imported_functions,
            imported_aliases,
            ImportedRecords::default(),
        )
    }

    fn new_with_imported_records(
        module: &'a Module,
        imported_functions: BTreeMap<(String, String), FunctionInfo>,
        imported_aliases: BTreeSet<String>,
        imported_records: ImportedRecords,
    ) -> Self {
        Self {
            module,
            diagnostics: vec![],
            functions: BTreeMap::new(),
            imported_functions,
            imported_aliases,
            types: imported_records.types,
            enum_variants: imported_records.enum_variants,
            enum_payloads: imported_records.enum_payloads,
            record_fields: imported_records.record_fields,
            record_generics: imported_records.record_generics,
            nominal_generics: imported_records.nominal_generics,
            record_required_fields: imported_records.record_required_fields,
            trait_methods: imported_records.trait_methods,
            trait_generics: imported_records.trait_generics,
            trait_implementations: imported_records.trait_implementations,
            impl_methods: imported_records.impl_methods,
            object_safe_traits: imported_records.object_safe_traits,
            generic_types: BTreeSet::new(),
            active_generic_bounds: BTreeMap::new(),
            active_generic_traits: BTreeMap::new(),
            scopes: vec![],
            lambda_scope_depths: Vec::new(),
            lambda_return_collectors: Vec::new(),
            active_uses: BTreeSet::new(),
            unsafe_depth: 0,
            effect_collectors: Vec::new(),
            self_type: None,
            return_type: Type::None,
            expected_call_result: None,
            loop_depth: 0,
            infer_private_effects: false,
            suppress_diagnostics: false,
        }
    }
    fn run(mut self) -> CheckResult {
        self.index();
        self.infer_private_function_effects();
        self.infer_private_effects = true;
        for item in &self.module.items {
            match item {
                Item::Function(f) => self.function(f),
                Item::Constant(c) => {
                    let got = self.expr(&c.value);
                    if let Some(a) = &c.annotation {
                        let expected = self.ty(a);
                        self.expect(&expected, &got, c.value.span());
                    }
                }
                Item::Test(t) => {
                    self.scopes.push(BTreeMap::new());
                    self.active_uses.clear();
                    self.return_type = Type::None;
                    self.block(&t.body);
                    self.scopes.pop();
                }
                _ => {}
            }
        }
        self.infer_private_effects = false;
        let function_types = self
            .functions
            .iter()
            .map(|(n, f)| (n.clone(), f.ty.clone()))
            .collect();
        CheckResult {
            diagnostics: self.diagnostics,
            function_types,
        }
    }
    fn infer_private_function_effects(&mut self) {
        let private_functions = self
            .module
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Function(function) if !function.is_public => Some(function),
                _ => None,
            })
            .collect::<Vec<_>>();
        if private_functions.is_empty() {
            return;
        }
        self.infer_private_effects = true;
        self.suppress_diagnostics = true;
        for _ in 0..=private_functions.len() {
            let before = private_functions
                .iter()
                .filter_map(|function| {
                    self.functions
                        .get(&function.name)
                        .map(|info| (function.name.clone(), info.uses.clone()))
                })
                .collect::<BTreeMap<_, _>>();
            for function in &private_functions {
                self.function(function);
            }
            let after = private_functions
                .iter()
                .filter_map(|function| {
                    self.functions
                        .get(&function.name)
                        .map(|info| (function.name.clone(), info.uses.clone()))
                })
                .collect::<BTreeMap<_, _>>();
            if before == after {
                break;
            }
        }
        self.suppress_diagnostics = false;
        self.infer_private_effects = false;
    }
    fn check_generic_parameters(&mut self, parameters: &[ast::GenericParameter]) {
        let mut seen = BTreeSet::new();
        for parameter in parameters {
            if !seen.insert(parameter.name.clone()) {
                self.err(
                    "E2075",
                    format!("duplicate generic parameter {}", parameter.name),
                    parameter.span,
                );
            }
        }
    }
    fn check_generic_bounds(&mut self, parameters: &[ast::GenericParameter]) {
        let previous_generic_types = self.generic_types.clone();
        self.generic_types
            .extend(parameters.iter().map(|parameter| parameter.name.clone()));
        for parameter in parameters {
            let mut seen_bounds = BTreeSet::new();
            for bound in &parameter.bounds {
                let identity = format!(
                    "{}|{}",
                    bound.name,
                    bound
                        .arguments
                        .iter()
                        .map(type_syntax_identity)
                        .collect::<Vec<_>>()
                        .join(",")
                );
                if !seen_bounds.insert(identity) {
                    self.err(
                        "E2077",
                        format!(
                            "duplicate trait bound {} on generic parameter {}",
                            bound.name, parameter.name
                        ),
                        bound.span,
                    );
                }
                if !self.trait_methods.contains_key(&bound.name) {
                    self.err(
                        "E2073",
                        format!("generic bound refers to unknown trait {}", bound.name),
                        bound.span,
                    );
                } else if self.trait_generics.get(&bound.name).map_or(0, Vec::len)
                    != bound.arguments.len()
                {
                    self.err(
                        "E2078",
                        format!(
                            "trait bound {} expects {} type argument(s), found {}",
                            bound.name,
                            self.trait_generics.get(&bound.name).map_or(0, Vec::len),
                            bound.arguments.len()
                        ),
                        bound.span,
                    );
                }
                for argument in &bound.arguments {
                    let _ = self.ty(argument);
                }
            }
        }
        self.generic_types = previous_generic_types;
    }
    fn method_signature(
        &mut self,
        generics: &[ast::GenericParameter],
        parameters: &[ast::Parameter],
        return_type: Option<&ast::TypeSyntax>,
        uses: &[String],
    ) -> MethodSignature {
        self.check_generic_parameters(generics);
        let previous_generic_types = self.generic_types.clone();
        self.generic_types
            .extend(generics.iter().map(|parameter| parameter.name.clone()));
        let inout_parameters = parameters
            .iter()
            .map(|parameter| parameter.inout)
            .collect::<Vec<_>>();
        let raw_parameters = parameters
            .iter()
            .map(|parameter| self.ty(&parameter.ty))
            .collect::<Vec<_>>();
        let raw_result = return_type.map_or(Type::None, |ty| self.ty(ty));
        let canonical_names = generics
            .iter()
            .enumerate()
            .map(|(index, _)| format!("\0astra_method_{index}"))
            .collect::<Vec<_>>();
        let substitutions = generics
            .iter()
            .zip(&canonical_names)
            .map(|(parameter, canonical)| {
                (
                    parameter.name.clone(),
                    Type::Named(canonical.clone(), Vec::new()),
                )
            })
            .collect::<BTreeMap<_, _>>();
        let parameters = raw_parameters
            .iter()
            .map(|ty| Self::substitute_type(ty, &substitutions))
            .collect();
        let result = Self::substitute_type(&raw_result, &substitutions);
        let canonical_names_by_parameter = generics
            .iter()
            .zip(&canonical_names)
            .map(|(parameter, canonical)| (parameter.name.clone(), canonical.clone()))
            .collect::<BTreeMap<_, _>>();
        let mut generic_bounds = BTreeMap::new();
        for (parameter, canonical) in generics.iter().zip(&canonical_names) {
            let bounds = parameter
                .bounds
                .iter()
                .map(|bound| ast::TraitBound {
                    name: bound.name.clone(),
                    arguments: bound
                        .arguments
                        .iter()
                        .map(|argument| {
                            rename_method_bound_type(argument, &canonical_names_by_parameter)
                        })
                        .collect(),
                    span: Span::default(),
                })
                .collect();
            generic_bounds.insert(canonical.clone(), bounds);
        }
        self.generic_types = previous_generic_types;
        MethodSignature {
            ty: Type::Function {
                parameters,
                inout_parameters: inout_parameters.clone(),
                result: Box::new(result),
                uses: uses.iter().cloned().collect(),
                unsafe_call: false,
                generic_parameters: canonical_names,
                generic_bounds,
            },
            inout_parameters,
        }
    }
    fn analyze_impl_method(&mut self, method: &ast::Function, signature: &mut MethodSignature) {
        if method.is_public {
            self.function(method);
            return;
        }
        self.effect_collectors.push(BTreeSet::new());
        self.function(method);
        let inferred = self.effect_collectors.pop().unwrap_or_default();
        if let Type::Function { uses, .. } = &mut signature.ty {
            uses.extend(inferred);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn register_impl_method(
        &mut self,
        target: &Type,
        implementation_generics: &[ast::GenericParameter],
        trait_name: Option<String>,
        trait_arguments: Vec<Type>,
        method_name: &str,
        signature: MethodSignature,
        span: Span,
    ) {
        let Type::Named(target_name, _) = target else {
            return;
        };
        let candidates = self
            .impl_methods
            .entry(target_name.clone())
            .or_default()
            .entry(method_name.to_owned())
            .or_default();
        if trait_name.is_none()
            && candidates
                .iter()
                .any(|candidate| candidate.trait_name.is_none())
        {
            self.err(
                "E2130",
                format!("duplicate inherent method {method_name} for {target_name}"),
                span,
            );
            return;
        }
        candidates.push(ImplMethodInfo {
            target: target.clone(),
            impl_generics: implementation_generics
                .iter()
                .map(|parameter| parameter.name.clone())
                .collect(),
            impl_bounds: implementation_generics
                .iter()
                .map(|parameter| (parameter.name.clone(), parameter.bounds.clone()))
                .collect(),
            trait_name,
            trait_arguments,
            signature,
        });
    }

    fn resolve_static_method(
        &mut self,
        type_name: &str,
        method_name: &str,
        span: Span,
    ) -> Option<MethodSignature> {
        let candidates = self.impl_methods.get(type_name)?.get(method_name)?.clone();
        let mut matches = Vec::new();
        for candidate in candidates {
            if candidate.trait_name.is_some() || !candidate.impl_generics.is_empty() {
                continue;
            }
            let Type::Function {
                parameters,
                result,
                uses,
                unsafe_call,
                generic_parameters,
                generic_bounds,
                ..
            } = candidate.signature.ty.clone()
            else {
                continue;
            };
            let has_receiver = parameters
                .first()
                .is_some_and(|first| *first == candidate.target);
            if has_receiver {
                continue;
            }
            self.check_generic_requirements(&candidate.impl_bounds, &BTreeMap::new(), span);
            matches.push(MethodSignature {
                ty: Type::Function {
                    parameters,
                    inout_parameters: candidate.signature.inout_parameters.clone(),
                    result,
                    uses,
                    unsafe_call,
                    generic_parameters,
                    generic_bounds,
                },
                inout_parameters: candidate.signature.inout_parameters,
            });
        }
        match matches.len() {
            0 => None,
            1 => matches.pop(),
            _ => {
                self.err(
                    "E2134",
                    format!("static method {type_name}.{method_name} is ambiguous"),
                    span,
                );
                Some(MethodSignature {
                    ty: Type::Error,
                    inout_parameters: Vec::new(),
                })
            }
        }
    }

    #[allow(clippy::too_many_lines)]
    fn resolve_impl_method(
        &mut self,
        receiver_type: &Type,
        method_name: &str,
        span: Span,
    ) -> Option<MethodSignature> {
        let Type::Named(receiver_name, _) = receiver_type else {
            return None;
        };
        let candidates = self
            .impl_methods
            .get(receiver_name)
            .and_then(|methods| methods.get(method_name))
            .cloned()?;
        let mut matching = Vec::new();
        for candidate in candidates {
            let mut substitutions = BTreeMap::new();
            if !infer_generic_types(
                &candidate.target,
                receiver_type,
                &candidate.impl_generics,
                &mut substitutions,
            ) {
                continue;
            }
            self.check_generic_requirements(&candidate.impl_bounds, &substitutions, span);
            let Type::Function {
                parameters,
                result,
                uses,
                unsafe_call,
                generic_parameters,
                generic_bounds,
                ..
            } = Self::substitute_type(&candidate.signature.ty, &substitutions)
            else {
                continue;
            };
            let Some(receiver_parameter) = parameters.first() else {
                continue;
            };
            let mut receiver_substitutions = substitutions.clone();
            if !infer_generic_types(
                receiver_parameter,
                receiver_type,
                &candidate.impl_generics,
                &mut receiver_substitutions,
            ) {
                continue;
            }
            if Self::substitute_type(receiver_parameter, &receiver_substitutions) != *receiver_type
            {
                continue;
            }
            matching.push((
                MethodSignature {
                    ty: Type::Function {
                        parameters: parameters.into_iter().skip(1).collect(),
                        inout_parameters: candidate
                            .signature
                            .inout_parameters
                            .iter()
                            .skip(1)
                            .copied()
                            .collect(),
                        result,
                        uses,
                        unsafe_call,
                        generic_parameters,
                        generic_bounds,
                    },
                    inout_parameters: candidate
                        .signature
                        .inout_parameters
                        .iter()
                        .skip(1)
                        .copied()
                        .collect(),
                },
                candidate.trait_name,
            ));
        }
        if matching.iter().any(|(_, trait_name)| trait_name.is_none()) {
            matching.retain(|(_, trait_name)| trait_name.is_none());
        }
        match matching.len() {
            0 => None,
            1 => matching.pop().map(|(signature, _)| signature),
            _ => {
                let sources = matching
                    .iter()
                    .map(|(_, trait_name)| trait_name.as_deref().unwrap_or("inherent"))
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .collect::<Vec<_>>()
                    .join(", ");
                self.err(
                    "E2131",
                    format!("method {method_name} is ambiguous for {receiver_name} (candidates: {sources})"),
                    span,
                );
                Some(MethodSignature {
                    ty: Type::Error,
                    inout_parameters: Vec::new(),
                })
            }
        }
    }

    #[allow(clippy::too_many_lines)]
    fn index(&mut self) {
        for item in &self.module.items {
            match item {
                Item::Type(t) => {
                    self.check_generic_parameters(&t.generics);
                    if !self.types.insert(t.name.clone()) {
                        self.err("E2001", format!("duplicate type {}", t.name), t.span);
                    }
                    let generic_names = t
                        .generics
                        .iter()
                        .map(|parameter| parameter.name.clone())
                        .collect::<Vec<_>>();
                    self.record_generics
                        .insert(t.name.clone(), generic_names.clone());
                    self.nominal_generics.insert(t.name.clone(), generic_names);
                }
                Item::Enum(e) => {
                    self.check_generic_parameters(&e.generics);
                    if !self.types.insert(e.name.clone()) {
                        self.err("E2001", format!("duplicate type {}", e.name), e.span);
                    }
                    let variants = e.variants.iter().map(|v| v.name.clone()).collect();
                    self.enum_variants.insert(e.name.clone(), variants);
                    self.nominal_generics.insert(
                        e.name.clone(),
                        e.generics.iter().map(|p| p.name.clone()).collect(),
                    );
                }
                Item::Trait(t) => {
                    self.check_generic_parameters(&t.generics);
                    let previous_generic_types = self.generic_types.clone();
                    self.generic_types
                        .extend(t.generics.iter().map(|p| p.name.clone()));
                    let mut methods = BTreeMap::new();
                    for method in &t.functions {
                        let signature = self.method_signature(
                            &method.generics,
                            &method.parameters,
                            method.return_type.as_ref(),
                            &method.uses,
                        );
                        if methods.insert(method.name.clone(), signature).is_some() {
                            self.err(
                                "E2106",
                                format!("duplicate method {} in trait {}", method.name, t.name),
                                method.span,
                            );
                        }
                    }
                    self.trait_methods.insert(t.name.clone(), methods);
                    self.trait_generics.insert(
                        t.name.clone(),
                        t.generics.iter().map(|p| p.name.clone()).collect(),
                    );
                    self.generic_types = previous_generic_types;
                    if !self.types.insert(t.name.clone()) {
                        self.err(
                            "E2001",
                            format!("duplicate type or trait {}", t.name),
                            t.span,
                        );
                    }
                }
                Item::Function(f) => {
                    self.check_generic_parameters(&f.generics);
                    let generic_parameters = f
                        .generics
                        .iter()
                        .map(|parameter| parameter.name.clone())
                        .collect::<BTreeSet<_>>();
                    let generic_bounds = f
                        .generics
                        .iter()
                        .map(|parameter| (parameter.name.clone(), parameter.bounds.clone()))
                        .collect::<BTreeMap<_, _>>();
                    self.generic_types
                        .extend(generic_parameters.iter().cloned());
                    let ps = f.parameters.iter().map(|p| self.ty(&p.ty)).collect();
                    let result = f.return_type.as_ref().map_or(Type::None, |t| self.ty(t));
                    let uses = f.uses.iter().cloned().collect::<BTreeSet<_>>();
                    let ty = Type::Function {
                        parameters: ps,
                        inout_parameters: f
                            .parameters
                            .iter()
                            .map(|parameter| parameter.inout)
                            .collect(),
                        result: Box::new(result),
                        uses: uses.clone(),
                        unsafe_call: false,
                        generic_parameters: generic_parameters.iter().cloned().collect(),
                        generic_bounds: generic_bounds.clone(),
                    };
                    if self
                        .functions
                        .insert(
                            f.name.clone(),
                            FunctionInfo {
                                ty,
                                unsafe_call: false,
                                inout_parameters: f
                                    .parameters
                                    .iter()
                                    .map(|parameter| parameter.inout)
                                    .collect(),
                                uses,
                                generic_parameters: generic_parameters.clone(),
                                generic_bounds,
                            },
                        )
                        .is_some()
                    {
                        self.err("E2002", format!("duplicate function {}", f.name), f.span);
                    }
                    for parameter in &generic_parameters {
                        self.generic_types.remove(parameter);
                    }
                }
                Item::Extern(declaration) => {
                    let is_builtin = declaration.library.starts_with("AstraBuiltin.");
                    let builtin_namespace = declaration
                        .library
                        .strip_prefix("AstraBuiltin.")
                        .unwrap_or("");
                    if is_builtin && declaration.link.is_some() {
                        self.err(
                            "E2062",
                            "compiler built-in declarations cannot specify a native library path",
                            declaration.span,
                        );
                    }
                    for external in &declaration.functions {
                        let parameters = external
                            .parameters
                            .iter()
                            .map(|parameter| self.ty(&parameter.ty))
                            .collect::<Vec<_>>();
                        let result = external
                            .return_type
                            .as_ref()
                            .map_or(Type::None, |ty| self.ty(ty));
                        if !is_builtin {
                            for (parameter, parameter_type) in
                                external.parameters.iter().zip(&parameters)
                            {
                                if !matches!(
                                    parameter_type,
                                    Type::Int | Type::Float | Type::Bool | Type::Error
                                ) {
                                    self.err(
                                    "E2060",
                                    format!(
                                        "C ABI parameter '{}' has unsupported type {}; supported parameter types are Int, Float, and Bool",
                                        parameter.name,
                                        parameter_type.display_name()
                                    ),
                                    parameter.span,
                                );
                                }
                            }
                            if !matches!(
                                result,
                                Type::Int | Type::Float | Type::Bool | Type::None | Type::Error
                            ) {
                                self.err(
                                "E2061",
                                format!(
                                    "C ABI function '{}' has unsupported result type {}; supported results are Int, Float, Bool, and Unit",
                                    external.name,
                                    result.display_name()
                                ),
                                external.span,
                            );
                            }
                        }
                        let inout_parameters = vec![false; parameters.len()];
                        let uses = if is_builtin {
                            if builtin_namespace == "prelude"
                                && matches!(external.name.as_str(), "print" | "println")
                            {
                                BTreeSet::from(["io.write".to_string()])
                            } else {
                                BTreeSet::new()
                            }
                        } else {
                            BTreeSet::from(["native".to_string()])
                        };
                        let ty = Type::Function {
                            parameters,
                            inout_parameters: inout_parameters.clone(),
                            result: Box::new(result),
                            uses: uses.clone(),
                            unsafe_call: !is_builtin,
                            generic_parameters: Vec::new(),
                            generic_bounds: BTreeMap::new(),
                        };
                        if self
                            .functions
                            .insert(
                                external.name.clone(),
                                FunctionInfo {
                                    ty,
                                    unsafe_call: !is_builtin,
                                    inout_parameters,
                                    uses,
                                    generic_parameters: BTreeSet::new(),
                                    generic_bounds: BTreeMap::new(),
                                },
                            )
                            .is_some()
                        {
                            self.err(
                                "E2002",
                                format!("duplicate function {}", external.name),
                                external.span,
                            );
                        }
                    }
                }
                _ => {}
            }
        }
        // Validate bounds only after every trait has been indexed, so declaration order is irrelevant.
        for item in &self.module.items {
            let parameters = match item {
                Item::Type(decl) => Some(decl.generics.as_slice()),
                Item::Enum(decl) => Some(decl.generics.as_slice()),
                Item::Trait(decl) => Some(decl.generics.as_slice()),
                Item::Function(decl) => Some(decl.generics.as_slice()),
                Item::Impl(decl) => Some(decl.generics.as_slice()),
                _ => None,
            };
            if let Some(parameters) = parameters {
                self.check_generic_bounds(parameters);
            }
            match item {
                Item::Trait(declaration) => {
                    let previous = self.generic_types.clone();
                    self.generic_types.extend(
                        declaration
                            .generics
                            .iter()
                            .map(|parameter| parameter.name.clone()),
                    );
                    for method in &declaration.functions {
                        self.check_generic_bounds(&method.generics);
                    }
                    self.generic_types = previous;
                }
                Item::Impl(declaration) => {
                    let previous = self.generic_types.clone();
                    self.generic_types.extend(
                        declaration
                            .generics
                            .iter()
                            .map(|parameter| parameter.name.clone()),
                    );
                    for method in &declaration.methods {
                        self.check_generic_bounds(&method.generics);
                    }
                    self.generic_types = previous;
                }
                _ => {}
            }
        }
        // Resolve enum payload types after all nominal declarations are indexed.
        for item in &self.module.items {
            if let Item::Enum(decl) = item {
                let mut variants = BTreeMap::new();
                let generic_names = decl
                    .generics
                    .iter()
                    .map(|parameter| parameter.name.clone())
                    .collect::<Vec<_>>();
                self.generic_types.extend(generic_names.iter().cloned());
                for variant in &decl.variants {
                    let mut payload_names = BTreeSet::new();
                    let payload = variant
                        .payload
                        .iter()
                        .map(|entry| match entry {
                            ast::EnumPayload::Named(field) => {
                                if !payload_names.insert(field.name.clone()) {
                                    self.err(
                                        "E2118",
                                        format!(
                                            "duplicate payload field {} in {}::{}",
                                            field.name, decl.name, variant.name
                                        ),
                                        field.span,
                                    );
                                }
                                (Some(field.name.clone()), self.ty(&field.ty))
                            }
                            ast::EnumPayload::Positional(ty) => (None, self.ty(ty)),
                        })
                        .collect();
                    if variants.insert(variant.name.clone(), payload).is_some() {
                        self.err(
                            "E2110",
                            format!("duplicate enum variant {}::{}", decl.name, variant.name),
                            variant.span,
                        );
                    }
                }
                self.enum_payloads.insert(decl.name.clone(), variants);
                for generic_name in generic_names {
                    self.generic_types.remove(&generic_name);
                }
            }
        }
        // Resolve record fields only after every nominal type has been indexed.
        for item in &self.module.items {
            if let Item::Type(record) = item {
                let generic_names = record
                    .generics
                    .iter()
                    .map(|parameter| parameter.name.clone())
                    .collect::<Vec<_>>();
                self.generic_types.extend(generic_names.iter().cloned());
                let mut fields = BTreeMap::new();
                let mut required_fields = BTreeSet::new();
                for field in &record.fields {
                    let field_type = self.ty(&field.ty);
                    if field.default.is_none() {
                        required_fields.insert(field.name.clone());
                    }
                    if fields.insert(field.name.clone(), field_type).is_some() {
                        self.err(
                            "E2090",
                            format!("duplicate field {} on {}", field.name, record.name),
                            field.span,
                        );
                    }
                }
                self.record_fields.insert(record.name.clone(), fields);
                self.record_required_fields
                    .insert(record.name.clone(), required_fields);
                for generic_name in generic_names {
                    self.generic_types.remove(&generic_name);
                }
            }
        }
        // Check each trait implementation against the declared method contract.
        let mut seen_implementations = BTreeSet::new();
        for item in &self.module.items {
            if let Item::Impl(implementation) = item {
                self.check_generic_parameters(&implementation.generics);
                let previous_generic_types = self.generic_types.clone();
                self.generic_types
                    .extend(implementation.generics.iter().map(|p| p.name.clone()));
                let previous_impl_bounds = self.active_generic_bounds.clone();
                for parameter in &implementation.generics {
                    let resolved_bounds = parameter
                        .bounds
                        .iter()
                        .map(|bound| {
                            format!(
                                "{}|{:?}",
                                bound.name,
                                bound
                                    .arguments
                                    .iter()
                                    .map(|arg| self.ty(arg))
                                    .collect::<Vec<_>>()
                            )
                        })
                        .collect();
                    self.active_generic_bounds
                        .insert(parameter.name.clone(), resolved_bounds);
                }
                let target_type = self.ty(&implementation.target);
                let previous_self_type = self.self_type.replace(target_type.clone());
                let Some(trait_name) = implementation.trait_name.as_ref() else {
                    for method in &implementation.methods {
                        let mut signature = self.method_signature(
                            &method.generics,
                            &method.parameters,
                            method.return_type.as_ref(),
                            &method.uses,
                        );
                        self.analyze_impl_method(method, &mut signature);
                        self.register_impl_method(
                            &target_type,
                            &implementation.generics,
                            None,
                            Vec::new(),
                            &method.name,
                            signature,
                            method.span,
                        );
                    }
                    self.self_type = previous_self_type;
                    self.generic_types = previous_generic_types;
                    self.active_generic_bounds = previous_impl_bounds;
                    continue;
                };
                let Some(mut required) = self.trait_methods.get(trait_name).cloned() else {
                    self.err(
                        "E2100",
                        format!("unknown trait {trait_name}"),
                        implementation.span,
                    );
                    self.generic_types = previous_generic_types;
                    self.active_generic_bounds = previous_impl_bounds;
                    continue;
                };
                let trait_parameters = self
                    .trait_generics
                    .get(trait_name)
                    .cloned()
                    .unwrap_or_default();
                let trait_arity_valid =
                    trait_parameters.len() == implementation.trait_arguments.len();
                if !trait_arity_valid {
                    self.err(
                        "E2112",
                        format!(
                            "trait {trait_name} expects {} type arguments, got {}",
                            trait_parameters.len(),
                            implementation.trait_arguments.len()
                        ),
                        implementation.span,
                    );
                }
                let trait_substitutions = trait_parameters
                    .iter()
                    .zip(&implementation.trait_arguments)
                    .map(|(name, argument)| (name.clone(), self.ty(argument)))
                    .collect::<BTreeMap<_, _>>();
                for signature in required.values_mut() {
                    signature.ty = Self::substitute_type(&signature.ty, &trait_substitutions);
                }
                let trait_argument_types = implementation
                    .trait_arguments
                    .iter()
                    .map(|argument| self.ty(argument))
                    .collect::<Vec<_>>();
                if trait_arity_valid {
                    self.trait_implementations.insert(format!(
                        "{trait_name}|{target_type:?}|{trait_argument_types:?}"
                    ));
                }
                let implementation_key =
                    format!("{trait_name} for {target_type:?} {trait_argument_types:?}");
                if !seen_implementations.insert(implementation_key) {
                    self.err(
                        "E2105",
                        format!(
                            "duplicate implementation of {trait_name} for {}",
                            target_type.show()
                        ),
                        implementation.span,
                    );
                }
                let mut provided = BTreeMap::new();
                for method in &implementation.methods {
                    let mut signature = self.method_signature(
                        &method.generics,
                        &method.parameters,
                        method.return_type.as_ref(),
                        &method.uses,
                    );
                    self.analyze_impl_method(method, &mut signature);
                    if provided.insert(method.name.clone(), signature).is_some() {
                        self.err(
                            "E2103",
                            format!("duplicate implementation method {}", method.name),
                            method.span,
                        );
                    }
                }
                for name in provided.keys() {
                    if !required.contains_key(name) {
                        self.err(
                            "E2104",
                            format!("method {name} is not declared by trait {trait_name}"),
                            implementation.span,
                        );
                    }
                }
                let self_substitutions = BTreeMap::from([("Self".to_owned(), target_type.clone())]);
                for (name, expected) in &required {
                    let expected = MethodSignature {
                        ty: Self::substitute_type(&expected.ty, &self_substitutions),
                        inout_parameters: expected.inout_parameters.clone(),
                    };
                    match provided.get(name) {
                        None => self.err("E2101", format!("implementation of {trait_name} is missing method {name}"), implementation.span),
                        Some(actual) if *actual != expected => self.err("E2102", format!("method {name} does not match the signature required by {trait_name}"), implementation.span),
                        Some(_) => {}
                    }
                }
                if trait_arity_valid {
                    for (method_name, signature) in provided {
                        self.register_impl_method(
                            &target_type,
                            &implementation.generics,
                            Some(trait_name.clone()),
                            trait_argument_types.clone(),
                            &method_name,
                            signature,
                            implementation.span,
                        );
                    }
                }
                self.self_type = previous_self_type;
                self.generic_types = previous_generic_types;
                self.active_generic_bounds = previous_impl_bounds;
            }
        }
    }
    fn record_effects(&mut self, effects: &BTreeSet<String>) {
        if let Some(collector) = self.effect_collectors.last_mut() {
            collector.extend(effects.iter().cloned());
        }
    }
    fn check_generic_requirements(
        &mut self,
        bounds: &BTreeMap<String, Vec<ast::TraitBound>>,
        substitutions: &BTreeMap<String, Type>,
        span: Span,
    ) {
        let previous_generic_types = self.generic_types.clone();
        self.generic_types.extend(substitutions.keys().cloned());
        for (parameter, required_traits) in bounds {
            let Some(concrete_type) = substitutions.get(parameter) else {
                continue;
            };
            for required_trait in required_traits {
                if !self.trait_methods.contains_key(&required_trait.name) {
                    self.err(
                        "E2073",
                        format!(
                            "generic bound refers to unknown trait {}",
                            required_trait.name
                        ),
                        span,
                    );
                    continue;
                }
                let trait_arguments = required_trait
                    .arguments
                    .iter()
                    .map(|argument| Self::substitute_type(&self.ty(argument), substitutions))
                    .collect::<Vec<_>>();
                let bound_key = format!("{}|{:?}", required_trait.name, trait_arguments);
                let implementation_key = format!(
                    "{}|{:?}|{:?}",
                    required_trait.name, concrete_type, trait_arguments
                );
                let proven_by_parameter = match concrete_type {
                    Type::Named(parameter_name, arguments) if arguments.is_empty() => self
                        .active_generic_bounds
                        .get(parameter_name)
                        .is_some_and(|active| active.contains(&bound_key)),
                    _ => false,
                };
                if !proven_by_parameter && !self.trait_implementations.contains(&implementation_key)
                {
                    self.err(
                        "E2074",
                        format!(
                            "type {} does not implement required trait {}",
                            concrete_type.show(),
                            required_trait.name
                        ),
                        span,
                    );
                }
            }
        }
        self.generic_types = previous_generic_types;
    }
    fn function(&mut self, f: &ast::Function) {
        let collecting_private_effects = self.infer_private_effects && !f.is_public;
        if collecting_private_effects {
            self.effect_collectors.push(BTreeSet::new());
        }
        let generic_parameters = f
            .generics
            .iter()
            .map(|parameter| parameter.name.clone())
            .collect::<BTreeSet<_>>();
        let previous_generic_bounds = self.active_generic_bounds.clone();
        let previous_generic_traits = self.active_generic_traits.clone();
        let previous_generic_types = self.generic_types.clone();
        self.generic_types
            .extend(generic_parameters.iter().cloned());
        // Method-level generic bounds extend the enclosing implementation bounds.
        for parameter in &f.generics {
            let resolved_trait_bounds = parameter
                .bounds
                .iter()
                .map(|bound| ResolvedTraitBound {
                    name: bound.name.clone(),
                    arguments: bound
                        .arguments
                        .iter()
                        .map(|argument| self.ty(argument))
                        .collect(),
                })
                .collect::<Vec<_>>();
            let resolved_bounds = resolved_trait_bounds
                .iter()
                .map(|bound| format!("{}|{:?}", bound.name, bound.arguments))
                .collect();
            self.active_generic_bounds
                .insert(parameter.name.clone(), resolved_bounds);
            self.active_generic_traits
                .insert(parameter.name.clone(), resolved_trait_bounds);
        }
        self.scopes.push(BTreeMap::new());
        self.active_uses = f.uses.iter().cloned().collect();
        self.return_type = f.return_type.as_ref().map_or(Type::None, |t| self.ty(t));
        for p in &f.parameters {
            let t = self.ty(&p.ty);
            self.bind(
                p.name.clone(),
                Binding {
                    ty: t.clone(),
                    mutable: p.inout,
                },
                p.span,
            );
            if let Some(default) = &p.default {
                let got = self.expr(default);
                self.expect(&t, &got, default.span());
            }
        }
        let expected_return = self.return_type.clone();
        let got = self.block_with_expected(&f.body, Some(&expected_return));
        if self.return_type != Type::None
            && (got != Type::None || !block_returns_on_all_paths(&f.body))
        {
            self.expect_return_value(&got, f.body.span);
        }
        if f.is_public {
            if let Some(info) = self.functions.get(&f.name).cloned() {
                for cap in info.uses.difference(&self.active_uses.clone()) {
                    self.err(
                        "E2050",
                        format!("function {} requires undeclared capability {}", f.name, cap),
                        f.span,
                    );
                }
            }
        }
        if collecting_private_effects {
            let inferred = self.effect_collectors.pop().unwrap_or_default();
            if let Some(info) = self.functions.get_mut(&f.name) {
                info.uses.extend(inferred);
                if let Type::Function { uses, .. } = &mut info.ty {
                    uses.clone_from(&info.uses);
                }
            }
        }
        self.scopes.pop();
        for parameter in &generic_parameters {
            self.generic_types.remove(parameter);
        }
        self.active_generic_bounds = previous_generic_bounds;
        self.active_generic_traits = previous_generic_traits;
        self.generic_types = previous_generic_types;
    }
    fn block(&mut self, b: &ast::Block) -> Type {
        self.block_with_expected(b, None)
    }

    #[allow(clippy::too_many_lines)]
    fn block_with_expected(&mut self, b: &ast::Block, expected_tail: Option<&Type>) -> Type {
        self.scopes.push(BTreeMap::new());
        for s in &b.statements {
            match s {
                Statement::Let {
                    mutable,
                    name,
                    annotation,
                    value,
                    span,
                } => {
                    let t = if let Some(annotation) = annotation {
                        let expected = self.ty(annotation);
                        let got = self.expr_with_expected(value, &expected, &BTreeSet::new());
                        if !expression_has_no_fallthrough(value) {
                            self.expect(&expected, &got, value.span());
                        }
                        expected
                    } else {
                        self.expr(value)
                    };
                    self.bind(
                        name.clone(),
                        Binding {
                            ty: t,
                            mutable: *mutable,
                        },
                        *span,
                    );
                }
                Statement::Return { value, span } => {
                    let got = if let Some(value) = value {
                        let expected = self.return_type.clone();
                        if expected == Type::None {
                            self.expr(value)
                        } else {
                            let generic_parameters = self.generic_types.clone();
                            self.expr_with_expected(value, &expected, &generic_parameters)
                        }
                    } else {
                        Type::None
                    };
                    if self.return_type != Type::None {
                        self.expect_return_value(&got, *span);
                    }
                    if let Some(returns) = self.lambda_return_collectors.last_mut() {
                        returns.push(got);
                    }
                }
                Statement::Fail { value, span } => {
                    let error_type = self.expr(value);
                    if !matches!(self.return_type, Type::Fallible(_)) {
                        self.err(
                            "E2063",
                            "fail statements require an enclosing fallible return type",
                            *span,
                        );
                    }
                    if error_type != Type::Str
                        && error_type != Type::Named("Error".into(), Vec::new())
                        && error_type != Type::Error
                    {
                        self.err(
                            "E2065",
                            format!("fail requires Str or Error, found {}", error_type.show()),
                            value.span(),
                        );
                    }
                }
                Statement::Defer { value, .. } | Statement::Expression { value, .. } => {
                    let _ = self.expr(value);
                }
                Statement::Assert { condition, .. } => {
                    let t = self.expr(condition);
                    self.expect(&Type::Bool, &t, condition.span());
                }
                Statement::Assignment {
                    target,
                    value,
                    span,
                    ..
                } => {
                    let rhs = self.expr(value);
                    if let Expr::Name { value: n, .. } = target {
                        if let Some(b) = self.lookup(n) {
                            if self.lambda_scope_depths.last().is_some_and(|boundary| {
                                self.lookup_scope_index(n)
                                    .is_some_and(|index| index < *boundary)
                            }) {
                                self.err(
                                    "E2064",
                                    format!("cannot assign to captured binding {n}; closures capture values"),
                                    *span,
                                );
                            }
                            if !b.mutable {
                                self.err(
                                    "E2010",
                                    format!("cannot assign to immutable binding {n}"),
                                    *span,
                                );
                            }
                            if !expression_has_no_fallthrough(value) {
                                self.expect(&b.ty, &rhs, value.span());
                            }
                        } else {
                            self.err("E2003", format!("unknown binding {n}"), target.span());
                        }
                    } else if let Expr::Member { base, name, .. } = target {
                        if let Expr::Name {
                            value: local_name, ..
                        } = base.as_ref()
                        {
                            if let Some(binding) = self.lookup(local_name) {
                                if !binding.mutable {
                                    self.err(
                                        "E2010",
                                        format!("cannot mutate record through immutable binding {local_name}"),
                                        *span,
                                    );
                                }
                                let base_type = self.expr(base);
                                let (field_type, _) =
                                    self.member_type(base_type, name, target.span());
                                if !expression_has_no_fallthrough(value) {
                                    self.expect(&field_type, &rhs, value.span());
                                }
                            } else {
                                self.err(
                                    "E2003",
                                    format!("unknown binding {local_name}"),
                                    base.span(),
                                );
                            }
                        } else {
                            self.err(
                                "E2066",
                                "record field assignment requires a direct named local record",
                                target.span(),
                            );
                        }
                    } else if matches!(target, Expr::Index { .. }) {
                        let _ = self.expr(target);
                    } else {
                        let _ = self.expr(target);
                        self.err(
                            "E2066",
                            "only local variables, collection indices, and direct record fields can be assigned",
                            target.span(),
                        );
                    }
                }
                Statement::While {
                    condition, body, ..
                } => {
                    let t = self.expr(condition);
                    self.expect(&Type::Bool, &t, condition.span());
                    self.loop_depth += 1;
                    self.block(body);
                    self.loop_depth -= 1;
                }
                Statement::For {
                    binding,
                    iterable,
                    body,
                    span,
                } => {
                    let t = self.expr(iterable);
                    let element = match t {
                        Type::List(x) => *x,
                        Type::Map(key, value) => Type::Tuple(vec![*key, *value]),
                        Type::Set(element) => *element,
                        Type::Named(ref n, _) if n == "Range" => Type::Int,
                        Type::Error => Type::Error,
                        x => {
                            self.err("E2020", format!("{} is not iterable", x.show()), *span);
                            Type::Error
                        }
                    };
                    self.scopes.push(BTreeMap::new());
                    self.bind(
                        binding.clone(),
                        Binding {
                            ty: element,
                            mutable: false,
                        },
                        *span,
                    );
                    self.loop_depth += 1;
                    self.block(body);
                    self.loop_depth -= 1;
                    self.scopes.pop();
                }
                Statement::Break { span } | Statement::Continue { span } => {
                    if self.loop_depth == 0 {
                        self.err("E2021", "loop control outside loop", *span);
                    }
                }
                Statement::Scope { body, .. } => {
                    self.block(body);
                }
            }
        }
        let result = if let Some(expression) = &b.tail {
            if let Some(expected) = expected_tail {
                let generic_parameters = self.generic_types.clone();
                self.expr_with_expected(expression, expected, &generic_parameters)
            } else {
                self.expr(expression)
            }
        } else {
            Type::None
        };
        self.scopes.pop();
        result
    }
    fn patterns_exhaustive(&self, ty: &Type, patterns: &[&Pattern]) -> bool {
        let rows = patterns
            .iter()
            .map(|pattern| vec![Some(*pattern)])
            .collect();
        self.pattern_matrix_exhaustive(std::slice::from_ref(ty), rows)
    }

    #[allow(clippy::too_many_lines)]
    fn pattern_matrix_exhaustive(&self, types: &[Type], rows: Vec<Vec<Option<&Pattern>>>) -> bool {
        if types.is_empty() {
            return !rows.is_empty();
        }
        if rows.iter().all(|row| {
            row.first().is_some_and(|pattern| {
                matches!(
                    pattern,
                    None | Some(Pattern::Wildcard { .. } | Pattern::Binding { .. })
                )
            })
        }) {
            let defaults = rows
                .into_iter()
                .map(|row| row.into_iter().skip(1).collect())
                .collect();
            return self.pattern_matrix_exhaustive(&types[1..], defaults);
        }
        let constructors: Vec<(String, Vec<Type>)> = match &types[0] {
            Type::Bool => vec![("bool:true".into(), vec![]), ("bool:false".into(), vec![])],
            Type::Optional(inner) => vec![
                ("optional:none".into(), vec![]),
                ("optional:some".into(), vec![(**inner).clone()]),
            ],
            Type::Tuple(items) => vec![("tuple".into(), items.clone())],
            Type::Named(name, arguments) => {
                self.enum_payloads
                    .get(name)
                    .map_or_else(Vec::new, |variants| {
                        let parameters =
                            self.nominal_generics.get(name).cloned().unwrap_or_default();
                        let substitutions = parameters
                            .into_iter()
                            .zip(arguments.iter().cloned())
                            .collect::<BTreeMap<_, _>>();
                        variants
                            .iter()
                            .map(|(variant, payload)| {
                                (
                                    format!("enum:{variant}"),
                                    payload
                                        .iter()
                                        .map(|(_, ty)| Self::substitute_type(ty, &substitutions))
                                        .collect(),
                                )
                            })
                            .collect()
                    })
            }
            _ => Vec::new(),
        };
        if constructors.is_empty() {
            let defaults = rows
                .into_iter()
                .filter_map(|row| {
                    row.first()
                        .is_some_and(|pattern| {
                            matches!(
                                pattern,
                                None | Some(Pattern::Wildcard { .. } | Pattern::Binding { .. })
                            )
                        })
                        .then(|| row.into_iter().skip(1).collect())
                })
                .collect();
            return self.pattern_matrix_exhaustive(&types[1..], defaults);
        }

        constructors.into_iter().all(|(constructor, fields)| {
            let mut specialized = Vec::new();
            for row in &rows {
                let Some(pattern) = row.first().copied().flatten() else {
                    continue;
                };
                let arguments: Option<Vec<Option<&Pattern>>> =
                    if matches!(pattern, Pattern::Wildcard { .. } | Pattern::Binding { .. }) {
                        Some(vec![None; fields.len()])
                    } else {
                        match (constructor.as_str(), pattern) {
                            ("bool:true", Pattern::Boolean { value: true, .. })
                            | ("bool:false", Pattern::Boolean { value: false, .. })
                            | ("optional:none", Pattern::None { .. }) => Some(vec![]),
                            (
                                "optional:some",
                                Pattern::Variant {
                                    name, arguments, ..
                                },
                            ) if name == "Some" && arguments.len() == 1 => {
                                Some(arguments.iter().map(Some).collect())
                            }
                            ("tuple", Pattern::Tuple { items, .. })
                                if items.len() == fields.len() =>
                            {
                                Some(items.iter().map(Some).collect())
                            }
                            (
                                _,
                                Pattern::Variant {
                                    name, arguments, ..
                                },
                            ) if constructor == format!("enum:{name}")
                                && arguments.len() == fields.len() =>
                            {
                                Some(arguments.iter().map(Some).collect())
                            }
                            _ => None,
                        }
                    };
                if let Some(arguments) = arguments {
                    let mut next = arguments;
                    next.extend(row.iter().skip(1).copied());
                    specialized.push(next);
                }
            }
            let mut next_types = fields;
            next_types.extend(types.iter().skip(1).cloned());
            self.pattern_matrix_exhaustive(&next_types, specialized)
        })
    }
    #[allow(clippy::many_single_char_names, clippy::too_many_lines)]
    fn expr_with_expected(
        &mut self,
        expression: &Expr,
        expected: &Type,
        generic_parameters: &BTreeSet<String>,
    ) -> Type {
        if let Expr::Group { value, .. } = expression {
            return self.expr_with_expected(value, expected, generic_parameters);
        }
        if matches!(expression, Expr::Call { .. }) {
            let previous = self.expected_call_result.replace(expected.clone());
            let actual = self.expr(expression);
            self.expected_call_result = previous;
            self.expect(expected, &actual, expression.span());
            return actual;
        }
        if let Expr::Block(block) = expression {
            return self.block_with_expected(block, Some(expected));
        }
        if let Expr::Catch {
            value,
            binding,
            handler,
            span,
        } = expression
        {
            let output_expected = match expected {
                Type::Fallible(inner) => inner.as_ref().clone(),
                other => other.clone(),
            };
            let expected_input = Type::Fallible(Box::new(output_expected.clone()));
            let value_type = self.expr_with_expected(value, &expected_input, generic_parameters);
            let success_type = match value_type {
                Type::Fallible(inner) => *inner,
                Type::Error => Type::Error,
                other => {
                    self.err(
                        "E2064",
                        format!("catch requires a fallible value, found {}", other.show()),
                        *span,
                    );
                    Type::Error
                }
            };
            self.scopes.push(BTreeMap::new());
            self.bind(
                binding.clone(),
                Binding {
                    ty: Type::Named("Error".into(), Vec::new()),
                    mutable: false,
                },
                *span,
            );
            let handler_type = self.block_with_expected(handler, Some(&output_expected));
            self.scopes.pop();
            self.expect(&output_expected, &success_type, *span);
            if !block_has_no_fallthrough(handler) {
                self.expect(&output_expected, &handler_type, handler.span);
            }
            return output_expected;
        }
        if let Expr::If {
            condition,
            then_block,
            else_branch,
            span,
        } = expression
        {
            let condition_type = self.expr(condition);
            self.expect(&Type::Bool, &condition_type, condition.span());
            let then_type = self.block_with_expected(then_block, Some(expected));
            if let Some(else_expression) = else_branch {
                let else_type =
                    self.expr_with_expected(else_expression, expected, generic_parameters);
                self.expect(&then_type, &else_type, *span);
            } else {
                self.expect(expected, &Type::None, *span);
            }
            return then_type;
        }
        if let Expr::Match { subject, arms, .. } = expression {
            let subject_type = self.expr(subject);
            let mut unguarded_patterns: Vec<&Pattern> = Vec::new();
            for arm in arms {
                self.scopes.push(BTreeMap::new());
                self.bind_pattern(&arm.pattern, &subject_type);
                if let Some(guard) = &arm.guard {
                    let guard_type = self.expr(guard);
                    self.expect(&Type::Bool, &guard_type, guard.span());
                } else {
                    unguarded_patterns.push(&arm.pattern);
                }
                if expression_has_no_fallthrough(&arm.value) {
                    self.expr(&arm.value);
                } else {
                    let arm_type =
                        self.expr_with_expected(&arm.value, expected, generic_parameters);
                    self.expect(expected, &arm_type, arm.span);
                }
                self.scopes.pop();
            }
            if !self.patterns_exhaustive(&subject_type, &unguarded_patterns) {
                self.err(
                    "E2080",
                    format!("non-exhaustive match for {}", subject_type.show()),
                    expression.span(),
                );
            }
            return expected.clone();
        }
        if let Expr::List { items, .. } = expression {
            if let Type::List(expected_item) = expected {
                for item in items {
                    let got = self.expr_with_expected(item, expected_item, generic_parameters);
                    self.expect(expected_item, &got, item.span());
                }
                return Type::List(expected_item.clone());
            }
        }
        if let Expr::Map { entries, .. } = expression {
            if let Type::Map(expected_key, expected_value) = expected {
                for (key, value) in entries {
                    let got_key = self.expr_with_expected(key, expected_key, generic_parameters);
                    let got_value =
                        self.expr_with_expected(value, expected_value, generic_parameters);
                    self.expect(expected_key, &got_key, key.span());
                    self.expect(expected_value, &got_value, value.span());
                }
                return Type::Map(expected_key.clone(), expected_value.clone());
            }
        }
        if let Expr::Tuple { items, .. } = expression {
            if let Type::Tuple(expected_items) = expected {
                if items.len() == expected_items.len() {
                    for (item, expected_item) in items.iter().zip(expected_items) {
                        let got = self.expr_with_expected(item, expected_item, generic_parameters);
                        self.expect(expected_item, &got, item.span());
                    }
                    return Type::Tuple(expected_items.clone());
                }
            }
        }
        if let Expr::Lambda {
            parameters, body, ..
        } = expression
        {
            let Type::Function {
                parameters: expected_parameters,
                inout_parameters: expected_inout_parameters,
                result: expected_result,
                ..
            } = expected
            else {
                return self.expr(expression);
            };
            if contains_unresolved_generic(expected, generic_parameters) {
                return self.expr(expression);
            }
            if parameters.len() != expected_parameters.len() {
                return self.expr(expression);
            }
            self.scopes.push(BTreeMap::new());
            for (parameter, expected_type) in parameters.iter().zip(expected_parameters) {
                let actual_type = parameter
                    .ty
                    .as_ref()
                    .map_or_else(|| expected_type.clone(), |ty| self.ty(ty));
                self.expect(expected_type, &actual_type, parameter.span);
                self.bind(
                    parameter.name.clone(),
                    Binding {
                        ty: actual_type,
                        mutable: parameter.inout,
                    },
                    parameter.span,
                );
            }
            self.effect_collectors.push(BTreeSet::new());
            self.lambda_return_collectors.push(Vec::new());
            let previous_return_type = std::mem::replace(&mut self.return_type, Type::None);
            let previous_loop_depth = std::mem::replace(&mut self.loop_depth, 0);
            let previous_unsafe_depth = std::mem::replace(&mut self.unsafe_depth, 0);
            let body_result = self.expr_with_expected(body, expected_result, generic_parameters);
            let returns = self.lambda_return_collectors.pop().unwrap_or_default();
            self.unsafe_depth = previous_unsafe_depth;
            self.loop_depth = previous_loop_depth;
            self.return_type = previous_return_type;
            let actual_result = if body_result == Type::None && !returns.is_empty() {
                returns.first().cloned().unwrap_or(Type::None)
            } else {
                body_result
            };
            for returned in &returns {
                self.expect(&actual_result, returned, body.span());
            }
            self.expect(expected_result, &actual_result, body.span());
            let uses = self.effect_collectors.pop().unwrap_or_default();
            self.scopes.pop();
            return Type::Function {
                parameters: expected_parameters.clone(),
                inout_parameters: expected_inout_parameters.clone(),
                result: Box::new(actual_result),
                uses,
                unsafe_call: false,
                generic_parameters: Vec::new(),
                generic_bounds: BTreeMap::new(),
            };
        }
        self.expr(expression)
    }

    #[allow(clippy::many_single_char_names, clippy::too_many_lines)]
    fn qualified_expression_path(expression: &Expr) -> Option<String> {
        match expression {
            Expr::Name { value, .. } => Some(value.clone()),
            Expr::Member { base, name, .. } => Some(format!(
                "{}.{}",
                Self::qualified_expression_path(base)?,
                name
            )),
            _ => None,
        }
    }

    fn module_path_prefix(&self, expression: &Expr) -> Option<(String, String)> {
        let path = Self::qualified_expression_path(expression)?;
        let segments = path.split('.').collect::<Vec<_>>();
        for prefix_len in (1..=segments.len()).rev() {
            let prefix = segments[..prefix_len].join(".");
            if self.imported_aliases.contains(&prefix) && self.lookup(&prefix).is_none() {
                return Some((prefix, segments[prefix_len..].join(".")));
            }
        }
        None
    }

    fn resolve_generic_trait_method(
        &mut self,
        parameter_name: &str,
        method_name: &str,
        span: Span,
    ) -> Option<MethodSignature> {
        let bounds = self.active_generic_traits.get(parameter_name)?.clone();
        let mut matches = Vec::new();
        for bound in bounds {
            let Some(signature) = self
                .trait_methods
                .get(&bound.name)
                .and_then(|methods| methods.get(method_name))
                .cloned()
            else {
                continue;
            };
            let generic_names = self
                .trait_generics
                .get(&bound.name)
                .cloned()
                .unwrap_or_default();
            let mut substitutions = generic_names
                .into_iter()
                .zip(bound.arguments)
                .collect::<BTreeMap<_, _>>();
            substitutions.insert(
                "Self".to_owned(),
                Type::Named(parameter_name.to_owned(), Vec::new()),
            );
            let ty = Self::substitute_type(&signature.ty, &substitutions);
            let Type::Function {
                parameters,
                inout_parameters,
                result,
                uses,
                unsafe_call,
                generic_parameters,
                generic_bounds,
            } = ty
            else {
                continue;
            };
            if parameters.is_empty() {
                continue;
            }
            matches.push(MethodSignature {
                ty: Type::Function {
                    parameters: parameters.into_iter().skip(1).collect(),
                    inout_parameters: inout_parameters.iter().skip(1).copied().collect(),
                    result,
                    uses,
                    unsafe_call,
                    generic_parameters,
                    generic_bounds,
                },
                inout_parameters: inout_parameters.into_iter().skip(1).collect(),
            });
        }
        match matches.len() {
            0 => None,
            1 => matches.pop(),
            _ => {
                self.err(
                    "E2136",
                    format!(
                        "method {method_name} is ambiguous for generic parameter {parameter_name}"
                    ),
                    span,
                );
                None
            }
        }
    }

    #[allow(clippy::too_many_lines)]
    fn member_type(
        &mut self,
        base_type: Type,
        name: &str,
        span: Span,
    ) -> (Type, Option<Vec<bool>>) {
        let receiver_type = base_type.clone();
        match base_type {
            Type::Named(ref type_name, ref type_args) => {
                if let Some(fields) = self.record_fields.get(type_name).cloned() {
                    if let Some(field_type) = fields.get(name) {
                        let generic_names = self
                            .record_generics
                            .get(type_name)
                            .cloned()
                            .unwrap_or_default();
                        let substitutions = generic_names
                            .into_iter()
                            .zip(type_args.iter().cloned())
                            .collect::<BTreeMap<_, _>>();
                        (Self::substitute_type(field_type, &substitutions), None)
                    } else if let Some(signature) =
                        self.resolve_impl_method(&receiver_type, name, span)
                    {
                        (signature.ty, Some(signature.inout_parameters))
                    } else if let Some(signature) =
                        self.resolve_generic_trait_method(type_name, name, span)
                    {
                        (signature.ty, Some(signature.inout_parameters))
                    } else {
                        self.err(
                            "E2091",
                            format!("type {type_name} has no field or method {name}"),
                            span,
                        );
                        (Type::Error, None)
                    }
                } else if let Some(signature) = self.resolve_impl_method(&receiver_type, name, span)
                {
                    (signature.ty, Some(signature.inout_parameters))
                } else if let Some(signature) =
                    self.resolve_generic_trait_method(type_name, name, span)
                {
                    (signature.ty, Some(signature.inout_parameters))
                } else {
                    self.err(
                        "E2092",
                        format!("member access is not supported for type {type_name}"),
                        span,
                    );
                    (Type::Error, None)
                }
            }
            Type::Shared(inner) if name == "get" => (
                Type::Function {
                    parameters: Vec::new(),
                    inout_parameters: Vec::new(),
                    result: inner.clone(),
                    uses: BTreeSet::new(),
                    unsafe_call: false,
                    generic_parameters: Vec::new(),
                    generic_bounds: BTreeMap::new(),
                },
                Some(Vec::new()),
            ),
            Type::Shared(inner) if name == "set" => (
                Type::Function {
                    parameters: vec![inner.as_ref().clone()],
                    inout_parameters: Vec::new(),
                    result: Box::new(Type::Tuple(Vec::new())),
                    uses: BTreeSet::new(),
                    unsafe_call: false,
                    generic_parameters: Vec::new(),
                    generic_bounds: BTreeMap::new(),
                },
                Some(Vec::new()),
            ),
            Type::Shared(inner) if name == "update" => (
                Type::Function {
                    parameters: vec![Type::Function {
                        parameters: vec![inner.as_ref().clone()],
                        inout_parameters: vec![false],
                        result: inner.clone(),
                        uses: BTreeSet::new(),
                        unsafe_call: false,
                        generic_parameters: Vec::new(),
                        generic_bounds: BTreeMap::new(),
                    }],
                    inout_parameters: vec![false],
                    result: Box::new(Type::Tuple(Vec::new())),
                    uses: BTreeSet::new(),
                    unsafe_call: false,
                    generic_parameters: Vec::new(),
                    generic_bounds: BTreeMap::new(),
                },
                Some(vec![false]),
            ),
            Type::Shared(inner) if name == "downgrade" => (
                Type::Function {
                    parameters: Vec::new(),
                    inout_parameters: Vec::new(),
                    result: Box::new(Type::Weak(inner.clone())),
                    uses: BTreeSet::new(),
                    unsafe_call: false,
                    generic_parameters: Vec::new(),
                    generic_bounds: BTreeMap::new(),
                },
                Some(Vec::new()),
            ),
            Type::Weak(inner) if name == "upgrade" => (
                Type::Function {
                    parameters: Vec::new(),
                    inout_parameters: Vec::new(),
                    result: Box::new(Type::Optional(Box::new(Type::Shared(inner.clone())))),
                    uses: BTreeSet::new(),
                    unsafe_call: false,
                    generic_parameters: Vec::new(),
                    generic_bounds: BTreeMap::new(),
                },
                Some(Vec::new()),
            ),
            Type::DynamicTrait(ref trait_name) => {
                let signature = self
                    .trait_methods
                    .get(trait_name)
                    .and_then(|methods| methods.get(name))
                    .cloned();
                match signature {
                    Some(MethodSignature {
                        ty:
                            Type::Function {
                                parameters,
                                result,
                                uses,
                                unsafe_call,
                                generic_parameters,
                                generic_bounds,
                                ..
                            },
                        inout_parameters,
                    }) if !parameters.is_empty() => (
                        Type::Function {
                            parameters: parameters.into_iter().skip(1).collect(),
                            inout_parameters: inout_parameters.iter().skip(1).copied().collect(),
                            result,
                            uses,
                            unsafe_call,
                            generic_parameters,
                            generic_bounds,
                        },
                        Some(inout_parameters.iter().skip(1).copied().collect()),
                    ),
                    Some(_) => {
                        self.err(
                            "E2093",
                            format!(
                                "trait object method {trait_name}.{name} has no receiver signature"
                            ),
                            span,
                        );
                        (Type::Error, None)
                    }
                    None => {
                        self.err(
                            "E2093",
                            format!("trait {trait_name} has no method {name}"),
                            span,
                        );
                        (Type::Error, None)
                    }
                }
            }
            Type::Error => (Type::Error, None),
            other => {
                self.err(
                    "E2092",
                    format!("type {} has no named fields or methods", other.show()),
                    span,
                );
                (Type::Error, None)
            }
        }
    }

    #[allow(clippy::many_single_char_names, clippy::too_many_lines)]
    fn expr(&mut self, e: &Expr) -> Type {
        match e {
            Expr::Integer { .. } => Type::Int,
            Expr::Float { .. } => Type::Float,
            Expr::String { .. } => Type::Str,
            Expr::InterpolatedString { parts, .. } => {
                for part in parts {
                    if let astra_syntax::StringPart::Expression(expression) = part {
                        let ty = self.expr(expression);
                        if !matches!(
                            ty,
                            Type::Str | Type::Int | Type::Float | Type::Bool | Type::Error
                        ) {
                            self.err("E2075", "string interpolation supports only Str, Int, Float, and Bool values", expression.span());
                        }
                    }
                }
                Type::Str
            }
            Expr::Boolean { .. } => Type::Bool,
            Expr::None { .. } => Type::None,
            Expr::Name { value, span } => {
                if let Some(b) = self.lookup(value) {
                    b.ty
                } else if let Some(f) = self.functions.get(value) {
                    f.ty.clone()
                } else if self.record_fields.contains_key(value) {
                    Type::Named(value.clone(), vec![])
                } else {
                    self.err("E2003", format!("unknown name {value}"), *span);
                    Type::Error
                }
            }
            Expr::Group { value, .. } => self.expr(value),
            Expr::Tuple { items, .. } => Type::Tuple(items.iter().map(|x| self.expr(x)).collect()),
            Expr::List { items, .. } => {
                let mut t = Type::Error;
                for (i, x) in items.iter().enumerate() {
                    let got = self.expr(x);
                    if i == 0 {
                        t = got;
                    } else {
                        self.expect(&t, &got, x.span());
                    }
                }
                Type::List(Box::new(t))
            }
            Expr::Unary { value, .. } => {
                let t = self.expr(value);
                if !numeric(&t) && t != Type::Error {
                    self.err("E2030", "unary minus requires a number", e.span());
                }
                t
            }
            Expr::Not { value, .. } => {
                let t = self.expr(value);
                self.expect(&Type::Bool, &t, value.span());
                Type::Bool
            }
            Expr::Binary {
                left,
                operator,
                right,
                span,
            } => {
                let l = self.expr(left);
                let r = self.expr(right);
                match operator {
                    BinaryOperator::Add
                    | BinaryOperator::Subtract
                    | BinaryOperator::Multiply
                    | BinaryOperator::IntegerDivide
                    | BinaryOperator::Remainder => {
                        self.expect(&l, &r, right.span());
                        if !numeric(&l) && l != Type::Error {
                            self.err("E2031", "arithmetic requires numeric operands", *span);
                            Type::Error
                        } else {
                            l
                        }
                    }
                    BinaryOperator::Divide => {
                        self.expect(&l, &r, right.span());
                        if !numeric(&l) && l != Type::Error {
                            self.err("E2031", "division requires numeric operands", *span);
                        }
                        Type::Float
                    }
                    BinaryOperator::Less
                    | BinaryOperator::LessEqual
                    | BinaryOperator::Greater
                    | BinaryOperator::GreaterEqual => {
                        self.expect(&l, &r, right.span());
                        if !numeric(&l) && l != Type::Error {
                            self.err("E2032", "comparison requires numeric operands", *span);
                        }
                        Type::Bool
                    }
                    BinaryOperator::Equal | BinaryOperator::NotEqual => {
                        self.expect(&l, &r, right.span());
                        Type::Bool
                    }
                    BinaryOperator::And | BinaryOperator::Or => {
                        self.expect(&Type::Bool, &l, left.span());
                        self.expect(&Type::Bool, &r, right.span());
                        Type::Bool
                    }
                    BinaryOperator::Range | BinaryOperator::InclusiveRange => {
                        self.expect(&Type::Int, &l, left.span());
                        self.expect(&Type::Int, &r, right.span());
                        Type::Named("Range".into(), vec![])
                    }
                    BinaryOperator::PipeForward => Type::Error,
                }
            }
            Expr::Call {
                callee,
                arguments,
                span,
            } => {
                // Consume the expected result at this call node so it cannot leak
                // into nested calls evaluated while checking its arguments.
                let expected_call_result = self.expected_call_result.take();
                if let Expr::Member { base, name, .. } = callee.as_ref() {
                    if matches!(name.as_str(), "insert" | "contains" | "remove") {
                        if !matches!(base.as_ref(), Expr::Name { .. }) {
                            self.err(
                                "E2090",
                                format!("Set.{name} requires a local set binding"),
                                base.span(),
                            );
                            return Type::Error;
                        }
                        let receiver = self.expr(base);
                        if let Type::Set(element) = receiver {
                            if arguments.len() != 1 || arguments[0].name.is_some() {
                                self.err(
                                    "E2090",
                                    format!("Set.{name} expects exactly one positional argument"),
                                    *span,
                                );
                                return Type::Error;
                            }
                            if matches!(name.as_str(), "insert" | "remove") {
                                let mutable = match base.as_ref() {
                                    Expr::Name { value, .. } => {
                                        self.lookup(value).is_some_and(|binding| binding.mutable)
                                    }
                                    _ => false,
                                };
                                if !mutable {
                                    self.err(
                                        "E2090",
                                        format!("Set.{name} requires a mutable set binding"),
                                        base.span(),
                                    );
                                }
                            }
                            let argument = self.expr(&arguments[0].value);
                            self.expect(&element, &argument, arguments[0].span);
                            return if name == "insert" {
                                Type::Named("Unit".into(), Vec::new())
                            } else {
                                Type::Bool
                            };
                        }
                    }
                }
                if let Expr::Member { base, name, .. } = callee.as_ref() {
                    if matches!(base.as_ref(), Expr::Name { value, .. } if value == "Set")
                        && name == "from"
                    {
                        if arguments.len() != 1 || arguments[0].name.is_some() {
                            self.err(
                                "E2090",
                                "Set.from expects exactly one positional List argument",
                                *span,
                            );
                            return Type::Error;
                        }
                        let list_type = self.expr(&arguments[0].value);
                        if let Type::List(element) = list_type {
                            if matches!(*element, Type::Int | Type::Bool | Type::Str | Type::Error)
                                || matches!(&*element, Type::Named(generic, _) if self.generic_types.contains(generic))
                            {
                                return Type::Set(element);
                            }
                            self.err(
                                "E2090",
                                "Set element type must be Int, Bool, or Str",
                                arguments[0].span,
                            );
                        } else {
                            self.err(
                                "E2090",
                                "Set.from expects a List argument",
                                arguments[0].span,
                            );
                        }
                        return Type::Error;
                    }
                }
                if matches!(callee.as_ref(), Expr::Name { value, .. } if value == "Shared") {
                    if arguments.len() != 1 || arguments[0].name.is_some() {
                        self.err(
                            "E2090",
                            "Shared expects exactly one positional payload",
                            *span,
                        );
                        return Type::Error;
                    }
                    let payload = self.expr(&arguments[0].value);
                    return Type::Shared(Box::new(payload));
                }
                if matches!(callee.as_ref(), Expr::Name { value, .. } if value == "Some") {
                    if arguments.len() != 1 || arguments[0].name.is_some() {
                        self.err(
                            "E2090",
                            "Some expects exactly one positional payload",
                            *span,
                        );
                        return Type::Error;
                    }
                    let payload = self.expr(&arguments[0].value);
                    return Type::Optional(Box::new(payload));
                }
                if let Expr::Member {
                    base,
                    name: variant_name,
                    ..
                } = callee.as_ref()
                {
                    let enum_name = match base.as_ref() {
                        Expr::Name { value, .. } => Some(value.clone()),
                        _ => self
                            .module_path_prefix(base)
                            .filter(|(_, suffix)| !suffix.is_empty())
                            .map(|(module_alias, suffix)| format!("{module_alias}.{suffix}")),
                    };
                    if let Some(enum_name) = enum_name {
                        if let Some(variants) = self.enum_payloads.get(&enum_name).cloned() {
                            if let Some(payload) = variants.get(variant_name) {
                                let inferred = self.check_enum_constructor(
                                    &enum_name,
                                    variant_name,
                                    payload,
                                    arguments,
                                    *span,
                                    expected_call_result.as_ref(),
                                );
                                return Type::Named(enum_name, inferred);
                            }
                            self.err(
                                "E2111",
                                format!("enum {enum_name} has no variant {variant_name}"),
                                *span,
                            );
                            return Type::Error;
                        }
                    }
                }
                let c = if let Expr::Member { base, name, .. } = callee.as_ref() {
                    if let Some((module_alias, suffix)) = self.module_path_prefix(base) {
                        if suffix.is_empty() {
                            if let Some(info) = self
                                .imported_functions
                                .get(&(module_alias.clone(), name.clone()))
                            {
                                info.ty.clone()
                            } else {
                                let qualified_name = format!("{module_alias}.{name}");
                                if self.record_fields.contains_key(&qualified_name) {
                                    Type::Named(qualified_name, Vec::new())
                                } else {
                                    self.err(
                                        "E2142",
                                        format!(
                                            "module alias {module_alias} has no public function or record {name}"
                                        ),
                                        *span,
                                    );
                                    Type::Error
                                }
                            }
                        } else {
                            let type_name = format!("{module_alias}.{suffix}");
                            if self.types.contains(&type_name) {
                                self.resolve_static_method(&type_name, name, *span)
                                    .map_or_else(
                                        || {
                                            self.err(
                                                "E2135",
                                                format!(
                                                    "type {type_name} has no static method {name}"
                                                ),
                                                *span,
                                            );
                                            Type::Error
                                        },
                                        |signature| signature.ty,
                                    )
                            } else {
                                let receiver_type = self.expr(base);
                                self.member_type(receiver_type, name, *span).0
                            }
                        }
                    } else if let Expr::Name {
                        value: type_name, ..
                    } = base.as_ref()
                    {
                        if self.types.contains(type_name) {
                            self.resolve_static_method(type_name, name, *span)
                                .map_or_else(
                                    || {
                                        self.err(
                                            "E2135",
                                            format!("type {type_name} has no static method {name}"),
                                            *span,
                                        );
                                        Type::Error
                                    },
                                    |signature| signature.ty,
                                )
                        } else {
                            let receiver_type = self.expr(base);
                            self.member_type(receiver_type, name, *span).0
                        }
                    } else {
                        let receiver_type = self.expr(base);
                        self.member_type(receiver_type, name, *span).0
                    }
                } else {
                    self.expr(callee)
                };
                let constructor_name = match callee.as_ref() {
                    Expr::Name { value, .. } => Some(value.clone()),
                    Expr::Member { base, name, .. } => self
                        .module_path_prefix(base)
                        .filter(|(_, suffix)| suffix.is_empty())
                        .map(|(module_alias, _)| format!("{module_alias}.{name}")),
                    _ => None,
                };
                if let Some(n) = constructor_name.as_deref() {
                    if let Some(fields) = self.record_fields.get(n).cloned() {
                        let generic_names =
                            self.record_generics.get(n).cloned().unwrap_or_default();
                        let generic_set = generic_names.iter().cloned().collect::<BTreeSet<_>>();
                        let mut supplied = BTreeSet::new();
                        let mut evaluated = Vec::new();
                        let mut substitutions = BTreeMap::new();
                        if let Some(Type::Named(expected_name, expected_arguments)) =
                            expected_call_result.as_ref()
                        {
                            if expected_name == n {
                                substitutions.extend(
                                    generic_names
                                        .iter()
                                        .cloned()
                                        .zip(expected_arguments.iter().cloned()),
                                );
                            }
                        }
                        let mut generic_conflict = false;
                        for argument in arguments {
                            let Some(field_name) = argument.name.as_ref() else {
                                self.err(
                                    "E2095",
                                    "record constructors require named fields",
                                    argument.span,
                                );
                                let _ = self.expr(&argument.value);
                                continue;
                            };
                            let got = self.expr(&argument.value);
                            if !supplied.insert(field_name.clone()) {
                                self.err(
                                    "E2096",
                                    format!("field {field_name} supplied more than once"),
                                    argument.span,
                                );
                            }
                            if let Some(expected) = fields.get(field_name) {
                                if !infer_generic_types(
                                    expected,
                                    &got,
                                    &generic_set,
                                    &mut substitutions,
                                ) {
                                    generic_conflict = true;
                                }
                                evaluated.push((field_name.clone(), got, argument.span));
                            } else {
                                self.err(
                                    "E2094",
                                    format!("record {n} has no field {field_name}"),
                                    argument.span,
                                );
                            }
                        }
                        if let Some(declaration) = self.module.items.iter().find_map(|item| {
                            if let Item::Type(declaration) = item {
                                (declaration.name == n).then_some(declaration)
                            } else {
                                None
                            }
                        }) {
                            for field in &declaration.fields {
                                if supplied.contains(&field.name) {
                                    continue;
                                }
                                let Some(default) = &field.default else {
                                    continue;
                                };
                                let actual = self.expr(default);
                                if !infer_generic_types(
                                    fields.get(&field.name).expect("indexed record field"),
                                    &actual,
                                    &generic_set,
                                    &mut substitutions,
                                ) {
                                    generic_conflict = true;
                                }
                            }
                        }
                        if generic_conflict {
                            self.err(
                                "E2072",
                                format!(
                                    "generic fields in {n} constructor infer conflicting types"
                                ),
                                *span,
                            );
                        }
                        for (field_name, got, argument_span) in evaluated {
                            if let Some(expected) = fields.get(&field_name) {
                                let expected = Self::substitute_type(expected, &substitutions);
                                self.expect(&expected, &got, argument_span);
                            }
                        }
                        let required_fields = self
                            .record_required_fields
                            .get(n)
                            .cloned()
                            .unwrap_or_else(|| fields.keys().cloned().collect());
                        for field_name in &required_fields {
                            if !supplied.contains(field_name) {
                                self.err(
                                    "E2093",
                                    format!("missing field {field_name} in {n} constructor"),
                                    *span,
                                );
                            }
                        }
                        let type_arguments = generic_names
                            .iter()
                            .map(|name| substitutions.get(name).cloned().unwrap_or(Type::Error))
                            .collect();
                        return Type::Named(n.to_owned(), type_arguments);
                    }
                    if let Some(f) = self.functions.get(n).cloned() {
                        for (index, (argument, expected_inout)) in
                            arguments.iter().zip(f.inout_parameters.iter()).enumerate()
                        {
                            if argument.inout != *expected_inout {
                                self.err(
                                    "E2132",
                                    format!(
                                        "function argument {} {} the inout marker",
                                        index + 1,
                                        if *expected_inout {
                                            "requires"
                                        } else {
                                            "does not accept"
                                        }
                                    ),
                                    argument.span,
                                );
                            }
                            if *expected_inout {
                                let mutable_name = match &argument.value {
                                    Expr::Name { value, .. } => {
                                        self.lookup(value).is_some_and(|binding| binding.mutable)
                                    }
                                    _ => false,
                                };
                                if !mutable_name {
                                    self.err(
                                        "E2133",
                                        "an inout function argument must be a mutable local binding",
                                        argument.span,
                                    );
                                }
                            }
                        }
                        self.record_effects(&f.uses);
                        if f.unsafe_call && self.unsafe_depth == 0 {
                            self.err(
                                "E2052",
                                format!("call to {n} requires an explicit unsafe block"),
                                *span,
                            );
                        }
                        for cap in &f.uses {
                            if self.effect_collectors.is_empty() && !self.active_uses.contains(cap)
                            {
                                self.err(
                                    "E2051",
                                    format!("call to {n} requires capability {cap}"),
                                    *span,
                                );
                            }
                        }
                        if let Type::Function {
                            parameters, result, ..
                        } = f.ty
                        {
                            if parameters.len() != arguments.len() {
                                self.err(
                                    "E2040",
                                    format!(
                                        "{n} expects {} arguments, got {}",
                                        parameters.len(),
                                        arguments.len()
                                    ),
                                    *span,
                                );
                            }
                            let mut substitutions = BTreeMap::new();
                            let mut generic_conflict = false;
                            if let Some(expected_result) = expected_call_result.clone() {
                                if !infer_generic_types(
                                    &result,
                                    &expected_result,
                                    &f.generic_parameters,
                                    &mut substitutions,
                                ) {
                                    generic_conflict = true;
                                }
                            }
                            let mut actual_arguments = vec![None; arguments.len()];
                            for (index, (argument, expected)) in
                                arguments.iter().zip(parameters.iter()).enumerate()
                            {
                                if !matches!(argument.value, Expr::Lambda { .. }) {
                                    let got = self.expr(&argument.value);
                                    if !infer_generic_types(
                                        expected,
                                        &got,
                                        &f.generic_parameters,
                                        &mut substitutions,
                                    ) {
                                        generic_conflict = true;
                                    }
                                    actual_arguments[index] = Some((argument.span, got));
                                }
                            }
                            for (index, (argument, expected)) in
                                arguments.iter().zip(parameters.iter()).enumerate()
                            {
                                if matches!(argument.value, Expr::Lambda { .. }) {
                                    let resolved_expected =
                                        substitute_generics(expected, &substitutions);
                                    let got = self.expr_with_expected(
                                        &argument.value,
                                        &resolved_expected,
                                        &f.generic_parameters,
                                    );
                                    if !infer_generic_types(
                                        expected,
                                        &got,
                                        &f.generic_parameters,
                                        &mut substitutions,
                                    ) {
                                        generic_conflict = true;
                                    }
                                    actual_arguments[index] = Some((argument.span, got));
                                }
                            }
                            let actual_arguments =
                                actual_arguments.into_iter().flatten().collect::<Vec<_>>();
                            if generic_conflict {
                                self.err(
                                    "E2072",
                                    format!("generic arguments to {n} infer conflicting types"),
                                    *span,
                                );
                            }
                            for (index, (argument_span, got)) in actual_arguments.iter().enumerate()
                            {
                                let expected =
                                    substitute_generics(&parameters[index], &substitutions);
                                if !contains_unresolved_generic(&expected, &f.generic_parameters) {
                                    self.expect(&expected, got, *argument_span);
                                }
                            }
                            self.check_generic_requirements(
                                &f.generic_bounds,
                                &substitutions,
                                *span,
                            );
                            let resolved_result = substitute_generics(&result, &substitutions);
                            return resolved_result;
                        }
                    }
                }
                if let Type::Function {
                    parameters,
                    inout_parameters,
                    result,
                    uses,
                    unsafe_call,
                    generic_parameters,
                    generic_bounds,
                } = c
                {
                    for (index, (argument, expected_inout)) in
                        arguments.iter().zip(inout_parameters.iter()).enumerate()
                    {
                        if argument.inout != *expected_inout {
                            self.err(
                                "E2132",
                                format!(
                                    "function-value argument {} {} the inout marker",
                                    index + 1,
                                    if *expected_inout {
                                        "requires"
                                    } else {
                                        "does not accept"
                                    }
                                ),
                                argument.span,
                            );
                        }
                        if *expected_inout {
                            let mutable_name = match &argument.value {
                                Expr::Name { value, .. } => {
                                    self.lookup(value).is_some_and(|binding| binding.mutable)
                                }
                                _ => false,
                            };
                            if !mutable_name {
                                self.err(
                                    "E2133",
                                    "an inout function-value argument must be a mutable local binding",
                                    argument.span,
                                );
                            }
                        }
                    }
                    self.record_effects(&uses);
                    if unsafe_call && self.unsafe_depth == 0 {
                        self.err(
                            "E2052",
                            "call through function value requires an explicit unsafe block",
                            *span,
                        );
                    }
                    for cap in &uses {
                        if self.effect_collectors.is_empty() && !self.active_uses.contains(cap) {
                            self.err(
                                "E2051",
                                format!("call through function value requires capability {cap}"),
                                *span,
                            );
                        }
                    }
                    if parameters.len() != arguments.len() {
                        self.err(
                            "E2040",
                            format!(
                                "function value expects {} arguments, got {}",
                                parameters.len(),
                                arguments.len()
                            ),
                            *span,
                        );
                    }
                    let generic_set = generic_parameters.iter().cloned().collect::<BTreeSet<_>>();
                    let mut substitutions = BTreeMap::new();
                    let mut generic_conflict = false;
                    if let Some(expected_result) = expected_call_result.clone() {
                        if !infer_generic_types(
                            &result,
                            &expected_result,
                            &generic_set,
                            &mut substitutions,
                        ) {
                            generic_conflict = true;
                        }
                    }
                    let mut actual_arguments = vec![None; arguments.len()];
                    for (index, (argument, expected)) in
                        arguments.iter().zip(parameters.iter()).enumerate()
                    {
                        if !matches!(argument.value, Expr::Lambda { .. }) {
                            let got = self.expr(&argument.value);
                            if !infer_generic_types(
                                expected,
                                &got,
                                &generic_set,
                                &mut substitutions,
                            ) {
                                generic_conflict = true;
                            }
                            actual_arguments[index] = Some((argument.span, got));
                        }
                    }
                    for (index, (argument, expected)) in
                        arguments.iter().zip(parameters.iter()).enumerate()
                    {
                        if matches!(argument.value, Expr::Lambda { .. }) {
                            let resolved_expected = substitute_generics(expected, &substitutions);
                            let got = self.expr_with_expected(
                                &argument.value,
                                &resolved_expected,
                                &generic_set,
                            );
                            if !infer_generic_types(
                                expected,
                                &got,
                                &generic_set,
                                &mut substitutions,
                            ) {
                                generic_conflict = true;
                            }
                            actual_arguments[index] = Some((argument.span, got));
                        }
                    }
                    let actual_arguments =
                        actual_arguments.into_iter().flatten().collect::<Vec<_>>();
                    if generic_conflict {
                        self.err(
                            "E2072",
                            "generic function value arguments infer conflicting types",
                            *span,
                        );
                    }
                    for (index, (argument_span, got)) in actual_arguments.iter().enumerate() {
                        let expected = substitute_generics(&parameters[index], &substitutions);
                        if !contains_unresolved_generic(&expected, &generic_set) {
                            self.expect(&expected, got, *argument_span);
                        }
                    }
                    self.check_generic_requirements(&generic_bounds, &substitutions, *span);
                    Self::substitute_type(&result, &substitutions)
                } else {
                    for a in arguments {
                        let _ = self.expr(&a.value);
                    }
                    if c != Type::Error {
                        self.err("E2041", format!("{} is not callable", c.show()), *span);
                    }
                    Type::Error
                }
            }
            Expr::If {
                condition,
                then_block,
                else_branch,
                ..
            } => {
                let c = self.expr(condition);
                self.expect(&Type::Bool, &c, condition.span());
                let a = self.block(then_block);
                let b = else_branch.as_ref().map_or(Type::None, |x| self.expr(x));
                self.expect(&a, &b, e.span());
                a
            }
            Expr::Block(b) => self.block(b),
            Expr::Catch {
                value,
                binding,
                handler,
                span,
            } => {
                let value_type = self.expr(value);
                let success_type = match value_type {
                    Type::Fallible(inner) => *inner,
                    Type::Error => Type::Error,
                    other => {
                        self.err(
                            "E2064",
                            format!("catch requires a fallible value, found {}", other.show()),
                            *span,
                        );
                        Type::Error
                    }
                };
                self.scopes.push(BTreeMap::new());
                self.bind(
                    binding.clone(),
                    Binding {
                        ty: Type::Named("Error".into(), Vec::new()),
                        mutable: false,
                    },
                    *span,
                );
                let handler_type = self.block(handler);
                self.scopes.pop();
                if !block_has_no_fallthrough(handler) {
                    self.expect(&success_type, &handler_type, handler.span);
                }
                success_type
            }
            Expr::Propagate { value, span } => match self.expr(value) {
                Type::Fallible(x) => {
                    if let Type::Fallible(expected) = self.return_type.clone() {
                        self.expect(&expected, &x, *span);
                    } else {
                        self.err(
                            "E2061",
                            "fallible propagation requires an enclosing fallible return type",
                            *span,
                        );
                    }
                    *x
                }
                Type::Optional(x) => {
                    if let Type::Optional(expected) = self.return_type.clone() {
                        self.expect(&expected, &x, *span);
                    } else {
                        self.err(
                            "E2062",
                            "optional propagation requires an enclosing optional return type",
                            *span,
                        );
                    }
                    *x
                }
                Type::Error => Type::Error,
                t => {
                    self.err(
                        "E2060",
                        format!("cannot propagate non-fallible type {}", t.display_name()),
                        *span,
                    );
                    Type::Error
                }
            },
            Expr::Match { subject, arms, .. } => {
                let subject_type = self.expr(subject);
                let mut result = Type::Error;
                let mut unguarded_patterns: Vec<&Pattern> = Vec::new();
                for (i, a) in arms.iter().enumerate() {
                    self.scopes.push(BTreeMap::new());
                    self.bind_pattern(&a.pattern, &subject_type);
                    if let Some(g) = &a.guard {
                        let t = self.expr(g);
                        self.expect(&Type::Bool, &t, g.span());
                    } else {
                        unguarded_patterns.push(&a.pattern);
                    }
                    let t = self.expr(&a.value);
                    if i == 0 {
                        result = t;
                    } else {
                        self.expect(&result, &t, a.span);
                    }
                    self.scopes.pop();
                }
                if !self.patterns_exhaustive(&subject_type, &unguarded_patterns) {
                    self.err(
                        "E2080",
                        format!("non-exhaustive match for {}", subject_type.show()),
                        e.span(),
                    );
                }
                result
            }
            Expr::Index { base, index, span } => {
                let b = self.expr(base);
                let i = self.expr(index);
                match b {
                    Type::List(t) => {
                        self.expect(&Type::Int, &i, index.span());
                        *t
                    }
                    Type::Map(k, v) => {
                        self.expect(&k, &i, index.span());
                        *v
                    }
                    Type::Str => {
                        self.expect(&Type::Int, &i, index.span());
                        Type::Str
                    }
                    Type::Tuple(items) => {
                        self.expect(&Type::Int, &i, index.span());
                        if let Expr::Integer { value, .. } = index.as_ref() {
                            let Ok(position) = value.replace('_', "").parse::<usize>() else {
                                self.err(
                                    "E2035",
                                    "tuple index is outside the supported range",
                                    index.span(),
                                );
                                return Type::Error;
                            };
                            items.get(position).cloned().unwrap_or_else(|| {
                                self.err("E2035", "tuple index is out of bounds", *span);
                                Type::Error
                            })
                        } else if let Some(first) = items.first() {
                            if items.iter().all(|item| item == first) {
                                first.clone()
                            } else {
                                self.err("E2035", "dynamic tuple indexing requires all elements to have the same type", index.span());
                                Type::Error
                            }
                        } else {
                            self.err("E2035", "cannot index an empty tuple", *span);
                            Type::Error
                        }
                    }
                    Type::Error => Type::Error,
                    t => {
                        self.err("E2035", format!("cannot index {}", t.display_name()), *span);
                        Type::Error
                    }
                }
            }
            Expr::Member { base, name, span } => {
                if let Expr::Name { value: alias, .. } = base.as_ref() {
                    if self.lookup(alias).is_none() && self.imported_aliases.contains(alias) {
                        if let Some(info) =
                            self.imported_functions.get(&(alias.clone(), name.clone()))
                        {
                            return info.ty.clone();
                        }
                        self.err(
                            "E2142",
                            format!("module alias {alias} has no public function {name}"),
                            *span,
                        );
                        return Type::Error;
                    }
                }
                let base_type = self.expr(base);
                self.member_type(base_type, name, *span).0
            }
            Expr::Map { entries, .. } => {
                let (mut k, mut v) = (Type::Error, Type::Error);
                for (i, (a, b)) in entries.iter().enumerate() {
                    let x = self.expr(a);
                    let y = self.expr(b);
                    if i == 0 {
                        k = x;
                        v = y;
                    } else {
                        self.expect(&k, &x, a.span());
                        self.expect(&v, &y, b.span());
                    }
                }
                Type::Map(Box::new(k), Box::new(v))
            }
            Expr::Lambda {
                parameters, body, ..
            } => {
                let capture_boundary = self.scopes.len();
                self.scopes.push(BTreeMap::new());
                self.lambda_scope_depths.push(capture_boundary);
                for p in parameters {
                    let t = p.ty.as_ref().map_or(Type::Error, |x| self.ty(x));
                    self.bind(
                        p.name.clone(),
                        Binding {
                            ty: t,
                            mutable: p.inout,
                        },
                        p.span,
                    );
                }
                self.effect_collectors.push(BTreeSet::new());
                self.lambda_return_collectors.push(Vec::new());
                let previous_return_type = std::mem::replace(&mut self.return_type, Type::None);
                let previous_loop_depth = std::mem::replace(&mut self.loop_depth, 0);
                let previous_unsafe_depth = std::mem::replace(&mut self.unsafe_depth, 0);
                let body_result = self.expr(body);
                let returns = self.lambda_return_collectors.pop().unwrap_or_default();
                self.unsafe_depth = previous_unsafe_depth;
                self.loop_depth = previous_loop_depth;
                self.return_type = previous_return_type;
                let result = if body_result == Type::None && !returns.is_empty() {
                    returns.first().cloned().unwrap_or(Type::None)
                } else {
                    body_result
                };
                for returned in &returns {
                    self.expect(&result, returned, body.span());
                }
                let uses = self.effect_collectors.pop().unwrap_or_default();
                self.lambda_scope_depths.pop();
                self.scopes.pop();
                Type::Function {
                    parameters: parameters
                        .iter()
                        .map(|p| p.ty.as_ref().map_or(Type::Error, |x| self.ty(x)))
                        .collect(),
                    inout_parameters: parameters.iter().map(|parameter| parameter.inout).collect(),
                    result: Box::new(result),
                    uses,
                    unsafe_call: false,
                    generic_parameters: Vec::new(),
                    generic_bounds: BTreeMap::new(),
                }
            }
            Expr::Parallel { tasks, .. } => {
                Type::Tuple(tasks.iter().map(|x| self.expr(x)).collect())
            }
            Expr::ParallelFor {
                iterable,
                body,
                binding,
                span,
                ..
            } => {
                let it = self.expr(iterable);
                let elem = if let Type::List(x) = it {
                    *x
                } else {
                    Type::Error
                };
                self.scopes.push(BTreeMap::new());
                self.bind(
                    binding.clone(),
                    Binding {
                        ty: elem,
                        mutable: false,
                    },
                    *span,
                );
                let r = self.block(body);
                self.scopes.pop();
                Type::List(Box::new(r))
            }
            Expr::Unsafe { body, .. } => {
                self.unsafe_depth += 1;
                let result = self.block(body);
                self.unsafe_depth -= 1;
                result
            }
            Expr::Comptime { body, .. } => self.block(body),
        }
    }
    fn substitute_type(ty: &Type, substitutions: &BTreeMap<String, Type>) -> Type {
        match ty {
            Type::Named(name, arguments)
                if substitutions.contains_key(name) && arguments.is_empty() =>
            {
                substitutions
                    .get(name)
                    .cloned()
                    .unwrap_or_else(|| ty.clone())
            }
            Type::List(inner) => Type::List(Box::new(Self::substitute_type(inner, substitutions))),
            Type::Map(key, value) => Type::Map(
                Box::new(Self::substitute_type(key, substitutions)),
                Box::new(Self::substitute_type(value, substitutions)),
            ),
            Type::Set(element) => {
                Type::Set(Box::new(Self::substitute_type(element, substitutions)))
            }
            Type::Tuple(items) => Type::Tuple(
                items
                    .iter()
                    .map(|item| Self::substitute_type(item, substitutions))
                    .collect(),
            ),
            Type::Named(name, arguments) => Type::Named(
                name.clone(),
                arguments
                    .iter()
                    .map(|item| Self::substitute_type(item, substitutions))
                    .collect(),
            ),
            Type::Optional(inner) => {
                Type::Optional(Box::new(Self::substitute_type(inner, substitutions)))
            }
            Type::Fallible(inner) => {
                Type::Fallible(Box::new(Self::substitute_type(inner, substitutions)))
            }
            Type::Function {
                parameters,
                inout_parameters,
                result,
                uses,
                unsafe_call,
                generic_parameters,
                generic_bounds,
            } => Type::Function {
                parameters: parameters
                    .iter()
                    .map(|item| Self::substitute_type(item, substitutions))
                    .collect(),
                inout_parameters: inout_parameters.clone(),
                result: Box::new(Self::substitute_type(result, substitutions)),
                uses: uses.clone(),
                unsafe_call: *unsafe_call,
                generic_parameters: generic_parameters.clone(),
                generic_bounds: generic_bounds
                    .iter()
                    .map(|(parameter, bounds)| {
                        (
                            parameter.clone(),
                            bounds
                                .iter()
                                .map(|bound| ast::TraitBound {
                                    name: bound.name.clone(),
                                    arguments: bound
                                        .arguments
                                        .iter()
                                        .map(|argument| {
                                            substitute_bound_type_syntax(argument, substitutions)
                                        })
                                        .collect(),
                                    span: bound.span,
                                })
                                .collect(),
                        )
                    })
                    .collect(),
            },
            other => other.clone(),
        }
    }

    #[allow(clippy::too_many_lines)]
    fn ty(&mut self, t: &TypeSyntax) -> Type {
        let base = match &t.kind {
            TypeKind::Named { name, arguments } => {
                let args = arguments
                    .iter()
                    .map(|item| self.ty(item))
                    .collect::<Vec<_>>();
                match name.as_str() {
                    "Int" => Type::Int,
                    "Float" => Type::Float,
                    "Bool" => Type::Bool,
                    "Str" => Type::Str,
                    "Byte" => Type::Byte,
                    "Bytes" => Type::Bytes,
                    "I32" => Type::I32,
                    "U32" => Type::U32,
                    "U64" => Type::U64,
                    "F32" => Type::F32,
                    "Error" if args.is_empty() => Type::Named("Error".into(), Vec::new()),
                    "List" if args.len() == 1 => Type::List(Box::new(args[0].clone())),
                    "Map" if args.len() == 2 => {
                        Type::Map(Box::new(args[0].clone()), Box::new(args[1].clone()))
                    }
                    "Shared" if args.len() == 1 => Type::Shared(Box::new(args[0].clone())),
                    "Weak" if args.len() == 1 => Type::Weak(Box::new(args[0].clone())),
                    "Set" if args.len() == 1 => {
                        if !matches!(args[0], Type::Int | Type::Bool | Type::Str | Type::Error)
                            && !matches!(&args[0], Type::Named(generic, _) if self.generic_types.contains(generic))
                        {
                            self.err(
                                "E2090",
                                "Set element type must be Int, Bool, or Str",
                                t.span,
                            );
                            Type::Error
                        } else {
                            Type::Set(Box::new(args[0].clone()))
                        }
                    }
                    _ if name == "Self" => self
                        .self_type
                        .clone()
                        .unwrap_or_else(|| Type::Named(name.clone(), args.clone())),
                    _ if self.generic_types.contains(name) => Type::Named(name.clone(), args),
                    _ => {
                        if !self.types.contains(name)
                            && !matches!(
                                name.as_str(),
                                "Set" | "Shared" | "Weak" | "Channel" | "Range"
                            )
                        {
                            self.err("E2070", format!("unknown type {name}"), t.span);
                        }
                        if let Some(parameters) = self.nominal_generics.get(name) {
                            if parameters.len() != args.len() {
                                self.err(
                                    "E2076",
                                    format!(
                                        "type {name} expects {} generic arguments, got {}",
                                        parameters.len(),
                                        args.len()
                                    ),
                                    t.span,
                                );
                            }
                        }
                        Type::Named(name.clone(), args)
                    }
                }
            }
            TypeKind::Tuple(items) => Type::Tuple(items.iter().map(|item| self.ty(item)).collect()),
            TypeKind::DynamicTrait { name } => {
                let local_trait = self.module.items.iter().any(
                    |item| matches!(item, Item::Trait(declaration) if declaration.name == *name),
                );
                let object_safety = if local_trait {
                    self.module.items.iter().find_map(|item| {
                        if let Item::Trait(declaration) = item {
                            (declaration.name == *name)
                                .then(|| trait_object_safety_issue(declaration))
                        } else {
                            None
                        }
                    })
                } else if self.trait_methods.contains_key(name) {
                    Some(if self.object_safe_traits.contains(name) {
                        None
                    } else {
                        Some("the imported trait is not object-safe".to_owned())
                    })
                } else {
                    None
                };
                match object_safety {
                    None => self.err("E2071", format!("unknown trait {name}"), t.span),
                    Some(Some(reason)) => self.err(
                        "E2120",
                        format!("trait {name} is not object-safe: {reason}"),
                        t.span,
                    ),
                    Some(None) => {}
                }
                Type::DynamicTrait(name.clone())
            }
            TypeKind::Function {
                parameters,
                inout_parameters,
                result,
                uses,
            } => Type::Function {
                parameters: parameters.iter().map(|item| self.ty(item)).collect(),
                inout_parameters: inout_parameters.clone(),
                result: Box::new(self.ty(result)),
                uses: uses.iter().cloned().collect(),
                unsafe_call: false,
                generic_parameters: Vec::new(),
                generic_bounds: BTreeMap::new(),
            },
        };
        let base = if t.optional {
            Type::Optional(Box::new(base))
        } else {
            base
        };
        if t.fallible {
            Type::Fallible(Box::new(base))
        } else {
            base
        }
    }

    #[allow(clippy::too_many_lines)]
    fn check_enum_constructor(
        &mut self,
        enum_name: &str,
        variant_name: &str,
        payload: &[(Option<String>, Type)],
        arguments: &[ast::Argument],
        span: Span,
        expected_result: Option<&Type>,
    ) -> Vec<Type> {
        let named = payload.iter().all(|(name, _)| name.is_some());
        let positional = payload.iter().all(|(name, _)| name.is_none());
        let generic_names = self
            .nominal_generics
            .get(enum_name)
            .cloned()
            .unwrap_or_default();
        let generic_set = generic_names.iter().cloned().collect::<BTreeSet<_>>();
        let mut substitutions = BTreeMap::new();
        if let Some(Type::Named(expected_name, expected_arguments)) = expected_result {
            if expected_name == enum_name {
                substitutions.extend(
                    generic_names
                        .iter()
                        .cloned()
                        .zip(expected_arguments.iter().cloned()),
                );
            }
        }
        let use_expected_payloads = expected_result
            .is_some_and(|expected| matches!(expected, Type::Named(name, _) if name == enum_name));
        let evaluated = arguments
            .iter()
            .enumerate()
            .map(|(index, argument)| {
                let expected_payload = if use_expected_payloads && named {
                    argument.name.as_ref().and_then(|name| {
                        payload
                            .iter()
                            .find(|(field, _)| field.as_deref() == Some(name.as_str()))
                            .map(|(_, ty)| Self::substitute_type(ty, &substitutions))
                    })
                } else if use_expected_payloads && positional {
                    payload
                        .get(index)
                        .map(|(_, ty)| Self::substitute_type(ty, &substitutions))
                } else {
                    None
                };
                let got = if let Some(expected) = expected_payload.as_ref() {
                    self.expr_with_expected(&argument.value, expected, &generic_set)
                } else {
                    self.expr(&argument.value)
                };
                (argument.name.clone(), got, argument.span)
            })
            .collect::<Vec<_>>();
        let mut checks = Vec::new();
        let mut generic_conflict = false;

        if named {
            let mut supplied = BTreeSet::new();
            for (argument_name, got, argument_span) in &evaluated {
                let Some(name) = argument_name else {
                    self.err(
                        "E2112",
                        "named enum payload requires named arguments",
                        *argument_span,
                    );
                    continue;
                };
                if !supplied.insert(name.clone()) {
                    self.err(
                        "E2113",
                        format!("enum payload field {name} supplied more than once"),
                        *argument_span,
                    );
                }
                if let Some((_, expected)) = payload
                    .iter()
                    .find(|(field, _)| field.as_deref() == Some(name.as_str()))
                {
                    if !infer_generic_types(expected, got, &generic_set, &mut substitutions) {
                        generic_conflict = true;
                    }
                    checks.push((expected.clone(), got.clone(), *argument_span));
                } else {
                    self.err(
                        "E2114",
                        format!("variant {enum_name}::{variant_name} has no payload field {name}"),
                        *argument_span,
                    );
                }
            }
            for (name, _) in payload {
                if let Some(name) = name {
                    if !supplied.contains(name) {
                        self.err("E2115", format!("missing enum payload field {name}"), span);
                    }
                }
            }
        } else if positional {
            if arguments.len() != payload.len() {
                self.err(
                    "E2112",
                    format!(
                        "variant {enum_name}::{variant_name} expects {} payload values, got {}",
                        payload.len(),
                        arguments.len()
                    ),
                    span,
                );
            }
            for ((argument_name, got, argument_span), (_, expected)) in
                evaluated.iter().zip(payload)
            {
                if argument_name.is_some() {
                    self.err(
                        "E2112",
                        "positional enum payload does not accept named arguments",
                        *argument_span,
                    );
                }
                if !infer_generic_types(expected, got, &generic_set, &mut substitutions) {
                    generic_conflict = true;
                }
                checks.push((expected.clone(), got.clone(), *argument_span));
            }
        } else {
            self.err(
                "E2116",
                format!("variant {enum_name}::{variant_name} mixes named and positional payloads"),
                span,
            );
        }

        if generic_conflict {
            self.err(
                "E2119",
                format!(
                    "payload values for {enum_name}::{variant_name} infer conflicting generic types"
                ),
                span,
            );
        }
        for (expected, got, argument_span) in checks {
            let expected = Self::substitute_type(&expected, &substitutions);
            self.expect(&expected, &got, argument_span);
        }
        generic_names
            .iter()
            .map(|name| substitutions.get(name).cloned().unwrap_or(Type::Error))
            .collect()
    }
    #[allow(clippy::too_many_lines)]
    fn bind_pattern(&mut self, pattern: &Pattern, expected: &Type) {
        match pattern {
            Pattern::Binding { name, span } => self.bind(
                name.clone(),
                Binding {
                    ty: expected.clone(),
                    mutable: false,
                },
                *span,
            ),
            Pattern::Tuple { items, span } => {
                if let Type::Tuple(types) = expected {
                    if items.len() != types.len() {
                        self.err(
                            "E2081",
                            format!(
                                "tuple pattern expects {} elements, found {}",
                                types.len(),
                                items.len()
                            ),
                            *span,
                        );
                    }
                    for (item, ty) in items.iter().zip(types.iter()) {
                        self.bind_pattern(item, ty);
                    }
                } else if *expected != Type::Error {
                    self.err(
                        "E2082",
                        format!("tuple pattern cannot match {}", expected.show()),
                        *span,
                    );
                }
            }
            Pattern::Integer { span, .. } => self.expect(&Type::Int, expected, *span),
            Pattern::Float { span, .. } => self.expect(&Type::Float, expected, *span),
            Pattern::String { span, .. } => self.expect(&Type::Str, expected, *span),
            Pattern::Boolean { span, .. } => self.expect(&Type::Bool, expected, *span),
            Pattern::None { span } => {
                if !matches!(expected, Type::Optional(_) | Type::None | Type::Error) {
                    self.err(
                        "E2083",
                        format!("none pattern cannot match {}", expected.show()),
                        *span,
                    );
                }
            }
            Pattern::Variant {
                name,
                arguments,
                span,
            } => {
                if let Type::Optional(inner) = expected {
                    if name == "Some" && arguments.len() == 1 {
                        self.bind_pattern(&arguments[0], inner);
                    } else {
                        self.err("E2084", "optional value pattern must be Some(value)", *span);
                    }
                } else if let Type::Named(enum_name, _) = expected {
                    if let Some(variants) = self.enum_payloads.get(enum_name).cloned() {
                        if let Some(payload) = variants.get(name) {
                            let generic_names = self
                                .nominal_generics
                                .get(enum_name)
                                .cloned()
                                .unwrap_or_default();
                            let substitutions = generic_names
                                .into_iter()
                                .zip(match expected {
                                    Type::Named(_, args) => args.clone(),
                                    _ => Vec::new(),
                                })
                                .collect::<BTreeMap<_, _>>();
                            let payload = payload
                                .iter()
                                .map(|(field, ty)| {
                                    (field.clone(), Self::substitute_type(ty, &substitutions))
                                })
                                .collect::<Vec<_>>();
                            if arguments.len() != payload.len() {
                                self.err(
                                    "E2112",
                                    format!("pattern {enum_name}::{name} expects {} payload values, found {}", payload.len(), arguments.len()),
                                    *span,
                                );
                            }
                            for (pattern, (_, ty)) in arguments.iter().zip(payload.iter()) {
                                self.bind_pattern(pattern, ty);
                            }
                        } else {
                            self.err(
                                "E2111",
                                format!("enum {enum_name} has no variant {name}"),
                                *span,
                            );
                        }
                    } else {
                        self.err(
                            "E2117",
                            format!("{enum_name} is not a known enum type"),
                            *span,
                        );
                    }
                } else if *expected != Type::Error {
                    self.err(
                        "E2117",
                        format!("variant pattern cannot match {}", expected.show()),
                        *span,
                    );
                }
            }
            Pattern::Wildcard { .. } => {}
        }
    }
    fn bind(&mut self, n: String, b: Binding, s: Span) {
        use std::collections::btree_map::Entry;
        let duplicate = if let Some(scope) = self.scopes.last_mut() {
            match scope.entry(n) {
                Entry::Occupied(_) => true,
                Entry::Vacant(entry) => {
                    entry.insert(b);
                    false
                }
            }
        } else {
            false
        };
        if duplicate {
            self.err("E2004", "duplicate binding", s);
        }
    }
    fn lookup(&self, n: &str) -> Option<Binding> {
        self.scopes.iter().rev().find_map(|s| s.get(n).cloned())
    }
    fn lookup_scope_index(&self, n: &str) -> Option<usize> {
        self.scopes.iter().rposition(|scope| scope.contains_key(n))
    }
    fn expect_return_value(&mut self, actual: &Type, span: Span) {
        let expected = self.return_type.clone();
        match expected {
            Type::Fallible(inner) | Type::Optional(inner) if *inner == *actual => {}
            expected => self.expect(&expected, actual, span),
        }
    }
    fn expect(&mut self, e: &Type, a: &Type, s: Span) {
        if type_compatible(e, a) {
            return;
        }
        if let (
            Type::Function {
                parameters: expected_parameters,
                inout_parameters: expected_inout_parameters,
                result: expected_result,
                uses: expected_uses,
                unsafe_call: expected_unsafe_call,
                ..
            },
            Type::Function {
                parameters: actual_parameters,
                inout_parameters: actual_inout_parameters,
                result: actual_result,
                uses: actual_uses,
                unsafe_call: actual_unsafe_call,
                generic_parameters,
                generic_bounds,
                ..
            },
        ) = (e, a)
        {
            let generic_set = generic_parameters.iter().cloned().collect::<BTreeSet<_>>();
            let mut substitutions = BTreeMap::new();
            let compatible = expected_parameters.len() == actual_parameters.len()
                && expected_inout_parameters == actual_inout_parameters
                && actual_uses.is_subset(expected_uses)
                && (!actual_unsafe_call || *expected_unsafe_call)
                && actual_parameters
                    .iter()
                    .zip(expected_parameters)
                    .all(|(actual, expected)| {
                        infer_generic_types(actual, expected, &generic_set, &mut substitutions)
                    })
                && infer_generic_types(
                    actual_result,
                    expected_result,
                    &generic_set,
                    &mut substitutions,
                )
                && actual_parameters
                    .iter()
                    .zip(expected_parameters)
                    .all(|(actual, expected)| {
                        type_compatible(&Self::substitute_type(actual, &substitutions), expected)
                    })
                && type_compatible(
                    expected_result,
                    &Self::substitute_type(actual_result, &substitutions),
                );
            if compatible {
                self.check_generic_requirements(generic_bounds, &substitutions, s);
                return;
            }
        }
        self.err(
            "E2011",
            format!("expected {}, found {}", e.show(), a.show()),
            s,
        );
    }
    fn err(&mut self, c: &str, m: impl Into<String>, s: Span) {
        if !self.suppress_diagnostics {
            self.diagnostics.push(Diagnostic::error(c, m, s));
        }
    }
}

/// Checks assignment compatibility at the current expression boundary.
fn type_compatible(expected: &Type, actual: &Type) -> bool {
    expected == actual
        || *expected == Type::Error
        || *actual == Type::Error
        || (matches!(expected, Type::Optional(_)) && *actual == Type::None)
        || (matches!(expected, Type::Float) && matches!(actual, Type::Int))
        || nested_type_compatible(expected, actual)
}

/// Checks nested type compatibility without introducing implicit conversions
/// inside invariant containers or user-defined generic types.
fn nested_type_compatible(expected: &Type, actual: &Type) -> bool {
    if expected == actual || *expected == Type::Error || *actual == Type::Error {
        return true;
    }

    match (expected, actual) {
        (Type::List(expected_item), Type::List(actual_item))
        | (Type::Optional(expected_item), Type::Optional(actual_item))
        | (Type::Fallible(expected_item), Type::Fallible(actual_item)) => {
            nested_type_compatible(expected_item, actual_item)
        }
        (Type::Set(expected), Type::Set(actual)) => nested_type_compatible(expected, actual),
        (Type::Map(expected_key, expected_value), Type::Map(actual_key, actual_value)) => {
            nested_type_compatible(expected_key, actual_key)
                && nested_type_compatible(expected_value, actual_value)
        }
        (Type::Tuple(expected_items), Type::Tuple(actual_items)) => {
            expected_items.len() == actual_items.len()
                && expected_items
                    .iter()
                    .zip(actual_items)
                    .all(|(expected, actual)| nested_type_compatible(expected, actual))
        }
        (Type::Named(expected_name, expected_args), Type::Named(actual_name, actual_args)) => {
            expected_name == actual_name && expected_args == actual_args
        }
        (
            Type::Function {
                parameters: expected_parameters,
                inout_parameters: expected_inout,
                result: expected_result,
                uses: expected_uses,
                unsafe_call: expected_unsafe,
                generic_parameters: expected_generics,
                ..
            },
            Type::Function {
                parameters: actual_parameters,
                inout_parameters: actual_inout,
                result: actual_result,
                uses: actual_uses,
                unsafe_call: actual_unsafe,
                generic_parameters: actual_generics,
                ..
            },
        ) => {
            if expected_parameters.len() != actual_parameters.len()
                || expected_inout != actual_inout
                || !actual_uses.is_subset(expected_uses)
                || (*actual_unsafe && !*expected_unsafe)
                || expected_generics.len() != actual_generics.len()
            {
                return false;
            }

            let substitutions = actual_generics
                .iter()
                .zip(expected_generics)
                .map(|(actual, expected)| {
                    (actual.clone(), Type::Named(expected.clone(), Vec::new()))
                })
                .collect::<BTreeMap<_, _>>();
            actual_parameters
                .iter()
                .zip(expected_parameters)
                .all(|(actual, expected)| {
                    let actual = Checker::substitute_type(actual, &substitutions);
                    nested_type_compatible(&actual, expected)
                })
                && nested_type_compatible(
                    expected_result,
                    &Checker::substitute_type(actual_result, &substitutions),
                )
        }
        (Type::DynamicTrait(expected), Type::DynamicTrait(actual)) => expected == actual,
        _ => false,
    }
}

#[allow(clippy::too_many_lines)]
fn infer_generic_types(
    expected: &Type,
    actual: &Type,
    generic_parameters: &BTreeSet<String>,
    substitutions: &mut BTreeMap<String, Type>,
) -> bool {
    match expected {
        Type::Named(name, args) if generic_parameters.contains(name) && args.is_empty() => {
            if let Some(previous) = substitutions.get(name) {
                previous == actual
            } else {
                substitutions.insert(name.clone(), actual.clone());
                true
            }
        }
        Type::List(expected_item) => {
            if let Type::List(actual_item) = actual {
                infer_generic_types(
                    expected_item,
                    actual_item,
                    generic_parameters,
                    substitutions,
                )
            } else {
                !contains_unresolved_generic(expected, generic_parameters)
            }
        }
        Type::Set(expected_element) => {
            if let Type::Set(actual_element) = actual {
                infer_generic_types(
                    expected_element,
                    actual_element,
                    generic_parameters,
                    substitutions,
                )
            } else {
                !contains_unresolved_generic(expected, generic_parameters)
            }
        }
        Type::Map(expected_key, expected_value) => {
            if let Type::Map(actual_key, actual_value) = actual {
                infer_generic_types(expected_key, actual_key, generic_parameters, substitutions)
                    && infer_generic_types(
                        expected_value,
                        actual_value,
                        generic_parameters,
                        substitutions,
                    )
            } else {
                !contains_unresolved_generic(expected, generic_parameters)
            }
        }
        Type::Tuple(expected_items) => {
            if let Type::Tuple(actual_items) = actual {
                expected_items.len() == actual_items.len()
                    && expected_items
                        .iter()
                        .zip(actual_items)
                        .all(|(e, a)| infer_generic_types(e, a, generic_parameters, substitutions))
            } else {
                !contains_unresolved_generic(expected, generic_parameters)
            }
        }
        Type::Function {
            parameters: expected_parameters,
            inout_parameters: expected_inout,
            result: expected_result,
            ..
        } => {
            if let Type::Function {
                parameters: actual_parameters,
                inout_parameters: actual_inout,
                result: actual_result,
                generic_parameters: actual_generics,
                ..
            } = actual
            {
                if expected_parameters.len() != actual_parameters.len()
                    || expected_inout != actual_inout
                {
                    return false;
                }
                if actual_generics.is_empty() {
                    expected_parameters
                        .iter()
                        .zip(actual_parameters)
                        .all(|(expected, actual)| {
                            infer_generic_types(expected, actual, generic_parameters, substitutions)
                        })
                        && infer_generic_types(
                            expected_result,
                            actual_result,
                            generic_parameters,
                            substitutions,
                        )
                } else {
                    // A polymorphic callback can be instantiated after the
                    // enclosing function's other arguments determine its types.
                    true
                }
            } else {
                !contains_unresolved_generic(expected, generic_parameters)
            }
        }
        Type::Optional(expected_inner) => {
            if *actual == Type::None {
                true
            } else if let Type::Optional(actual_inner) = actual {
                infer_generic_types(
                    expected_inner,
                    actual_inner,
                    generic_parameters,
                    substitutions,
                )
            } else {
                infer_generic_types(expected_inner, actual, generic_parameters, substitutions)
            }
        }
        Type::Fallible(expected_inner) => {
            if let Type::Fallible(actual_inner) = actual {
                infer_generic_types(
                    expected_inner,
                    actual_inner,
                    generic_parameters,
                    substitutions,
                )
            } else {
                true
            }
        }
        Type::Named(expected_name, expected_args) => {
            if let Type::Named(actual_name, actual_args) = actual {
                expected_name == actual_name
                    && expected_args.len() == actual_args.len()
                    && expected_args
                        .iter()
                        .zip(actual_args)
                        .all(|(e, a)| infer_generic_types(e, a, generic_parameters, substitutions))
            } else {
                !contains_unresolved_generic(expected, generic_parameters)
            }
        }
        _ => true,
    }
}

fn substitute_generics(ty: &Type, substitutions: &BTreeMap<String, Type>) -> Type {
    match ty {
        Type::Named(name, args) if args.is_empty() => substitutions
            .get(name)
            .cloned()
            .unwrap_or_else(|| ty.clone()),
        Type::List(inner) => Type::List(Box::new(substitute_generics(inner, substitutions))),
        Type::Map(key, value) => Type::Map(
            Box::new(substitute_generics(key, substitutions)),
            Box::new(substitute_generics(value, substitutions)),
        ),
        Type::Set(element) => Type::Set(Box::new(substitute_generics(element, substitutions))),
        Type::Tuple(items) => Type::Tuple(
            items
                .iter()
                .map(|item| substitute_generics(item, substitutions))
                .collect(),
        ),
        Type::Function {
            parameters,
            inout_parameters,
            result,
            uses,
            unsafe_call,
            generic_parameters,
            generic_bounds,
        } => Type::Function {
            parameters: parameters
                .iter()
                .map(|parameter| substitute_generics(parameter, substitutions))
                .collect(),
            inout_parameters: inout_parameters.clone(),
            result: Box::new(substitute_generics(result, substitutions)),
            uses: uses.clone(),
            unsafe_call: *unsafe_call,
            generic_parameters: generic_parameters.clone(),
            generic_bounds: generic_bounds.clone(),
        },
        Type::Optional(inner) => {
            Type::Optional(Box::new(substitute_generics(inner, substitutions)))
        }
        Type::Fallible(inner) => {
            Type::Fallible(Box::new(substitute_generics(inner, substitutions)))
        }
        Type::Named(name, args) => Type::Named(
            name.clone(),
            args.iter()
                .map(|arg| substitute_generics(arg, substitutions))
                .collect(),
        ),
        _ => ty.clone(),
    }
}

fn contains_unresolved_generic(ty: &Type, generic_parameters: &BTreeSet<String>) -> bool {
    match ty {
        Type::Named(name, args) => {
            (generic_parameters.contains(name) && args.is_empty())
                || args
                    .iter()
                    .any(|arg| contains_unresolved_generic(arg, generic_parameters))
        }
        Type::List(inner) | Type::Optional(inner) | Type::Fallible(inner) => {
            contains_unresolved_generic(inner, generic_parameters)
        }
        Type::Map(key, value) => {
            contains_unresolved_generic(key, generic_parameters)
                || contains_unresolved_generic(value, generic_parameters)
        }
        Type::Set(element) => contains_unresolved_generic(element, generic_parameters),
        Type::Tuple(items) => items
            .iter()
            .any(|item| contains_unresolved_generic(item, generic_parameters)),
        Type::Function {
            parameters, result, ..
        } => {
            parameters
                .iter()
                .any(|parameter| contains_unresolved_generic(parameter, generic_parameters))
                || contains_unresolved_generic(result, generic_parameters)
        }
        _ => false,
    }
}

fn type_syntax_contains_self(ty: &TypeSyntax) -> bool {
    match &ty.kind {
        TypeKind::Named { name, arguments } => {
            name == "Self" || arguments.iter().any(type_syntax_contains_self)
        }
        TypeKind::Tuple(items) => items.iter().any(type_syntax_contains_self),
        TypeKind::Function {
            parameters, result, ..
        } => parameters.iter().any(type_syntax_contains_self) || type_syntax_contains_self(result),
        TypeKind::DynamicTrait { .. } => false,
    }
}

fn is_direct_self_type(ty: &TypeSyntax) -> bool {
    !ty.optional
        && !ty.fallible
        && matches!(
            &ty.kind,
            TypeKind::Named { name, arguments } if name == "Self" && arguments.is_empty()
        )
}

fn trait_object_safety_issue(declaration: &ast::TraitDecl) -> Option<String> {
    if !declaration.generics.is_empty() {
        return Some("generic traits cannot be used as trait objects".into());
    }
    for method in &declaration.functions {
        if !method.generics.is_empty() {
            return Some(format!("method {} has generic parameters", method.name));
        }
        if method
            .return_type
            .as_ref()
            .is_some_and(type_syntax_contains_self)
        {
            return Some(format!("method {} returns Self", method.name));
        }
        for parameter in &method.parameters {
            if type_syntax_contains_self(&parameter.ty)
                && !(parameter.name == "self" && is_direct_self_type(&parameter.ty))
            {
                return Some(format!(
                    "method {} uses Self outside its receiver",
                    method.name
                ));
            }
        }
    }
    None
}

fn block_returns_on_all_paths(block: &ast::Block) -> bool {
    if let Some(tail) = &block.tail {
        return expression_has_value_or_returns(tail);
    }
    block
        .statements
        .iter()
        .any(statement_returns_without_fallthrough)
}

fn statement_returns_without_fallthrough(statement: &Statement) -> bool {
    match statement {
        Statement::Return { .. } | Statement::Fail { .. } => true,
        Statement::Scope { body, .. } => block_has_no_fallthrough(body),
        Statement::Let { value, .. } | Statement::Expression { value, .. } => {
            expression_has_no_fallthrough(value)
        }
        Statement::Assignment { target, value, .. } => {
            expression_has_no_fallthrough(target) || expression_has_no_fallthrough(value)
        }
        _ => false,
    }
}

fn block_has_no_fallthrough(block: &ast::Block) -> bool {
    if let Some(tail) = &block.tail {
        return expression_has_no_fallthrough(tail);
    }
    block
        .statements
        .iter()
        .any(statement_returns_without_fallthrough)
}

fn expression_has_no_fallthrough(expression: &Expr) -> bool {
    match expression {
        Expr::Group { value, .. } | Expr::Catch { value, .. } => {
            expression_has_no_fallthrough(value)
        }
        Expr::Block(block)
        | Expr::Unsafe { body: block, .. }
        | Expr::Comptime { body: block, .. } => block_has_no_fallthrough(block),
        Expr::If {
            then_block,
            else_branch: Some(else_branch),
            ..
        } => block_has_no_fallthrough(then_block) && expression_has_no_fallthrough(else_branch),
        Expr::Match { arms, .. } => {
            !arms.is_empty()
                && arms
                    .iter()
                    .all(|arm| expression_has_no_fallthrough(&arm.value))
                && arms.iter().any(|arm| {
                    arm.guard.is_none()
                        && matches!(
                            arm.pattern,
                            Pattern::Wildcard { .. } | Pattern::Binding { .. }
                        )
                })
        }
        _ => false,
    }
}

fn expression_has_value_or_returns(expression: &Expr) -> bool {
    match expression {
        Expr::Group { value, .. } => expression_has_value_or_returns(value),
        Expr::Block(block)
        | Expr::Unsafe { body: block, .. }
        | Expr::Comptime { body: block, .. } => block_returns_on_all_paths(block),
        Expr::If {
            then_block,
            else_branch: Some(else_branch),
            ..
        } => block_returns_on_all_paths(then_block) && expression_has_value_or_returns(else_branch),
        Expr::If {
            else_branch: None, ..
        } => false,
        _ => true,
    }
}

fn numeric(t: &Type) -> bool {
    matches!(
        t,
        Type::Int | Type::Float | Type::Byte | Type::I32 | Type::U32 | Type::U64 | Type::F32
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use astra_syntax::parse;
    fn run(s: &str) -> CheckResult {
        let p = parse(s);
        assert!(p.diagnostics.is_empty(), "{:?}", p.diagnostics);
        check(&p.module)
    }
    #[test]
    fn accepts_typed_arithmetic() {
        let r = run("fn add(a: Int, b: Int) -> Int { a + b }\nfn main() -> Int { add(2, 3) }");
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn rejects_non_abi_safe_external_parameter_types() {
        let r = run(
            "extern \"C\" link \"sample\" { fn consume(value: Str) -> Int }\nfn main() -> Int uses native { unsafe { consume(\"x\") } }",
        );
        assert!(
            r.diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "E2060")
        );
    }

    #[test]
    fn rejects_non_abi_safe_external_result_types() {
        let r = run(
            "extern \"C\" link \"sample\" { fn produce() -> Str }\nfn main() uses native { unsafe { produce() } }",
        );
        assert!(
            r.diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "E2061")
        );
    }

    #[test]
    fn accepts_scalar_c_abi_parameters_and_unit_results() {
        let r =
            run("extern \"C\" link \"sample\" { fn mix(a: Int, b: Float, c: Bool) fn reset() }");
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn accepts_calls_to_declared_external_functions() {
        let r = run(
            "extern \"math\" { fn add(a: Int, b: Int) -> Int }\nfn main() -> Int uses native { unsafe { add(2, 3) } }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
        assert!(matches!(
            r.function_types.get("add"),
            Some(Type::Function { uses, unsafe_call, .. }) if uses.contains("native") && *unsafe_call
        ));
    }

    #[test]
    fn private_external_caller_infers_native_capability() {
        let r = run(
            "extern \"math\" { fn add(a: Int, b: Int) -> Int }\nfn main() -> Int { unsafe { add(2, 3) } }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
        assert!(matches!(
            r.function_types.get("main"),
            Some(Type::Function { uses, unsafe_call, .. }) if uses.contains("native") && !unsafe_call
        ));
    }

    #[test]
    fn external_function_alias_preserves_native_and_unsafe_requirements() {
        let r = run(
            "extern \"math\" { fn add(a: Int, b: Int) -> Int }\npub fn main() -> Int uses native { let add_fn = add\n unsafe { add_fn(2, 3) } }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn rejects_external_function_as_safe_callback_type() {
        let r = run(
            "extern \"math\" { fn raw() -> Int }\npub fn main() -> Int uses native { let callback: fn() -> Int = raw\n unsafe { callback() } }",
        );
        assert!(
            r.diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "E2011"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn rejects_external_calls_outside_unsafe_blocks() {
        let r = run(
            "extern \"math\" { fn add(a: Int, b: Int) -> Int }\npub fn main() -> Int uses native { add(2, 3) }",
        );
        assert!(
            r.diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "E2052"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn function_value_alias_requires_unsafe_at_invocation() {
        let r = run(
            "extern \"math\" { fn add(a: Int, b: Int) -> Int }\npub fn main() -> Int uses native { let add_fn = add\n add_fn(2, 3) }",
        );
        assert!(
            r.diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "E2052"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn unsafe_scope_does_not_leak_after_its_block() {
        let r = run(
            "extern \"math\" { fn add(a: Int, b: Int) -> Int }\npub fn main() -> Int uses native { let first = unsafe { add(1, 2) }\n add(3, 4) }",
        );
        assert!(
            r.diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "E2052"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn unsafe_scope_does_not_extend_into_deferred_lambda_body() {
        let r = run(
            "extern \"math\" { fn add(a: Int, b: Int) -> Int }\npub fn main() uses native { let callback = unsafe { () => add(1, 2) } }",
        );
        assert!(
            r.diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "E2052"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn private_external_effect_inference_keeps_unsafe_separate_from_capabilities() {
        let r = run(
            "extern \"math\" { fn add(a: Int, b: Int) -> Int }\nfn main() -> Int { unsafe { add(2, 3) } }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
        assert!(matches!(
            r.function_types.get("main"),
            Some(Type::Function { uses, unsafe_call, .. }) if uses.contains("native") && !unsafe_call
        ));
    }

    #[test]
    fn rejects_external_calls_without_native_capability() {
        let r = run(
            "extern \"math\" { fn add(a: Int, b: Int) -> Int }\npub fn main() -> Int { add(2, 3) }",
        );
        assert!(
            r.diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "E2051"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn checks_argument_types_for_external_functions() {
        let r = run(
            "extern \"math\" { fn add(a: Int, b: Int) -> Int }\nfn main() -> Int uses native { unsafe { add(2, \"three\") } }",
        );
        assert!(r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn rejects_duplicate_external_and_local_function_names() {
        let r = run(
            "extern \"math\" { fn add(a: Int, b: Int) -> Int }\nfn add(a: Int, b: Int) -> Int { a + b }",
        );
        assert!(
            r.diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "E2002"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn accepts_function_that_returns_from_every_wildcard_match_arm() {
        let r = run(
            "fn choose(flag: Bool) -> Int { match flag { true => { return 1 }, _ => { return 2 } } }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn accepts_terminating_guarded_match_arms_with_an_unguarded_fallback() {
        let r = run(
            "fn choose(flag: Bool) -> Int { match flag { true if flag => { return 1 }, _ => { return 2 } } }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn rejects_function_that_returns_only_from_one_conditional_branch() {
        let r = run("fn choose(flag: Bool) -> Int { if flag { return 1 } }");
        assert!(r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn rejects_conditional_statement_with_a_value_only_on_one_branch() {
        let r = run(
            "fn choose(flag: Bool) -> Int {\n if flag { return 1 } else { 2 }\n let value = 3\n}",
        );
        assert!(r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn accepts_function_that_returns_from_both_conditional_branches() {
        let r = run("fn choose(flag: Bool) -> Int { if flag { return 1 } else { return 2 } }");
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn rejects_function_whose_only_return_is_inside_a_loop() {
        let r = run("fn maybe(flag: Bool) -> Int { while flag { return 1 } }");
        assert!(r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn rejects_break_inside_lambda_nested_in_loop() {
        let r = run("fn main() { while true { let callback = () => { break } } }");
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2021"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn rejects_continue_inside_lambda_nested_in_loop() {
        let r = run("fn main() { while true { let callback = () => { continue } } }");
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2021"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn accepts_break_inside_a_loop_local_to_a_lambda() {
        let r = run("fn main() { while true { let callback = () => { while true { break } } } }");
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn accepts_break_directly_inside_loop() {
        let r = run("fn main() { while true { break } }");
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn accepts_nested_conditionals_that_return_on_every_path() {
        let r = run(
            "fn choose(a: Bool, b: Bool) -> Int { if a { if b { return 1 } else { return 2 } } else { return 3 } }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn accepts_function_with_return_after_non_exhaustive_conditional() {
        let r = run("fn choose(flag: Bool) -> Int { if flag { return 1 } return 2 }");
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn accepts_set_types_and_iteration_for_supported_primitives() {
        let result = run("fn visit(values: Set<Int>) { for value in values { let copy = value } }");
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
    }

    #[test]
    fn rejects_set_mutation_through_immutable_binding() {
        let result = run("fn update() { let values = Set.from([1])\n values.insert(2) }");
        assert!(
            result
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "E2090")
        );
    }

    #[test]
    fn infers_generic_parameters_through_set_types() {
        let result = run(
            "fn identity<T>(values: Set<T>) -> Set<T> { values }\nfn main() -> Set<Int> { identity(Set.from([1, 2])) }",
        );
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
    }

    #[test]
    fn accepts_set_from_list_construction() {
        let result = run("fn build() -> Set<Int> { Set.from([1, 2, 2]) }");
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
    }

    #[test]
    fn accepts_set_from_an_empty_list_with_an_expected_result_type() {
        let result = run("fn build() -> Set<Int> { Set.from([]) }");
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
    }

    #[test]
    fn allows_membership_checks_on_immutable_set_bindings() {
        let result =
            run("fn has_value() -> Bool { let values = Set.from([1, 2])\n values.contains(2) }");
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
    }

    #[test]
    fn rejects_unsupported_set_element_types() {
        let result = run("
fn visit(values: Set<Float>) {}");
        assert!(
            result
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "E2090")
        );
    }

    #[test]
    fn annotated_empty_list_infers_its_element_type() {
        let r = run("fn main() { let values: List<Int> = [] }");
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn explicit_return_context_infers_empty_list_element_type() {
        let r = run("fn values() -> List<Int> { return [] }");
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn annotated_nested_empty_lists_infer_element_types() {
        let r = run("fn main() { let values: List<List<Str>> = [[], [\"astra\"]] }");
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn expected_types_flow_into_both_if_expression_branches() {
        let r = run("fn main(ready: Bool) -> List<Int> { if ready { [] } else { [] } }");
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn expected_types_reject_wrong_if_branch_values() {
        let r = run("fn main(ready: Bool) -> List<Int> { if ready { [] } else { [\"wrong\"] } }");
        assert!(r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn expected_types_flow_into_match_expression_list_arms() {
        let r =
            run("fn main(ready: Bool) -> List<Int> { match ready { true => [], false => [] } }");
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn expected_types_flow_into_match_expression_map_arms() {
        let r = run(
            "fn main(ready: Bool) -> Map<Str, Int> { match ready { true => [:], false => [:] } }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn expected_types_reject_wrong_match_expression_arm_values() {
        let r = run(
            "fn main(ready: Bool) -> List<Int> { match ready { true => [], false => [\"wrong\"] } }",
        );
        assert!(r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn annotated_empty_map_infers_key_and_value_types() {
        let r = run("fn main() -> Map<Str, Int> { let values: Map<Str, Int> = [:]\n values }");
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn annotated_map_checks_key_and_value_types() {
        let r =
            run("fn main() -> Map<Str, Int> { let values: Map<Str, Int> = [1: \"bad\"]\n values }");
        assert!(r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn annotated_tuple_propagates_expected_types_to_empty_lists() {
        let r = run("fn main() { let value: (List<Int>, List<Str>) = ([], []) }");
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn annotated_list_rejects_elements_with_the_wrong_type() {
        let r = run("fn main() { let values: List<Int> = [\"wrong\"] }");
        assert!(r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn infers_empty_nested_generic_enum_payload_from_expected_result() {
        let r = run(
            "enum Wrapped<T> { Items(List<T>) }\nfn make() -> Wrapped<List<Int>> { Wrapped.Items([[]]) }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn rejects_wrong_element_type_in_contextually_typed_nested_enum_payload() {
        let r = run(
            "enum Wrapped<T> { Items(List<T>) }\nfn make() -> Wrapped<List<Int>> { Wrapped.Items([[\"bad\"]]) }",
        );
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2011"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn forwards_expected_enum_payload_type_into_nested_generic_call() {
        let r = run(
            "enum Wrapped<T> { Item(T) }\nfn empty<U>() -> List<U> { [] }\nfn make() -> Wrapped<List<Int>> { Wrapped.Item(empty()) }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn infers_empty_named_generic_enum_payload_from_expected_result() {
        let r = run(
            "enum Wrapped<T> { Items(values: List<T>) }\nfn make() -> Wrapped<Int> { Wrapped.Items(values: []) }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn infers_empty_generic_enum_variant_from_annotated_binding() {
        let r = run(
            "enum Marker<T> { Mark }\nfn main() -> Marker<Int> { let marker: Marker<Int> = Marker.Mark()\n marker }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn infers_generic_record_constructor_from_annotated_binding_without_fields() {
        let r = run(
            "type Marker<T> { }\nfn main() -> Marker<Int> { let marker: Marker<Int> = Marker()\n marker }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn infers_generic_factory_result_from_annotated_binding() {
        let r = run(
            "fn empty<T>() -> List<T> { [] }\nfn main() -> List<Int> { let values: List<Int> = empty()\n values }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn generic_callback_lambda_infers_empty_collection_from_expected_result() {
        let result = run(
            "fn invoke<T>(callback: fn() -> List<T>) -> List<T> { callback() }\nfn main() -> List<Int> { invoke(() => []) }",
        );
        assert!(!result.has_errors(), "{:?}", result.diagnostics);
    }

    #[test]
    fn generic_callback_lambda_rejects_wrong_collection_element_type() {
        let result = run(
            "fn invoke<T>(callback: fn() -> List<T>) -> List<T> { callback() }\nfn main() -> List<Int> { invoke(() => [\"wrong\"]) }",
        );
        assert!(
            result
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "E2011" || diagnostic.code == "E2072"),
            "{:?}",
            result.diagnostics
        );
    }

    #[test]
    fn expected_result_context_does_not_leak_into_nested_argument_calls() {
        let r = run(
            "fn make() -> Int { 1 }\nfn wrap<T>(value: Int) -> List<T> { [] }\nfn main() -> List<Str> { wrap(make()) }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn contextual_generic_result_does_not_hide_return_type_mismatch() {
        let r = run(
            "fn empty<T>() -> List<T> { [] }\nfn main() -> List<Int> { let values: List<Str> = empty()\n values }",
        );
        assert!(r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn infers_simple_function_generic_types() {
        let r = run("fn identity<T>(value: T) -> T { value }\nfn main() -> Int { identity(42) }");
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }
    #[test]
    fn infers_nested_list_generic_types() {
        let r = run(
            "fn first<T>(values: List<T>) -> T { values[0] }\nfn main() -> Int { first([42]) }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }
    #[test]
    fn rejects_conflicting_generic_argument_types() {
        let r = run(
            "fn same<T>(left: T, right: T) -> T { left }\nfn main() -> Int { same(1, \"two\") }",
        );
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2072"),
            "{:?}",
            r.diagnostics
        );
    }
    #[test]
    fn rejects_wrong_container_shape_for_generic_parameter() {
        let r =
            run("fn first<T>(values: List<T>) -> T { values[0] }\nfn main() -> Int { first(42) }");
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2072"),
            "{:?}",
            r.diagnostics
        );
    }
    #[test]
    fn accepts_generic_trait_bound_when_implementation_exists() {
        let r = run(
            "trait Marker {}\ntype Point { x: Int }\nimpl Marker for Point {}\nfn accept<T: Marker>(value: T) -> T { value }\nfn main(value: Point) -> Point { accept(value) }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }
    #[test]
    fn rejects_generic_trait_bound_without_implementation() {
        let r = run(
            "trait Marker {}\ntype Point { x: Int }\nfn accept<T: Marker>(value: T) -> T { value }\nfn main(value: Point) -> Point { accept(value) }",
        );
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2074"),
            "{:?}",
            r.diagnostics
        );
    }
    #[test]
    fn rejects_unknown_trait_in_generic_bound_at_call() {
        let r = run(
            "type Point { x: Int }\nfn accept<T: Missing>(value: T) -> T { value }\nfn main(value: Point) -> Point { accept(value) }",
        );
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2073"),
            "{:?}",
            r.diagnostics
        );
    }
    #[test]
    fn forwards_outer_generic_trait_bound_to_nested_generic_call() {
        let r = run(
            "trait Marker {}\nfn inner<U: Marker>(value: U) -> U { value }\nfn outer<T: Marker>(value: T) -> T { inner(value) }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }
    #[test]
    fn rejects_nested_generic_call_without_forwarded_outer_bound() {
        let r = run(
            "trait Marker {}\nfn inner<U: Marker>(value: U) -> U { value }\nfn outer<T>(value: T) -> T { inner(value) }",
        );
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2074"),
            "{:?}",
            r.diagnostics
        );
    }
    #[test]
    fn rejects_nominal_type_used_as_generic_trait_bound() {
        let r = run(
            "type Marker {}\ntype Point { x: Int }\nfn accept<T: Marker>(value: T) -> T { value }\nfn main(value: Point) -> Point { accept(value) }",
        );
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2073"),
            "{:?}",
            r.diagnostics
        );
    }
    #[test]
    fn generic_parameter_names_do_not_leak_between_functions() {
        let r = run("fn identity<T>(value: T) -> T { value }\nfn invalid(value: T) -> Int { 1 }");
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2070"),
            "{:?}",
            r.diagnostics
        );
    }
    #[test]
    fn rejects_unknown_names() {
        assert!(
            run("fn main() -> Int { missing }")
                .diagnostics
                .iter()
                .any(|d| d.code == "E2003")
        );
    }
    #[test]
    fn allows_fallible_propagation_from_fallible_function() {
        let r = run("fn unwrap(value: Int!) -> Int! { value? }");
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }
    #[test]
    fn allows_explicit_return_with_fallible_propagation() {
        let r = run("fn unwrap(value: Int!) -> Int! { return value? }");
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }
    #[test]
    fn allows_fail_statement_in_fallible_function() {
        let r = run("fn read() -> Int! { fail \"unavailable\" }");
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn fail_accepts_typed_error_value_from_catch() {
        let r = run("fn convert(value: Int!) -> Int! { value catch err { fail err } }");
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn rejects_fail_with_non_error_value() {
        let r = run("fn read() -> Int! { fail 42 }");
        assert!(
            r.diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "E2065"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn rejects_fail_statement_in_non_fallible_function() {
        let r = run("fn read() -> Int { fail \"unavailable\" }");
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2063"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn lambda_cannot_reassign_captured_mutable_binding() {
        let result = run(
            "fn main() { var count = 1\n let increment = () => { count = count + 1 }\n increment() }",
        );
        assert!(
            result
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "E2064"),
            "{:?}",
            result.diagnostics
        );
    }

    #[test]
    fn nested_lambda_cannot_reassign_an_enclosing_lambda_parameter() {
        let result = run(
            "fn make() { let outer = (inout value: Int) => { let inner = () => { value = value + 1 }\n inner() } }",
        );
        assert!(
            result
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "E2064"),
            "{:?}",
            result.diagnostics
        );
    }

    #[test]
    fn lambda_can_reassign_its_own_mutable_parameter() {
        let result = run(
            "fn apply() { let update = (inout value: Int) => { value = value + 1 }\n var number = 1\n update(inout number) }",
        );
        assert!(!result.has_errors(), "{:?}", result.diagnostics);
    }

    #[test]
    fn lambda_cannot_borrow_enclosing_fallible_return_context_for_fail() {
        let r = run("fn read() -> Int! { let closure = () => { fail \"unavailable\" }\n 1 }");
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2063"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn lambda_cannot_borrow_enclosing_fallible_return_context() {
        let r = run("fn read(value: Int!) -> Int! { let closure = () => value?\n 1 }");
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2061"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn allows_optional_propagation_from_optional_function() {
        let r = run("fn unwrap(value: Int | none) -> Int | none { value? }");
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }
    #[test]
    fn rejects_optional_propagation_from_non_optional_function() {
        let r = run("fn unwrap(value: Int | none) -> Int { value? }");
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2062"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn rejects_fallible_propagation_from_non_fallible_function() {
        let r = run("fn unwrap(value: Int!) -> Int { value? }");
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2061"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn rejects_return_mismatch() {
        assert!(
            run("fn main() -> Bool { 42 }")
                .diagnostics
                .iter()
                .any(|d| d.code == "E2011")
        );
    }
    #[test]
    fn checks_boolean_conditions() {
        assert!(run("fn main() -> Int { if 1 { 2 } else { 3 } }").has_errors());
    }
    #[test]
    fn public_function_must_declare_call_capabilities() {
        let r = run(
            "pub fn read_data() -> Str uses files.read { \"x\" }\npub fn main() -> Str { read_data() }",
        );
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2051"),
            "{:?}",
            r.diagnostics
        );
    }
    #[test]
    fn private_function_infers_effect_from_function_value_call() {
        let r = run(
            "pub fn read_data() -> Str uses files.read { \"x\" }\nfn main() -> Str { let f = read_data\n f() }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
        assert!(matches!(
            r.function_types.get("main"),
            Some(Type::Function { uses, .. }) if uses.contains("files.read")
        ));
    }
    #[test]
    fn function_value_call_accepts_declared_capability() {
        let r = run(
            "fn read_data() -> Str uses files.read { \"x\" }\nfn main() -> Str uses files.read { let f = read_data\n f() }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }
    #[test]
    fn private_function_infers_effects_from_invoked_lambda() {
        let r = run(
            "pub fn read_data() -> Str uses files.read { \"x\" }\nfn main() -> Str { let invoke = () => read_data()\n invoke() }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
        assert!(matches!(
            r.function_types.get("main"),
            Some(Type::Function { uses, .. }) if uses.contains("files.read")
        ));
    }
    #[test]
    fn direct_call_lambda_accepts_granted_effects() {
        let r = run(
            "fn read_data() -> Str uses files.read { \"x\" }\nfn main() -> Str uses files.read { let invoke = () => read_data()\n invoke() }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn private_function_infers_effects_from_lambda_function_values() {
        let r = run(
            "pub fn read_data() -> Str uses files.read { \"x\" }\nfn main() -> Str { let f = read_data\n let invoke = () => f()\n invoke() }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
        assert!(matches!(
            r.function_types.get("main"),
            Some(Type::Function { uses, .. }) if uses.contains("files.read")
        ));
    }
    #[test]
    fn creating_a_lambda_does_not_require_its_capability_until_invoked() {
        let r = run(
            "fn read_data() -> Str uses files.read { \"x\" }\nfn main() -> Int { let f = read_data\n let invoke = () => f()\n 1 }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn lambda_effects_are_checked_when_the_lambda_is_invoked() {
        let r = run(
            "fn read_data() -> Str uses files.read { \"x\" }\nfn main() -> Str uses files.read { let f = read_data\n let invoke = () => f()\n invoke() }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn private_caller_infers_effects_of_returned_lambda() {
        let r = run(
            "pub fn read_data() -> Str uses files.read { \"x\" }\nfn factory() -> fn() -> Str uses files.read { let f = read_data\n () => f() }\nfn main() -> Str { let invoke = factory()\n invoke() }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
        assert!(matches!(
            r.function_types.get("factory"),
            Some(Type::Function { uses, .. }) if uses.is_empty()
        ));
        assert!(matches!(
            r.function_types.get("main"),
            Some(Type::Function { uses, .. }) if uses.contains("files.read")
        ));
    }
    #[test]
    fn returned_lambda_accepts_effects_granted_at_the_call_site() {
        let r = run(
            "fn read_data() -> Str uses files.read { \"x\" }\nfn factory() -> fn() -> Str uses files.read { let f = read_data\n () => f() }\nfn main() -> Str uses files.read { let invoke = factory()\n invoke() }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn infers_unannotated_lambda_parameter_types_from_callback_context() {
        let r = run(
            "fn apply(f: fn(Int) -> Int) -> Int { f(2) }\nfn main() -> Int { apply((value) => value + 1) }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn contextual_lambda_result_infers_empty_collection_from_callback_type() {
        let r = run(
            "fn apply(callback: fn() -> List<Int>) -> List<Int> { callback() }\nfn main() -> List<Int> { apply(() => []) }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn contextual_lambda_result_rejects_wrong_collection_element_type() {
        let r = run(
            "fn apply(callback: fn() -> List<Int>) -> List<Int> { callback() }\nfn main() -> List<Int> { apply(() => [\"wrong\"]) }",
        );
        assert!(r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn generic_direct_calls_infer_lambda_context_after_other_arguments() {
        let r = run(
            "fn apply<T>(callback: fn(T) -> T, value: T) -> T { callback(value) }\nfn main() -> Int { apply((item) => item + 1, 2) }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn generic_function_value_calls_infer_lambda_context_after_other_arguments() {
        let r = run(
            "fn main<T>(apply: fn(fn(T) -> T, T) -> T, value: T) -> T { apply((item) => item, value) }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn function_value_calls_contextually_type_lambda_arguments() {
        let r =
            run("fn main(apply: fn(fn(Int) -> Int) -> Int) -> Int { apply((value) => value + 1) }");
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn checks_lambda_body_against_contextual_callback_result_type() {
        let r = run(
            "fn apply(f: fn(Int) -> Str) -> Str { f(2) }\nfn main() -> Str { apply((value) => value + 1) }",
        );
        assert!(r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn contextual_lambda_infers_capabilities_required_by_its_body() {
        let r = run(
            "fn read_data() -> Str uses files.read { \"x\" }\nfn apply(f: fn() -> Str uses files.read) -> Str uses files.read { f() }\nfn main() -> Str uses files.read { apply(() => read_data()) }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn contextual_lambda_rejects_missing_capability_annotation() {
        let r = run(
            "fn read_data() -> Str uses files.read { \"x\" }\nfn apply(f: fn() -> Str) -> Str { f() }\nfn main() -> Str { apply(() => read_data()) }",
        );
        assert!(
            r.diagnostics
                .iter()
                .any(|d| d.code == "E2011" || d.code == "E2051"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn infers_direct_effects_for_private_functions() {
        let r = run(
            "pub fn read_data() -> Str uses files.read { \"x\" }\nfn helper() -> Str { read_data() }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
        assert!(matches!(
            r.function_types.get("helper"),
            Some(Type::Function { uses, .. }) if uses.contains("files.read")
        ));
    }

    #[test]
    fn infers_transitive_effects_across_private_function_call_graph() {
        let r = run(
            "fn outer() -> Str { middle() }\nfn middle() -> Str { leaf() }\npub fn leaf() -> Str uses net { \"x\" }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
        for name in ["outer", "middle"] {
            assert!(
                matches!(
                    r.function_types.get(name),
                    Some(Type::Function { uses, .. }) if uses.contains("net")
                ),
                "{:?}",
                r.function_types.get(name)
            );
        }
    }

    #[test]
    fn infers_effects_through_recursive_private_call_cycles() {
        let r = run(
            "fn alpha() { beta() }\nfn beta() { alpha()\n read_data() }\npub fn read_data() uses net {}",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
        for name in ["alpha", "beta"] {
            assert!(
                matches!(
                    r.function_types.get(name),
                    Some(Type::Function { uses, .. }) if uses.contains("net")
                ),
                "{:?}",
                r.function_types.get(name)
            );
        }
    }

    #[test]
    fn unions_declared_and_inferred_effects_on_private_functions() {
        let r = run("pub fn read_data() uses net {}\nfn helper() uses files.read { read_data() }");
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
        assert!(matches!(
            r.function_types.get("helper"),
            Some(Type::Function { uses, .. }) if uses.contains("net") && uses.contains("files.read")
        ));
    }

    #[test]
    fn public_function_must_declare_effects_of_private_callees() {
        let r = run(
            "pub fn caller() -> Str { helper() }\nfn helper() -> Str { read_data() }\npub fn read_data() -> Str uses files.read { \"x\" }",
        );
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2051"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn infers_effects_of_invoked_callback_in_private_function() {
        let r = run(
            "pub fn read_data() -> Int uses files.read { 1 }\nfn invoke(callback: fn() -> Int uses files.read) -> Int { callback() }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
        assert!(matches!(
            r.function_types.get("invoke"),
            Some(Type::Function { uses, .. }) if uses.contains("files.read")
        ));
    }

    #[test]
    fn private_function_does_not_infer_effects_of_uninvoked_closure() {
        let r = run(
            "pub fn read_data() -> Int uses files.read { 1 }\nfn make_callback() -> fn() -> Int uses files.read { () => read_data() }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
        assert!(matches!(
            r.function_types.get("make_callback"),
            Some(Type::Function { uses, .. }) if uses.is_empty()
        ));
    }

    #[test]
    fn accepts_function_with_fewer_effects_than_callback_requirement() {
        let r = run(
            "fn safe(value: Int) -> Int { value }\nfn invoke(callback: fn(Int) -> Int uses net) -> Int uses net { callback(1) }\nfn main() -> Int uses net { invoke(safe) }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn rejects_function_with_more_effects_than_callback_allows() {
        let r = run(
            "fn network(value: Int) -> Int uses net { value }\nfn invoke(callback: fn(Int) -> Int) -> Int { callback(1) }\nfn main() -> Int uses net { invoke(network) }",
        );
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2011"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn higher_order_function_parameter_preserves_declared_effects() {
        let r = run(
            "fn read_data() -> Str uses files.read { \"x\" }\nfn apply(f: fn() -> Str uses files.read) -> Str uses files.read { f() }\nfn main() -> Str uses files.read { apply(read_data) }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }
    #[test]
    fn higher_order_function_parameter_rejects_missing_effect_annotation() {
        let r = run(
            "fn read_data() -> Str uses files.read { \"x\" }\nfn apply(f: fn() -> Str) -> Str { f() }\nfn main() -> Str { apply(read_data) }",
        );
        assert!(
            r.diagnostics
                .iter()
                .any(|d| d.code == "E2011" || d.code == "E2051"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn accepts_granted_capabilities() {
        let r = run(
            "fn read_data() -> Str uses files.read { \"x\" }\nfn main() -> Str uses files.read { read_data() }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }
    #[test]
    fn detects_duplicate_functions() {
        assert!(
            run("fn same() {}\nfn same() {}")
                .diagnostics
                .iter()
                .any(|d| d.code == "E2002")
        );
    }
    #[test]
    fn rejects_extra_trait_implementation_methods() {
        let r = run(
            "type Point { x: Int }\ntrait Display { fn display(self: Self) -> Str }\nimpl Display for Point { fn display(self: Self) -> Str { \"point\" } fn debug(self: Self) -> Str { \"debug\" } }",
        );
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2104"),
            "{:?}",
            r.diagnostics
        );
    }
    #[test]
    fn rejects_duplicate_trait_implementations() {
        let r = run(
            "type Point { x: Int }\ntrait Display { fn display(self: Self) -> Str }\nimpl Display for Point { fn display(self: Self) -> Str { \"a\" } }\nimpl Display for Point { fn display(self: Self) -> Str { \"b\" } }",
        );
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2105"),
            "{:?}",
            r.diagnostics
        );
    }
    #[test]
    fn rejects_duplicate_trait_method_declarations() {
        let r =
            run("trait Display { fn display(self: Self) -> Str fn display(self: Self) -> Str }");
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2106"),
            "{:?}",
            r.diagnostics
        );
    }
    #[test]
    fn resolves_declared_record_type() {
        let r = run("type Point { x: Int }\nfn get(p: Point) -> Int { 1 }");
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }
    #[test]
    fn accepts_exhaustive_enum_match() {
        let r = run(
            "enum Color { Red, Green }\nfn value(c: Color) -> Int { match c { Red => 1, Green => 2 } }",
        );
        assert!(
            !r.diagnostics.iter().any(|d| d.code == "E2080"),
            "{:?}",
            r.diagnostics
        );
    }
    #[test]
    fn rejects_non_exhaustive_enum_match() {
        let r = run(
            "enum Color { Red, Green, Blue }\nfn value(c: Color) -> Int { match c { Red => 1, Green => 2 } }",
        );
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2080"),
            "{:?}",
            r.diagnostics
        );
    }
    #[test]
    fn refutable_enum_payload_pattern_does_not_cover_whole_variant() {
        let r = run(
            "enum Outcome { Success(Int), Failure }\nfn value(outcome: Outcome) -> Int { match outcome { Success(1) => 1, Failure => 0 } }",
        );
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2080"),
            "{:?}",
            r.diagnostics
        );
    }
    #[test]
    fn guarded_enum_arm_does_not_count_as_exhaustive() {
        let r = run(
            "enum Color { Red, Green }\nfn value(c: Color) -> Int { match c { Red if true => 1, Green => 2 } }",
        );
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2080"),
            "{:?}",
            r.diagnostics
        );
    }
    #[test]
    fn checks_boolean_match_exhaustiveness() {
        let r = run("fn value(flag: Bool) -> Int { match flag { true => 1 } }");
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2080"),
            "{:?}",
            r.diagnostics
        );
    }
    #[test]
    fn resolves_record_member_types() {
        let r = run("type Point { x: Int, label: Str }\nfn get(p: Point) -> Int { p.x }");
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }
    #[test]
    fn rejects_unknown_record_members() {
        let r = run("type Point { x: Int }\nfn get(p: Point) -> Int { p.y }");
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2091"),
            "{:?}",
            r.diagnostics
        );
    }
    #[test]
    fn rejects_member_access_on_non_records() {
        let r = run("fn get(x: Int) -> Int { x.value }");
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2092"),
            "{:?}",
            r.diagnostics
        );
    }
    #[test]
    fn infers_effects_for_private_inherent_methods() {
        let r = run(
            "pub fn read_data() -> Int uses net { 1 }\ntype Point { x: Int }\nimpl Point { fn read(self: Self) -> Int { read_data() } }\npub fn main(point: Point) -> Int uses net { point.read() }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn public_caller_must_declare_private_method_effects() {
        let r = run(
            "pub fn read_data() -> Int uses net { 1 }\ntype Point { x: Int }\nimpl Point { fn read(self: Self) -> Int { read_data() } }\npub fn main(point: Point) -> Int { point.read() }",
        );
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2051"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn trait_method_implementation_infers_effects_for_signature_conformance() {
        let r = run(
            "pub fn read_data() -> Int uses net { 1 }\ntype Point { x: Int }\ntrait Read { fn read(self: Self) -> Int uses net }\nimpl Read for Point { fn read(self: Self) -> Int { read_data() } }\npub fn main(point: Point) -> Int uses net { point.read() }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn accepts_direct_function_call_with_matching_inout_argument_mode() {
        let r = run(
            "fn update(inout value: Int) -> Int { value }\nfn main() -> Int { var value = 1\nupdate(inout value) }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn rejects_direct_function_call_missing_inout_marker() {
        let r = run(
            "fn update(inout value: Int) -> Int { value }\nfn main(value: Int) -> Int { update(value) }",
        );
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2132"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn rejects_unexpected_inout_marker_on_direct_function_call() {
        let r = run(
            "fn read(value: Int) -> Int { value }\nfn main(value: Int) -> Int { read(inout value) }",
        );
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2132"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn accepts_function_value_alias_with_matching_inout_argument_mode() {
        let r = run(
            "fn update(inout value: Int) -> Int { value }\nfn main() -> Int { let updater = update\nvar value = 1\nupdater(inout value) }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn accepts_inout_function_as_matching_callback_type() {
        let r = run(
            "fn update(inout value: Int) -> Int { value }\nfn invoke(callback: fn(inout Int) -> Int) -> Int { var value = 1\ncallback(inout value) }\nfn main() -> Int { invoke(update) }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn rejects_plain_function_as_inout_callback() {
        let r = run(
            "fn read(value: Int) -> Int { value }\nfn invoke(callback: fn(inout Int) -> Int) -> Int { var value = 1\ncallback(inout value) }\nfn main() -> Int { invoke(read) }",
        );
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2011"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn rejects_inout_function_as_plain_function_callback() {
        let r = run(
            "fn update(inout value: Int) -> Int { value }\nfn invoke(callback: fn(Int) -> Int, value: Int) -> Int { callback(value) }\nfn main() -> Int { invoke(update, 1) }",
        );
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2011"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn rejects_function_value_alias_missing_inout_marker() {
        let r = run(
            "fn update(inout value: Int) -> Int { value }\nfn main(value: Int) -> Int { let updater = update\nupdater(value) }",
        );
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2132"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn preserves_inout_modes_through_chained_function_value_aliases() {
        let r = run(
            "fn update(inout value: Int) -> Int { value }\nfn main() -> Int { let first = update\nlet second = first\nvar value = 1\nsecond(inout value) }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn accepts_method_value_alias_with_matching_inout_argument_mode() {
        let r = run(
            "type Counter { value: Int }\nimpl Counter { fn update(self: Self, inout value: Int) -> Int { value } }\nfn main(counter: Counter) -> Int { let updater = counter.update\nvar value = 1\nupdater(inout value) }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn rejects_method_value_alias_missing_inout_marker() {
        let r = run(
            "type Counter { value: Int }\nimpl Counter { fn update(self: Self, inout value: Int) -> Int { value } }\nfn main(counter: Counter, value: Int) -> Int { let updater = counter.update\nupdater(value) }",
        );
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2132"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn accepts_method_call_with_matching_inout_argument_mode() {
        let r = run(
            "type Counter { value: Int }\nimpl Counter { fn update(self: Self, inout value: Int) -> Int { value } }\nfn main(counter: Counter) -> Int { var value = 1\ncounter.update(inout value) }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn rejects_method_call_missing_required_inout_marker() {
        let r = run(
            "type Counter { value: Int }\nimpl Counter { fn update(self: Self, inout value: Int) -> Int { value } }\nfn main(counter: Counter, value: Int) -> Int { counter.update(value) }",
        );
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2132"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn rejects_immutable_binding_as_inout_method_argument() {
        let r = run(
            "type Counter { value: Int }\nimpl Counter { fn update(self: Self, inout value: Int) -> Int { value } }\nfn main(counter: Counter, value: Int) -> Int { counter.update(inout value) }",
        );
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2133"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn rejects_inout_marker_for_ordinary_method_parameter() {
        let r = run(
            "type Counter { value: Int }\nimpl Counter { fn read(self: Self, value: Int) -> Int { value } }\nfn main(counter: Counter, value: Int) -> Int { counter.read(inout value) }",
        );
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2132"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn resolves_static_associated_functions_without_receiver() {
        let r = run(
            "type Counter { value: Int }\nimpl Counter { fn zero() -> Int { 0 } }\nfn main() -> Int { Counter.zero() }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn rejects_unknown_static_associated_function() {
        let r = run(
            "type Counter { value: Int }\nimpl Counter { fn zero() -> Int { 0 } }\nfn main() -> Int { Counter.missing() }",
        );
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2135"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn supports_generic_parameters_on_static_associated_functions() {
        let r = run(
            "type Factory {}\nimpl Factory { fn identity<T>(value: T) -> T { value } }\nfn main() -> Int { Factory.identity(7) }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn resolves_inherent_record_method_calls() {
        let r = run(
            "type Point { x: Int }\nimpl Point { fn value(self: Self) -> Int { self.x } }\nfn main(point: Point) -> Int { point.value() }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn checks_implementation_generic_bounds_when_resolving_methods() {
        let r = run(
            "trait Marker<U> {}\ntype Point { x: Int }\nimpl Marker<Int> for Point {}\ntype Box<T> { value: T }\nimpl<T: Marker<Int>> Box<T> { fn get(self: Self) -> T { self.value } }\nfn main(value: Box<Point>) -> Point { value.get() }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn rejects_method_call_when_implementation_generic_bound_is_unproven() {
        let r = run(
            "trait Marker<U> {}\ntype Point { x: Int }\ntype Box<T> { value: T }\nimpl<T: Marker<Int>> Box<T> { fn get(self: Self) -> T { self.value } }\nfn main(value: Box<Point>) -> Point { value.get() }",
        );
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2074"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn resolves_methods_on_generic_record_implementations() {
        let r = run(
            "type Box<T> { value: T }\nimpl<T> Box<T> { fn get(self: Self) -> T { self.value } }\nfn main(value: Box<Int>) -> Int { value.get() }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn resolves_trait_method_calls_on_implemented_records() {
        let r = run(
            "type Point { x: Int }\ntrait Get { fn get(self: Self) -> Int }\nimpl Get for Point { fn get(self: Self) -> Int { self.x } }\nfn main(point: Point) -> Int { point.get() }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn infers_generic_method_parameters_at_call_sites() {
        let r = run(
            "type Point { x: Int }\nimpl Point { fn identity<T>(self: Self, value: T) -> T { value } }\nfn main(point: Point) -> Int { point.identity(1) }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn checks_generic_method_bounds_at_method_call_sites() {
        let r = run(
            "type Point { x: Int }\ntrait Marker<U> {}\nimpl Marker<Int> for Point {}\nimpl Point { fn accept<T: Marker<Int>>(self: Self, value: T) -> T { value } }\nfn main(point: Point, value: Point) -> Point { point.accept(value) }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn rejects_missing_generic_method_bound_implementation_at_call_site() {
        let r = run(
            "type Point { x: Int }\ntrait Marker<U> {}\nimpl Point { fn accept<T: Marker<Int>>(self: Self, value: T) -> T { value } }\nfn main(point: Point, value: Point) -> Point { point.accept(value) }",
        );
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2074"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn reports_ambiguous_trait_method_calls() {
        let r = run(
            "type Point { x: Int }\ntrait First { fn value(self: Self) -> Int }\ntrait Second { fn value(self: Self) -> Int }\nimpl First for Point { fn value(self: Self) -> Int { 1 } }\nimpl Second for Point { fn value(self: Self) -> Int { 2 } }\nfn main(point: Point) -> Int { point.value() }",
        );
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2131"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn rejects_duplicate_inherent_method_definitions() {
        let r = run(
            "type Point { x: Int }\nimpl Point { fn value(self: Self) -> Int { 1 } }\nimpl Point { fn value(self: Self) -> Int { 2 } }",
        );
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2130"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn inherent_methods_take_precedence_over_trait_methods() {
        let r = run(
            "type Point { x: Int }\ntrait Get { fn value(self: Self) -> Int }\nimpl Get for Point { fn value(self: Self) -> Int { 1 } }\nimpl Point { fn value(self: Self) -> Int { 2 } }\nfn main(point: Point) -> Int { point.value() }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn resolves_parameterized_trait_methods_on_generic_records() {
        let r = run(
            "type Box<T> { value: T }\ntrait Get<T> { fn get(self: Self) -> T }\nimpl<T> Get<T> for Box<T> { fn get(self: Self) -> T { self.value } }\nfn main(value: Box<Int>) -> Int { value.get() }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn checks_record_constructor_field_types() {
        let r = run(
            "type Point { x: Int, label: Str }\nfn make() -> Point { Point(x: 3, label: \"origin\") }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }
    #[test]
    fn rejects_missing_record_constructor_fields() {
        let r = run("type Point { x: Int, y: Int }\nfn make() -> Point { Point(x: 3) }");
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2093"),
            "{:?}",
            r.diagnostics
        );
    }
    #[test]
    fn rejects_wrong_record_constructor_field_type() {
        let r = run("type Point { x: Int }\nfn make() -> Point { Point(x: \"wrong\") }");
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2011"),
            "{:?}",
            r.diagnostics
        );
    }
    #[test]
    fn match_binding_is_visible_inside_its_arm() {
        let r = run("fn identity(value: Int) -> Int { match value { item => item } }");
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }
    #[test]
    fn rejects_duplicate_generic_parameters_on_records() {
        let r = run("type Pair<T, T> { first: T }");
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2075"),
            "{:?}",
            r.diagnostics
        );
    }
    #[test]
    fn rejects_duplicate_generic_parameters_on_functions() {
        let r = run("fn identity<T, T>(value: T) -> T { value }");
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2075"),
            "{:?}",
            r.diagnostics
        );
    }
    #[test]
    fn rejects_duplicate_named_enum_payload_fields() {
        let r = run("enum Event { Data(value: Int, value: Str) }");
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2118"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn duplicate_enum_constructor_arguments_keep_their_own_diagnostic_code() {
        let r = run(
            "enum Event { Data(value: Int) }\nfn main() -> Event { Event.Data(value: 1, value: 2) }",
        );
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2113"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn infers_generic_record_constructor_type_arguments() {
        let r = run("type Box<T> { value: T }\nfn make() -> Box<Int> { Box(value: 42) }");
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }
    #[test]
    fn infers_generic_record_type_arguments_from_default_values() {
        let r = run(
            "type Box<T> { value: T = 42 }\nfn main() -> Int { let value = Box() value.value }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn rejects_conflicting_generic_record_field_types() {
        let r = run(
            "type Pair<T> { left: T, right: T }\nfn make() -> Pair<Int> { Pair(left: 1, right: \"two\") }",
        );
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2072"),
            "{:?}",
            r.diagnostics
        );
    }
    #[test]
    fn rejects_conflicting_generic_enum_payload_types() {
        let r =
            run("enum Pair<T> { Both(T, T) }\nfn make() -> Pair<Int> { Pair.Both(1, \"two\") }");
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2119"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn rejects_wrong_generic_record_constructor_field_type() {
        let r = run("type Box<T> { value: T }\nfn make() -> Box<Int> { Box(value: \"wrong\") }");
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2011"),
            "{:?}",
            r.diagnostics
        );
    }
    #[test]
    fn infers_generic_enum_constructor_type_arguments() {
        let r = run("enum Maybe<T> { Some(T), None }\nfn make() -> Maybe<Int> { Maybe.Some(42) }");
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }
    #[test]
    fn checks_generic_enum_match_payload_types() {
        let r = run(
            "enum Maybe<T> { Some(T), None }\nfn unwrap(value: Maybe<Int>) -> Int { match value { Some(item) => item, None => 0 } }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }
    #[test]
    fn accepts_generic_trait_method_with_alpha_renamed_implementation_parameter() {
        let r = run(
            "type Point { x: Int }\ntrait Convert { fn convert<T>(self: Self, value: T) -> T }\nimpl Convert for Point { fn convert<U>(self: Self, value: U) -> U { value } }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn accepts_generic_method_on_parameterized_trait_with_alpha_renaming() {
        let r = run(
            "type Point { x: Int }\ntrait Convert<X> { fn convert<T>(self: Self, value: T, marker: X) -> T }\nimpl Convert<Int> for Point { fn convert<U>(self: Self, value: U, marker: Int) -> U { value } }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn rejects_generic_trait_method_with_mismatched_parameter_type() {
        let r = run(
            "type Point { x: Int }\ntrait Convert { fn convert<T>(self: Self, value: T) -> T }\nimpl Convert for Point { fn convert<U>(self: Self, value: Int) -> Int { value } }",
        );
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2102"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn rejects_missing_generic_parameter_on_trait_method_implementation() {
        let r = run(
            "type Point { x: Int }\ntrait Convert { fn convert<T>(self: Self, value: T) -> T }\nimpl Convert for Point { fn convert(self: Self, value: Int) -> Int { value } }",
        );
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2102"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn accepts_matching_generic_trait_method_bounds() {
        let r = run(
            "type Point { x: Int }\ntrait Marker<T> {}\ntrait Convert { fn convert<T: Marker<Int>>(self: Self, value: T) -> T }\nimpl Convert for Point { fn convert<U: Marker<Int>>(self: Self, value: U) -> U { value } }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn accepts_forward_referenced_method_generic_bounds_with_alpha_renaming() {
        let r = run(
            "type Point { x: Int }\ntrait Marker<U> {}\ntrait Convert { fn convert<T: Marker<U>, U>(self: Self, value: T, tag: U) -> T }\nimpl Convert for Point { fn convert<A: Marker<B>, B>(self: Self, value: A, tag: B) -> A { value } }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn forwards_generic_trait_method_bounds_into_implementation_bodies() {
        let r = run(
            "type Point { x: Int }\ntrait Marker<U> {}\nfn helper<T: Marker<Int>>(value: T) {}\ntrait Convert { fn convert<T: Marker<Int>>(self: Self, value: T) -> T }\nimpl Convert for Point { fn convert<U: Marker<Int>>(self: Self, value: U) -> U { helper(value)\n value } }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn rejects_generic_trait_method_with_mismatched_bound() {
        let r = run(
            "type Point { x: Int }\ntrait Marker<T> {}\ntrait Convert { fn convert<T: Marker<Int>>(self: Self, value: T) -> T }\nimpl Convert for Point { fn convert<U: Marker<Str>>(self: Self, value: U) -> U { value } }",
        );
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2102"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn accepts_generic_trait_method_bounds_using_enclosing_trait_arguments() {
        let r = run(
            "type Box<T> { value: T }\ntype Data { value: Int }\ntrait Marker<T> {}\ntrait Convert<X> { fn convert<T: Marker<X>>(self: Self, value: T) -> T }\nimpl<X> Convert<X> for Box<X> { fn convert<U: Marker<X>>(self: Self, value: U) -> U { value } }\nimpl Marker<Int> for Data {}\nfn main(boxed: Box<Int>, value: Data) -> Data { boxed.convert(value) }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn rejects_generic_trait_method_bound_when_enclosing_argument_does_not_match() {
        let r = run(
            "type Box<T> { value: T }\ntype Data { value: Int }\ntrait Marker<T> {}\ntrait Convert<X> { fn convert<T: Marker<X>>(self: Self, value: T) -> T }\nimpl<X> Convert<X> for Box<X> { fn convert<U: Marker<X>>(self: Self, value: U) -> U { value } }\nimpl Marker<Str> for Data {}\nfn main(boxed: Box<Int>, value: Data) -> Data { boxed.convert(value) }",
        );
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2074"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn accepts_generic_method_bound_using_enclosing_impl_parameter() {
        let r = run(
            "type Box<T> { value: T }\ntype Data { value: Int }\ntrait Marker<T> {}\nimpl Marker<Int> for Data {}\nimpl<X> Box<X> { fn convert<U: Marker<X>>(self: Self, value: U) -> U { value } }\nfn main(boxed: Box<Int>, value: Data) -> Data { boxed.convert(value) }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn rejects_unknown_trait_in_generic_method_bound() {
        let r = run("trait Convert { fn convert<T: Missing>(self: Self, value: T) -> T }");
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2073"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn rejects_wrong_arity_in_generic_method_bound() {
        let r = run(
            "trait Marker<U> {}\ntrait Convert { fn convert<T: Marker>(self: Self, value: T) -> T }",
        );
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2078"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn rejects_duplicate_parameterized_generic_method_bounds() {
        let r = run(
            "trait Marker<U> {}\ntrait Convert { fn convert<T: Marker<Int> + Marker<Int>>(self: Self, value: T) -> T }",
        );
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2077"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn validates_generic_trait_method_bounds_after_trait_indexing() {
        let r = run(
            "trait Convert { fn convert<T: Marker<Int>>(self: Self, value: T) -> T }\ntrait Marker<U> {}",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn accepts_unparameterized_generic_trait_method_bounds() {
        let r = run(
            "trait Marker {}\ntrait Convert { fn convert<T: Marker>(self: Self, value: T) -> T }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn accepts_generic_trait_method_signatures() {
        let r = run("trait Convert<T> { fn convert(self: Self, value: T) -> T }");
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn accepts_trait_implementation_with_matching_inout_parameters() {
        let r = run(
            "trait Mutate { fn update(inout value: Int) -> Int }\nimpl Mutate for Int { fn update(inout value: Int) -> Int { value } }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }
    #[test]
    fn rejects_trait_implementation_missing_required_inout_parameter() {
        let r = run(
            "trait Mutate { fn update(inout value: Int) -> Int }\nimpl Mutate for Int { fn update(value: Int) -> Int { value } }",
        );
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2102"),
            "{:?}",
            r.diagnostics
        );
    }
    #[test]
    fn rejects_unexpected_inout_parameter_in_trait_implementation() {
        let r = run(
            "trait Mutate { fn update(value: Int) -> Int }\nimpl Mutate for Int { fn update(inout value: Int) -> Int { value } }",
        );
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2102"),
            "{:?}",
            r.diagnostics
        );
    }
    #[test]
    fn resolves_generic_implementation_target_and_self_receiver() {
        let r = run(
            "type Box<T> { value: T }\ntrait Marker { fn inspect(self: Self) -> Int }\nimpl<T> Marker for Box<T> { fn inspect(self: Box<T>) -> Int { 1 } }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }
    #[test]
    fn rejects_generic_implementation_with_wrong_self_target() {
        let r = run(
            "type Box<T> { value: T }\ntrait Marker { fn inspect(self: Self) -> Int }\nimpl<T> Marker for Box<T> { fn inspect(self: T) -> Int { 1 } }",
        );
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2102"),
            "{:?}",
            r.diagnostics
        );
    }
    #[test]
    fn allows_omitting_record_fields_with_default_values() {
        let r = run("type Point { x: Int = 0, y: Int }\nfn make() -> Point { Point(y: 4) }");
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }
    #[test]
    fn still_requires_record_fields_without_defaults() {
        let r = run("type Point { x: Int = 0, y: Int }\nfn make() -> Point { Point(x: 2) }");
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2093"),
            "{:?}",
            r.diagnostics
        );
    }
    #[test]
    fn rejects_missing_generic_arguments_on_record_types() {
        let r = run("type Box<T> { value: T }\nfn get(value: Box) -> Int { 1 }");
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2076"),
            "{:?}",
            r.diagnostics
        );
    }
    #[test]
    fn rejects_extra_generic_arguments_on_record_types() {
        let r = run("type Box<T> { value: T }\nfn get(value: Box<Int, Str>) -> Int { 1 }");
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2076"),
            "{:?}",
            r.diagnostics
        );
    }
    #[test]
    fn rejects_generic_arguments_on_non_generic_records() {
        let r = run("type Point { x: Int }\nfn get(value: Point<Int>) -> Int { 1 }");
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2076"),
            "{:?}",
            r.diagnostics
        );
    }
    #[test]
    fn rejects_missing_generic_arguments_on_enum_types() {
        let r = run("enum Maybe<T> { Some(T), None }\nfn get(value: Maybe) -> Int { 1 }");
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2076"),
            "{:?}",
            r.diagnostics
        );
    }
    #[test]
    fn rejects_extra_generic_arguments_on_enum_types() {
        let r = run("enum Event { Ready }\nfn get(value: Event<Int>) -> Int { 1 }");
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2076"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn accepts_trait_implementation_with_matching_methods() {
        let r = run(
            "type Point { x: Int }\ntrait Display { fn display(self: Self) -> Str }\nimpl Display for Point { fn display(self: Self) -> Str { \"point\" } }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }
    #[test]
    fn rejects_trait_implementation_missing_required_method() {
        let r = run(
            "type Point { x: Int }\ntrait Display { fn display(self: Self) -> Str }\nimpl Display for Point { }",
        );
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2101"),
            "{:?}",
            r.diagnostics
        );
    }
    #[test]
    fn rejects_trait_implementation_with_wrong_signature() {
        let r = run(
            "type Point { x: Int }\ntrait Display { fn display(self: Self) -> Str }\nimpl Display for Point { fn display(self: Self) -> Int { 1 } }",
        );
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2102"),
            "{:?}",
            r.diagnostics
        );
    }
    #[test]
    fn rejects_implementation_of_unknown_trait() {
        let r = run("type Point { x: Int }\nimpl Missing for Point { }");
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2100"),
            "{:?}",
            r.diagnostics
        );
    }
    #[test]
    fn rejects_duplicate_trait_implementation_methods() {
        let r = run(
            "type Point { x: Int }\ntrait Display { fn display(self: Self) -> Str }\nimpl Display for Point { fn display(self: Self) -> Str { \"a\" } fn display(self: Self) -> Str { \"b\" } }",
        );
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2103"),
            "{:?}",
            r.diagnostics
        );
    }
    #[test]
    fn accepts_generic_trait_arguments_and_substitutes_method_types() {
        let r = run(
            "type Point { x: Int }\ntrait Convert<T> { fn convert(self: Self, value: T) -> T }\nimpl Convert<Int> for Point { fn convert(self: Self, value: Int) -> Int { value } }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn allows_distinct_generic_trait_instantiations_for_same_target() {
        let r = run(
            "type Point { x: Int }\ntrait Convert<T> { fn convert(self: Self, value: T) -> T }\nimpl Convert<Int> for Point { fn convert(self: Self, value: Int) -> Int { value } }\nimpl Convert<Str> for Point { fn convert(self: Self, value: Str) -> Str { value } }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn rejects_duplicate_parameterized_trait_implementation() {
        let r = run(
            "type Point { x: Int }\ntrait Convert<T> { fn convert(self: Self, value: T) -> T }\nimpl Convert<Int> for Point { fn convert(self: Self, value: Int) -> Int { value } }\nimpl Convert<Int> for Point { fn convert(self: Self, value: Int) -> Int { value } }",
        );
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2105"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn generic_trait_bound_without_arguments_does_not_match_parameterized_impl() {
        let r = run(
            "type Point { x: Int }\ntrait Convert<T> { fn convert(self: Self, value: T) -> T }\nimpl Convert<Int> for Point { fn convert(self: Self, value: Int) -> Int { value } }\nfn require<T: Convert>(value: T) {}\nfn main(value: Point) { require(value) }",
        );
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2074"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn rejects_generic_trait_implementation_with_wrong_substituted_signature() {
        let r = run(
            "type Point { x: Int }\ntrait Convert<T> { fn convert(self: Self, value: T) -> T }\nimpl Convert<Int> for Point { fn convert(self: Self, value: Str) -> Str { \"wrong\" } }",
        );
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2102"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn rejects_wrong_generic_trait_argument_arity() {
        let r = run(
            "type Point { x: Int }\ntrait Convert<T> { fn convert(self: Self, value: T) -> T }\nimpl Convert for Point { }",
        );
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2112"),
            "{:?}",
            r.diagnostics
        );
    }
    #[test]
    fn wrong_arity_trait_implementation_does_not_prove_generic_bound() {
        let r = run(
            "type Point { x: Int }\ntrait Convert<T> { fn convert(self: Self, value: T) -> T }\nimpl Convert for Point { }\nfn require<T: Convert>(value: T) {}\nfn main(value: Point) { require(value) }",
        );
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2112"),
            "{:?}",
            r.diagnostics
        );
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2074"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn accepts_generic_trait_arguments_forwarded_from_impl_parameters() {
        let r = run(
            "type Box<T> { value: T }\ntrait Convert<T> { fn convert(self: Self, value: T) -> T }\nimpl<T> Convert<T> for Box<T> { fn convert(self: Self, value: T) -> T { value } }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }
    #[test]
    fn accepts_exhaustive_optional_match() {
        let r = run("fn value(x: Int | none) -> Int { match x { none => 0, Some(v) => v } }");
        assert!(
            !r.diagnostics.iter().any(|d| d.code == "E2080"),
            "{:?}",
            r.diagnostics
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn rejects_non_exhaustive_optional_match() {
        let r = run("fn value(x: Int | none) -> Int { match x { none => 0 } }");
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2080"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn checks_nested_enum_payload_exhaustiveness() {
        let r = run(
            "enum Flag { On(Bool), Off }\nfn value(x: Flag) -> Int { match x { On(true) => 1, On(false) => 2, Off => 0 } }",
        );
        assert!(
            !r.diagnostics.iter().any(|d| d.code == "E2080"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn recursive_enum_payload_with_irrefutable_nested_pattern_terminates() {
        let r = run(
            "enum Chain { Link(Int, Chain), End }\nfn head(x: Chain) -> Int { match x { Link(value, _) => value, End => 0 } }",
        );
        assert!(
            !r.diagnostics.iter().any(|d| d.code == "E2080"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn rejects_incomplete_nested_enum_payload_exhaustiveness() {
        let r = run(
            "enum Flag { On(Bool), Off }\nfn value(x: Flag) -> Int { match x { On(true) => 1, Off => 0 } }",
        );
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2080"),
            "{:?}",
            r.diagnostics
        );
    }
    #[test]
    fn tuple_match_requires_all_combinations_not_just_all_columns() {
        let r = run(
            "fn value(x: (Bool, Bool)) -> Int { match x { (true, true) => 1, (false, false) => 0 } }",
        );
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2080"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn tuple_match_accepts_complete_cartesian_coverage() {
        let r = run(
            "fn value(x: (Bool, Bool)) -> Int { match x { (true, true) => 1, (true, false) => 2, (false, true) => 3, (false, false) => 0 } }",
        );
        assert!(
            !r.diagnostics.iter().any(|d| d.code == "E2080"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn optional_payload_match_checks_nested_boolean_coverage() {
        let r = run("fn value(x: Bool | none) -> Int { match x { none => 0, Some(true) => 1 } }");
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2080"),
            "{:?}",
            r.diagnostics
        );
    }
    #[test]
    fn generic_enum_payload_exhaustiveness_uses_concrete_type_arguments() {
        let r = run(
            "enum Choice<T> { Value(T), Empty }\nfn value(x: Choice<Bool>) -> Int { match x { Value(true) => 1, Value(false) => 2, Empty => 0 } }",
        );
        assert!(
            !r.diagnostics.iter().any(|d| d.code == "E2080"),
            "{:?}",
            r.diagnostics
        );
    }
    #[test]
    fn tuple_matrix_combines_wildcard_rows_with_specific_constructors() {
        let r = run(
            "fn value(x: (Bool, Bool)) -> Int { match x { (true, true) => 1, (_, false) => 2, (false, true) => 3 } }",
        );
        assert!(
            !r.diagnostics.iter().any(|d| d.code == "E2080"),
            "{:?}",
            r.diagnostics
        );
    }
    #[test]
    fn rejects_fallible_propagation_with_incompatible_inner_return_type() {
        let r = run("fn convert(value: Str!) -> Int! { value? }");
        assert!(r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn rejects_optional_propagation_with_incompatible_inner_return_type() {
        let r = run("fn convert(value: Str | none) -> Int | none { value? }");
        assert!(r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn allows_fallible_propagation_inside_value_branch_of_conditional() {
        let r =
            run("fn convert(flag: Bool, value: Int!) -> Int! { if flag { value? } else { 0 } }");
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn rejects_propagation_in_contextually_typed_lambda() {
        let r = run(
            "fn consume(callback: fn() -> Int!) {}\nfn outer(value: Int!) { consume(() => value?) }",
        );
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2061"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn allows_optional_propagation_inside_value_branch_of_conditional() {
        let r = run(
            "fn convert(flag: Bool, value: Int | none) -> Int | none { if flag { value? } else { 0 } }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn rejects_incompatible_propagation_payload_in_conditional_branch() {
        let r =
            run("fn convert(flag: Bool, value: Str!) -> Int! { if flag { value? } else { 0 } }");
        assert!(r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn rejects_unknown_generic_trait_bound_even_when_function_is_not_called() {
        let r = run("fn inspect<T: Missing>(value: T) -> Int { 1 }");
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2073"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn rejects_duplicate_generic_trait_bounds() {
        let r = run("trait Marker { }\nfn inspect<T: Marker + Marker>(value: T) -> Int { 1 }");
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2077"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn parameterized_generic_trait_bound_accepts_matching_implementation() {
        let r = run(
            "type Point { x: Int }\ntrait Convert<T> { fn convert(self: Self, value: T) -> T }\nimpl Convert<Int> for Point { fn convert(self: Self, value: Int) -> Int { value } }\nfn require<T: Convert<Int>>(value: T) {}\nfn main(value: Point) { require(value) }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn parameterized_generic_trait_bound_rejects_wrong_implementation_argument() {
        let r = run(
            "type Point { x: Int }\ntrait Convert<T> { fn convert(self: Self, value: T) -> T }\nimpl Convert<Str> for Point { fn convert(self: Self, value: Str) -> Str { value } }\nfn require<T: Convert<Int>>(value: T) {}\nfn main(value: Point) { require(value) }",
        );
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2074"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn resolves_forward_referenced_generic_names_in_trait_bounds() {
        let r = run(
            "trait Convert<U> {}\nfn inner<T: Convert<U>, U>(value: T, tag: U) {}\nfn outer<T: Convert<U>, U>(value: T, tag: U) { inner(value, tag) }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn reuses_generic_parameter_names_in_independent_functions() {
        let r = run("fn first<T>(value: T) {}\nfn second<T>(value: T) {}");
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn validates_forward_referenced_bounds_on_records_and_enums() {
        let r = run(
            "type Box<T: Convert<U>, U> { value: T }\nenum Maybe<T: Convert<U>, U> { Some(T), None }\ntrait Convert<U> {}",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn substitutes_renamed_generic_parameters_in_forward_referenced_bounds() {
        let r = run(
            "trait Convert<U> {}\nfn inner<A: Convert<B>, B>(value: A, tag: B) {}\nfn outer<X: Convert<Y>, Y>(value: X, tag: Y) { inner(value, tag) }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn rejects_mismatched_parameterized_bound_forwarding() {
        let r = run(
            "trait Convert<U> {}\nfn inner<A: Convert<Int>>(value: A) {}\nfn outer<X: Convert<Str>>(value: X) { inner(value) }",
        );
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2074"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn rejects_unknown_forward_referenced_generic_bound_type() {
        let r = run("trait Convert<U> {}\nfn require<T: Convert<Missing>, U>(value: T, tag: U) {}");
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2070"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn forwards_parameterized_trait_bound_to_nested_generic_call() {
        let r = run(
            "type Point { x: Int }\ntrait Convert<T> { fn convert(self: Self, value: T) -> T }\nfn inner<U: Convert<Int>>(value: U) {}\nfn outer<T: Convert<Int>>(value: T) { inner(value) }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn validates_generic_bounds_on_nominal_declarations_after_trait_indexing() {
        let r = run(
            "type Box<T: Marker> { value: T }\nenum Maybe<T: Missing> { Some(T), None }\ntrait Marker { }",
        );
        assert_eq!(
            r.diagnostics.iter().filter(|d| d.code == "E2073").count(),
            1,
            "{:?}",
            r.diagnostics
        );
        assert!(
            !r.diagnostics
                .iter()
                .any(|d| d.code == "E2073" && d.message.contains("Marker")),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn validates_generic_bounds_on_implementation_parameters() {
        let r = run(
            "type Box<T> { value: T }\ntrait Marker { }\nimpl<T: Missing> Marker for Box<T> { }",
        );
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2073"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn rejects_unknown_type_in_parameterized_trait_bound() {
        let r = run("trait Convert<U> {}\nfn require<T: Convert<Missing>>(value: T) {}");
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2070"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn rejects_wrong_arity_in_parameterized_trait_bound() {
        let r = run("trait Convert<T> {}\nfn require<T: Convert>(value: T) {}");
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2078"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn forwards_impl_bounds_with_later_generic_arguments_into_method_bodies() {
        let r = run(
            "type Box<T> { value: T }\ntrait Convert<U> {}\ntrait Read<U> { fn read(self: Self, tag: U) -> Int }\nfn helper<T: Convert<U>, U>(value: T, tag: U) -> Int { 1 }\nimpl<T: Convert<U>, U> Read<U> for Box<T> { fn read(self: Box<T>, tag: U) -> Int { helper(self.value, tag) } }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn forwards_parameterized_implementation_bounds_into_method_bodies() {
        let r = run(
            "type Box<T> { value: T }\ntrait Convert<U> {}\ntrait Read { fn read(self: Self) -> Int }\nfn helper<T: Convert<Int>>(value: T) -> Int { 1 }\nimpl<T: Convert<Int>> Read for Box<T> { fn read(self: Box<T>) -> Int { helper(self.value) } }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn forwards_implementation_generic_bounds_into_method_bodies() {
        let r = run(
            "type Box<T> { value: T }\ntrait Marker { }\ntrait Read { fn read(self: Self) -> Int }\nfn helper<T: Marker>(value: T) -> Int { 1 }\nimpl<T: Marker> Read for Box<T> { fn read(self: Box<T>) -> Int { helper(self.value) } }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn does_not_invent_implementation_bounds_inside_method_bodies() {
        let r = run(
            "type Box<T> { value: T }\ntrait Marker { }\ntrait Read { fn read(self: Self) -> Int }\nfn helper<T: Marker>(value: T) -> Int { 1 }\nimpl<T> Read for Box<T> { fn read(self: Box<T>) -> Int { helper(self.value) } }",
        );
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2074"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn implementation_bounds_are_visible_inside_nested_closures() {
        let r = run(
            "type Box<T> { value: T }\ntrait Marker { }\ntrait Read { fn read(self: Self) -> Int }\nfn helper<T: Marker>(value: T) -> Int { 1 }\nimpl<T: Marker> Read for Box<T> { fn read(self: Box<T>) -> Int { let invoke = () => helper(self.value)\n invoke() } }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn nested_closures_do_not_gain_undeclared_implementation_bounds() {
        let r = run(
            "type Box<T> { value: T }\ntrait Marker { }\ntrait Read { fn read(self: Self) -> Int }\nfn helper<T: Marker>(value: T) -> Int { 1 }\nimpl<T> Read for Box<T> { fn read(self: Box<T>) -> Int { let invoke = () => helper(self.value)\n invoke() } }",
        );
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2074"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn generic_function_values_infer_arguments_and_results() {
        let r = run(
            "fn identity<T>(value: T) -> T { value }\nfn main() -> Int { let copy = identity\n copy(42) }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn generic_function_values_enforce_trait_bounds() {
        let r = run(
            "trait Marker {}\ntype Point { x: Int }\nimpl Marker for Point {}\nfn accept<T: Marker>(value: T) -> T { value }\nfn main(value: Point) -> Point { let apply = accept\n apply(value) }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn parameterized_trait_bounds_survive_generic_function_value_aliases() {
        let r = run(
            "trait Convert<U> {}\ntype Point { x: Int }\nimpl Convert<Int> for Point {}\nfn accept<T: Convert<Int>>(value: T) -> T { value }\nfn main(value: Point) -> Point { let apply = accept\n apply(value) }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn parameterized_trait_bounds_survive_generic_callback_parameters() {
        let r = run(
            "trait Convert<U> {}\ntype Point { x: Int }\nimpl Convert<Int> for Point {}\nfn accept<U: Convert<Int>>(value: U) -> U { value }\nfn apply<T: Convert<Int>>(callback: fn(T) -> T, value: T) -> T { callback(value) }\nfn main(value: Point) -> Point { apply(accept, value) }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn parameterized_generic_function_value_rejects_wrong_trait_argument() {
        let r = run(
            "trait Convert<U> {}\ntype Point { x: Int }\nimpl Convert<Str> for Point {}\nfn accept<T: Convert<Int>>(value: T) -> T { value }\nfn main(value: Point) -> Point { let apply = accept\n apply(value) }",
        );
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2074"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn generic_function_values_reject_unproven_trait_bounds() {
        let r = run(
            "trait Marker {}\ntype Point { x: Int }\nfn accept<T: Marker>(value: T) -> T { value }\nfn main(value: Point) -> Point { let apply = accept\n apply(value) }",
        );
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2074"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn generic_function_values_forward_enclosing_trait_bounds() {
        let r = run(
            "trait Marker {}\nfn accept<T: Marker>(value: T) -> T { value }\nfn forward<T: Marker>(value: T) -> T { let apply = accept\n apply(value) }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn private_generic_function_value_call_infers_capability() {
        let r = run(
            "pub fn read_data<T>(value: T) -> Str uses files.read { \"x\" }\nfn main() -> Str { let read = read_data\n read(1) }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
        assert!(matches!(
            r.function_types.get("main"),
            Some(Type::Function { uses, .. }) if uses.contains("files.read")
        ));
    }
    #[test]
    fn generic_function_values_accept_granted_capabilities() {
        let r = run(
            "fn read_data<T>(value: T) -> Str uses files.read { \"x\" }\nfn main() -> Str uses files.read { let read = read_data\n read(1) }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn generic_function_values_can_fill_generic_callback_parameters() {
        let r = run(
            "trait Marker {}\ntype Point { x: Int }\nimpl Marker for Point {}\nfn accept<U: Marker>(value: U) -> U { value }\nfn apply<T: Marker>(callback: fn(T) -> T, value: T) -> T { callback(value) }\nfn main(value: Point) -> Point { apply(accept, value) }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn generic_callback_parameters_reject_unproven_function_bounds() {
        let r = run(
            "trait Marker {}\ntype Point { x: Int }\nfn accept<U: Marker>(value: U) -> U { value }\nfn apply<T: Marker>(callback: fn(T) -> T, value: T) -> T { callback(value) }\nfn main(value: Point) -> Point { apply(accept, value) }",
        );
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2074"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn generic_callback_parameters_forward_enclosing_bounds() {
        let r = run(
            "trait Marker {}\nfn accept<U: Marker>(value: U) -> U { value }\nfn apply<T: Marker>(callback: fn(T) -> T, value: T) -> T { callback(value) }\nfn forward<T: Marker>(value: T) -> T { apply(accept, value) }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn accepts_object_safe_trait_objects_with_a_self_receiver() {
        let r = run(
            "trait Display { fn show(self: Self) -> Str }\nfn render(value: dyn Display) -> Str { \"ok\" }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn resolves_object_safe_trait_method_calls() {
        let r = run(
            "trait Display { fn show(self: Self) -> Str }\nfn render(value: dyn Display) -> Str { value.show() }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn enforces_inout_modes_on_trait_object_method_calls() {
        let r = run(
            "trait Updater { fn update(self: Self, inout value: Int) -> Int }\nfn apply(value: dyn Updater) -> Int { var number = 1\nvalue.update(inout number) }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn supports_trait_object_method_value_aliases() {
        let r = run(
            "trait Display { fn show(self: Self) -> Str }\nfn render(value: dyn Display) -> Str { let show = value.show\nshow() }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn preserves_inout_modes_through_trait_object_method_aliases() {
        let r = run(
            "trait Updater { fn update(self: Self, inout value: Int) -> Int }\nfn apply(value: dyn Updater) -> Int { let update = value.update\nvar number = 1\nupdate(inout number) }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn rejects_unknown_trait_object_method() {
        let r = run(
            "trait Display { fn show(self: Self) -> Str }\nfn render(value: dyn Display) -> Str { value.missing() }",
        );
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2093"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn resolves_trait_objects_when_the_trait_is_declared_later() {
        let r = run(
            "fn render(value: dyn Display) -> Str { \"ok\" }\ntrait Display { fn show(self: Self) -> Str }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn rejects_traits_with_generic_methods_as_trait_objects() {
        let r = run(
            "trait Converter { fn convert<T>(self: Self, value: T) -> T }\nfn use_converter(value: dyn Converter) {}",
        );
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2120"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn rejects_generic_traits_as_trait_objects() {
        let r = run("trait Convert<T> {}\nfn convert(value: dyn Convert) -> Int { 1 }");
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2120"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn rejects_trait_objects_with_self_returning_methods() {
        let r = run(
            "trait Cloneable { fn clone(self: Self) -> Self }\nfn clone_value(value: dyn Cloneable) -> Int { 1 }",
        );
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2120"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn rejects_trait_objects_with_non_receiver_self_parameters() {
        let r = run(
            "trait Compare { fn compare(self: Self, other: Self) -> Bool }\nfn compare_values(value: dyn Compare) -> Bool { true }",
        );
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2120"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn rejects_records_used_as_trait_objects() {
        let r = run("type Point { x: Int }\nfn render(value: dyn Point) -> Int { 1 }");
        assert!(
            r.diagnostics.iter().any(|d| d.code == "E2071"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn catches_fallible_value_with_matching_handler_type() {
        let r = run("fn parse(value: Int!) -> Int { value catch err { 0 } }");
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn catch_binds_a_typed_error_value() {
        let r = run(
            "fn parse(value: Int!) -> Int { value catch err { let message: Error = err\n 0 } }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn rejects_catch_on_non_fallible_value() {
        let r = run("fn parse(value: Int) -> Int { value catch err { 0 } }");
        assert!(
            r.diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "E2064"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn rejects_catch_handler_with_incompatible_result_type() {
        let r = run("fn parse(value: Int!) -> Int { value catch err { \"zero\" } }");
        assert!(r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn optional_type_accepts_none_literal() {
        let r = run("fn maybe() -> Int | none { let value: Int | none = none\n value }");
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn catch_accepts_optional_success_payload_inside_fallible_wrapper() {
        let r = run("fn convert(value: Int | none!) -> Int | none { value catch err { none } }");
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn catch_error_binding_does_not_escape_handler_scope() {
        let r = run("fn convert(value: Int!) -> Int { let result = value catch err { 0 }\n err }");
        assert!(
            r.diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "E2003"),
            "{:?}",
            r.diagnostics
        );
    }

    #[test]
    fn catch_handler_can_fail_to_enclosing_fallible_function() {
        let r = run("fn convert(value: Int!) -> Int! { value catch err { fail err } }");
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn catch_handler_can_return_from_enclosing_function() {
        let r = run("fn convert(value: Int!) -> Int! { value catch err { return 0 } }");
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    #[test]
    fn contextual_catch_infers_generic_fallible_call_result() {
        let r = run(
            "fn identity<T>(value: T) -> T! { value }\nfn parse() -> Int { identity(42) catch err { 0 } }",
        );
        assert!(!r.has_errors(), "{:?}", r.diagnostics);
    }

    fn project_module(source: &str) -> Module {
        let parsed = parse(source);
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        parsed.module
    }

    #[test]
    fn project_resolves_public_imported_function_calls() {
        let mut modules = BTreeMap::new();
        modules.insert(
            "math".into(),
            project_module("pub fn add(a: Int, b: Int) -> Int { a + b }"),
        );
        modules.insert(
            "app".into(),
            project_module("use math as m\npub fn main() -> Int { m.add(1, 2) }"),
        );
        let result = check_project(&modules);
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
        assert!(
            !result.modules["app"].has_errors(),
            "{:?}",
            result.modules["app"].diagnostics
        );
    }

    #[test]
    fn project_checks_imported_function_argument_types() {
        let mut modules = BTreeMap::new();
        modules.insert(
            "math".into(),
            project_module("pub fn add(a: Int, b: Int) -> Int { a + b }"),
        );
        modules.insert(
            "app".into(),
            project_module("use math as m\nfn main() -> Int { m.add(1, \"wrong\") }"),
        );
        let result = check_project(&modules);
        assert!(
            result.modules["app"]
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "E2011"),
            "{:?}",
            result.modules["app"].diagnostics
        );
    }

    #[test]
    fn project_rejects_access_to_private_imported_function() {
        let mut modules = BTreeMap::new();
        modules.insert("math".into(), project_module("fn hidden() -> Int { 1 }"));
        modules.insert(
            "app".into(),
            project_module("use math as m\nfn main() -> Int { m.hidden() }"),
        );
        let result = check_project(&modules);
        assert!(
            result.modules["app"]
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "E2142"),
            "{:?}",
            result.modules["app"].diagnostics
        );
    }

    #[test]
    fn project_reports_missing_imported_module() {
        let mut modules = BTreeMap::new();
        modules.insert(
            "app".into(),
            project_module("use missing.module as m\nfn main() {}"),
        );
        let result = check_project(&modules);
        assert!(
            result
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "E2140"),
            "{:?}",
            result.diagnostics
        );
    }

    #[test]
    fn project_reports_circular_module_imports() {
        let mut modules = BTreeMap::new();
        modules.insert(
            "alpha".into(),
            project_module("use beta\npub fn alpha() {}"),
        );
        modules.insert("beta".into(), project_module("use alpha\npub fn beta() {}"));
        let result = check_project(&modules);
        assert!(
            result
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "E2143"),
            "{:?}",
            result.diagnostics
        );
    }

    #[test]
    fn project_rejects_duplicate_module_aliases() {
        let mut modules = BTreeMap::new();
        modules.insert(
            "math".into(),
            project_module("pub fn add(a: Int, b: Int) -> Int { a + b }"),
        );
        modules.insert(
            "text".into(),
            project_module("pub fn join(a: Str, b: Str) -> Str { a + b }"),
        );
        modules.insert(
            "app".into(),
            project_module("use math as shared\nuse text as shared\nfn main() {}"),
        );
        let result = check_project(&modules);
        assert!(
            result
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "E2141"),
            "{:?}",
            result.diagnostics
        );
    }

    #[test]
    fn project_checks_imported_function_capability_effects() {
        let mut modules = BTreeMap::new();
        modules.insert(
            "net".into(),
            project_module("pub fn fetch() -> Int uses network { 1 }"),
        );
        modules.insert(
            "app".into(),
            project_module("use net\npub fn main() -> Int { net.fetch() }"),
        );
        let result = check_project(&modules);
        assert!(
            result.modules["app"]
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "E2051"),
            "{:?}",
            result.modules["app"].diagnostics
        );

        modules.insert(
            "app".into(),
            project_module("use net\npub fn main() -> Int uses network { net.fetch() }"),
        );
        let result = check_project(&modules);
        assert!(
            !result.modules["app"].has_errors(),
            "{:?}",
            result.modules["app"].diagnostics
        );
    }

    #[test]
    fn project_resolves_public_imported_record_types_and_fields() {
        let mut modules = BTreeMap::new();
        modules.insert(
            "models".into(),
            project_module("pub type Point { x: Int }\npub fn make() -> Point { Point(x: 1) }"),
        );
        modules.insert(
            "app".into(),
            project_module("use models as m\npub fn read() -> Int { let point: m.Point = m.Point(x: 1)\n point.x }"),
        );
        let result = check_project(&modules);
        assert!(
            !result.modules["app"].has_errors(),
            "{:?}",
            result.modules["app"].diagnostics
        );
    }

    #[test]
    fn project_resolves_public_imported_generic_record_types() {
        let mut modules = BTreeMap::new();
        modules.insert(
            "models".into(),
            project_module(
                "pub type Box<T> { value: T }\npub fn make() -> Box<Int> { Box(value: 42) }",
            ),
        );
        modules.insert(
            "app".into(),
            project_module("use models as m\npub fn read() -> Int { let value: m.Box<Int> = m.Box(value: 42)\n value.value }"),
        );
        let result = check_project(&modules);
        assert!(
            !result.modules["app"].has_errors(),
            "{:?}",
            result.modules["app"].diagnostics
        );
    }

    #[test]
    fn project_resolves_public_imported_generic_enum_payloads_and_exhaustiveness() {
        let mut modules = BTreeMap::new();
        modules.insert(
            "models".into(),
            project_module(
                "pub enum Maybe<T> { Some(T), None }\npub fn get() -> Maybe<Int> { Maybe.Some(7) }",
            ),
        );
        modules.insert(
            "app".into(),
            project_module(
                "use models as m\npub fn read() -> Int { let value: m.Maybe<Int> = m.Maybe.Some(8)\n match value { Some(item) => item, None => 0 } }",
            ),
        );
        let result = check_project(&modules);
        assert!(
            !result.modules["app"].has_errors(),
            "{:?}",
            result.modules["app"].diagnostics
        );
    }

    #[test]
    fn project_resolves_public_imported_inherent_methods() {
        let mut modules = BTreeMap::new();
        modules.insert(
            "models".into(),
            project_module(
                "pub type Point { x: Int }\npub impl Point { fn doubled(self: Self) -> Int { self.x * 2 } fn origin() -> Point { Point(x: 0) } }",
            ),
        );
        modules.insert(
            "app".into(),
            project_module(
                "use models as m\npub fn read() -> Int { let point: m.Point = m.Point(x: 4)\n point.doubled() + m.Point.origin().x }",
            ),
        );
        let result = check_project(&modules);
        assert!(
            !result.modules["app"].has_errors(),
            "{:?}",
            result.modules["app"].diagnostics
        );
    }

    #[test]
    fn project_resolves_public_imported_trait_methods_and_generic_bounds() {
        let mut modules = BTreeMap::new();
        modules.insert(
            "models".into(),
            project_module(
                "pub type Point { x: Int }\npub trait Value { fn value(self: Self) -> Int }\npub impl Value for Point { fn value(self: Self) -> Int { self.x } }\npub fn make() -> Point { Point(x: 3) }",
            ),
        );
        modules.insert(
            "app".into(),
            project_module(
                "use models as m\npub fn read<T: m.Value>(item: T) -> Int { item.value() }\npub fn read_object(item: dyn m.Value) -> Int { item.value() }\npub fn main() -> Int { read(m.make()) }",
            ),
        );
        let result = check_project(&modules);
        assert!(
            !result.modules["app"].has_errors(),
            "{:?}",
            result.modules["app"].diagnostics
        );
    }

    #[test]
    fn project_resolves_public_reexported_modules_with_types_methods_and_functions() {
        let mut modules = BTreeMap::new();
        modules.insert(
            "models".into(),
            project_module(
                "pub type Point { x: Int }\npub impl Point { fn doubled(self: Self) -> Int { self.x * 2 } }\npub fn make() -> Point { Point(x: 5) }",
            ),
        );
        modules.insert("facade".into(), project_module("pub use models as models"));
        modules.insert("facade2".into(), project_module("pub use facade as api"));
        modules.insert(
            "app".into(),
            project_module(
                "use facade2 as f\npub fn read() -> Int { let point: f.api.models.Point = f.api.models.Point(x: 7)\n point.doubled() + f.api.models.make().x }",
            ),
        );
        let result = check_project(&modules);
        assert!(
            !result.modules["app"].has_errors(),
            "{:?}",
            result.modules["app"].diagnostics
        );
    }

    #[test]
    fn project_does_not_expose_private_imported_record_fields() {
        let mut modules = BTreeMap::new();
        modules.insert(
            "models".into(),
            project_module("type Hidden { x: Int }\npub fn make() -> Hidden { Hidden(x: 1) }"),
        );
        modules.insert(
            "app".into(),
            project_module("use models as m\nfn read() -> Int { m.make().x }"),
        );
        let result = check_project(&modules);
        assert!(
            result.modules["app"].has_errors(),
            "{:?}",
            result.modules["app"].diagnostics
        );
    }

    #[test]
    fn project_resolves_imported_generic_functions_and_values() {
        let mut modules = BTreeMap::new();
        modules.insert(
            "util".into(),
            project_module("pub fn identity<T>(value: T) -> T { value }"),
        );
        modules.insert(
            "app".into(),
            project_module(
                "use util as u\npub fn main() -> Int { let identity = u.identity\n identity(42) }",
            ),
        );
        let result = check_project(&modules);
        assert!(
            !result.modules["app"].has_errors(),
            "{:?}",
            result.modules["app"].diagnostics
        );
    }

    #[test]
    fn project_imported_external_functions_keep_native_and_unsafe_requirements() {
        let mut modules = BTreeMap::new();
        modules.insert(
            "ffi".into(),
            project_module("pub extern \"C\" { fn raw() -> Int }"),
        );
        modules.insert(
            "app".into(),
            project_module("use ffi as f\npub fn main() -> Int uses native { unsafe { f.raw() } }"),
        );
        let result = check_project(&modules);
        assert!(
            !result.modules["app"].has_errors(),
            "{:?}",
            result.modules["app"].diagnostics
        );

        modules.insert(
            "app".into(),
            project_module("use ffi as f\npub fn main() -> Int uses native { f.raw() }"),
        );
        let result = check_project(&modules);
        assert!(
            result.modules["app"]
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "E2052"),
            "{:?}",
            result.modules["app"].diagnostics
        );
    }

    #[test]
    fn project_resolves_dotted_module_paths_with_default_alias() {
        let mut modules = BTreeMap::new();
        modules.insert(
            "std.math".into(),
            project_module("pub fn square(value: Int) -> Int { value * value }"),
        );
        modules.insert(
            "app".into(),
            project_module("use std.math\nfn main() -> Int { math.square(4) }"),
        );
        let result = check_project(&modules);
        assert!(
            !result.modules["app"].has_errors(),
            "{:?}",
            result.modules["app"].diagnostics
        );
    }

    #[test]
    fn project_effects_from_imported_public_functions_flow_into_private_helpers() {
        let mut modules = BTreeMap::new();
        modules.insert(
            "network".into(),
            project_module("pub fn fetch() -> Int uses net { 1 }"),
        );
        modules.insert(
            "app".into(),
            project_module(
                "use network\nfn helper() -> Int { network.fetch() }\npub fn main() -> Int uses net { helper() }",
            ),
        );
        let result = check_project(&modules);
        assert!(
            !result.modules["app"].has_errors(),
            "{:?}",
            result.modules["app"].diagnostics
        );
        assert!(matches!(
            result.modules["app"].function_types.get("helper"),
            Some(Type::Function { uses, .. }) if uses.contains("net")
        ));
    }

    #[test]
    fn project_effects_from_imported_public_functions_are_required_by_public_callers() {
        let mut modules = BTreeMap::new();
        modules.insert(
            "network".into(),
            project_module("pub fn fetch() -> Int uses net { 1 }"),
        );
        modules.insert(
            "app".into(),
            project_module(
                "use network\nfn helper() -> Int { network.fetch() }\npub fn main() -> Int { helper() }",
            ),
        );
        let result = check_project(&modules);
        assert!(
            result.modules["app"]
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "E2051" || diagnostic.code == "E2050"),
            "{:?}",
            result.modules["app"].diagnostics
        );
    }

    #[test]
    fn semantic_checker_survives_deterministic_generated_program_corpus() {
        for i in 0..500 {
            let source = match i % 5 {
                0 => format!(
                    "type Box{i}<T> {{ value: T }}\nfn inspect{i}(value: Box{i}<Int>) -> Int {{ value.value }}"
                ),
                1 => format!(
                    "enum Maybe{i}<T> {{ Some(T), None }}\nfn inspect{i}(value: Maybe{i}<Int>) -> Int {{ match value {{ Maybe{i}::Some(x) => x, Maybe{i}::None => 0 }} }}"
                ),
                2 => format!(
                    "trait Marker{i} {{}}\ntype Point{i} {{ x: Int }}\nimpl Marker{i} for Point{i} {{}}\nfn accept{i}<T: Marker{i}>(value: T) -> T {{ value }}\nfn main{i}(value: Point{i}) -> Point{i} {{ let apply = accept{i}\n apply(value) }}"
                ),
                3 => format!(
                    "fn identity{i}<T>(value: T) -> T {{ value }}\nfn invoke{i}<T>(callback: fn(T) -> T, value: T) -> T {{ callback(value) }}\nfn main{i}(value: Int) -> Int {{ invoke{i}(identity{i}, value) }}"
                ),
                _ => format!(
                    "fn read{i}<T>(value: T) -> Str uses files.read {{ \"ok\" }}\nfn main{i}() -> Str uses files.read {{ let read = read{i}\n read(1) }}"
                ),
            };
            let parsed = parse(&source);
            let _ = check(&parsed.module);
        }
    }

    #[test]
    fn let_initializer_with_terminating_branches_satisfies_return_flow() {
        let result = run(
            "fn choose(flag: Bool) -> Int { let value = if flag { return 1 } else { return 2 } }",
        );
        assert!(!result.has_errors(), "{:?}", result.diagnostics);
    }

    #[test]
    fn annotated_let_with_terminating_branches_satisfies_return_flow() {
        let result = run(
            "fn choose(flag: Bool) -> Int { let value: Int = if flag { return 1 } else { return 2 } }",
        );
        assert!(!result.has_errors(), "{:?}", result.diagnostics);
    }

    #[test]
    fn assignment_with_terminating_branches_satisfies_return_flow() {
        let result = run(
            "fn choose(flag: Bool) -> Int { var value = 0\n value = if flag { return 1 } else { return 2 } }",
        );
        assert!(!result.has_errors(), "{:?}", result.diagnostics);
    }

    #[test]
    fn let_initializer_with_fallthrough_branch_does_not_satisfy_return_flow() {
        let result =
            run("fn choose(flag: Bool) -> Int { let value = if flag { return 1 } else { 2 } }");
        assert!(
            result
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "E2011"),
            "{:?}",
            result.diagnostics
        );
    }

    #[test]
    fn function_effect_subtyping_is_contravariant_in_callback_parameters() {
        let result = run(
            "fn accepts_net(callback: fn() -> Int uses net) -> Int uses net { callback() }\nfn main() -> Int uses net { let apply: fn(fn() -> Int) -> Int uses net = accepts_net\n apply(() => 1) }",
        );
        assert!(!result.has_errors(), "{:?}", result.diagnostics);
    }

    #[test]
    fn function_effect_subtyping_rejects_narrower_callback_parameter_types() {
        let result = run(
            "fn network() -> Int uses net { 1 }\nfn accepts_safe(callback: fn() -> Int) -> Int uses net { network() + callback() }\nfn main() -> Int uses net { let apply: fn(fn() -> Int uses net) -> Int uses net = accepts_safe\n apply(network) }",
        );
        assert!(
            result
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "E2011"),
            "{:?}",
            result.diagnostics
        );
    }

    #[test]
    fn nested_function_effect_subtyping_accepts_safer_functions_in_lists() {
        let result = run(
            "fn safe() -> Int { 1 }\nfn produce() -> List<fn() -> Int> { [safe] }\nfn consume() -> List<fn() -> Int uses net> { produce() }",
        );
        assert!(!result.has_errors(), "{:?}", result.diagnostics);
    }

    #[test]
    fn nested_function_effect_subtyping_accepts_safer_functions_in_maps() {
        let result = run(
            "fn safe() -> Int { 1 }\nfn produce() -> Map<Str, fn() -> Int> { [\"safe\": safe] }\nfn consume() -> Map<Str, fn() -> Int uses net> { produce() }",
        );
        assert!(!result.has_errors(), "{:?}", result.diagnostics);
    }

    #[test]
    fn nested_function_effect_subtyping_rejects_effectful_functions_in_nested_results() {
        let result = run(
            "fn network() -> Int uses net { 1 }\nfn produce() -> fn() -> fn() -> Int uses net { () => () => network() }\nfn consume() -> fn() -> fn() -> Int { produce() }",
        );
        assert!(
            result
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "E2011"),
            "{:?}",
            result.diagnostics
        );
    }

    #[test]
    fn nested_function_effect_subtyping_does_not_allow_numeric_conversion_in_lists() {
        let result =
            run("fn integers() -> List<Int> { [1] }\nfn floats() -> List<Float> { integers() }");
        assert!(
            result
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "E2011"),
            "{:?}",
            result.diagnostics
        );
    }

    #[test]
    fn nested_function_effect_subtyping_rejects_unsafe_functions_in_lists() {
        let result = run(
            "fn network() -> Int uses net { 1 }\nfn produce() -> List<fn() -> Int uses net> { [network] }\nfn consume() -> List<fn() -> Int> { produce() }",
        );
        assert!(
            result
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "E2011"),
            "{:?}",
            result.diagnostics
        );
    }
}
