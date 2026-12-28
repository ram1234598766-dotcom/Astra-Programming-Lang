//! Typed, source-mapped IR. The first executable slice is intentionally explicit.
use astra_diagnostics::{Diagnostic, Span};
use astra_syntax::{
    BinaryOperator, Expr, Module, Statement, StringKind, TypeKind, TypeSyntax,
    ast::{Block, Item},
};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IrType {
    Unit,
    Int,
    Float,
    Bool,
    Str,
    Error,
    Optional(Box<IrType>),
    Fallible(Box<IrType>),
    Enum(String),
    Record(String),
    List(Box<IrType>),
    Map(Box<IrType>, Box<IrType>),
    Set(Box<IrType>),
    Shared(Box<IrType>),
    Weak(Box<IrType>),
    Tuple(Vec<IrType>),
    Function {
        parameters: Vec<IrType>,
        result: Box<IrType>,
    },
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnumPayloadInfo {
    pub name: Option<String>,
    pub ty: IrType,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EnumVariantInfo {
    pub payload: Vec<EnumPayloadInfo>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordFieldInfo {
    pub name: String,
    pub ty: IrType,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RecordInfo {
    pub fields: Vec<RecordFieldInfo>,
    /// Compile-time defaults in declaration order, aligned with `fields`.
    pub defaults: Vec<Option<TypedExpr>>,
    /// Concrete generic arguments that identify this nominal instantiation.
    pub generic_arguments: Vec<IrType>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TypedExpr {
    pub kind: IrExprKind,
    pub ty: IrType,
    pub span: Span,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IrExprKind {
    Int(i64),
    Float(String),
    Bool(bool),
    Str(String),
    Interpolate(Vec<TypedExpr>),
    OptionalNone,
    OptionalSome(Box<TypedExpr>),
    OptionalIsSome(Box<TypedExpr>),
    OptionalPayload(Box<TypedExpr>),
    FallibleOk(Box<TypedExpr>),
    FallibleErr(Box<TypedExpr>),
    FalliblePropagate(Box<TypedExpr>),
    OptionalPropagate(Box<TypedExpr>),
    Catch {
        value: Box<TypedExpr>,
        value_slot: usize,
        error_slot: usize,
        handler_statements: Vec<IrStatement>,
        handler_value: Box<TypedExpr>,
    },
    EnumValue {
        enum_name: String,
        variant: String,
        payload: Vec<TypedExpr>,
    },
    RecordValue {
        record_name: String,
        fields: Vec<TypedExpr>,
    },
    RecordField {
        value: Box<TypedExpr>,
        index: usize,
    },
    EnumPayload {
        value: Box<TypedExpr>,
        index: usize,
    },
    EnumIs {
        value: Box<TypedExpr>,
        enum_name: String,
        variant: String,
    },
    List(Vec<TypedExpr>),
    Map(Vec<(TypedExpr, TypedExpr)>),
    MapIndex {
        map: Box<TypedExpr>,
        key: Box<TypedExpr>,
    },
    MapEntries(Box<TypedExpr>),
    SetValues(Box<TypedExpr>),
    SetFromList(Box<TypedExpr>),
    SharedNew(Box<TypedExpr>),
    SharedGet(Box<TypedExpr>),
    SharedSet {
        shared: Box<TypedExpr>,
        value: Box<TypedExpr>,
    },
    SharedUpdate {
        shared: Box<TypedExpr>,
        update: Box<TypedExpr>,
    },
    SharedDowngrade(Box<TypedExpr>),
    WeakUpgrade(Box<TypedExpr>),
    SetInsert {
        slot: usize,
        value: Box<TypedExpr>,
    },
    SetContains {
        set: Box<TypedExpr>,
        value: Box<TypedExpr>,
    },
    SetRemove {
        slot: usize,
        value: Box<TypedExpr>,
    },
    Tuple(Vec<TypedExpr>),
    TupleIndex {
        tuple: Box<TypedExpr>,
        index: usize,
    },
    TupleDynamicIndex {
        tuple: Box<TypedExpr>,
        index: Box<TypedExpr>,
    },
    Index {
        base: Box<TypedExpr>,
        index: Box<TypedExpr>,
    },
    Local(usize),
    Neg(Box<TypedExpr>),
    Not(Box<TypedExpr>),
    Binary {
        op: IrBinaryOp,
        left: Box<TypedExpr>,
        right: Box<TypedExpr>,
    },
    Let {
        slot: usize,
        value: Box<TypedExpr>,
        body: Box<TypedExpr>,
    },
    Trap,
    If {
        condition: Box<TypedExpr>,
        then_statements: Vec<IrStatement>,
        then_value: Box<TypedExpr>,
        else_statements: Vec<IrStatement>,
        else_value: Box<TypedExpr>,
    },
    Call {
        function: String,
        arguments: Vec<TypedExpr>,
    },
    Closure {
        function: String,
        captures: Vec<usize>,
    },
    CallValue {
        callee: Box<TypedExpr>,
        arguments: Vec<TypedExpr>,
    },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IrBinaryOp {
    Add,
    Sub,
    Mul,
    Div,
    IntDiv,
    Rem,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IrStatement {
    Let {
        slot: usize,
        value: TypedExpr,
        span: Span,
    },
    Return {
        value: Option<TypedExpr>,
        span: Span,
    },
    Fail {
        value: TypedExpr,
        span: Span,
    },
    Evaluate {
        value: TypedExpr,
        span: Span,
    },
    Assert {
        condition: TypedExpr,
        span: Span,
    },
    Assign {
        slot: usize,
        value: TypedExpr,
        span: Span,
    },
    ListSet {
        slot: usize,
        index: TypedExpr,
        value: TypedExpr,
        span: Span,
    },
    MapSet {
        slot: usize,
        key: TypedExpr,
        value: TypedExpr,
        span: Span,
    },
    RecordSet {
        slot: usize,
        record_name: String,
        index: usize,
        value: TypedExpr,
        span: Span,
    },
    While {
        condition: TypedExpr,
        body: Vec<IrStatement>,
        span: Span,
    },
    ForEach {
        binding_slot: usize,
        list_slot: usize,
        index_slot: usize,
        iterable: TypedExpr,
        body: Vec<IrStatement>,
        span: Span,
    },
    ForRange {
        binding_slot: usize,
        end_slot: usize,
        start: TypedExpr,
        end: TypedExpr,
        inclusive: bool,
        body: Vec<IrStatement>,
        span: Span,
    },
    Break {
        span: Span,
    },
    Continue {
        span: Span,
    },
    If {
        condition: TypedExpr,
        then_body: Vec<IrStatement>,
        else_body: Vec<IrStatement>,
        span: Span,
    },
    Scope {
        body: Vec<IrStatement>,
        span: Span,
    },
    Defer {
        value: TypedExpr,
        span: Span,
    },
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IrFunction {
    /// Stable package-aware identity; `name` remains the local linker key.
    pub canonical_id: Option<String>,
    pub name: String,
    pub parameters: Vec<IrType>,
    pub result: IrType,
    pub local_count: usize,
    pub body: Vec<IrStatement>,
    pub span: Span,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExternalFunction {
    pub abi: String,
    pub library: Option<String>,
    pub symbol: String,
    pub parameters: Vec<IrType>,
    pub result: IrType,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Program {
    pub functions: BTreeMap<String, IrFunction>,
    pub external_functions: BTreeMap<String, ExternalFunction>,
    pub enums: BTreeMap<String, BTreeMap<String, EnumVariantInfo>>,
    pub records: BTreeMap<String, RecordInfo>,
    /// Local nominal type names mapped to canonical package identities.
    pub canonical_nominal_types: BTreeMap<String, String>,
}
#[derive(Clone, Debug, Default)]
pub struct LowerResult {
    pub program: Program,
    pub diagnostics: Vec<Diagnostic>,
}
#[derive(Clone)]
struct Signature {
    parameters: Vec<IrType>,
    result: IrType,
}

/// Lower a module and attach stable canonical identities to selected nominal types.
#[must_use]
pub fn lower_with_canonical_nominal_types(
    module: &Module,
    bindings: &[(String, String)],
) -> LowerResult {
    let mut output = lower(module);
    attach_canonical_nominal_types(&mut output, bindings);
    output
}

/// Lower a module and attach canonical identities to imported functions and nominal types.
#[must_use]
pub fn lower_with_canonical_symbols(
    module: &Module,
    function_bindings: &[(String, String)],
    nominal_type_bindings: &[(String, String)],
) -> LowerResult {
    let mut output = lower_with_canonical_functions(module, function_bindings);
    attach_canonical_nominal_types(&mut output, nominal_type_bindings);
    output
}

fn attach_canonical_nominal_types(output: &mut LowerResult, bindings: &[(String, String)]) {
    let mut canonical_ids = BTreeSet::new();
    for (local_name, canonical_id) in bindings {
        if !canonical_ids.insert(canonical_id.clone()) {
            output.diagnostics.push(Diagnostic::error(
                "E3015",
                format!("duplicate canonical nominal type identity '{canonical_id}'"),
                Span::default(),
            ));
            continue;
        }
        if !output.program.records.contains_key(local_name)
            && !output.program.enums.contains_key(local_name)
        {
            output.diagnostics.push(Diagnostic::error(
                "E3016",
                format!("canonical nominal type binding refers to missing type '{local_name}'"),
                Span::default(),
            ));
            continue;
        }
        output
            .program
            .canonical_nominal_types
            .insert(local_name.clone(), canonical_id.clone());
    }
}
#[must_use]
pub fn lower_with_canonical_functions(
    module: &Module,
    bindings: &[(String, String)],
) -> LowerResult {
    let mut output = lower(module);
    let mut canonical_ids = BTreeSet::new();
    for (local_name, canonical_id) in bindings {
        if !canonical_ids.insert(canonical_id.clone()) {
            output.diagnostics.push(Diagnostic::error(
                "E3013",
                format!("duplicate canonical function identity '{canonical_id}'"),
                Span::default(),
            ));
            continue;
        }
        let Some(function) = output.program.functions.get_mut(local_name) else {
            output.diagnostics.push(Diagnostic::error(
                "E3014",
                format!(
                    "canonical function binding refers to missing linked function '{local_name}'"
                ),
                Span::default(),
            ));
            continue;
        };
        function.canonical_id = Some(canonical_id.clone());
    }
    output
}
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn lower(module: &Module) -> LowerResult {
    let mut output = LowerResult::default();
    let mut declared_enums = BTreeSet::new();
    let mut generic_enum_declarations = BTreeMap::new();
    for item in &module.items {
        if let Item::Enum(enumeration) = item {
            if !enumeration.generics.is_empty() {
                if !declared_enums.insert(enumeration.name.clone()) {
                    output.diagnostics.push(Diagnostic::error(
                        "E3001",
                        "module contains a duplicate enum declaration",
                        enumeration.span,
                    ));
                    continue;
                }
                generic_enum_declarations.insert(enumeration.name.clone(), enumeration.clone());
                continue;
            }
            if !declared_enums.insert(enumeration.name.clone()) {
                output.diagnostics.push(Diagnostic::error(
                    "E3001",
                    "module contains a duplicate enum declaration",
                    enumeration.span,
                ));
                continue;
            }
            output
                .program
                .enums
                .insert(enumeration.name.clone(), BTreeMap::new());
        }
    }
    let mut generic_record_declarations = BTreeMap::new();
    let mut declared_records = BTreeSet::new();
    for item in &module.items {
        if let Item::Type(record) = item {
            if !record.generics.is_empty() {
                if !declared_records.insert(record.name.clone()) {
                    output.diagnostics.push(Diagnostic::error(
                        "E3001",
                        "module contains a duplicate record declaration",
                        record.span,
                    ));
                    continue;
                }
                generic_record_declarations.insert(record.name.clone(), record.clone());
                continue;
            }
            if !declared_records.insert(record.name.clone()) {
                output.diagnostics.push(Diagnostic::error(
                    "E3001",
                    "module contains a duplicate record declaration",
                    record.span,
                ));
                continue;
            }
            output
                .program
                .records
                .insert(record.name.clone(), RecordInfo::default());
        }
    }
    let mut populated_records = BTreeSet::new();
    for item in &module.items {
        if let Item::Type(record) = item {
            if !record.generics.is_empty() || !populated_records.insert(record.name.clone()) {
                continue;
            }
            let mut fields = Vec::with_capacity(record.fields.len());
            let mut defaults = Vec::with_capacity(record.fields.len());
            let mut names = BTreeSet::new();
            let mut invalid = false;
            for field in &record.fields {
                if !names.insert(field.name.clone()) {
                    output.diagnostics.push(Diagnostic::error(
                        "E3001",
                        "record contains duplicate field names",
                        field.span,
                    ));
                    invalid = true;
                    break;
                }
                let Some(ty) =
                    lower_type(&field.ty, &output.program.enums, &output.program.records)
                else {
                    output.diagnostics.push(Diagnostic::error(
                        "E3001",
                        "record field type is outside the Phase 3 executable subset",
                        field.span,
                    ));
                    invalid = true;
                    break;
                };
                let default = field.default.as_ref().map(|expression| {
                    eval_constant(expression, &mut 10_000usize).and_then(|value| {
                        if value.ty == ty {
                            Ok(value)
                        } else {
                            Err(format!(
                                "default for field '{}' does not match its declared type",
                                field.name
                            ))
                        }
                    })
                });
                if let Some(Err(message)) = &default {
                    output.diagnostics.push(Diagnostic::error(
                        "E3007",
                        message.clone(),
                        field.span,
                    ));
                    invalid = true;
                    break;
                }
                defaults.push(default.and_then(Result::ok));
                fields.push(RecordFieldInfo {
                    name: field.name.clone(),
                    ty,
                });
            }
            if invalid {
                output.program.records.remove(&record.name);
            } else {
                output.program.records.insert(
                    record.name.clone(),
                    RecordInfo {
                        fields,
                        defaults,
                        generic_arguments: Vec::new(),
                    },
                );
            }
        }
    }
    let mut populated_enums = BTreeSet::new();
    for item in &module.items {
        if let Item::Enum(enumeration) = item {
            if !enumeration.generics.is_empty() || !populated_enums.insert(enumeration.name.clone())
            {
                continue;
            }
            let mut variants = BTreeMap::new();
            let mut invalid = false;
            for variant in &enumeration.variants {
                let mut payload = Vec::with_capacity(variant.payload.len());
                for field in &variant.payload {
                    let (name, syntax) = match field {
                        astra_syntax::ast::EnumPayload::Named(field) => {
                            (Some(field.name.clone()), &field.ty)
                        }
                        astra_syntax::ast::EnumPayload::Positional(ty) => (None, ty),
                    };
                    let Some(ty) =
                        lower_type(syntax, &output.program.enums, &output.program.records)
                    else {
                        output.diagnostics.push(Diagnostic::error(
                            "E3001",
                            "enum payload type is outside the Phase 3 executable subset",
                            syntax.span,
                        ));
                        invalid = true;
                        break;
                    };
                    payload.push(EnumPayloadInfo { name, ty });
                }
                if invalid {
                    break;
                }
                if variants
                    .insert(variant.name.clone(), EnumVariantInfo { payload })
                    .is_some()
                {
                    output.diagnostics.push(Diagnostic::error(
                        "E3001",
                        "enum contains duplicate variants",
                        variant.span,
                    ));
                    invalid = true;
                    break;
                }
            }
            if invalid {
                output.program.enums.remove(&enumeration.name);
            } else {
                output
                    .program
                    .enums
                    .insert(enumeration.name.clone(), variants);
            }
        }
    }
    for item in &module.items {
        if let Item::Function(function) = item {
            for parameter in &function.parameters {
                ensure_generic_record_instance(
                    &parameter.ty,
                    &generic_record_declarations,
                    &mut output.program.records,
                    &output.program.enums,
                );
                ensure_generic_enum_instance(
                    &parameter.ty,
                    &generic_enum_declarations,
                    &mut output.program.enums,
                    &output.program.records,
                );
            }
            if let Some(result) = &function.return_type {
                ensure_generic_record_instance(
                    result,
                    &generic_record_declarations,
                    &mut output.program.records,
                    &output.program.enums,
                );
                ensure_generic_enum_instance(
                    result,
                    &generic_enum_declarations,
                    &mut output.program.enums,
                    &output.program.records,
                );
            }
            ensure_generic_record_instances_in_block(
                &function.body,
                &generic_record_declarations,
                &mut output.program.records,
                &output.program.enums,
            );
            ensure_generic_enum_instances_in_block(
                &function.body,
                &generic_enum_declarations,
                &mut output.program.enums,
                &output.program.records,
            );
        }
    }
    let mut signatures = BTreeMap::new();
    for item in &module.items {
        if let Item::Function(function) = item {
            let Some(parameters) = function
                .parameters
                .iter()
                .map(|parameter| {
                    lower_type(
                        &parameter.ty,
                        &output.program.enums,
                        &output.program.records,
                    )
                })
                .collect::<Option<Vec<_>>>()
            else {
                output.diagnostics.push(Diagnostic::error(
                    "E3001",
                    "parameter type is outside the Phase 3 executable subset",
                    function.span,
                ));
                continue;
            };
            let Some(result) = function
                .return_type
                .as_ref()
                .map_or(Some(IrType::Unit), |ty| {
                    lower_type(ty, &output.program.enums, &output.program.records)
                })
            else {
                output.diagnostics.push(Diagnostic::error(
                    "E3001",
                    "return type is outside the Phase 3 executable subset",
                    function.span,
                ));
                continue;
            };
            signatures.insert(function.name.clone(), Signature { parameters, result });
        }
    }
    for item in &module.items {
        if let Item::Extern(declaration) = item {
            let is_builtin = declaration.library.starts_with("AstraBuiltin.");
            if is_builtin && declaration.link.is_some() {
                output.diagnostics.push(Diagnostic::error(
                    "E3014",
                    "compiler built-ins cannot specify a native library path",
                    declaration.span,
                ));
            }
            let builtin_namespace = declaration
                .library
                .strip_prefix("AstraBuiltin.")
                .unwrap_or("");
            for external in &declaration.functions {
                let Some(parameters) = external
                    .parameters
                    .iter()
                    .map(|parameter| {
                        lower_type(
                            &parameter.ty,
                            &output.program.enums,
                            &output.program.records,
                        )
                    })
                    .collect::<Option<Vec<_>>>()
                else {
                    output.diagnostics.push(Diagnostic::error(
                        "E3012",
                        "external parameter type is outside the supported C ABI subset",
                        external.span,
                    ));
                    continue;
                };
                let Some(result) = external
                    .return_type
                    .as_ref()
                    .map_or(Some(IrType::Unit), |ty| {
                        lower_type(ty, &output.program.enums, &output.program.records)
                    })
                else {
                    output.diagnostics.push(Diagnostic::error(
                        "E3012",
                        "external result type is outside the supported C ABI subset",
                        external.span,
                    ));
                    continue;
                };
                if is_builtin {
                    let prefix = format!("{builtin_namespace}_");
                    let Some(symbol) = external.name.strip_prefix(&prefix) else {
                        output.diagnostics.push(Diagnostic::error(
                            "E3014",
                            format!("built-in function name '{}' must use the '{builtin_namespace}_' prefix after module linking", external.name),
                            external.span,
                        ));
                        continue;
                    };
                    if !supported_builtin(builtin_namespace, symbol) {
                        output.diagnostics.push(Diagnostic::error(
                            "E3014",
                            format!("unknown compiler built-in '{builtin_namespace}.{symbol}'"),
                            external.span,
                        ));
                        continue;
                    }
                } else {
                    let valid_parameters = parameters
                        .iter()
                        .all(|ty| matches!(ty, IrType::Int | IrType::Float | IrType::Bool));
                    let valid_result = matches!(
                        result,
                        IrType::Int | IrType::Float | IrType::Bool | IrType::Unit
                    );
                    if !valid_parameters || !valid_result {
                        output.diagnostics.push(Diagnostic::error(
                            "E3012",
                            "C ABI supports only Int, Float, and Bool parameters and Int, Float, Bool, or Unit results",
                            external.span,
                        ));
                        continue;
                    }
                }
                let signature = Signature {
                    parameters: parameters.clone(),
                    result: result.clone(),
                };
                if signatures
                    .insert(external.name.clone(), signature)
                    .is_some()
                {
                    output.diagnostics.push(Diagnostic::error(
                        "E3001",
                        format!("duplicate function {}", external.name),
                        external.span,
                    ));
                    continue;
                }
                output.program.external_functions.insert(
                    external.name.clone(),
                    ExternalFunction {
                        abi: declaration.library.clone(),
                        library: declaration.link.clone(),
                        symbol: if is_builtin {
                            external
                                .name
                                .strip_prefix(&format!("{builtin_namespace}_"))
                                .unwrap_or(&external.name)
                                .to_owned()
                        } else {
                            external.name.clone()
                        },
                        parameters,
                        result,
                    },
                );
            }
        }
    }
    for item in &module.items {
        if let Item::Function(function) = item {
            if let Some(signature) = signatures.get(&function.name) {
                let (lowered, diagnostics, generated) = lower_function(
                    function,
                    signature,
                    &signatures,
                    &mut output.program.enums,
                    &generic_enum_declarations,
                    &generic_record_declarations,
                    &mut output.program.records,
                );
                output
                    .program
                    .functions
                    .insert(function.name.clone(), lowered);
                output.program.functions.extend(generated);
                output.diagnostics.extend(diagnostics);
            }
        }
    }
    output
}

fn lower_function(
    function: &astra_syntax::ast::Function,
    signature: &Signature,
    signatures: &BTreeMap<String, Signature>,
    enums: &mut BTreeMap<String, BTreeMap<String, EnumVariantInfo>>,
    generic_enums: &BTreeMap<String, astra_syntax::ast::EnumDecl>,
    generic_records: &BTreeMap<String, astra_syntax::ast::TypeDecl>,
    records: &mut BTreeMap<String, RecordInfo>,
) -> (IrFunction, Vec<Diagnostic>, BTreeMap<String, IrFunction>) {
    let mut builder = Builder {
        signatures,
        enums,
        generic_enums,
        generic_records,
        records,
        locals: BTreeMap::new(),
        local_types: Vec::new(),
        diagnostics: Vec::new(),
        result_type: signature.result.clone(),
        check_return_type: true,
        loop_depth: 0,
        generated: BTreeMap::new(),
        lambda_counter: 0,
        function_prefix: function.name.clone(),
    };
    for (index, parameter) in function.parameters.iter().enumerate() {
        let ty = signature.parameters[index].clone();
        builder
            .locals
            .insert(parameter.name.clone(), (index, ty.clone(), parameter.inout));
        builder.local_types.push(ty);
    }
    let mut body = Vec::new();
    for statement in &function.body.statements {
        if let Some(statement) = builder.statement(statement) {
            body.push(statement);
        }
    }
    if let Some(tail) = &function.body.tail {
        let expected_result = builder.return_value_type();
        if if_branches_terminate(tail) {
            if let Expr::If {
                condition,
                then_block,
                else_branch,
                ..
            } = tail.as_ref()
            {
                if let Some(statement) =
                    builder.if_statement(condition, then_block, else_branch.as_deref(), tail.span())
                {
                    body.push(statement);
                }
            }
        } else if let Some(value) = builder.expression_expected(tail, Some(&expected_result)) {
            if value.ty == expected_result {
                let value = if let IrType::Fallible(inner) = &builder.result_type {
                    TypedExpr {
                        kind: IrExprKind::FallibleOk(Box::new(value.clone())),
                        ty: IrType::Fallible(inner.clone()),
                        span: value.span,
                    }
                } else {
                    value
                };
                body.push(IrStatement::Return {
                    span: value.span,
                    value: Some(value),
                });
            } else {
                builder.diagnostics.push(Diagnostic::error(
                    "E3002",
                    "tail expression does not match the function result type",
                    tail.span(),
                ));
            }
        }
    }
    (
        IrFunction {
            canonical_id: None,
            name: function.name.clone(),
            parameters: signature.parameters.clone(),
            result: signature.result.clone(),
            local_count: builder.local_types.len(),
            body,
            span: function.span,
        },
        builder.diagnostics,
        builder.generated,
    )
}
fn if_branches_terminate(expression: &Expr) -> bool {
    let Expr::If {
        then_block,
        else_branch,
        ..
    } = expression
    else {
        return false;
    };
    let block_terminates = |block: &Block| {
        block.tail.as_deref().is_some_and(if_branches_terminate)
            || block
                .statements
                .last()
                .is_some_and(|statement| match statement {
                    Statement::Return { .. } => true,
                    Statement::Expression { value, .. } => if_branches_terminate(value),
                    _ => false,
                })
    };
    block_terminates(then_block)
        && else_branch.as_deref().is_some_and(|branch| match branch {
            Expr::Block(block) => block_terminates(block),
            Expr::If { .. } => if_branches_terminate(branch),
            _ => false,
        })
}

fn decode_string(kind: StringKind, lexeme: &str) -> String {
    let content = match kind {
        StringKind::Quoted => lexeme
            .strip_prefix('"')
            .and_then(|s| s.strip_suffix('"'))
            .unwrap_or(lexeme),
        StringKind::Raw => lexeme
            .strip_prefix("r\"")
            .and_then(|s| s.strip_suffix('"'))
            .unwrap_or(lexeme),
        StringKind::Multiline => lexeme
            .strip_prefix("\"\"\"")
            .and_then(|s| s.strip_suffix("\"\"\""))
            .unwrap_or(lexeme),
    };
    if kind != StringKind::Quoted {
        return content.to_owned();
    }
    let mut output = String::new();
    let mut chars = content.chars();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            output.push(ch);
            continue;
        }
        match chars.next() {
            Some('n') => output.push('\n'),
            Some('r') => output.push('\r'),
            Some('t') => output.push('\t'),
            Some('0') => output.push('\0'),
            Some('\\') | None => output.push('\\'),
            Some('"') => output.push('"'),
            Some('\'') => output.push('\''),
            Some(other) => {
                output.push('\\');
                output.push(other);
            }
        }
    }
    output
}

fn ir_type_identity(ty: &IrType) -> String {
    match ty {
        IrType::Unit => "Unit".into(),
        IrType::Int => "Int".into(),
        IrType::Float => "Float".into(),
        IrType::Bool => "Bool".into(),
        IrType::Str => "Str".into(),
        IrType::Error => "Error".into(),
        IrType::Optional(item) => format!("{}?", ir_type_identity(item)),
        IrType::Fallible(item) => format!("{}!", ir_type_identity(item)),
        IrType::Enum(name) | IrType::Record(name) => name.clone(),
        IrType::List(item) => format!("List<{}>", ir_type_identity(item)),
        IrType::Map(key, value) => format!(
            "Map<{}, {}>",
            ir_type_identity(key),
            ir_type_identity(value)
        ),
        IrType::Set(element) => format!("Set<{}>", ir_type_identity(element)),
        IrType::Shared(element) => format!("Shared<{}>", ir_type_identity(element)),
        IrType::Weak(element) => format!("Weak<{}>", ir_type_identity(element)),
        IrType::Tuple(items) => format!(
            "({})",
            items
                .iter()
                .map(ir_type_identity)
                .collect::<Vec<_>>()
                .join(", ")
        ),
        IrType::Function { parameters, result } => format!(
            "fn({}) -> {}",
            parameters
                .iter()
                .map(ir_type_identity)
                .collect::<Vec<_>>()
                .join(", "),
            ir_type_identity(result)
        ),
    }
}

fn lower_type_with_substitution(
    t: &TypeSyntax,
    substitutions: &BTreeMap<String, IrType>,
    enums: &BTreeMap<String, BTreeMap<String, EnumVariantInfo>>,
    records: &BTreeMap<String, RecordInfo>,
) -> Option<IrType> {
    if t.fallible {
        let mut inner = t.clone();
        inner.fallible = false;
        return lower_type_with_substitution(&inner, substitutions, enums, records)
            .map(|ty| IrType::Fallible(Box::new(ty)));
    }
    if t.optional {
        let mut inner = t.clone();
        inner.optional = false;
        return lower_type_with_substitution(&inner, substitutions, enums, records)
            .map(|ty| IrType::Optional(Box::new(ty)));
    }
    if let TypeKind::Named { name, arguments } = &t.kind {
        if arguments.is_empty() {
            if let Some(ty) = substitutions.get(name) {
                return Some(ty.clone());
            }
        }
        if name == "List" && arguments.len() == 1 {
            return Some(IrType::List(Box::new(lower_type_with_substitution(
                &arguments[0],
                substitutions,
                enums,
                records,
            )?)));
        }
        if name == "Set" && arguments.len() == 1 {
            let element =
                lower_type_with_substitution(&arguments[0], substitutions, enums, records)?;
            if !matches!(element, IrType::Int | IrType::Bool | IrType::Str) {
                return None;
            }
            return Some(IrType::Set(Box::new(element)));
        }
        if name == "Shared" && arguments.len() == 1 {
            return Some(IrType::Shared(Box::new(lower_type_with_substitution(
                &arguments[0],
                substitutions,
                enums,
                records,
            )?)));
        }
        if name == "Weak" && arguments.len() == 1 {
            return Some(IrType::Weak(Box::new(lower_type_with_substitution(
                &arguments[0],
                substitutions,
                enums,
                records,
            )?)));
        }
        if name == "Map" && arguments.len() == 2 {
            let key = lower_type_with_substitution(&arguments[0], substitutions, enums, records)?;
            if !matches!(key, IrType::Int | IrType::Bool | IrType::Str) {
                return None;
            }
            let value = lower_type_with_substitution(&arguments[1], substitutions, enums, records)?;
            return Some(IrType::Map(Box::new(key), Box::new(value)));
        }
        if !arguments.is_empty()
            && name != "List"
            && name != "Map"
            && name != "Set"
            && name != "Shared"
            && name != "Weak"
        {
            let identity = format!(
                "{}<{}>",
                name,
                arguments
                    .iter()
                    .map(|argument| lower_type_with_substitution(
                        argument,
                        substitutions,
                        enums,
                        records
                    )
                    .map(|ty| ir_type_identity(&ty)))
                    .collect::<Option<Vec<_>>>()?
                    .join(", ")
            );
            if records.contains_key(&identity) {
                return Some(IrType::Record(identity));
            }
            if enums.contains_key(&identity) {
                return Some(IrType::Enum(identity));
            }
            return None;
        }
    }
    if let TypeKind::Tuple(items) = &t.kind {
        return items
            .iter()
            .map(|item| lower_type_with_substitution(item, substitutions, enums, records))
            .collect::<Option<Vec<_>>>()
            .map(IrType::Tuple);
    }
    lower_type(t, enums, records)
}

fn instantiate_generic_enum(
    declaration: &astra_syntax::ast::EnumDecl,
    arguments: &[TypeSyntax],
    enums: &mut BTreeMap<String, BTreeMap<String, EnumVariantInfo>>,
    records: &BTreeMap<String, RecordInfo>,
) -> Option<String> {
    if arguments.len() != declaration.generics.len() {
        return None;
    }
    let concrete = arguments
        .iter()
        .map(|argument| lower_type(argument, enums, records))
        .collect::<Option<Vec<_>>>()?;
    let identity = format!(
        "{}<{}>",
        declaration.name,
        concrete
            .iter()
            .map(ir_type_identity)
            .collect::<Vec<_>>()
            .join(", ")
    );
    if enums.contains_key(&identity) {
        return Some(identity);
    }
    let substitutions = declaration
        .generics
        .iter()
        .zip(concrete)
        .map(|(parameter, ty)| (parameter.name.clone(), ty))
        .collect::<BTreeMap<_, _>>();
    let mut variants = BTreeMap::new();
    for variant in &declaration.variants {
        let mut payload = Vec::new();
        for field in &variant.payload {
            let (name, syntax) = match field {
                astra_syntax::ast::EnumPayload::Named(field) => {
                    (Some(field.name.clone()), &field.ty)
                }
                astra_syntax::ast::EnumPayload::Positional(ty) => (None, ty),
            };
            payload.push(EnumPayloadInfo {
                name,
                ty: lower_type_with_substitution(syntax, &substitutions, enums, records)?,
            });
        }
        if variants
            .insert(variant.name.clone(), EnumVariantInfo { payload })
            .is_some()
        {
            return None;
        }
    }
    enums.insert(identity.clone(), variants);
    Some(identity)
}

fn instantiate_generic_enum_from_types(
    declaration: &astra_syntax::ast::EnumDecl,
    substitutions: &BTreeMap<String, IrType>,
    enums: &mut BTreeMap<String, BTreeMap<String, EnumVariantInfo>>,
    records: &BTreeMap<String, RecordInfo>,
) -> Option<String> {
    if declaration
        .generics
        .iter()
        .any(|parameter| !substitutions.contains_key(&parameter.name))
    {
        return None;
    }
    let identity = format!(
        "{}<{}>",
        declaration.name,
        declaration
            .generics
            .iter()
            .map(|parameter| ir_type_identity(
                substitutions
                    .get(&parameter.name)
                    .expect("checked generic substitution")
            ))
            .collect::<Vec<_>>()
            .join(", ")
    );
    if enums.contains_key(&identity) {
        return Some(identity);
    }
    let mut variants = BTreeMap::new();
    for variant in &declaration.variants {
        let mut payload = Vec::new();
        for field in &variant.payload {
            let (name, syntax) = match field {
                astra_syntax::ast::EnumPayload::Named(field) => {
                    (Some(field.name.clone()), &field.ty)
                }
                astra_syntax::ast::EnumPayload::Positional(ty) => (None, ty),
            };
            payload.push(EnumPayloadInfo {
                name,
                ty: lower_type_with_substitution(syntax, substitutions, enums, records)?,
            });
        }
        variants.insert(variant.name.clone(), EnumVariantInfo { payload });
    }
    enums.insert(identity.clone(), variants);
    Some(identity)
}

fn ensure_nested_generic_record_types(
    syntax: &TypeSyntax,
    substitutions: &BTreeMap<String, IrType>,
    generic_records: &BTreeMap<String, astra_syntax::ast::TypeDecl>,
    records: &mut BTreeMap<String, RecordInfo>,
    enums: &BTreeMap<String, BTreeMap<String, EnumVariantInfo>>,
    visiting: &mut BTreeSet<String>,
) -> bool {
    match &syntax.kind {
        TypeKind::Named { name, arguments } => {
            for argument in arguments {
                if !ensure_nested_generic_record_types(
                    argument,
                    substitutions,
                    generic_records,
                    records,
                    enums,
                    visiting,
                ) {
                    return false;
                }
            }
            let Some(declaration) = generic_records.get(name) else {
                return true;
            };
            if arguments.len() != declaration.generics.len() {
                return false;
            }
            let Some(concrete) = arguments
                .iter()
                .map(|argument| {
                    lower_type_with_substitution(argument, substitutions, enums, records)
                })
                .collect::<Option<Vec<_>>>()
            else {
                return false;
            };
            let nested_substitutions = declaration
                .generics
                .iter()
                .zip(concrete)
                .map(|(parameter, ty)| (parameter.name.clone(), ty))
                .collect::<BTreeMap<_, _>>();
            instantiate_generic_record_from_types(
                declaration,
                &nested_substitutions,
                generic_records,
                records,
                enums,
                visiting,
            )
            .is_some()
        }
        TypeKind::Tuple(items) => items.iter().all(|item| {
            ensure_nested_generic_record_types(
                item,
                substitutions,
                generic_records,
                records,
                enums,
                visiting,
            )
        }),
        TypeKind::Function {
            parameters, result, ..
        } => {
            parameters.iter().all(|parameter| {
                ensure_nested_generic_record_types(
                    parameter,
                    substitutions,
                    generic_records,
                    records,
                    enums,
                    visiting,
                )
            }) && ensure_nested_generic_record_types(
                result,
                substitutions,
                generic_records,
                records,
                enums,
                visiting,
            )
        }
        TypeKind::DynamicTrait { .. } => true,
    }
}

fn instantiate_generic_record_from_types(
    declaration: &astra_syntax::ast::TypeDecl,
    substitutions: &BTreeMap<String, IrType>,
    generic_records: &BTreeMap<String, astra_syntax::ast::TypeDecl>,
    records: &mut BTreeMap<String, RecordInfo>,
    enums: &BTreeMap<String, BTreeMap<String, EnumVariantInfo>>,
    visiting: &mut BTreeSet<String>,
) -> Option<String> {
    if declaration
        .generics
        .iter()
        .any(|parameter| !substitutions.contains_key(&parameter.name))
    {
        return None;
    }
    let identity = format!(
        "{}<{}>",
        declaration.name,
        declaration
            .generics
            .iter()
            .map(|parameter| ir_type_identity(
                substitutions
                    .get(&parameter.name)
                    .expect("checked generic substitution")
            ))
            .collect::<Vec<_>>()
            .join(", ")
    );
    if records.contains_key(&identity) {
        return Some(identity);
    }
    if !visiting.insert(identity.clone()) {
        return Some(identity);
    }
    let generic_arguments = declaration
        .generics
        .iter()
        .map(|parameter| substitutions.get(&parameter.name).cloned())
        .collect::<Option<Vec<_>>>()?;
    // Install a placeholder first so recursive generic record declarations terminate.
    records.insert(
        identity.clone(),
        RecordInfo {
            fields: Vec::new(),
            defaults: Vec::new(),
            generic_arguments: generic_arguments.clone(),
        },
    );
    let mut fields = Vec::with_capacity(declaration.fields.len());
    let mut defaults = Vec::with_capacity(declaration.fields.len());
    let mut names = BTreeSet::new();
    for field in &declaration.fields {
        if !names.insert(field.name.clone())
            || !ensure_nested_generic_record_types(
                &field.ty,
                substitutions,
                generic_records,
                records,
                enums,
                visiting,
            )
        {
            records.remove(&identity);
            visiting.remove(&identity);
            return None;
        }
        let known_records = records.clone();
        let Some(ty) =
            lower_type_with_substitution(&field.ty, substitutions, enums, &known_records)
        else {
            records.remove(&identity);
            visiting.remove(&identity);
            return None;
        };
        let default = if let Some(expression) = &field.default {
            let mut fuel = 10_000;
            match eval_constant(expression, &mut fuel) {
                Ok(value) if value.ty == ty => Some(value),
                _ => {
                    records.remove(&identity);
                    visiting.remove(&identity);
                    return None;
                }
            }
        } else {
            None
        };
        defaults.push(default);
        fields.push(RecordFieldInfo {
            name: field.name.clone(),
            ty,
        });
    }
    records.insert(
        identity.clone(),
        RecordInfo {
            fields,
            defaults,
            generic_arguments,
        },
    );
    visiting.remove(&identity);
    Some(identity)
}

#[allow(clippy::too_many_lines)]
fn infer_generic_substitution(
    syntax: &TypeSyntax,
    actual: &IrType,
    generic_names: &BTreeSet<String>,
    substitutions: &mut BTreeMap<String, IrType>,
    enums: &BTreeMap<String, BTreeMap<String, EnumVariantInfo>>,
    records: &BTreeMap<String, RecordInfo>,
    generic_records: &BTreeMap<String, astra_syntax::ast::TypeDecl>,
) -> bool {
    if syntax.fallible {
        let IrType::Fallible(inner) = actual else {
            return false;
        };
        let mut unwrapped = syntax.clone();
        unwrapped.fallible = false;
        return infer_generic_substitution(
            &unwrapped,
            inner,
            generic_names,
            substitutions,
            enums,
            records,
            generic_records,
        );
    }
    if syntax.optional {
        let IrType::Optional(inner) = actual else {
            return false;
        };
        let mut unwrapped = syntax.clone();
        unwrapped.optional = false;
        return infer_generic_substitution(
            &unwrapped,
            inner,
            generic_names,
            substitutions,
            enums,
            records,
            generic_records,
        );
    }
    match &syntax.kind {
        TypeKind::Named { name, arguments }
            if arguments.is_empty() && generic_names.contains(name) =>
        {
            if let Some(existing) = substitutions.get(name) {
                existing == actual
            } else {
                substitutions.insert(name.clone(), actual.clone());
                true
            }
        }
        TypeKind::Named { name, arguments } if name == "List" && arguments.len() == 1 => {
            if let IrType::List(element) = actual {
                infer_generic_substitution(
                    &arguments[0],
                    element,
                    generic_names,
                    substitutions,
                    enums,
                    records,
                    generic_records,
                )
            } else {
                false
            }
        }
        TypeKind::Named { name, arguments } if name == "Set" && arguments.len() == 1 => {
            if let IrType::Set(element) = actual {
                infer_generic_substitution(
                    &arguments[0],
                    element,
                    generic_names,
                    substitutions,
                    enums,
                    records,
                    generic_records,
                )
            } else {
                false
            }
        }
        TypeKind::Named { name, arguments } if name == "Set" && arguments.len() == 1 => {
            if let IrType::Set(element) = actual {
                infer_generic_substitution(
                    &arguments[0],
                    element,
                    generic_names,
                    substitutions,
                    enums,
                    records,
                    generic_records,
                )
            } else {
                false
            }
        }
        TypeKind::Named { name, arguments } if name == "Shared" && arguments.len() == 1 => {
            if let IrType::Shared(inner) = actual {
                infer_generic_substitution(
                    &arguments[0],
                    inner,
                    generic_names,
                    substitutions,
                    enums,
                    records,
                    generic_records,
                )
            } else {
                false
            }
        }
        TypeKind::Named { name, arguments } if name == "Weak" && arguments.len() == 1 => {
            if let IrType::Weak(inner) = actual {
                infer_generic_substitution(
                    &arguments[0],
                    inner,
                    generic_names,
                    substitutions,
                    enums,
                    records,
                    generic_records,
                )
            } else {
                false
            }
        }
        TypeKind::Named { name, arguments } if name == "Map" && arguments.len() == 2 => {
            if let IrType::Map(key, value) = actual {
                infer_generic_substitution(
                    &arguments[0],
                    key,
                    generic_names,
                    substitutions,
                    enums,
                    records,
                    generic_records,
                ) && infer_generic_substitution(
                    &arguments[1],
                    value,
                    generic_names,
                    substitutions,
                    enums,
                    records,
                    generic_records,
                )
            } else {
                false
            }
        }
        TypeKind::Tuple(items) => {
            if let IrType::Tuple(types) = actual {
                items.len() == types.len()
                    && items.iter().zip(types).all(|(item, ty)| {
                        infer_generic_substitution(
                            item,
                            ty,
                            generic_names,
                            substitutions,
                            enums,
                            records,
                            generic_records,
                        )
                    })
            } else {
                false
            }
        }
        TypeKind::Named { name, arguments } if !arguments.is_empty() => {
            let Some(declaration) = generic_records.get(name) else {
                return lower_type(syntax, enums, records).as_ref() == Some(actual);
            };
            let IrType::Record(identity) = actual else {
                return false;
            };
            let Some(info) = records.get(identity) else {
                return false;
            };
            if !identity.starts_with(&format!("{name}<"))
                || declaration.generics.len() != arguments.len()
                || arguments.len() != info.generic_arguments.len()
            {
                return false;
            }
            arguments
                .iter()
                .zip(&info.generic_arguments)
                .all(|(argument, concrete)| {
                    infer_generic_substitution(
                        argument,
                        concrete,
                        generic_names,
                        substitutions,
                        enums,
                        records,
                        generic_records,
                    )
                })
        }
        _ => lower_type(syntax, enums, records).as_ref() == Some(actual),
    }
}

fn ensure_generic_record_instances_in_block(
    block: &Block,
    declarations: &BTreeMap<String, astra_syntax::ast::TypeDecl>,
    records: &mut BTreeMap<String, RecordInfo>,
    enums: &BTreeMap<String, BTreeMap<String, EnumVariantInfo>>,
) {
    for statement in &block.statements {
        match statement {
            Statement::Let {
                annotation: Some(annotation),
                ..
            } => ensure_generic_record_instance(annotation, declarations, records, enums),
            Statement::Scope { body, .. }
            | Statement::While { body, .. }
            | Statement::For { body, .. } => {
                ensure_generic_record_instances_in_block(body, declarations, records, enums);
            }
            _ => {}
        }
    }
}

fn ensure_generic_record_instance(
    t: &TypeSyntax,
    declarations: &BTreeMap<String, astra_syntax::ast::TypeDecl>,
    records: &mut BTreeMap<String, RecordInfo>,
    enums: &BTreeMap<String, BTreeMap<String, EnumVariantInfo>>,
) {
    match &t.kind {
        TypeKind::Named { name, arguments } => {
            for argument in arguments {
                ensure_generic_record_instance(argument, declarations, records, enums);
            }
            if let Some(declaration) = declarations.get(name) {
                if let Some(concrete) = arguments
                    .iter()
                    .map(|argument| lower_type(argument, enums, records))
                    .collect::<Option<Vec<_>>>()
                {
                    let substitutions = declaration
                        .generics
                        .iter()
                        .zip(concrete)
                        .map(|(parameter, ty)| (parameter.name.clone(), ty))
                        .collect::<BTreeMap<_, _>>();
                    let _ = instantiate_generic_record_from_types(
                        declaration,
                        &substitutions,
                        declarations,
                        records,
                        enums,
                        &mut BTreeSet::new(),
                    );
                }
            }
        }
        TypeKind::Tuple(items) => {
            for item in items {
                ensure_generic_record_instance(item, declarations, records, enums);
            }
        }
        TypeKind::Function {
            parameters, result, ..
        } => {
            for parameter in parameters {
                ensure_generic_record_instance(parameter, declarations, records, enums);
            }
            ensure_generic_record_instance(result, declarations, records, enums);
        }
        TypeKind::DynamicTrait { .. } => {}
    }
}

fn ensure_generic_enum_instances_in_block(
    block: &Block,
    declarations: &BTreeMap<String, astra_syntax::ast::EnumDecl>,
    enums: &mut BTreeMap<String, BTreeMap<String, EnumVariantInfo>>,
    records: &BTreeMap<String, RecordInfo>,
) {
    for statement in &block.statements {
        match statement {
            Statement::Let {
                annotation: Some(annotation),
                ..
            } => ensure_generic_enum_instance(annotation, declarations, enums, records),
            Statement::Scope { body, .. }
            | Statement::While { body, .. }
            | Statement::For { body, .. } => {
                ensure_generic_enum_instances_in_block(body, declarations, enums, records);
            }
            _ => {}
        }
    }
}

fn ensure_generic_enum_instance(
    t: &TypeSyntax,
    declarations: &BTreeMap<String, astra_syntax::ast::EnumDecl>,
    enums: &mut BTreeMap<String, BTreeMap<String, EnumVariantInfo>>,
    records: &BTreeMap<String, RecordInfo>,
) {
    match &t.kind {
        TypeKind::Named { name, arguments } => {
            for argument in arguments {
                ensure_generic_enum_instance(argument, declarations, enums, records);
            }
            if let Some(declaration) = declarations.get(name) {
                let _ = instantiate_generic_enum(declaration, arguments, enums, records);
            }
        }
        TypeKind::Tuple(items) => {
            for item in items {
                ensure_generic_enum_instance(item, declarations, enums, records);
            }
        }
        TypeKind::Function {
            parameters, result, ..
        } => {
            for parameter in parameters {
                ensure_generic_enum_instance(parameter, declarations, enums, records);
            }
            ensure_generic_enum_instance(result, declarations, enums, records);
        }
        TypeKind::DynamicTrait { .. } => {}
    }
}

fn supported_builtin(namespace: &str, symbol: &str) -> bool {
    match namespace {
        "prelude" => matches!(symbol, "print" | "println"),
        "text" => matches!(
            symbol,
            "trim" | "split" | "join" | "len" | "includes" | "to_int" | "from_int"
        ),
        "csv" => matches!(symbol, "parse" | "stringify"),
        "json" => matches!(symbol, "parse" | "stringify" | "is_valid"),
        "math" => matches!(symbol, "abs" | "min" | "max" | "clamp"),
        _ => false,
    }
}
fn lower_type(
    t: &TypeSyntax,
    enums: &BTreeMap<String, BTreeMap<String, EnumVariantInfo>>,
    records: &BTreeMap<String, RecordInfo>,
) -> Option<IrType> {
    if t.fallible {
        let mut inner = t.clone();
        inner.fallible = false;
        return lower_type(&inner, enums, records).map(|ty| IrType::Fallible(Box::new(ty)));
    }
    if t.optional {
        let mut inner = t.clone();
        inner.optional = false;
        return lower_type(&inner, enums, records).map(|ty| IrType::Optional(Box::new(ty)));
    }
    match &t.kind {
        TypeKind::Named { name, arguments } if arguments.is_empty() => match name.as_str() {
            "Unit" => Some(IrType::Unit),
            "Int" => Some(IrType::Int),
            "Float" => Some(IrType::Float),
            "Bool" => Some(IrType::Bool),
            "Str" => Some(IrType::Str),
            "Error" => Some(IrType::Error),
            _ if enums.contains_key(name) => Some(IrType::Enum(name.clone())),
            _ if records.contains_key(name) => Some(IrType::Record(name.clone())),
            _ => None,
        },
        TypeKind::Named { name, arguments }
            if !arguments.is_empty()
                && name != "List"
                && name != "Map"
                && name != "Set"
                && name != "Shared"
                && name != "Weak" =>
        {
            let identity = format!(
                "{}<{}>",
                name,
                arguments
                    .iter()
                    .map(|argument| lower_type(argument, enums, records)
                        .map(|ty| ir_type_identity(&ty)))
                    .collect::<Option<Vec<_>>>()?
                    .join(", ")
            );
            if enums.contains_key(&identity) {
                Some(IrType::Enum(identity))
            } else if records.contains_key(&identity) {
                Some(IrType::Record(identity))
            } else {
                None
            }
        }
        TypeKind::Named { name, arguments } if name == "List" && arguments.len() == 1 => {
            lower_type(&arguments[0], enums, records).map(|element| IrType::List(Box::new(element)))
        }
        TypeKind::Named { name, arguments } if name == "Set" && arguments.len() == 1 => {
            let element = lower_type(&arguments[0], enums, records)?;
            if !matches!(element, IrType::Int | IrType::Bool | IrType::Str) {
                return None;
            }
            Some(IrType::Set(Box::new(element)))
        }
        TypeKind::Named { name, arguments } if name == "Shared" && arguments.len() == 1 => {
            lower_type(&arguments[0], enums, records).map(|inner| IrType::Shared(Box::new(inner)))
        }
        TypeKind::Named { name, arguments } if name == "Weak" && arguments.len() == 1 => {
            lower_type(&arguments[0], enums, records).map(|inner| IrType::Weak(Box::new(inner)))
        }
        TypeKind::Named { name, arguments } if name == "Map" && arguments.len() == 2 => {
            let key = lower_type(&arguments[0], enums, records)?;
            if !matches!(key, IrType::Int | IrType::Bool | IrType::Str) {
                return None;
            }
            Some(IrType::Map(
                Box::new(key),
                Box::new(lower_type(&arguments[1], enums, records)?),
            ))
        }
        TypeKind::Tuple(items) => items
            .iter()
            .map(|item| lower_type(item, enums, records))
            .collect::<Option<Vec<_>>>()
            .map(IrType::Tuple),
        TypeKind::Function {
            parameters,
            inout_parameters,
            result,
            uses,
        } if uses.is_empty()
            && inout_parameters.len() == parameters.len()
            && inout_parameters.iter().all(|inout| !inout) =>
        {
            Some(IrType::Function {
                parameters: parameters
                    .iter()
                    .map(|item| lower_type(item, enums, records))
                    .collect::<Option<Vec<_>>>()?,
                result: Box::new(lower_type(result, enums, records)?),
            })
        }
        _ => None,
    }
}
struct Builder<'a> {
    signatures: &'a BTreeMap<String, Signature>,
    enums: &'a mut BTreeMap<String, BTreeMap<String, EnumVariantInfo>>,
    generic_enums: &'a BTreeMap<String, astra_syntax::ast::EnumDecl>,
    generic_records: &'a BTreeMap<String, astra_syntax::ast::TypeDecl>,
    records: &'a mut BTreeMap<String, RecordInfo>,
    locals: BTreeMap<String, (usize, IrType, bool)>,
    local_types: Vec<IrType>,
    diagnostics: Vec<Diagnostic>,
    result_type: IrType,
    check_return_type: bool,
    loop_depth: usize,
    generated: BTreeMap<String, IrFunction>,
    lambda_counter: usize,
    function_prefix: String,
}
fn collect_pattern_bindings(
    pattern: &astra_syntax::Pattern,
    bound: &mut std::collections::BTreeSet<String>,
) {
    match pattern {
        astra_syntax::Pattern::Binding { name, .. } => {
            bound.insert(name.clone());
        }
        astra_syntax::Pattern::Variant { arguments, .. } => {
            for argument in arguments {
                collect_pattern_bindings(argument, bound);
            }
        }
        astra_syntax::Pattern::Tuple { items, .. } => {
            for item in items {
                collect_pattern_bindings(item, bound);
            }
        }
        _ => {}
    }
}

fn collect_free_names_block(
    block: &Block,
    bound: &mut std::collections::BTreeSet<String>,
    free: &mut std::collections::BTreeSet<String>,
) {
    let saved = bound.clone();
    for statement in &block.statements {
        match statement {
            Statement::Let { name, value, .. } => {
                collect_free_names_expr(value, bound, free);
                bound.insert(name.clone());
            }
            Statement::Return { value, .. } => {
                if let Some(value) = value {
                    collect_free_names_expr(value, bound, free);
                }
            }
            Statement::Fail { value, .. }
            | Statement::Assert {
                condition: value, ..
            }
            | Statement::Defer { value, .. }
            | Statement::Expression { value, .. } => collect_free_names_expr(value, bound, free),
            Statement::Assignment { target, value, .. } => {
                collect_free_names_expr(target, bound, free);
                collect_free_names_expr(value, bound, free);
            }
            Statement::For {
                binding,
                iterable,
                body,
                ..
            } => {
                collect_free_names_expr(iterable, bound, free);
                let loop_saved = bound.clone();
                bound.insert(binding.clone());
                collect_free_names_block(body, bound, free);
                *bound = loop_saved;
            }
            Statement::While {
                condition, body, ..
            } => {
                collect_free_names_expr(condition, bound, free);
                collect_free_names_block(body, bound, free);
            }
            Statement::Scope { body, .. } => collect_free_names_block(body, bound, free),
            Statement::Break { .. } | Statement::Continue { .. } => {}
        }
    }
    if let Some(tail) = &block.tail {
        collect_free_names_expr(tail, bound, free);
    }
    *bound = saved;
}

// A single exhaustive visitor keeps closure capture analysis consistent across AST variants.
#[allow(clippy::too_many_lines)]
fn collect_free_names_expr(
    expression: &Expr,
    bound: &mut std::collections::BTreeSet<String>,
    free: &mut std::collections::BTreeSet<String>,
) {
    match expression {
        Expr::Name { value, .. } => {
            if !bound.contains(value) {
                free.insert(value.clone());
            }
        }
        Expr::InterpolatedString { parts, .. } => {
            for part in parts {
                if let astra_syntax::StringPart::Expression(expression) = part {
                    collect_free_names_expr(expression, bound, free);
                }
            }
        }
        Expr::List { items, .. }
        | Expr::Tuple { items, .. }
        | Expr::Parallel { tasks: items, .. } => {
            for item in items {
                collect_free_names_expr(item, bound, free);
            }
            if let Expr::Parallel {
                limit: Some(limit), ..
            } = expression
            {
                collect_free_names_expr(limit, bound, free);
            }
        }
        Expr::Map { entries, .. } => {
            for (key, value) in entries {
                collect_free_names_expr(key, bound, free);
                collect_free_names_expr(value, bound, free);
            }
        }
        Expr::Group { value, .. }
        | Expr::Unary { value, .. }
        | Expr::Not { value, .. }
        | Expr::Propagate { value, .. } => collect_free_names_expr(value, bound, free),
        Expr::Binary { left, right, .. } => {
            collect_free_names_expr(left, bound, free);
            collect_free_names_expr(right, bound, free);
        }
        Expr::Call {
            callee, arguments, ..
        } => {
            let is_module_call = matches!(
                callee.as_ref(),
                Expr::Member { base, .. }
                    if matches!(
                        base.as_ref(),
                        Expr::Name { value, .. }
                            if matches!(value.as_str(), "prelude" | "text" | "csv" | "json" | "math")
                    )
            );
            if !is_module_call {
                collect_free_names_expr(callee, bound, free);
            }
            for argument in arguments {
                collect_free_names_expr(&argument.value, bound, free);
            }
        }
        Expr::Member { base, .. } => collect_free_names_expr(base, bound, free),
        Expr::Index { base, index, .. } => {
            collect_free_names_expr(base, bound, free);
            collect_free_names_expr(index, bound, free);
        }
        Expr::Catch {
            value,
            binding,
            handler,
            ..
        } => {
            collect_free_names_expr(value, bound, free);
            let saved = bound.clone();
            bound.insert(binding.clone());
            collect_free_names_block(handler, bound, free);
            *bound = saved;
        }
        Expr::Lambda {
            parameters, body, ..
        } => {
            let mut nested_bound = parameters
                .iter()
                .map(|parameter| parameter.name.clone())
                .collect();
            let mut nested_free = std::collections::BTreeSet::new();
            collect_free_names_expr(body, &mut nested_bound, &mut nested_free);
            for name in nested_free {
                if !bound.contains(&name) {
                    free.insert(name);
                }
            }
        }
        Expr::If {
            condition,
            then_block,
            else_branch,
            ..
        } => {
            collect_free_names_expr(condition, bound, free);
            collect_free_names_block(then_block, bound, free);
            if let Some(branch) = else_branch {
                collect_free_names_expr(branch, bound, free);
            }
        }
        Expr::Match { subject, arms, .. } => {
            collect_free_names_expr(subject, bound, free);
            for arm in arms {
                let saved = bound.clone();
                collect_pattern_bindings(&arm.pattern, bound);
                if let Some(guard) = &arm.guard {
                    collect_free_names_expr(guard, bound, free);
                }
                collect_free_names_expr(&arm.value, bound, free);
                *bound = saved;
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
                collect_free_names_expr(limit, bound, free);
            }
            collect_free_names_expr(iterable, bound, free);
            let saved = bound.clone();
            bound.insert(binding.clone());
            collect_free_names_block(body, bound, free);
            *bound = saved;
        }
        Expr::Unsafe { body, .. } | Expr::Comptime { body, .. } | Expr::Block(body) => {
            collect_free_names_block(body, bound, free);
        }
        Expr::Integer { .. }
        | Expr::Float { .. }
        | Expr::String { .. }
        | Expr::Boolean { .. }
        | Expr::None { .. } => {}
    }
}

fn collect_ir_return_types(statements: &[IrStatement], returns: &mut Vec<Option<IrType>>) {
    for statement in statements {
        match statement {
            IrStatement::Return { value, .. } => {
                returns.push(value.as_ref().map(|value| value.ty.clone()));
            }
            IrStatement::If {
                then_body,
                else_body,
                ..
            } => {
                collect_ir_return_types(then_body, returns);
                collect_ir_return_types(else_body, returns);
            }
            IrStatement::While { body, .. }
            | IrStatement::ForEach { body, .. }
            | IrStatement::ForRange { body, .. }
            | IrStatement::Scope { body, .. } => collect_ir_return_types(body, returns),
            _ => {}
        }
    }
}

fn inferred_ir_return_type(statements: &[IrStatement]) -> Option<IrType> {
    let mut returns = Vec::new();
    collect_ir_return_types(statements, &mut returns);
    let inferred = returns.first().cloned().flatten().unwrap_or(IrType::Unit);
    returns
        .iter()
        .all(|result| result.as_ref().unwrap_or(&IrType::Unit) == &inferred)
        .then_some(inferred)
}

fn ir_returns_match(statements: &[IrStatement], expected: &IrType) -> bool {
    let mut returns = Vec::new();
    collect_ir_return_types(statements, &mut returns);
    returns
        .iter()
        .all(|result| result.as_ref().unwrap_or(&IrType::Unit) == expected)
}

fn ir_statement_terminates(statement: &IrStatement) -> bool {
    match statement {
        IrStatement::Return { .. } => true,
        IrStatement::If {
            then_body,
            else_body,
            ..
        } => ir_statements_terminate(then_body) && ir_statements_terminate(else_body),
        _ => false,
    }
}

fn ir_statements_terminate(statements: &[IrStatement]) -> bool {
    statements.iter().any(ir_statement_terminates)
}

fn ir_contains_return(statements: &[IrStatement]) -> bool {
    statements.iter().any(|statement| match statement {
        IrStatement::Return { .. } => true,
        IrStatement::If {
            then_body,
            else_body,
            ..
        } => ir_contains_return(then_body) || ir_contains_return(else_body),
        IrStatement::While { body, .. }
        | IrStatement::ForEach { body, .. }
        | IrStatement::ForRange { body, .. }
        | IrStatement::Scope { body, .. } => ir_contains_return(body),
        _ => false,
    })
}

fn ir_has_return_in_loop(statements: &[IrStatement]) -> bool {
    statements.iter().any(|statement| match statement {
        IrStatement::While { body, .. }
        | IrStatement::ForEach { body, .. }
        | IrStatement::ForRange { body, .. }
        | IrStatement::Scope { body, .. } => ir_contains_return(body),
        IrStatement::If {
            then_body,
            else_body,
            ..
        } => ir_has_return_in_loop(then_body) || ir_has_return_in_loop(else_body),
        _ => false,
    })
}

#[allow(clippy::too_many_lines)]
fn lower_match_pattern(
    pattern: &astra_syntax::Pattern,
    value: TypedExpr,
    ty: &IrType,
    enums: &BTreeMap<String, BTreeMap<String, EnumVariantInfo>>,
) -> Result<(TypedExpr, Vec<(String, TypedExpr)>), Diagnostic> {
    let span = pattern.span();
    let always = || TypedExpr {
        kind: IrExprKind::Bool(true),
        ty: IrType::Bool,
        span,
    };
    let equality = |right: TypedExpr| TypedExpr {
        kind: IrExprKind::Binary {
            op: IrBinaryOp::Eq,
            left: Box::new(value.clone()),
            right: Box::new(right),
        },
        ty: IrType::Bool,
        span,
    };
    match pattern {
        astra_syntax::Pattern::Wildcard { .. } => Ok((always(), Vec::new())),
        astra_syntax::Pattern::None { .. } => {
            if !matches!(ty, IrType::Optional(_)) {
                return Err(Diagnostic::error(
                    "E3005",
                    "None pattern requires an optional subject",
                    span,
                ));
            }
            let is_some = TypedExpr {
                kind: IrExprKind::OptionalIsSome(Box::new(value)),
                ty: IrType::Bool,
                span,
            };
            Ok((
                TypedExpr {
                    kind: IrExprKind::Not(Box::new(is_some)),
                    ty: IrType::Bool,
                    span,
                },
                Vec::new(),
            ))
        }
        astra_syntax::Pattern::Binding { name, .. } => Ok((always(), vec![(name.clone(), value)])),
        astra_syntax::Pattern::Boolean { value: literal, .. } if *ty == IrType::Bool => Ok((
            equality(TypedExpr {
                kind: IrExprKind::Bool(*literal),
                ty: IrType::Bool,
                span,
            }),
            Vec::new(),
        )),
        astra_syntax::Pattern::Integer { value: literal, .. } if *ty == IrType::Int => {
            let clean = literal.replace('_', "");
            let parsed = clean.strip_prefix("0x").map_or_else(
                || {
                    clean.strip_prefix("0b").map_or_else(
                        || clean.parse::<i64>().ok(),
                        |digits| i64::from_str_radix(digits, 2).ok(),
                    )
                },
                |digits| i64::from_str_radix(digits, 16).ok(),
            );
            let Some(parsed) = parsed else {
                return Err(Diagnostic::error(
                    "E3003",
                    "match integer pattern is outside the supported range",
                    span,
                ));
            };
            Ok((
                equality(TypedExpr {
                    kind: IrExprKind::Int(parsed),
                    ty: IrType::Int,
                    span,
                }),
                Vec::new(),
            ))
        }
        astra_syntax::Pattern::Float { value: literal, .. } if *ty == IrType::Float => {
            if literal.parse::<f64>().is_err() {
                return Err(Diagnostic::error(
                    "E3003",
                    "invalid floating-point match pattern",
                    span,
                ));
            }
            Ok((
                equality(TypedExpr {
                    kind: IrExprKind::Float(literal.clone()),
                    ty: IrType::Float,
                    span,
                }),
                Vec::new(),
            ))
        }
        astra_syntax::Pattern::String {
            kind,
            value: literal,
            ..
        } if *ty == IrType::Str => Ok((
            equality(TypedExpr {
                kind: IrExprKind::Str(decode_string(*kind, literal)),
                ty: IrType::Str,
                span,
            }),
            Vec::new(),
        )),
        astra_syntax::Pattern::Variant {
            name, arguments, ..
        } => {
            if let IrType::Optional(inner) = ty {
                if name != "Some" || arguments.len() != 1 {
                    return Err(Diagnostic::error(
                        "E3005",
                        "optional values support only Some(payload) patterns",
                        span,
                    ));
                }
                let is_some = TypedExpr {
                    kind: IrExprKind::OptionalIsSome(Box::new(value.clone())),
                    ty: IrType::Bool,
                    span,
                };
                let payload = TypedExpr {
                    kind: IrExprKind::OptionalPayload(Box::new(value)),
                    ty: inner.as_ref().clone(),
                    span: arguments[0].span(),
                };
                let (nested_condition, bindings) =
                    lower_match_pattern(&arguments[0], payload, inner, enums)?;
                let condition = TypedExpr {
                    kind: IrExprKind::Binary {
                        op: IrBinaryOp::And,
                        left: Box::new(is_some),
                        right: Box::new(nested_condition),
                    },
                    ty: IrType::Bool,
                    span,
                };
                return Ok((condition, bindings));
            }
            let IrType::Enum(enum_name) = ty else {
                return Err(Diagnostic::error(
                    "E3005",
                    "enum variant pattern requires an enum subject",
                    span,
                ));
            };
            let Some(variant_info) = enums.get(enum_name).and_then(|variants| variants.get(name))
            else {
                return Err(Diagnostic::error(
                    "E3004",
                    format!("unknown enum variant '{enum_name}.{name}'"),
                    span,
                ));
            };
            if arguments.len() != variant_info.payload.len() {
                return Err(Diagnostic::error(
                    "E3005",
                    format!(
                        "variant pattern '{name}' expects {} payload patterns, received {}",
                        variant_info.payload.len(),
                        arguments.len()
                    ),
                    span,
                ));
            }
            let mut conditions = vec![TypedExpr {
                kind: IrExprKind::EnumIs {
                    value: Box::new(value.clone()),
                    enum_name: enum_name.clone(),
                    variant: name.clone(),
                },
                ty: IrType::Bool,
                span,
            }];
            let mut bindings = Vec::new();
            for (index, (argument, payload_info)) in
                arguments.iter().zip(&variant_info.payload).enumerate()
            {
                let payload_value = TypedExpr {
                    kind: IrExprKind::EnumPayload {
                        value: Box::new(value.clone()),
                        index,
                    },
                    ty: payload_info.ty.clone(),
                    span: argument.span(),
                };
                let (condition, mut nested_bindings) =
                    lower_match_pattern(argument, payload_value, &payload_info.ty, enums)?;
                conditions.push(condition);
                bindings.append(&mut nested_bindings);
            }
            let condition = conditions
                .into_iter()
                .reduce(|left, right| TypedExpr {
                    kind: IrExprKind::Binary {
                        op: IrBinaryOp::And,
                        left: Box::new(left),
                        right: Box::new(right),
                    },
                    ty: IrType::Bool,
                    span,
                })
                .unwrap_or_else(always);
            Ok((condition, bindings))
        }
        astra_syntax::Pattern::Tuple { items, .. } => {
            let IrType::Tuple(types) = ty else {
                return Err(Diagnostic::error(
                    "E3005",
                    "tuple pattern requires a tuple subject",
                    span,
                ));
            };
            if items.len() != types.len() {
                return Err(Diagnostic::error(
                    "E3005",
                    "tuple pattern arity does not match the subject",
                    span,
                ));
            }
            let mut conditions = Vec::with_capacity(items.len());
            let mut bindings = Vec::new();
            for (index, (item, item_type)) in items.iter().zip(types).enumerate() {
                let item_value = TypedExpr {
                    kind: IrExprKind::TupleIndex {
                        tuple: Box::new(value.clone()),
                        index,
                    },
                    ty: item_type.clone(),
                    span: item.span(),
                };
                let (condition, mut item_bindings) =
                    lower_match_pattern(item, item_value, item_type, enums)?;
                conditions.push(condition);
                bindings.append(&mut item_bindings);
            }
            let condition = conditions
                .into_iter()
                .reduce(|left, right| TypedExpr {
                    kind: IrExprKind::Binary {
                        op: IrBinaryOp::And,
                        left: Box::new(left),
                        right: Box::new(right),
                    },
                    ty: IrType::Bool,
                    span,
                })
                .unwrap_or_else(always);
            Ok((condition, bindings))
        }
        _ => Err(Diagnostic::error(
            "E3001",
            "this match pattern is not yet supported by the Phase 3 runtime",
            span,
        )),
    }
}

impl Builder<'_> {
    fn infer_expression_type(&self, expression: &Expr) -> Option<IrType> {
        match expression {
            Expr::Integer { .. } => Some(IrType::Int),
            Expr::Float { .. } => Some(IrType::Float),
            Expr::String { .. } => Some(IrType::Str),
            Expr::Boolean { .. } | Expr::Not { .. } => Some(IrType::Bool),
            Expr::Name { value, .. } => self.locals.get(value).map(|(_, ty, _)| ty.clone()),
            Expr::Group { value, .. } | Expr::Unary { value, .. } => {
                self.infer_expression_type(value)
            }
            Expr::List { items, .. } => {
                let first = items.first()?;
                let element = self.infer_expression_type(first)?;
                items
                    .iter()
                    .skip(1)
                    .all(|item| self.infer_expression_type(item).as_ref() == Some(&element))
                    .then_some(IrType::List(Box::new(element)))
            }
            Expr::Tuple { items, .. } => items
                .iter()
                .map(|item| self.infer_expression_type(item))
                .collect::<Option<Vec<_>>>()
                .map(IrType::Tuple),
            Expr::Map { entries, .. } => {
                let (first_key, first_value) = entries.first()?;
                let key = self.infer_expression_type(first_key)?;
                let value = self.infer_expression_type(first_value)?;
                if !matches!(key, IrType::Int | IrType::Bool | IrType::Str) {
                    return None;
                }
                entries
                    .iter()
                    .skip(1)
                    .all(|(k, v)| {
                        self.infer_expression_type(k).as_ref() == Some(&key)
                            && self.infer_expression_type(v).as_ref() == Some(&value)
                    })
                    .then_some(IrType::Map(Box::new(key), Box::new(value)))
            }
            Expr::Member { base, name, .. } => {
                let IrType::Record(record_name) = self.infer_expression_type(base)? else {
                    return None;
                };
                self.records
                    .get(&record_name)?
                    .fields
                    .iter()
                    .find(|field| field.name == *name)
                    .map(|field| field.ty.clone())
            }
            Expr::Call { callee, .. } => match callee.as_ref() {
                Expr::Name { value, .. } => self
                    .signatures
                    .get(value)
                    .map(|signature| signature.result.clone())
                    .or_else(|| match self.locals.get(value).map(|(_, ty, _)| ty) {
                        Some(IrType::Function { result, .. }) => Some((**result).clone()),
                        _ => None,
                    }),
                Expr::Member { base, name, .. } => match base.as_ref() {
                    Expr::Name { value: alias, .. } => self
                        .signatures
                        .get(&format!("{alias}_{name}"))
                        .map(|signature| signature.result.clone()),
                    _ => None,
                },
                _ => None,
            },
            Expr::Index { base, .. } => match self.infer_expression_type(base)? {
                IrType::List(element) => Some(*element),
                IrType::Map(_, value) => Some(*value),
                IrType::Tuple(items)
                    if !items.is_empty() && items.iter().all(|item| item == &items[0]) =>
                {
                    Some(items[0].clone())
                }
                _ => None,
            },
            _ => None,
        }
    }

    fn lower_named_call(
        &mut self,
        name: &str,
        arguments: &[astra_syntax::ast::Argument],
        span: Span,
    ) -> Option<(IrExprKind, IrType)> {
        let Some(signature) = self.signatures.get(name).cloned() else {
            self.diagnostics.push(Diagnostic::error(
                "E3004",
                format!("unknown function '{name}' in IR"),
                span,
            ));
            return None;
        };
        if arguments.len() != signature.parameters.len() {
            self.diagnostics.push(Diagnostic::error(
                "E3006",
                "wrong number of function arguments",
                span,
            ));
            return None;
        }
        let lowered = arguments
            .iter()
            .zip(&signature.parameters)
            .map(|(argument, expected)| self.expression_expected(&argument.value, Some(expected)))
            .collect::<Option<Vec<_>>>()?;
        if lowered
            .iter()
            .zip(&signature.parameters)
            .any(|(argument, expected)| &argument.ty != expected)
        {
            self.diagnostics.push(Diagnostic::error(
                "E3005",
                "function argument type mismatch",
                span,
            ));
            return None;
        }
        Some((
            IrExprKind::Call {
                function: name.to_owned(),
                arguments: lowered,
            },
            signature.result,
        ))
    }

    fn value_block(
        &mut self,
        block: &Block,
        expected: Option<&IrType>,
    ) -> Option<(Vec<IrStatement>, TypedExpr)> {
        let saved_locals = self.locals.clone();
        let mut statements = Vec::new();
        for statement in &block.statements {
            match statement {
                Statement::Let { .. }
                | Statement::Assignment { .. }
                | Statement::Expression { .. } => {
                    if let Some(lowered) = self.statement(statement) {
                        statements.push(lowered);
                    } else {
                        self.locals = saved_locals;
                        return None;
                    }
                }
                _ => {
                    self.diagnostics.push(Diagnostic::error(
                        "E3001",
                        "if branches currently support local bindings and expression statements only",
                        stmt_span(statement),
                    ));
                    self.locals = saved_locals;
                    return None;
                }
            }
        }
        let Some(tail) = block.tail.as_ref() else {
            self.diagnostics.push(Diagnostic::error(
                "E3001",
                "value-producing if branch requires a tail expression",
                block.span,
            ));
            self.locals = saved_locals;
            return None;
        };
        let value = self.expression_expected(tail, expected);
        self.locals = saved_locals;
        value.map(|value| (statements, value))
    }

    fn statement_block(&mut self, block: &Block) -> Option<Vec<IrStatement>> {
        let saved_locals = self.locals.clone();
        let mut statements = Vec::new();
        for statement in &block.statements {
            let Some(lowered) = self.statement(statement) else {
                self.locals = saved_locals;
                return None;
            };
            statements.push(lowered);
        }
        if let Some(tail) = block.tail.as_ref() {
            if let Expr::If {
                condition,
                then_block,
                else_branch,
                ..
            } = tail.as_ref()
            {
                let Some(statement) =
                    self.if_statement(condition, then_block, else_branch.as_deref(), tail.span())
                else {
                    self.locals = saved_locals;
                    return None;
                };
                statements.push(statement);
            } else {
                let value = self.expression(tail);
                let Some(value) = value else {
                    self.locals = saved_locals;
                    return None;
                };
                statements.push(IrStatement::Evaluate {
                    value,
                    span: tail.span(),
                });
            }
        }
        self.locals = saved_locals;
        Some(statements)
    }

    fn if_statement(
        &mut self,
        condition: &Expr,
        then_block: &Block,
        else_branch: Option<&Expr>,
        span: Span,
    ) -> Option<IrStatement> {
        let condition = self.expression(condition)?;
        if condition.ty != IrType::Bool {
            self.diagnostics.push(Diagnostic::error(
                "E3005",
                "if condition must be Bool",
                span,
            ));
            return None;
        }
        let then_body = self.statement_block(then_block)?;
        let else_body = match else_branch {
            Some(Expr::Block(block)) => self.statement_block(block)?,
            Some(Expr::If {
                condition,
                then_block,
                else_branch,
                span,
            }) => {
                vec![self.if_statement(condition, then_block, else_branch.as_deref(), *span)?]
            }
            Some(expression) => vec![IrStatement::Evaluate {
                value: self.expression(expression)?,
                span: expression.span(),
            }],
            None => Vec::new(),
        };
        Some(IrStatement::If {
            condition,
            then_body: vec![IrStatement::Scope {
                body: then_body,
                span,
            }],
            else_body: vec![IrStatement::Scope {
                body: else_body,
                span,
            }],
            span,
        })
    }

    fn while_statement(
        &mut self,
        condition: &Expr,
        body: &Block,
        span: Span,
    ) -> Option<IrStatement> {
        let condition = self.expression(condition)?;
        if condition.ty != IrType::Bool {
            self.diagnostics.push(Diagnostic::error(
                "E3005",
                "while condition must be Bool",
                span,
            ));
            return None;
        }
        self.loop_depth += 1;
        let lowered_body = self.statement_block(body);
        self.loop_depth -= 1;
        let body = lowered_body?;
        Some(IrStatement::While {
            condition,
            body,
            span,
        })
    }

    fn for_range_statement(
        &mut self,
        binding: &str,
        iterable: &Expr,
        body: &Block,
        span: Span,
    ) -> Option<IrStatement> {
        let Expr::Binary {
            left,
            operator,
            right,
            ..
        } = iterable
        else {
            return self.for_each_statement(binding, iterable, body, span);
        };
        if !matches!(
            operator,
            BinaryOperator::Range | BinaryOperator::InclusiveRange
        ) {
            return self.for_each_statement(binding, iterable, body, span);
        }
        let inclusive = match operator {
            BinaryOperator::Range => false,
            BinaryOperator::InclusiveRange => true,
            _ => {
                self.diagnostics.push(Diagnostic::error(
                    "E3001",
                    "the Phase 3 for-loop currently requires an integer range",
                    iterable.span(),
                ));
                return None;
            }
        };
        let start = self.expression(left)?;
        let end = self.expression(right)?;
        if start.ty != IrType::Int || end.ty != IrType::Int {
            self.diagnostics.push(Diagnostic::error(
                "E3005",
                "for-loop range bounds must both be Int",
                iterable.span(),
            ));
            return None;
        }
        let saved_locals = self.locals.clone();
        let binding_slot = self.local_types.len();
        self.local_types.push(IrType::Int);
        let end_slot = self.local_types.len();
        self.local_types.push(IrType::Int);
        self.locals
            .insert(binding.to_owned(), (binding_slot, IrType::Int, false));
        self.loop_depth += 1;
        let lowered_body = self.statement_block(body);
        self.loop_depth -= 1;
        self.locals = saved_locals;
        Some(IrStatement::ForRange {
            binding_slot,
            end_slot,
            start,
            end,
            inclusive,
            body: vec![IrStatement::Scope {
                body: lowered_body?,
                span: body.span,
            }],
            span,
        })
    }

    fn for_each_statement(
        &mut self,
        binding: &str,
        iterable: &Expr,
        body: &Block,
        span: Span,
    ) -> Option<IrStatement> {
        let iterable = self.expression(iterable)?;
        let iterable = match &iterable.ty {
            IrType::List(_) => iterable,
            IrType::Map(key, value) => TypedExpr {
                kind: IrExprKind::MapEntries(Box::new(iterable.clone())),
                ty: IrType::List(Box::new(IrType::Tuple(vec![
                    (**key).clone(),
                    (**value).clone(),
                ]))),
                span: iterable.span,
            },
            IrType::Set(element) => TypedExpr {
                kind: IrExprKind::SetValues(Box::new(iterable.clone())),
                ty: IrType::List(element.clone()),
                span: iterable.span,
            },
            _ => {
                self.diagnostics.push(Diagnostic::error(
                    "E3005",
                    "for-loop iterable must be a List, Map, Set, or an integer range",
                    iterable.span,
                ));
                return None;
            }
        };
        let IrType::List(element_type) = &iterable.ty else {
            unreachable!("list and map iterables lower to a list of loop values")
        };
        let saved_locals = self.locals.clone();
        let binding_slot = self.local_types.len();
        self.local_types.push((**element_type).clone());
        let list_slot = self.local_types.len();
        self.local_types.push(iterable.ty.clone());
        let index_slot = self.local_types.len();
        self.local_types.push(IrType::Int);
        self.locals.insert(
            binding.to_owned(),
            (binding_slot, (**element_type).clone(), false),
        );
        self.loop_depth += 1;
        let lowered_body = self.statement_block(body);
        self.loop_depth -= 1;
        self.locals = saved_locals;
        Some(IrStatement::ForEach {
            binding_slot,
            list_slot,
            index_slot,
            iterable,
            body: vec![IrStatement::Scope {
                body: lowered_body?,
                span: body.span,
            }],
            span,
        })
    }

    // Keep the shared assignment dispatcher together so list/map/local checks stay consistent.
    #[allow(clippy::too_many_lines)]
    fn assignment_statement(
        &mut self,
        target: &Expr,
        operator: astra_syntax::Punct,
        expression: &Expr,
        span: Span,
    ) -> Option<IrStatement> {
        if operator != astra_syntax::Punct::Eq {
            let Expr::Name { value: name, .. } = target else {
                self.diagnostics.push(Diagnostic::error(
                    "E3001",
                    "Phase 3 compound assignment currently supports mutable local variables only",
                    target.span(),
                ));
                return None;
            };
            let Some((slot, expected, mutable)) = self.locals.get(name).cloned() else {
                self.diagnostics.push(Diagnostic::error(
                    "E3004",
                    format!("unknown local '{name}' in IR"),
                    target.span(),
                ));
                return None;
            };
            if !mutable {
                self.diagnostics.push(Diagnostic::error(
                    "E3006",
                    format!("cannot assign to immutable local '{name}'"),
                    span,
                ));
                return None;
            }
            if !matches!(expected, IrType::Int | IrType::Float) {
                self.diagnostics.push(Diagnostic::error(
                    "E3005",
                    "Phase 3 compound assignment requires an Int or Float local",
                    span,
                ));
                return None;
            }
            if expected == IrType::Int && operator == astra_syntax::Punct::SlashEq {
                self.diagnostics.push(Diagnostic::error(
                    "E3005",
                    "operator /= produces Float and cannot be assigned to an Int local",
                    span,
                ));
                return None;
            }
            if expected == IrType::Float && operator == astra_syntax::Punct::SlashSlashEq {
                self.diagnostics.push(Diagnostic::error(
                    "E3005",
                    "integer division compound assignment requires Int",
                    span,
                ));
                return None;
            }
            let op = match operator {
                astra_syntax::Punct::PlusEq => IrBinaryOp::Add,
                astra_syntax::Punct::MinusEq => IrBinaryOp::Sub,
                astra_syntax::Punct::StarEq => IrBinaryOp::Mul,
                astra_syntax::Punct::SlashEq => IrBinaryOp::Div,
                astra_syntax::Punct::SlashSlashEq => IrBinaryOp::IntDiv,
                astra_syntax::Punct::PercentEq => IrBinaryOp::Rem,
                _ => {
                    self.diagnostics.push(Diagnostic::error(
                        "E3005",
                        "unsupported compound assignment operator in Phase 3",
                        span,
                    ));
                    return None;
                }
            };
            let right = self.expression(expression)?;
            if right.ty != expected {
                self.diagnostics.push(Diagnostic::error(
                    "E3002",
                    "compound assignment value does not match local type",
                    span,
                ));
                return None;
            }
            let value = TypedExpr {
                kind: IrExprKind::Binary {
                    op,
                    left: Box::new(TypedExpr {
                        kind: IrExprKind::Local(slot),
                        ty: expected.clone(),
                        span: target.span(),
                    }),
                    right: Box::new(right),
                },
                ty: expected,
                span,
            };
            return Some(IrStatement::Assign { slot, value, span });
        }
        if let Expr::Member { base, name, .. } = target {
            let Expr::Name {
                value: local_name, ..
            } = base.as_ref()
            else {
                self.diagnostics.push(Diagnostic::error(
                    "E3001",
                    "record field mutation requires a direct named local record",
                    target.span(),
                ));
                return None;
            };
            let Some((slot, record_type, mutable)) = self.locals.get(local_name).cloned() else {
                self.diagnostics.push(Diagnostic::error(
                    "E3004",
                    format!("unknown local '{local_name}' in IR"),
                    target.span(),
                ));
                return None;
            };
            if !mutable {
                self.diagnostics.push(Diagnostic::error(
                    "E3006",
                    format!("cannot mutate record through immutable local '{local_name}'"),
                    span,
                ));
                return None;
            }
            let IrType::Record(record_name) = record_type else {
                self.diagnostics.push(Diagnostic::error(
                    "E3005",
                    "field assignment requires a record local",
                    target.span(),
                ));
                return None;
            };
            let Some((index, field_type)) = self.records.get(&record_name).and_then(|record| {
                record
                    .fields
                    .iter()
                    .enumerate()
                    .find(|(_, field)| field.name == *name)
                    .map(|(index, field)| (index, field.ty.clone()))
            }) else {
                self.diagnostics.push(Diagnostic::error(
                    "E3004",
                    format!("record '{record_name}' has no field '{name}'"),
                    target.span(),
                ));
                return None;
            };
            let value = self.expression_expected(expression, Some(&field_type))?;
            if value.ty != field_type {
                self.diagnostics.push(Diagnostic::error(
                    "E3002",
                    "assigned value does not match record field type",
                    span,
                ));
                return None;
            }
            return Some(IrStatement::RecordSet {
                slot,
                record_name,
                index,
                value,
                span,
            });
        }
        if let Expr::Index { base, index, .. } = target {
            let Expr::Name { value: name, .. } = base.as_ref() else {
                self.diagnostics.push(Diagnostic::error(
                    "E3001",
                    "list mutation requires a named local list",
                    target.span(),
                ));
                return None;
            };
            let Some((slot, list_type, mutable)) = self.locals.get(name).cloned() else {
                self.diagnostics.push(Diagnostic::error(
                    "E3004",
                    format!("unknown local '{name}' in IR"),
                    target.span(),
                ));
                return None;
            };
            if !mutable {
                self.diagnostics.push(Diagnostic::error(
                    "E3006",
                    format!("cannot mutate collection through immutable local '{name}'"),
                    span,
                ));
                return None;
            }
            if let IrType::Map(key_type, value_type) = list_type {
                let key = self.expression(index)?;
                if key.ty != *key_type {
                    self.diagnostics.push(Diagnostic::error(
                        "E3005",
                        "map assignment key type does not match map key type",
                        key.span,
                    ));
                    return None;
                }
                let value = self.expression(expression)?;
                if value.ty != *value_type {
                    self.diagnostics.push(Diagnostic::error(
                        "E3002",
                        "assigned value does not match map value type",
                        span,
                    ));
                    return None;
                }
                return Some(IrStatement::MapSet {
                    slot,
                    key,
                    value,
                    span,
                });
            }
            let IrType::List(element_type) = list_type else {
                self.diagnostics.push(Diagnostic::error(
                    "E3005",
                    "indexed assignment requires a List or Map",
                    target.span(),
                ));
                return None;
            };
            let index = self.expression(index)?;
            if index.ty != IrType::Int {
                self.diagnostics.push(Diagnostic::error(
                    "E3005",
                    "list index must be Int",
                    index.span,
                ));
                return None;
            }
            let value = self.expression(expression)?;
            if value.ty != *element_type {
                self.diagnostics.push(Diagnostic::error(
                    "E3002",
                    "assigned value does not match list element type",
                    span,
                ));
                return None;
            }
            return Some(IrStatement::ListSet {
                slot,
                index,
                value,
                span,
            });
        }
        let Expr::Name { value: name, .. } = target else {
            self.diagnostics.push(Diagnostic::error(
                "E3001",
                "only local-variable, list-index, or map-index assignment is supported by the Phase 3 IR lowerer",
                target.span(),
            ));
            return None;
        };
        let Some((slot, expected, mutable)) = self.locals.get(name).cloned() else {
            self.diagnostics.push(Diagnostic::error(
                "E3004",
                format!("unknown local '{name}' in IR"),
                target.span(),
            ));
            return None;
        };
        if !mutable {
            self.diagnostics.push(Diagnostic::error(
                "E3006",
                format!("cannot assign to immutable local '{name}'"),
                span,
            ));
            return None;
        }
        let value = self.expression_expected(expression, Some(&expected))?;
        if value.ty != expected {
            self.diagnostics.push(Diagnostic::error(
                "E3002",
                "assignment value does not match local type",
                span,
            ));
            return None;
        }
        Some(IrStatement::Assign { slot, value, span })
    }

    // Keep AST statement dispatch centralized so unsupported syntax follows one diagnostic path.
    #[allow(clippy::too_many_lines)]
    fn statement(&mut self, s: &Statement) -> Option<IrStatement> {
        match s {
            Statement::Let {
                mutable,
                name,
                annotation,
                value,
                span,
            } => {
                let expected_annotation = annotation
                    .as_ref()
                    .and_then(|ty| lower_type(ty, self.enums, self.records));
                let value = if matches!(value, Expr::Map { entries, .. } if entries.is_empty()) {
                    let Some(ty @ IrType::Map(_, _)) = annotation
                        .as_ref()
                        .and_then(|ty| lower_type(ty, self.enums, self.records))
                    else {
                        self.diagnostics.push(Diagnostic::error(
                            "E3005",
                            "empty map literals require an explicit Map<K, V> annotation",
                            *span,
                        ));
                        return None;
                    };
                    TypedExpr {
                        kind: IrExprKind::Map(Vec::new()),
                        ty,
                        span: value.span(),
                    }
                } else if matches!(value, Expr::List { items, .. } if items.is_empty()) {
                    let Some(ty @ IrType::List(_)) = annotation
                        .as_ref()
                        .and_then(|ty| lower_type(ty, self.enums, self.records))
                    else {
                        self.diagnostics.push(Diagnostic::error(
                            "E3005",
                            "empty list literals require an explicit List<T> annotation",
                            *span,
                        ));
                        return None;
                    };
                    TypedExpr {
                        kind: IrExprKind::List(Vec::new()),
                        ty,
                        span: value.span(),
                    }
                } else {
                    self.expression_expected(value, expected_annotation.as_ref())?
                };
                if annotation.as_ref().is_some_and(|a| {
                    lower_type(a, self.enums, self.records).as_ref() != Some(&value.ty)
                }) {
                    self.diagnostics.push(Diagnostic::error(
                        "E3002",
                        "binding annotation does not match initializer",
                        *span,
                    ));
                    return None;
                }
                let slot = self.local_types.len();
                self.local_types.push(value.ty.clone());
                self.locals
                    .insert(name.clone(), (slot, value.ty.clone(), *mutable));
                Some(IrStatement::Let {
                    slot,
                    value,
                    span: *span,
                })
            }
            Statement::Break { span } => {
                if self.loop_depth == 0 {
                    self.diagnostics.push(Diagnostic::error(
                        "E3009",
                        "break is only valid inside a loop",
                        *span,
                    ));
                    None
                } else {
                    Some(IrStatement::Break { span: *span })
                }
            }
            Statement::Continue { span } => {
                if self.loop_depth == 0 {
                    self.diagnostics.push(Diagnostic::error(
                        "E3010",
                        "continue is only valid inside a loop",
                        *span,
                    ));
                    None
                } else {
                    Some(IrStatement::Continue { span: *span })
                }
            }
            Statement::Assert { condition, span } => {
                let condition = self.expression(condition)?;
                if condition.ty != IrType::Bool {
                    self.diagnostics.push(Diagnostic::error(
                        "E3005",
                        "assert condition must be Bool",
                        *span,
                    ));
                    return None;
                }
                Some(IrStatement::Assert {
                    condition,
                    span: *span,
                })
            }
            Statement::While {
                condition,
                body,
                span,
            } => self.while_statement(condition, body, *span),
            Statement::For {
                binding,
                iterable,
                body,
                span,
            } => self.for_range_statement(binding, iterable, body, *span),
            Statement::Assignment {
                target,
                operator,
                value,
                span,
            } => self.assignment_statement(target, *operator, value, *span),
            Statement::Return { value, span } => {
                let expected_result = self.return_value_type();
                let value = value
                    .as_ref()
                    .and_then(|v| self.expression_expected(v, Some(&expected_result)));
                if self.check_return_type
                    && value.as_ref().map_or(IrType::Unit, |v| v.ty.clone()) != expected_result
                {
                    self.diagnostics.push(Diagnostic::error(
                        "E3002",
                        "return value does not match function result type",
                        *span,
                    ));
                    return None;
                }
                let value = value.map(|value| {
                    if let IrType::Fallible(inner) = &self.result_type {
                        TypedExpr {
                            kind: IrExprKind::FallibleOk(Box::new(value.clone())),
                            ty: IrType::Fallible(inner.clone()),
                            span: *span,
                        }
                    } else {
                        value
                    }
                });
                Some(IrStatement::Return { value, span: *span })
            }
            Statement::Fail { value, span } => {
                if !matches!(&self.result_type, IrType::Fallible(_)) {
                    self.diagnostics.push(Diagnostic::error(
                        "E3001",
                        "fail requires a fallible function result type",
                        *span,
                    ));
                    return None;
                }
                let value = self.expression(value)?;
                if !matches!(value.ty, IrType::Str | IrType::Error) {
                    self.diagnostics.push(Diagnostic::error(
                        "E3001",
                        "fail expects a Str message or Error value",
                        *span,
                    ));
                    return None;
                }
                Some(IrStatement::Fail { value, span: *span })
            }
            Statement::Defer { value, span } => Some(IrStatement::Defer {
                value: self.expression(value)?,
                span: *span,
            }),
            Statement::Scope { body, span, .. } => Some(IrStatement::Scope {
                body: self.statement_block(body)?,
                span: *span,
            }),
            Statement::Expression {
                value:
                    Expr::If {
                        condition,
                        then_block,
                        else_branch,
                        ..
                    },
                span,
            } => self.if_statement(condition, then_block, else_branch.as_deref(), *span),
            Statement::Expression { value, span } => Some(IrStatement::Evaluate {
                value: self.expression(value)?,
                span: *span,
            }),
        }
    }
    fn expression(&mut self, e: &Expr) -> Option<TypedExpr> {
        self.expression_expected(e, None)
    }

    fn return_value_type(&self) -> IrType {
        match &self.result_type {
            IrType::Fallible(inner) => inner.as_ref().clone(),
            other => other.clone(),
        }
    }

    fn catch_expression(
        &mut self,
        value: &Expr,
        binding: &str,
        handler: &Block,
        expected: Option<&IrType>,
        span: Span,
    ) -> Option<TypedExpr> {
        let value = self.expression(value)?;
        let IrType::Fallible(success_type) = &value.ty else {
            self.diagnostics.push(Diagnostic::error(
                "E3001",
                "catch requires a fallible value",
                span,
            ));
            return None;
        };
        let success_type = success_type.as_ref().clone();
        let output_type = match expected {
            Some(IrType::Fallible(inner)) => inner.as_ref().clone(),
            Some(other) => other.clone(),
            None => success_type.clone(),
        };
        if output_type != success_type {
            self.diagnostics.push(Diagnostic::error(
                "E3002",
                "catch result type does not match the fallible success payload",
                span,
            ));
            return None;
        }

        let saved_locals = self.locals.clone();
        let value_slot = self.local_types.len();
        self.local_types.push(value.ty.clone());
        let error_slot = self.local_types.len();
        self.local_types.push(IrType::Error);
        self.locals
            .insert(binding.to_owned(), (error_slot, IrType::Error, false));

        let mut handler_statements = Vec::new();
        for statement in &handler.statements {
            let Some(lowered) = self.statement(statement) else {
                self.locals = saved_locals;
                return None;
            };
            handler_statements.push(lowered);
        }
        let handler_value = if let Some(tail) = &handler.tail {
            let Some(value) = self.expression_expected(tail, Some(&output_type)) else {
                self.locals = saved_locals;
                return None;
            };
            if value.ty != output_type {
                self.diagnostics.push(Diagnostic::error(
                    "E3002",
                    "catch handler result does not match its success payload type",
                    tail.span(),
                ));
                self.locals = saved_locals;
                return None;
            }
            value
        } else if handler.statements.last().is_some_and(|statement| {
            matches!(statement, Statement::Return { .. } | Statement::Fail { .. })
        }) {
            TypedExpr {
                kind: IrExprKind::Trap,
                ty: output_type.clone(),
                span: handler.span,
            }
        } else {
            self.diagnostics.push(Diagnostic::error(
                "E3001",
                "catch handler requires a result expression or a terminating return/fail",
                handler.span,
            ));
            self.locals = saved_locals;
            return None;
        };
        self.locals = saved_locals;
        Some(TypedExpr {
            kind: IrExprKind::Catch {
                value: Box::new(value),
                value_slot,
                error_slot,
                handler_statements,
                handler_value: Box::new(handler_value),
            },
            ty: output_type,
            span,
        })
    }

    // Keep AST-to-IR dispatch together so expected types and unsupported syntax share one path.
    #[allow(clippy::too_many_lines)]
    fn expression_expected(&mut self, e: &Expr, expected: Option<&IrType>) -> Option<TypedExpr> {
        let span = e.span();
        let (kind, ty) = match e {
            Expr::Integer { value, .. } => {
                let clean = value.replace('_', "");
                let parsed = clean.strip_prefix("0x").map_or_else(
                    || {
                        clean
                            .strip_prefix("0b")
                            .map_or_else(|| clean.parse().ok(), |v| i64::from_str_radix(v, 2).ok())
                    },
                    |v| i64::from_str_radix(v, 16).ok(),
                );
                let Some(n) = parsed else {
                    self.diagnostics.push(Diagnostic::error(
                        "E3003",
                        "integer literal is outside the supported 64-bit range",
                        span,
                    ));
                    return None;
                };
                (IrExprKind::Int(n), IrType::Int)
            }
            Expr::Float { value, .. } => (IrExprKind::Float(value.clone()), IrType::Float),
            Expr::Boolean { value, .. } => (IrExprKind::Bool(*value), IrType::Bool),
            Expr::String { kind, value, .. } => {
                (IrExprKind::Str(decode_string(*kind, value)), IrType::Str)
            }
            Expr::InterpolatedString { parts, .. } => {
                let mut lowered = Vec::new();
                for part in parts {
                    match part {
                        astra_syntax::StringPart::Text(text) => lowered.push(TypedExpr {
                            kind: IrExprKind::Str(decode_string(
                                StringKind::Quoted,
                                &format!("\"{text}\""),
                            )),
                            ty: IrType::Str,
                            span,
                        }),
                        astra_syntax::StringPart::Expression(expression) => {
                            let value = self.expression(expression)?;
                            if !matches!(
                                value.ty,
                                IrType::Str | IrType::Int | IrType::Float | IrType::Bool
                            ) {
                                self.diagnostics.push(Diagnostic::error(
                                    "E3012", "string interpolation supports only Str, Int, Float, and Bool values", expression.span(),
                                ));
                                return None;
                            }
                            lowered.push(value);
                        }
                    }
                }
                (IrExprKind::Interpolate(lowered), IrType::Str)
            }
            Expr::None { .. } => {
                let Some(IrType::Optional(_)) = expected else {
                    self.diagnostics.push(Diagnostic::error(
                        "E3005",
                        "None requires an expected optional type",
                        span,
                    ));
                    return None;
                };
                (
                    IrExprKind::OptionalNone,
                    expected.cloned().expect("checked optional expected type"),
                )
            }
            Expr::Catch {
                value,
                binding,
                handler,
                ..
            } => return self.catch_expression(value, binding, handler, expected, span),
            Expr::Propagate { value, .. } => {
                let propagated = self.expression(value)?;
                match &propagated.ty {
                    IrType::Fallible(inner) => {
                        let inner_type = inner.as_ref().clone();
                        if !matches!(&self.result_type, IrType::Fallible(_)) {
                            self.diagnostics.push(Diagnostic::error(
                                "E3001",
                                "? on a fallible value requires an enclosing fallible function",
                                span,
                            ));
                            return None;
                        }
                        (
                            IrExprKind::FalliblePropagate(Box::new(propagated)),
                            inner_type,
                        )
                    }
                    IrType::Optional(inner) => {
                        let inner_type = inner.as_ref().clone();
                        if !matches!(&self.result_type, IrType::Optional(_)) {
                            self.diagnostics.push(Diagnostic::error(
                                "E3001",
                                "? on an optional value requires an enclosing optional function",
                                span,
                            ));
                            return None;
                        }
                        (
                            IrExprKind::OptionalPropagate(Box::new(propagated)),
                            inner_type,
                        )
                    }
                    _ => {
                        self.diagnostics.push(Diagnostic::error(
                            "E3001",
                            "? requires a fallible or optional value",
                            span,
                        ));
                        return None;
                    }
                }
            }
            Expr::List { items, .. } => {
                let expected_element = match expected {
                    Some(IrType::List(element)) => Some(element.as_ref()),
                    _ => None,
                };
                if items.is_empty() {
                    if let Some(IrType::List(_)) = expected {
                        return Some(TypedExpr {
                            kind: IrExprKind::List(Vec::new()),
                            ty: expected.cloned().expect("checked expected list type"),
                            span,
                        });
                    }
                    self.diagnostics.push(Diagnostic::error(
                        "E3005",
                        "empty list literals need an explicit List<T> annotation in this phase",
                        span,
                    ));
                    return None;
                }
                let values = items
                    .iter()
                    .map(|item| self.expression_expected(item, expected_element))
                    .collect::<Option<Vec<_>>>()?;
                let element_type = expected_element
                    .cloned()
                    .unwrap_or_else(|| values[0].ty.clone());
                if values.iter().any(|value| value.ty != element_type) {
                    self.diagnostics.push(Diagnostic::error(
                        "E3005",
                        "list elements must all have the same type",
                        span,
                    ));
                    return None;
                }
                (
                    IrExprKind::List(values),
                    IrType::List(Box::new(element_type)),
                )
            }
            Expr::Map { entries, .. } => {
                let expected_types = match expected {
                    Some(IrType::Map(key, value)) => Some((key.as_ref(), value.as_ref())),
                    _ => None,
                };
                if entries.is_empty() {
                    if let Some(IrType::Map(_, _)) = expected {
                        return Some(TypedExpr {
                            kind: IrExprKind::Map(Vec::new()),
                            ty: expected.cloned().expect("checked expected map type"),
                            span,
                        });
                    }
                    self.diagnostics.push(Diagnostic::error(
                        "E3005",
                        "empty map literals require an explicit Map<K, V> annotation",
                        span,
                    ));
                    return None;
                }
                let values = entries
                    .iter()
                    .map(|(key, value)| {
                        Some((
                            self.expression_expected(key, expected_types.map(|types| types.0))?,
                            self.expression_expected(value, expected_types.map(|types| types.1))?,
                        ))
                    })
                    .collect::<Option<Vec<_>>>()?;
                let key_type =
                    expected_types.map_or_else(|| values[0].0.ty.clone(), |types| types.0.clone());
                let value_type =
                    expected_types.map_or_else(|| values[0].1.ty.clone(), |types| types.1.clone());
                if !matches!(key_type, IrType::Int | IrType::Bool | IrType::Str) {
                    self.diagnostics.push(Diagnostic::error(
                        "E3005",
                        "map keys must be Int, Bool, or Str in this phase",
                        span,
                    ));
                    return None;
                }
                if values
                    .iter()
                    .any(|(key, value)| key.ty != key_type || value.ty != value_type)
                {
                    self.diagnostics.push(Diagnostic::error(
                        "E3005",
                        "map entries must have consistent key and value types",
                        span,
                    ));
                    return None;
                }
                (
                    IrExprKind::Map(values),
                    IrType::Map(Box::new(key_type), Box::new(value_type)),
                )
            }
            Expr::Tuple { items, .. } => {
                let expected_items = match expected {
                    Some(IrType::Tuple(types)) if types.len() == items.len() => Some(types),
                    Some(IrType::Tuple(_)) => {
                        self.diagnostics.push(Diagnostic::error(
                            "E3005",
                            "tuple literal arity does not match its expected type",
                            span,
                        ));
                        return None;
                    }
                    _ => None,
                };
                let values = items
                    .iter()
                    .enumerate()
                    .map(|(index, item)| {
                        self.expression_expected(item, expected_items.map(|types| &types[index]))
                    })
                    .collect::<Option<Vec<_>>>()?;
                let types = values.iter().map(|value| value.ty.clone()).collect();
                (IrExprKind::Tuple(values), IrType::Tuple(types))
            }
            Expr::Index { base, index, .. } => {
                let base = self.expression(base)?;
                if let IrType::Map(key_type, value_type) = base.ty.clone() {
                    let key = self.expression(index)?;
                    if key.ty != *key_type {
                        self.diagnostics.push(Diagnostic::error(
                            "E3005",
                            "map index type does not match map key type",
                            span,
                        ));
                        return None;
                    }
                    (
                        IrExprKind::MapIndex {
                            map: Box::new(base),
                            key: Box::new(key),
                        },
                        *value_type,
                    )
                } else if let IrType::Tuple(types) = base.ty.clone() {
                    if let Expr::Integer { value, .. } = index.as_ref() {
                        let Ok(index) = value.replace('_', "").parse::<usize>() else {
                            self.diagnostics.push(Diagnostic::error(
                                "E3005",
                                "tuple index is outside the supported range",
                                index.span(),
                            ));
                            return None;
                        };
                        let Some(result_type) = types.get(index).cloned() else {
                            self.diagnostics.push(Diagnostic::error(
                                "E3005",
                                "tuple index is out of bounds",
                                span,
                            ));
                            return None;
                        };
                        (
                            IrExprKind::TupleIndex {
                                tuple: Box::new(base),
                                index,
                            },
                            result_type,
                        )
                    } else {
                        let index = self.expression(index)?;
                        if index.ty != IrType::Int
                            || types.is_empty()
                            || types.iter().any(|ty| ty != &types[0])
                        {
                            self.diagnostics.push(Diagnostic::error("E3005", "dynamic tuple indexing requires a non-empty homogeneous tuple and an Int index", span));
                            return None;
                        }
                        (
                            IrExprKind::TupleDynamicIndex {
                                tuple: Box::new(base),
                                index: Box::new(index),
                            },
                            types[0].clone(),
                        )
                    }
                } else {
                    let index = self.expression(index)?;
                    if index.ty != IrType::Int {
                        self.diagnostics.push(Diagnostic::error(
                            "E3005",
                            "list index must be Int",
                            span,
                        ));
                        return None;
                    }
                    let IrType::List(element_type) = &base.ty else {
                        self.diagnostics.push(Diagnostic::error(
                            "E3005",
                            "indexing is currently supported only for Lists",
                            span,
                        ));
                        return None;
                    };
                    let result_type = (**element_type).clone();
                    (
                        IrExprKind::Index {
                            base: Box::new(base),
                            index: Box::new(index),
                        },
                        result_type,
                    )
                }
            }
            Expr::Name { value, .. } => {
                let Some((slot, ty, _mutable)) = self.locals.get(value).cloned() else {
                    self.diagnostics.push(Diagnostic::error(
                        "E3004",
                        format!("unknown local '{value}' in IR"),
                        span,
                    ));
                    return None;
                };
                (IrExprKind::Local(slot), ty)
            }
            Expr::Member { base, name, .. } => {
                if let Expr::Name {
                    value: type_name, ..
                } = base.as_ref()
                {
                    if !self.locals.contains_key(type_name) {
                        let enum_identity = match expected {
                            Some(IrType::Enum(identity))
                                if identity.starts_with(&format!("{type_name}<")) =>
                            {
                                identity.as_str()
                            }
                            _ => type_name.as_str(),
                        };
                        if let Some(variant_info) = self
                            .enums
                            .get(enum_identity)
                            .and_then(|variants| variants.get(name))
                        {
                            if !variant_info.payload.is_empty() {
                                self.diagnostics.push(Diagnostic::error(
                                    "E3005",
                                    format!("enum variant '{type_name}.{name}' requires payload arguments"),
                                    span,
                                ));
                                return None;
                            }
                            return Some(TypedExpr {
                                kind: IrExprKind::EnumValue {
                                    enum_name: enum_identity.to_owned(),
                                    variant: name.clone(),
                                    payload: Vec::new(),
                                },
                                ty: IrType::Enum(enum_identity.to_owned()),
                                span,
                            });
                        }
                    }
                }
                let value = self.expression(base)?;
                let IrType::Record(record_name) = &value.ty else {
                    self.diagnostics.push(Diagnostic::error(
                        "E3005",
                        "field access is currently supported only for record values",
                        span,
                    ));
                    return None;
                };
                let Some((index, field)) = self.records.get(record_name).and_then(|record| {
                    record
                        .fields
                        .iter()
                        .enumerate()
                        .find(|(_, field)| field.name == *name)
                }) else {
                    self.diagnostics.push(Diagnostic::error(
                        "E3004",
                        format!("record '{record_name}' has no field '{name}'"),
                        span,
                    ));
                    return None;
                };
                return Some(TypedExpr {
                    kind: IrExprKind::RecordField {
                        value: Box::new(value),
                        index,
                    },
                    ty: field.ty.clone(),
                    span,
                });
            }
            Expr::Group { value, .. } => return self.expression(value),
            Expr::Unary {
                operator: astra_syntax::Punct::Minus,
                value,
                ..
            } => {
                let inner = self.expression(value)?;
                if !matches!(inner.ty, IrType::Int | IrType::Float) {
                    self.diagnostics.push(Diagnostic::error(
                        "E3005",
                        "unary minus requires a numeric value",
                        span,
                    ));
                    return None;
                }
                let ty = inner.ty.clone();
                (IrExprKind::Neg(Box::new(inner)), ty)
            }
            Expr::Not { value, .. } => {
                let inner = self.expression(value)?;
                if inner.ty != IrType::Bool {
                    self.diagnostics.push(Diagnostic::error(
                        "E3005",
                        "logical not requires Bool",
                        span,
                    ));
                    return None;
                }
                (IrExprKind::Not(Box::new(inner)), IrType::Bool)
            }
            Expr::Binary {
                left,
                operator,
                right,
                ..
            } => {
                let left = self.expression(left)?;
                let right = self.expression(right)?;
                let op = match operator {
                    BinaryOperator::Add => IrBinaryOp::Add,
                    BinaryOperator::Subtract => IrBinaryOp::Sub,
                    BinaryOperator::Multiply => IrBinaryOp::Mul,
                    BinaryOperator::Divide => IrBinaryOp::Div,
                    BinaryOperator::IntegerDivide => IrBinaryOp::IntDiv,
                    BinaryOperator::Remainder => IrBinaryOp::Rem,
                    BinaryOperator::Equal => IrBinaryOp::Eq,
                    BinaryOperator::NotEqual => IrBinaryOp::Ne,
                    BinaryOperator::Less => IrBinaryOp::Lt,
                    BinaryOperator::LessEqual => IrBinaryOp::Le,
                    BinaryOperator::Greater => IrBinaryOp::Gt,
                    BinaryOperator::GreaterEqual => IrBinaryOp::Ge,
                    BinaryOperator::And => IrBinaryOp::And,
                    BinaryOperator::Or => IrBinaryOp::Or,
                    _ => {
                        self.diagnostics.push(Diagnostic::error(
                            "E3001",
                            "operator is not yet supported by the Phase 3 IR lowerer",
                            span,
                        ));
                        return None;
                    }
                };
                let logical = matches!(op, IrBinaryOp::And | IrBinaryOp::Or);
                let compare = matches!(
                    op,
                    IrBinaryOp::Eq
                        | IrBinaryOp::Ne
                        | IrBinaryOp::Lt
                        | IrBinaryOp::Le
                        | IrBinaryOp::Gt
                        | IrBinaryOp::Ge
                        | IrBinaryOp::And
                        | IrBinaryOp::Or
                );
                if left.ty != right.ty || (logical && left.ty != IrType::Bool) {
                    self.diagnostics.push(Diagnostic::error(
                        "E3005",
                        "binary operands have incompatible types",
                        span,
                    ));
                    return None;
                }
                if !compare && !matches!(left.ty, IrType::Int | IrType::Float) {
                    self.diagnostics.push(Diagnostic::error(
                        "E3005",
                        "arithmetic requires numeric operands",
                        span,
                    ));
                    return None;
                }
                let ty = if compare {
                    IrType::Bool
                } else if op == IrBinaryOp::Div {
                    IrType::Float
                } else {
                    left.ty.clone()
                };
                (
                    IrExprKind::Binary {
                        op,
                        left: Box::new(left),
                        right: Box::new(right),
                    },
                    ty,
                )
            }
            Expr::If {
                condition,
                then_block,
                else_branch,
                ..
            } => {
                let condition = self.expression(condition)?;
                if condition.ty != IrType::Bool {
                    self.diagnostics.push(Diagnostic::error(
                        "E3005",
                        "if condition must be Bool",
                        span,
                    ));
                    return None;
                }
                let (then_statements, then_value) = self.value_block(then_block, expected)?;
                let Some(else_branch) = else_branch else {
                    self.diagnostics.push(Diagnostic::error(
                        "E3001",
                        "value-producing if expressions require an else branch",
                        span,
                    ));
                    return None;
                };
                let branch_expected = expected.unwrap_or(&then_value.ty);
                let (else_statements, else_value) = if let Expr::Block(block) = else_branch.as_ref()
                {
                    self.value_block(block, Some(branch_expected))?
                } else {
                    (
                        Vec::new(),
                        self.expression_expected(else_branch, Some(branch_expected))?,
                    )
                };
                if then_value.ty != else_value.ty
                    || expected.is_some_and(|expected| expected != &then_value.ty)
                {
                    self.diagnostics.push(Diagnostic::error(
                        "E3005",
                        "if branches have incompatible result types or do not match the expected type",
                        span,
                    ));
                    return None;
                }
                let ty = then_value.ty.clone();
                (
                    IrExprKind::If {
                        condition: Box::new(condition),
                        then_statements,
                        then_value: Box::new(then_value),
                        else_statements,
                        else_value: Box::new(else_value),
                    },
                    ty,
                )
            }
            Expr::Match { subject, arms, .. } => {
                let subject = self.expression(subject)?;
                let subject_type = subject.ty.clone();
                let subject_slot = self.local_types.len();
                self.local_types.push(subject_type.clone());
                let saved_locals = self.locals.clone();
                let mut lowered_arms = Vec::with_capacity(arms.len());
                let mut result_type = expected.cloned();
                for arm in arms {
                    self.locals = saved_locals.clone();
                    let (condition, bindings) = match lower_match_pattern(
                        &arm.pattern,
                        TypedExpr {
                            kind: IrExprKind::Local(subject_slot),
                            ty: subject_type.clone(),
                            span: arm.pattern.span(),
                        },
                        &subject_type,
                        self.enums,
                    ) {
                        Ok(lowered) => lowered,
                        Err(diagnostic) => {
                            self.diagnostics.push(diagnostic);
                            return None;
                        }
                    };
                    let mut binding_statements = Vec::with_capacity(bindings.len());
                    for (name, binding_value) in bindings {
                        let slot = self.local_types.len();
                        let binding_type = binding_value.ty.clone();
                        self.local_types.push(binding_type.clone());
                        self.locals.insert(name, (slot, binding_type, false));
                        binding_statements.push(IrStatement::Let {
                            slot,
                            value: binding_value,
                            span: arm.pattern.span(),
                        });
                    }
                    let arm_expected = result_type.as_ref();
                    let value = self.expression_expected(&arm.value, arm_expected)?;
                    if result_type.as_ref().is_some_and(|ty| ty != &value.ty) {
                        self.diagnostics.push(Diagnostic::error(
                            "E3005",
                            "match arms have incompatible result types",
                            arm.span,
                        ));
                        return None;
                    }
                    result_type.get_or_insert_with(|| value.ty.clone());
                    let guard = if let Some(guard) = &arm.guard {
                        let guard = self.expression_expected(guard, Some(&IrType::Bool))?;
                        if guard.ty != IrType::Bool {
                            self.diagnostics.push(Diagnostic::error(
                                "E3005",
                                "match guard must be Bool",
                                guard.span,
                            ));
                            return None;
                        }
                        Some(guard)
                    } else {
                        None
                    };
                    lowered_arms.push((condition, binding_statements, guard, value, arm.span));
                }
                self.locals = saved_locals;
                let Some(result_type) = result_type else {
                    self.diagnostics.push(Diagnostic::error(
                        "E3001",
                        "match expression requires at least one arm",
                        span,
                    ));
                    return None;
                };
                let mut fallback = TypedExpr {
                    kind: IrExprKind::Trap,
                    ty: result_type.clone(),
                    span,
                };
                for (condition, binding_statements, guard, value, arm_span) in
                    lowered_arms.into_iter().rev()
                {
                    let selected = if let Some(guard) = guard {
                        TypedExpr {
                            kind: IrExprKind::If {
                                condition: Box::new(guard),
                                then_statements: Vec::new(),
                                then_value: Box::new(value),
                                else_statements: Vec::new(),
                                else_value: Box::new(fallback.clone()),
                            },
                            ty: result_type.clone(),
                            span: arm_span,
                        }
                    } else {
                        value
                    };
                    let then_statements = binding_statements;
                    fallback = TypedExpr {
                        kind: IrExprKind::If {
                            condition: Box::new(condition),
                            then_statements,
                            then_value: Box::new(selected),
                            else_statements: Vec::new(),
                            else_value: Box::new(fallback),
                        },
                        ty: result_type.clone(),
                        span: arm_span,
                    };
                }
                (
                    IrExprKind::Let {
                        slot: subject_slot,
                        value: Box::new(subject),
                        body: Box::new(fallback),
                    },
                    result_type,
                )
            }
            Expr::Lambda {
                parameters, body, ..
            } => {
                let expected_function = match expected {
                    Some(IrType::Function { parameters, result }) => {
                        Some((parameters.clone(), result.as_ref().clone()))
                    }
                    _ => None,
                };
                if expected_function
                    .as_ref()
                    .is_some_and(|(types, _)| types.len() != parameters.len())
                {
                    self.diagnostics.push(Diagnostic::error(
                        "E3006",
                        "lambda parameter count does not match the expected function type",
                        span,
                    ));
                    return None;
                }
                let mut parameter_types = Vec::with_capacity(parameters.len());
                for (index, parameter) in parameters.iter().enumerate() {
                    if parameter.inout {
                        self.diagnostics.push(Diagnostic::error(
                            "E3001",
                            "Phase 3 closures do not yet support inout parameters",
                            parameter.span,
                        ));
                        return None;
                    }
                    let ty = parameter
                        .ty
                        .as_ref()
                        .and_then(|ty| lower_type(ty, self.enums, self.records))
                        .or_else(|| {
                            expected_function
                                .as_ref()
                                .and_then(|(types, _)| types.get(index).cloned())
                        });
                    let Some(ty) = ty else {
                        self.diagnostics.push(Diagnostic::error(
                            "E3001",
                            "lambda parameter types require an explicit annotation or an expected function type",
                            parameter.span,
                        ));
                        return None;
                    };
                    parameter_types.push(ty);
                }
                if expected_function
                    .as_ref()
                    .is_some_and(|(types, _)| types != &parameter_types)
                {
                    self.diagnostics.push(Diagnostic::error(
                        "E3002",
                        "lambda parameter types do not match the expected function type",
                        span,
                    ));
                    return None;
                }
                let mut bound = parameters
                    .iter()
                    .map(|parameter| parameter.name.clone())
                    .collect::<std::collections::BTreeSet<_>>();
                let mut free_names = std::collections::BTreeSet::new();
                collect_free_names_expr(body, &mut bound, &mut free_names);
                let captures = self
                    .locals
                    .iter()
                    .filter(|(name, _)| free_names.contains(*name))
                    .map(|(name, (slot, ty, _))| (name.clone(), *slot, ty.clone()))
                    .collect::<Vec<_>>();
                let capture_slots = captures
                    .iter()
                    .map(|(_, slot, _)| *slot)
                    .collect::<Vec<_>>();
                let function_name = loop {
                    let candidate =
                        format!("__lambda_{}_{}", self.function_prefix, self.lambda_counter);
                    self.lambda_counter += 1;
                    if !self.signatures.contains_key(&candidate)
                        && !self.generated.contains_key(&candidate)
                    {
                        break candidate;
                    }
                };
                let mut nested = Builder {
                    signatures: self.signatures,
                    enums: self.enums,
                    generic_enums: self.generic_enums,
                    generic_records: self.generic_records,
                    records: self.records,
                    locals: BTreeMap::new(),
                    local_types: Vec::new(),
                    diagnostics: Vec::new(),
                    result_type: expected_function
                        .as_ref()
                        .map_or(IrType::Unit, |(_, result)| result.clone()),
                    check_return_type: expected_function.is_some(),
                    loop_depth: 0,
                    generated: BTreeMap::new(),
                    lambda_counter: 0,
                    function_prefix: function_name.clone(),
                };
                let mut function_parameters = Vec::new();
                for (name, _, ty) in &captures {
                    let slot = nested.local_types.len();
                    nested.local_types.push(ty.clone());
                    nested
                        .locals
                        .insert(name.clone(), (slot, ty.clone(), false));
                    function_parameters.push(ty.clone());
                }
                for (parameter, ty) in parameters.iter().zip(&parameter_types) {
                    let slot = nested.local_types.len();
                    nested.local_types.push(ty.clone());
                    nested
                        .locals
                        .insert(parameter.name.clone(), (slot, ty.clone(), parameter.inout));
                    function_parameters.push(ty.clone());
                }
                let expected_result = expected_function.as_ref().map(|(_, result)| result.clone());
                let mut function_body = Vec::new();
                let result_type = if let Expr::Block(block) = body.as_ref() {
                    let mut valid = true;
                    for statement in &block.statements {
                        if let Some(lowered) = nested.statement(statement) {
                            function_body.push(lowered);
                        } else {
                            valid = false;
                            break;
                        }
                    }
                    if !valid {
                        self.diagnostics.extend(nested.diagnostics);
                        self.generated.extend(nested.generated);
                        return None;
                    }
                    if let Some(tail) = block.tail.as_ref() {
                        if if_branches_terminate(tail) {
                            let Expr::If {
                                condition,
                                then_block,
                                else_branch,
                                span: if_span,
                            } = tail.as_ref()
                            else {
                                unreachable!()
                            };
                            if let Some(statement) = nested.if_statement(
                                condition,
                                then_block,
                                else_branch.as_deref(),
                                *if_span,
                            ) {
                                function_body.push(statement);
                                if let Some(result) = inferred_ir_return_type(&function_body) {
                                    result
                                } else {
                                    nested.diagnostics.push(Diagnostic::error(
                                        "E3002",
                                        "lambda branches return incompatible types",
                                        *if_span,
                                    ));
                                    self.diagnostics.extend(nested.diagnostics);
                                    self.generated.extend(nested.generated);
                                    return None;
                                }
                            } else {
                                self.diagnostics.extend(nested.diagnostics);
                                self.generated.extend(nested.generated);
                                return None;
                            }
                        } else if let Some(value) =
                            nested.expression_expected(tail, expected_result.as_ref())
                        {
                            let result = value.ty.clone();
                            function_body.push(IrStatement::Return {
                                value: Some(value),
                                span: tail.span(),
                            });
                            result
                        } else {
                            self.diagnostics.extend(nested.diagnostics);
                            self.generated.extend(nested.generated);
                            return None;
                        }
                    } else {
                        let has_returns = ir_contains_return(&function_body);
                        if has_returns
                            && (ir_has_return_in_loop(&function_body)
                                || !ir_statements_terminate(&function_body))
                        {
                            nested.diagnostics.push(Diagnostic::error(
                                "E3001",
                                "a closure with return statements must return on every path; returns inside loops are not yet supported",
                                span,
                            ));
                            self.diagnostics.extend(nested.diagnostics);
                            self.generated.extend(nested.generated);
                            return None;
                        }
                        if let Some(result) = inferred_ir_return_type(&function_body) {
                            result
                        } else {
                            nested.diagnostics.push(Diagnostic::error(
                                "E3002",
                                "closure return statements have incompatible result types",
                                span,
                            ));
                            self.diagnostics.extend(nested.diagnostics);
                            self.generated.extend(nested.generated);
                            return None;
                        }
                    }
                } else if let Some(value) =
                    nested.expression_expected(body, expected_result.as_ref())
                {
                    let result = value.ty.clone();
                    function_body.push(IrStatement::Return {
                        value: Some(value),
                        span: body.span(),
                    });
                    result
                } else {
                    self.diagnostics.extend(nested.diagnostics);
                    self.generated.extend(nested.generated);
                    return None;
                };
                if !ir_returns_match(&function_body, &result_type) {
                    self.diagnostics.push(Diagnostic::error(
                        "E3002",
                        "closure return statements do not match the inferred result type",
                        span,
                    ));
                    self.diagnostics.extend(nested.diagnostics);
                    self.generated.extend(nested.generated);
                    return None;
                }
                if expected_result
                    .as_ref()
                    .is_some_and(|expected| expected != &result_type)
                {
                    self.diagnostics.push(Diagnostic::error(
                        "E3002",
                        "lambda result does not match the expected function result type",
                        span,
                    ));
                    self.diagnostics.extend(nested.diagnostics);
                    self.generated.extend(nested.generated);
                    return None;
                }
                self.diagnostics.extend(nested.diagnostics);
                self.generated.extend(nested.generated);
                self.generated.insert(
                    function_name.clone(),
                    IrFunction {
                        canonical_id: None,
                        name: function_name.clone(),
                        parameters: function_parameters,
                        result: result_type.clone(),
                        local_count: nested.local_types.len(),
                        body: function_body,
                        span,
                    },
                );
                (
                    IrExprKind::Closure {
                        function: function_name,
                        captures: capture_slots,
                    },
                    IrType::Function {
                        parameters: parameter_types,
                        result: Box::new(result_type),
                    },
                )
            }
            Expr::Unsafe { body, .. } => {
                if !body.statements.is_empty() {
                    self.diagnostics.push(Diagnostic::error(
                        "E3013",
                        "unsafe expression blocks in this IR subset must contain a tail expression and no statements",
                        span,
                    ));
                    return None;
                }
                let Some(tail) = body.tail.as_ref() else {
                    self.diagnostics.push(Diagnostic::error(
                        "E3013",
                        "unsafe expression block requires a tail expression in this IR subset",
                        span,
                    ));
                    return None;
                };
                let value = self.expression_expected(tail, expected)?;
                (value.kind, value.ty)
            }
            Expr::Comptime { body, .. } => {
                let Some(tail) = &body.tail else {
                    self.diagnostics.push(Diagnostic::error(
                        "E3007",
                        "comptime block requires a constant tail expression in this IR subset",
                        span,
                    ));
                    return None;
                };
                let mut fuel = 10_000usize;
                match eval_constant(tail, &mut fuel) {
                    Ok(value) => (value.kind, value.ty),
                    Err(message) => {
                        self.diagnostics
                            .push(Diagnostic::error("E3007", message, span));
                        return None;
                    }
                }
            }
            Expr::Call {
                callee, arguments, ..
            } => {
                if let Expr::Member { base, name, .. } = callee.as_ref() {
                    if let Expr::Name { value: alias, .. } = base.as_ref() {
                        if !self.locals.contains_key(alias) {
                            let qualified = format!("{alias}_{name}");
                            if self.signatures.contains_key(&qualified) {
                                let (kind, ty) =
                                    self.lower_named_call(&qualified, arguments, span)?;
                                return Some(TypedExpr { kind, ty, span });
                            }
                        }
                    }
                }
                if let Expr::Member { base, name, .. } = callee.as_ref() {
                    if matches!(name.as_str(), "insert" | "contains" | "remove") {
                        let Expr::Name {
                            value: local_name, ..
                        } = base.as_ref()
                        else {
                            self.diagnostics.push(Diagnostic::error(
                                "E3005",
                                "set methods require a local set binding",
                                span,
                            ));
                            return None;
                        };
                        let Some((slot, set_type, mutable)) = self.locals.get(local_name).cloned()
                        else {
                            self.diagnostics.push(Diagnostic::error(
                                "E3004",
                                format!("unknown set binding '{local_name}'"),
                                span,
                            ));
                            return None;
                        };
                        let IrType::Set(element) = set_type else {
                            self.diagnostics.push(Diagnostic::error(
                                "E3005",
                                "set method receiver must be a Set",
                                span,
                            ));
                            return None;
                        };
                        if arguments.len() != 1 || arguments[0].name.is_some() {
                            self.diagnostics.push(Diagnostic::error(
                                "E3006",
                                format!("Set.{name} expects exactly one positional argument"),
                                span,
                            ));
                            return None;
                        }
                        if matches!(name.as_str(), "insert" | "remove") && !mutable {
                            self.diagnostics.push(Diagnostic::error(
                                "E3005",
                                format!("Set.{name} requires a mutable set binding"),
                                span,
                            ));
                            return None;
                        }
                        let value =
                            self.expression_expected(&arguments[0].value, Some(&element))?;
                        let (kind, ty) = match name.as_str() {
                            "insert" => (
                                IrExprKind::SetInsert {
                                    slot,
                                    value: Box::new(value),
                                },
                                IrType::Unit,
                            ),
                            "contains" => (
                                IrExprKind::SetContains {
                                    set: Box::new(TypedExpr {
                                        kind: IrExprKind::Local(slot),
                                        ty: IrType::Set(element.clone()),
                                        span,
                                    }),
                                    value: Box::new(value),
                                },
                                IrType::Bool,
                            ),
                            _ => (
                                IrExprKind::SetRemove {
                                    slot,
                                    value: Box::new(value),
                                },
                                IrType::Bool,
                            ),
                        };
                        return Some(TypedExpr { kind, ty, span });
                    }
                }
                if let Expr::Member { base, name, .. } = callee.as_ref() {
                    if matches!(base.as_ref(), Expr::Name { value, .. } if value == "Set")
                        && name == "from"
                    {
                        if arguments.len() != 1 || arguments[0].name.is_some() {
                            self.diagnostics.push(Diagnostic::error(
                                "E3006",
                                "Set.from expects exactly one positional List argument",
                                span,
                            ));
                            return None;
                        }
                        let list = self.expression(&arguments[0].value)?;
                        let IrType::List(element) = &list.ty else {
                            self.diagnostics.push(Diagnostic::error(
                                "E3005",
                                "Set.from expects a List argument",
                                list.span,
                            ));
                            return None;
                        };
                        if !matches!(element.as_ref(), IrType::Int | IrType::Bool | IrType::Str) {
                            self.diagnostics.push(Diagnostic::error(
                                "E3005",
                                "Set element type must be Int, Bool, or Str",
                                list.span,
                            ));
                            return None;
                        }
                        let ty = IrType::Set(element.clone());
                        if expected.is_some_and(|expected_type| expected_type != &ty) {
                            self.diagnostics.push(Diagnostic::error(
                                "E3005",
                                "Set.from result does not match the expected set type",
                                span,
                            ));
                            return None;
                        }
                        return Some(TypedExpr {
                            kind: IrExprKind::SetFromList(Box::new(list)),
                            ty,
                            span,
                        });
                    }
                }
                if let Expr::Member { base, name, .. } = callee.as_ref() {
                    if matches!(
                        name.as_str(),
                        "get" | "set" | "update" | "downgrade" | "upgrade"
                    ) {
                        let receiver = self.expression(base)?;
                        match (receiver.ty.clone(), name.as_str()) {
                            (IrType::Shared(inner), "get") => {
                                if !arguments.is_empty() {
                                    self.diagnostics.push(Diagnostic::error(
                                        "E3006",
                                        "Shared.get expects no arguments",
                                        span,
                                    ));
                                    return None;
                                }
                                return Some(TypedExpr {
                                    kind: IrExprKind::SharedGet(Box::new(receiver)),
                                    ty: inner.as_ref().clone(),
                                    span,
                                });
                            }
                            (IrType::Shared(inner), "set") => {
                                if arguments.len() != 1 || arguments[0].name.is_some() {
                                    self.diagnostics.push(Diagnostic::error(
                                        "E3006",
                                        "Shared.set expects exactly one positional value",
                                        span,
                                    ));
                                    return None;
                                }
                                let value =
                                    self.expression_expected(&arguments[0].value, Some(&inner))?;
                                return Some(TypedExpr {
                                    kind: IrExprKind::SharedSet {
                                        shared: Box::new(receiver),
                                        value: Box::new(value),
                                    },
                                    ty: IrType::Unit,
                                    span,
                                });
                            }
                            (IrType::Shared(inner), "update") => {
                                if arguments.len() != 1 || arguments[0].name.is_some() {
                                    self.diagnostics.push(Diagnostic::error(
                                        "E3006",
                                        "Shared.update expects exactly one positional callback",
                                        span,
                                    ));
                                    return None;
                                }
                                let callback_type = IrType::Function {
                                    parameters: vec![inner.as_ref().clone()],
                                    result: inner.clone(),
                                };
                                let callback = self.expression_expected(
                                    &arguments[0].value,
                                    Some(&callback_type),
                                )?;
                                return Some(TypedExpr {
                                    kind: IrExprKind::SharedUpdate {
                                        shared: Box::new(receiver),
                                        update: Box::new(callback),
                                    },
                                    ty: IrType::Unit,
                                    span,
                                });
                            }
                            (IrType::Shared(inner), "downgrade") => {
                                if !arguments.is_empty() {
                                    self.diagnostics.push(Diagnostic::error(
                                        "E3006",
                                        "Shared.downgrade expects no arguments",
                                        span,
                                    ));
                                    return None;
                                }
                                return Some(TypedExpr {
                                    kind: IrExprKind::SharedDowngrade(Box::new(receiver)),
                                    ty: IrType::Weak(inner),
                                    span,
                                });
                            }
                            (IrType::Weak(inner), "upgrade") => {
                                if !arguments.is_empty() {
                                    self.diagnostics.push(Diagnostic::error(
                                        "E3006",
                                        "Weak.upgrade expects no arguments",
                                        span,
                                    ));
                                    return None;
                                }
                                return Some(TypedExpr {
                                    kind: IrExprKind::WeakUpgrade(Box::new(receiver)),
                                    ty: IrType::Optional(Box::new(IrType::Shared(inner))),
                                    span,
                                });
                            }
                            _ => {}
                        }
                    }
                }
                if matches!(callee.as_ref(), Expr::Name { value, .. } if value == "Shared") {
                    if arguments.len() != 1 || arguments[0].name.is_some() {
                        self.diagnostics.push(Diagnostic::error(
                            "E3006",
                            "Shared expects exactly one positional payload",
                            span,
                        ));
                        return None;
                    }
                    let payload = self.expression(&arguments[0].value)?;
                    let ty = IrType::Shared(Box::new(payload.ty.clone()));
                    if expected.is_some_and(|expected_type| expected_type != &ty) {
                        self.diagnostics.push(Diagnostic::error(
                            "E3005",
                            "Shared payload does not match the expected Shared type",
                            span,
                        ));
                        return None;
                    }
                    return Some(TypedExpr {
                        kind: IrExprKind::SharedNew(Box::new(payload)),
                        ty,
                        span,
                    });
                }
                if matches!(callee.as_ref(), Expr::Name { value, .. } if value == "Some") {
                    if arguments.len() != 1 || arguments[0].name.is_some() {
                        self.diagnostics.push(Diagnostic::error(
                            "E3006",
                            "Some expects exactly one positional payload",
                            span,
                        ));
                        return None;
                    }
                    let payload_expected = match expected {
                        Some(IrType::Optional(inner)) => Some(inner.as_ref()),
                        _ => None,
                    };
                    let payload =
                        self.expression_expected(&arguments[0].value, payload_expected)?;
                    if let Some(expected_type) = expected {
                        if expected_type != &IrType::Optional(Box::new(payload.ty.clone())) {
                            self.diagnostics.push(Diagnostic::error(
                                "E3005",
                                "Some payload does not match the expected optional type",
                                span,
                            ));
                            return None;
                        }
                    }
                    return Some(TypedExpr {
                        kind: IrExprKind::OptionalSome(Box::new(payload.clone())),
                        ty: IrType::Optional(Box::new(payload.ty)),
                        span,
                    });
                }
                if let Expr::Name {
                    value: record_name, ..
                } = callee.as_ref()
                {
                    let mut concrete_record_name = match expected {
                        Some(IrType::Record(identity))
                            if identity.starts_with(&format!("{record_name}<")) =>
                        {
                            identity.clone()
                        }
                        _ => record_name.clone(),
                    };
                    if !self.records.contains_key(&concrete_record_name) {
                        if let Some(declaration) = self.generic_records.get(record_name).cloned() {
                            let generic_names = declaration
                                .generics
                                .iter()
                                .map(|parameter| parameter.name.clone())
                                .collect::<BTreeSet<_>>();
                            let mut substitutions = BTreeMap::new();
                            let mut seen = BTreeSet::new();
                            let mut valid =
                                arguments.iter().all(|argument| argument.name.is_some());
                            for argument in arguments {
                                let Some(field_name) = argument.name.as_ref() else {
                                    valid = false;
                                    break;
                                };
                                let Some(field) = declaration
                                    .fields
                                    .iter()
                                    .find(|field| field.name == *field_name)
                                else {
                                    valid = false;
                                    break;
                                };
                                if !seen.insert(field_name.clone()) {
                                    valid = false;
                                    break;
                                }
                                let Some(actual) = self.infer_expression_type(&argument.value)
                                else {
                                    valid = false;
                                    break;
                                };
                                if !infer_generic_substitution(
                                    &field.ty,
                                    &actual,
                                    &generic_names,
                                    &mut substitutions,
                                    self.enums,
                                    self.records,
                                    self.generic_records,
                                ) {
                                    valid = false;
                                    break;
                                }
                            }
                            if valid {
                                for field in &declaration.fields {
                                    if seen.contains(&field.name) {
                                        continue;
                                    }
                                    let Some(default) = &field.default else {
                                        valid = false;
                                        break;
                                    };
                                    let mut fuel = 10_000;
                                    let Ok(value) = eval_constant(default, &mut fuel) else {
                                        valid = false;
                                        break;
                                    };
                                    if !infer_generic_substitution(
                                        &field.ty,
                                        &value.ty,
                                        &generic_names,
                                        &mut substitutions,
                                        self.enums,
                                        self.records,
                                        self.generic_records,
                                    ) {
                                        valid = false;
                                        break;
                                    }
                                }
                            }
                            if valid {
                                if let Some(identity) = instantiate_generic_record_from_types(
                                    &declaration,
                                    &substitutions,
                                    self.generic_records,
                                    self.records,
                                    self.enums,
                                    &mut BTreeSet::new(),
                                ) {
                                    concrete_record_name = identity;
                                }
                            }
                        }
                    }
                    if let Some(info) = self.records.get(&concrete_record_name).cloned() {
                        if arguments.iter().any(|argument| argument.name.is_none()) {
                            self.diagnostics.push(Diagnostic::error(
                                "E3005",
                                "record constructor arguments must use declared field names",
                                span,
                            ));
                            return None;
                        }
                        let mut ordered = vec![None; info.fields.len()];
                        for argument in arguments {
                            let name = argument.name.as_ref().expect("checked named argument");
                            let Some(index) =
                                info.fields.iter().position(|field| field.name == *name)
                            else {
                                self.diagnostics.push(Diagnostic::error(
                                    "E3005",
                                    format!("unknown field '{name}' for record '{record_name}'"),
                                    argument.span,
                                ));
                                return None;
                            };
                            if ordered[index].replace(argument).is_some() {
                                self.diagnostics.push(Diagnostic::error(
                                    "E3005",
                                    format!("record field '{name}' is specified more than once"),
                                    argument.span,
                                ));
                                return None;
                            }
                        }
                        let mut fields = Vec::with_capacity(info.fields.len());
                        for (index, field) in info.fields.iter().enumerate() {
                            let value = if let Some(argument) = ordered[index] {
                                self.expression_expected(&argument.value, Some(&field.ty))?
                            } else if let Some(default) =
                                info.defaults.get(index).and_then(Option::as_ref)
                            {
                                default.clone()
                            } else {
                                self.diagnostics.push(Diagnostic::error(
                                    "E3005",
                                    format!("required field '{}' is missing from record '{record_name}'", field.name),
                                    span,
                                ));
                                return None;
                            };
                            if value.ty != field.ty {
                                self.diagnostics.push(Diagnostic::error(
                                    "E3005",
                                    format!("record field '{}' has the wrong type", field.name),
                                    ordered[index].map_or(span, |argument| argument.span),
                                ));
                                return None;
                            }
                            fields.push(value);
                        }
                        return Some(TypedExpr {
                            kind: IrExprKind::RecordValue {
                                record_name: concrete_record_name.clone(),
                                fields,
                            },
                            ty: IrType::Record(concrete_record_name.clone()),
                            span,
                        });
                    }
                }
                if let Expr::Member {
                    base,
                    name: variant,
                    ..
                } = callee.as_ref()
                {
                    if let Expr::Name {
                        value: enum_name, ..
                    } = base.as_ref()
                    {
                        let mut inferred_identity = None;
                        let has_context = matches!(expected, Some(IrType::Enum(identity)) if identity.starts_with(&format!("{enum_name}<")));
                        if !has_context {
                            if let Some(declaration) = self.generic_enums.get(enum_name).cloned() {
                                if let Some(variant_declaration) = declaration
                                    .variants
                                    .iter()
                                    .find(|item| item.name == *variant)
                                    .cloned()
                                {
                                    if arguments.len() == variant_declaration.payload.len() {
                                        let named = arguments
                                            .iter()
                                            .any(|argument| argument.name.is_some());
                                        let mut ordered = Vec::new();
                                        if named
                                            && arguments
                                                .iter()
                                                .all(|argument| argument.name.is_some())
                                        {
                                            let mut slots =
                                                vec![None; variant_declaration.payload.len()];
                                            for argument in arguments {
                                                if let Some(name) = &argument.name {
                                                    if let Some(index) = variant_declaration.payload.iter().position(|field| match field { astra_syntax::ast::EnumPayload::Named(field) => field.name == *name, astra_syntax::ast::EnumPayload::Positional(_) => false }) {
                                                        slots[index] = Some(argument);
                                                    }
                                                }
                                            }
                                            if slots.iter().all(Option::is_some) {
                                                ordered = slots.into_iter().flatten().collect();
                                            }
                                        } else if !named {
                                            ordered = arguments.iter().collect();
                                        }
                                        if ordered.len() == variant_declaration.payload.len() {
                                            let generic_names = declaration
                                                .generics
                                                .iter()
                                                .map(|parameter| parameter.name.clone())
                                                .collect::<BTreeSet<_>>();
                                            let mut substitutions = BTreeMap::new();
                                            let mut consistent = true;
                                            for (argument, field) in
                                                ordered.iter().zip(&variant_declaration.payload)
                                            {
                                                let syntax = match field {
                                                    astra_syntax::ast::EnumPayload::Named(
                                                        field,
                                                    ) => &field.ty,
                                                    astra_syntax::ast::EnumPayload::Positional(
                                                        ty,
                                                    ) => ty,
                                                };
                                                if let Some(actual) =
                                                    self.infer_expression_type(&argument.value)
                                                {
                                                    if !infer_generic_substitution(
                                                        syntax,
                                                        &actual,
                                                        &generic_names,
                                                        &mut substitutions,
                                                        self.enums,
                                                        self.records,
                                                        self.generic_records,
                                                    ) {
                                                        consistent = false;
                                                        break;
                                                    }
                                                } else {
                                                    consistent = false;
                                                    break;
                                                }
                                            }
                                            if consistent
                                                && declaration.generics.iter().all(|parameter| {
                                                    substitutions.contains_key(&parameter.name)
                                                })
                                            {
                                                inferred_identity =
                                                    instantiate_generic_enum_from_types(
                                                        &declaration,
                                                        &substitutions,
                                                        self.enums,
                                                        self.records,
                                                    );
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        let enum_identity = match expected {
                            Some(IrType::Enum(identity))
                                if identity.starts_with(&format!("{enum_name}<")) =>
                            {
                                identity.as_str()
                            }
                            _ => inferred_identity.as_deref().unwrap_or(enum_name.as_str()),
                        };
                        if let Some(info) = self
                            .enums
                            .get(enum_identity)
                            .and_then(|variants| variants.get(variant))
                            .cloned()
                        {
                            let named = arguments.iter().any(|argument| argument.name.is_some());
                            if named && arguments.iter().any(|argument| argument.name.is_none()) {
                                self.diagnostics.push(Diagnostic::error("E3005", "enum constructor arguments must be either all named or all positional", span));
                                return None;
                            }
                            if arguments.len() != info.payload.len() {
                                self.diagnostics.push(Diagnostic::error("E3005", format!("variant '{variant}' expects {} payload values, received {}", info.payload.len(), arguments.len()), span));
                                return None;
                            }
                            let ordered_arguments = if named {
                                let mut ordered = vec![None; info.payload.len()];
                                for argument in arguments {
                                    let Some(name) = argument.name.as_ref() else {
                                        unreachable!()
                                    };
                                    let Some(index) = info
                                        .payload
                                        .iter()
                                        .position(|field| field.name.as_ref() == Some(name))
                                    else {
                                        self.diagnostics.push(Diagnostic::error("E3005", format!("unknown payload field '{name}' for variant '{variant}'"), argument.span));
                                        return None;
                                    };
                                    if ordered[index].replace(argument).is_some() {
                                        self.diagnostics.push(Diagnostic::error(
                                            "E3005",
                                            format!(
                                                "payload field '{name}' is specified more than once"
                                            ),
                                            argument.span,
                                        ));
                                        return None;
                                    }
                                }
                                if ordered.iter().any(Option::is_none) {
                                    self.diagnostics.push(Diagnostic::error("E3005", format!("all named payload fields for variant '{variant}' must be supplied"), span));
                                    return None;
                                }
                                ordered.into_iter().flatten().collect::<Vec<_>>()
                            } else {
                                arguments.iter().collect::<Vec<_>>()
                            };
                            let mut payload = Vec::with_capacity(info.payload.len());
                            for (argument, field) in ordered_arguments.iter().zip(&info.payload) {
                                let value =
                                    self.expression_expected(&argument.value, Some(&field.ty))?;
                                if value.ty != field.ty {
                                    self.diagnostics.push(Diagnostic::error(
                                        "E3005",
                                        "enum payload value has the wrong type",
                                        argument.span,
                                    ));
                                    return None;
                                }
                                payload.push(value);
                            }
                            return Some(TypedExpr {
                                kind: IrExprKind::EnumValue {
                                    enum_name: enum_identity.to_owned(),
                                    variant: variant.clone(),
                                    payload,
                                },
                                ty: IrType::Enum(enum_identity.to_owned()),
                                span,
                            });
                        }
                    }
                }
                if let Expr::Name {
                    value: local_name, ..
                } = callee.as_ref()
                {
                    if let Some((slot, IrType::Function { parameters, result }, _)) =
                        self.locals.get(local_name).cloned()
                    {
                        if arguments.len() != parameters.len() {
                            self.diagnostics.push(Diagnostic::error(
                                "E3006",
                                "wrong number of function-value arguments",
                                span,
                            ));
                            return None;
                        }
                        let args = arguments
                            .iter()
                            .zip(&parameters)
                            .map(|(argument, expected)| {
                                self.expression_expected(&argument.value, Some(expected))
                            })
                            .collect::<Option<Vec<_>>>()?;
                        if args
                            .iter()
                            .zip(&parameters)
                            .any(|(argument, expected)| &argument.ty != expected)
                        {
                            self.diagnostics.push(Diagnostic::error(
                                "E3005",
                                "function-value argument type mismatch",
                                span,
                            ));
                            return None;
                        }
                        return Some(TypedExpr {
                            kind: IrExprKind::CallValue {
                                callee: Box::new(TypedExpr {
                                    kind: IrExprKind::Local(slot),
                                    ty: IrType::Function {
                                        parameters,
                                        result: result.clone(),
                                    },
                                    span,
                                }),
                                arguments: args,
                            },
                            ty: *result,
                            span,
                        });
                    }
                }
                let Expr::Name { value: name, .. } = callee.as_ref() else {
                    self.diagnostics.push(Diagnostic::error(
                        "E3001",
                        "only direct named calls are supported",
                        span,
                    ));
                    return None;
                };
                let Some(sig) = self.signatures.get(name).cloned() else {
                    self.diagnostics.push(Diagnostic::error(
                        "E3004",
                        format!("unknown function '{name}' in IR"),
                        span,
                    ));
                    return None;
                };
                if arguments.len() != sig.parameters.len() {
                    self.diagnostics.push(Diagnostic::error(
                        "E3006",
                        "wrong number of function arguments",
                        span,
                    ));
                    return None;
                }
                let args = arguments
                    .iter()
                    .zip(&sig.parameters)
                    .map(|(argument, expected)| {
                        self.expression_expected(&argument.value, Some(expected))
                    })
                    .collect::<Option<Vec<_>>>()?;
                if args.iter().zip(&sig.parameters).any(|(a, p)| &a.ty != p) {
                    self.diagnostics.push(Diagnostic::error(
                        "E3005",
                        "function argument type mismatch",
                        span,
                    ));
                    return None;
                }
                (
                    IrExprKind::Call {
                        function: name.clone(),
                        arguments: args,
                    },
                    sig.result,
                )
            }
            _ => {
                self.diagnostics.push(Diagnostic::error(
                    "E3001",
                    "expression is not yet supported by the Phase 3 IR lowerer",
                    span,
                ));
                return None;
            }
        };
        if let Some(IrType::Optional(inner)) = expected {
            if &ty == inner.as_ref() {
                return Some(TypedExpr {
                    kind: IrExprKind::OptionalSome(Box::new(TypedExpr { kind, ty, span })),
                    ty: IrType::Optional(inner.clone()),
                    span,
                });
            }
        }
        Some(TypedExpr { kind, ty, span })
    }
}
// The restricted evaluator is intentionally self-contained and fuel-bounded.
#[allow(clippy::too_many_lines)]
fn eval_constant(expression: &Expr, fuel: &mut usize) -> Result<TypedExpr, String> {
    if *fuel == 0 {
        return Err("comptime evaluation exceeded its 10,000-step fuel limit".into());
    }
    *fuel -= 1;
    let span = expression.span();
    let (kind, ty) = match expression {
        Expr::Integer { value, .. } => {
            let clean = value.replace('_', "");
            let parsed = clean
                .strip_prefix("0x")
                .map_or_else(
                    || {
                        clean
                            .strip_prefix("0b")
                            .map_or_else(|| clean.parse().ok(), |v| i64::from_str_radix(v, 2).ok())
                    },
                    |v| i64::from_str_radix(v, 16).ok(),
                )
                .ok_or_else(|| {
                    "comptime integer is outside the supported 64-bit range".to_string()
                })?;
            (IrExprKind::Int(parsed), IrType::Int)
        }
        Expr::Float { value, .. } => {
            value
                .parse::<f64>()
                .map_err(|_| "invalid floating-point constant".to_string())?;
            (IrExprKind::Float(value.clone()), IrType::Float)
        }
        Expr::Boolean { value, .. } => (IrExprKind::Bool(*value), IrType::Bool),
        Expr::String { kind, value, .. } => {
            (IrExprKind::Str(decode_string(*kind, value)), IrType::Str)
        }
        Expr::Group { value, .. } => {
            let value = eval_constant(value, fuel)?;
            (value.kind, value.ty)
        }
        Expr::Unary {
            operator: astra_syntax::Punct::Minus,
            value,
            ..
        } => {
            let value = eval_constant(value, fuel)?;
            let kind = match value.kind {
                IrExprKind::Int(v) => IrExprKind::Int(
                    v.checked_neg()
                        .ok_or_else(|| "comptime integer overflow".to_string())?,
                ),
                IrExprKind::Float(v) => IrExprKind::Float(format!(
                    "{}",
                    -v.parse::<f64>()
                        .map_err(|_| "invalid floating-point constant".to_string())?
                )),
                _ => return Err("comptime unary minus requires a numeric constant".into()),
            };
            (kind, value.ty)
        }
        Expr::Not { value, .. } => {
            let value = eval_constant(value, fuel)?;
            let IrExprKind::Bool(v) = value.kind else {
                return Err("comptime not requires a Bool constant".into());
            };
            (IrExprKind::Bool(!v), IrType::Bool)
        }
        Expr::Binary {
            left,
            operator,
            right,
            ..
        } => {
            let left = eval_constant(left, fuel)?;
            let right = eval_constant(right, fuel)?;
            if left.ty != right.ty {
                return Err("comptime binary operands have different types".into());
            }
            match (left.kind, right.kind) {
                (IrExprKind::Int(a), IrExprKind::Int(b)) => {
                    let value = match operator {
                        BinaryOperator::Add => IrExprKind::Int(
                            a.checked_add(b)
                                .ok_or_else(|| "comptime integer overflow".to_string())?,
                        ),
                        BinaryOperator::Subtract => IrExprKind::Int(
                            a.checked_sub(b)
                                .ok_or_else(|| "comptime integer overflow".to_string())?,
                        ),
                        BinaryOperator::Multiply => IrExprKind::Int(
                            a.checked_mul(b)
                                .ok_or_else(|| "comptime integer overflow".to_string())?,
                        ),
                        BinaryOperator::Divide | BinaryOperator::IntegerDivide => {
                            IrExprKind::Int(a.checked_div(b).ok_or_else(|| {
                                "comptime division by zero or overflow".to_string()
                            })?)
                        }
                        BinaryOperator::Remainder => {
                            IrExprKind::Int(a.checked_rem(b).ok_or_else(|| {
                                "comptime division by zero or overflow".to_string()
                            })?)
                        }
                        BinaryOperator::Equal => IrExprKind::Bool(a == b),
                        BinaryOperator::NotEqual => IrExprKind::Bool(a != b),
                        BinaryOperator::Less => IrExprKind::Bool(a < b),
                        BinaryOperator::LessEqual => IrExprKind::Bool(a <= b),
                        BinaryOperator::Greater => IrExprKind::Bool(a > b),
                        BinaryOperator::GreaterEqual => IrExprKind::Bool(a >= b),
                        _ => {
                            return Err(
                                "operator is not supported in comptime integer expressions".into(),
                            );
                        }
                    };
                    let ty = if matches!(value, IrExprKind::Bool(_)) {
                        IrType::Bool
                    } else {
                        IrType::Int
                    };
                    (value, ty)
                }
                (IrExprKind::Bool(a), IrExprKind::Bool(b)) => {
                    let value = match operator {
                        BinaryOperator::And => a && b,
                        BinaryOperator::Or => a || b,
                        BinaryOperator::Equal => a == b,
                        BinaryOperator::NotEqual => a != b,
                        _ => {
                            return Err(
                                "operator is not supported in comptime Bool expressions".into()
                            );
                        }
                    };
                    (IrExprKind::Bool(value), IrType::Bool)
                }
                _ => {
                    return Err(
                        "comptime expression uses a non-constant or unsupported operation".into(),
                    );
                }
            }
        }
        _ => {
            return Err(
                "comptime only accepts literal and pure constant expressions in this phase".into(),
            );
        }
    };
    Ok(TypedExpr { kind, ty, span })
}

fn stmt_span(s: &Statement) -> Span {
    match s {
        Statement::Let { span, .. }
        | Statement::Return { span, .. }
        | Statement::Fail { span, .. }
        | Statement::Break { span }
        | Statement::Continue { span }
        | Statement::Assert { span, .. }
        | Statement::Defer { span, .. }
        | Statement::Assignment { span, .. }
        | Statement::For { span, .. }
        | Statement::While { span, .. }
        | Statement::Scope { span, .. }
        | Statement::Expression { span, .. } => *span,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use astra_syntax::parse;
    #[test]
    fn lowers_match_to_single_subject_binding_and_ordered_branches() {
        let parsed = parse(
            "fn subject() -> Int { 42 } fn main() -> Int { match subject() { 42 => 42, _ => 0 } }",
        );
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        let lowered = lower(&parsed.module);
        assert!(lowered.diagnostics.is_empty(), "{:?}", lowered.diagnostics);
        let Some(IrStatement::Return {
            value: Some(value), ..
        }) = lowered.program.functions["main"].body.last()
        else {
            panic!("expected match return value");
        };
        let IrExprKind::Let {
            value: subject,
            body,
            ..
        } = &value.kind
        else {
            panic!("match subject must be evaluated into a local exactly once");
        };
        assert!(
            matches!(subject.kind, IrExprKind::Call { ref function, .. } if function == "subject")
        );
        assert!(matches!(body.kind, IrExprKind::If { .. }));
    }

    #[test]
    fn lowers_lambda_with_by_value_capture_and_function_value_call() {
        let parsed = parse(
            "fn main() -> Int { let unused = [1]\n let base = 40\n let add = (value: Int) => base + value\n add(2) }",
        );
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        let lowered = lower(&parsed.module);
        assert!(lowered.diagnostics.is_empty(), "{:?}", lowered.diagnostics);
        assert!(lowered.program.functions.contains_key("__lambda_main_0"));
        assert!(matches!(
            lowered.program.functions["main"].body.last(),
            Some(IrStatement::Return {
                value: Some(TypedExpr {
                    kind: IrExprKind::CallValue { .. },
                    ..
                }),
                ..
            })
        ));
        assert_eq!(
            lowered.program.functions["__lambda_main_0"].parameters,
            vec![IrType::Int, IrType::Int]
        );
    }

    #[test]
    fn nested_closures_capture_only_their_required_free_variables() {
        let parsed = parse(
            "fn main() -> Int { let unused = [1]\n let base = 40\n let make = (offset: Int) => { let add = (value: Int) => base + offset + value\n add }\n let add_two = make(1)\n add_two(1) }",
        );
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        let lowered = lower(&parsed.module);
        assert!(lowered.diagnostics.is_empty(), "{:?}", lowered.diagnostics);
        assert_eq!(
            lowered.program.functions["__lambda_main_0"].parameters,
            vec![IrType::Int, IrType::Int]
        );
        assert_eq!(
            lowered.program.functions["__lambda___lambda_main_0_0"].parameters,
            vec![IrType::Int, IrType::Int, IrType::Int]
        );
    }

    #[test]
    fn infers_lambda_parameter_types_from_function_contexts() {
        for source in [
            "fn apply(operation: fn(Int) -> Int) -> Int { operation(2) }\nfn main() -> Int { apply((value) => value + 40) }",
            "fn main() -> Int { let operation: fn(Int) -> Int = (value) => value + 40\n operation(2) }",
            "fn make() -> fn(Int) -> Int { (value) => value + 40 }",
        ] {
            let parsed = parse(source);
            assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
            let lowered = lower(&parsed.module);
            assert!(lowered.diagnostics.is_empty(), "{:?}", lowered.diagnostics);
        }
    }

    #[test]
    fn preserves_lowering_diagnostics_from_inside_closure_bodies() {
        let parsed = parse("fn main() { let invalid = (value: Int) => [] }");
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        let lowered = lower(&parsed.module);
        assert!(
            lowered
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "E3005"),
            "{:?}",
            lowered.diagnostics
        );
    }

    #[test]
    fn rejects_closure_parameters_with_inout_mode_until_reference_calls_exist() {
        let parsed = parse("fn main() { let update = (inout value: Int) => value }");
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        let lowered = lower(&parsed.module);
        assert!(
            lowered
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "E3001")
        );
    }

    #[test]
    fn lowers_typed_arithmetic_and_local_slots() {
        let parsed = parse(
            "fn add(a: Int, b: Int) -> Int { let total = a + b
 total }",
        );
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        let lowered = lower(&parsed.module);
        assert!(lowered.diagnostics.is_empty(), "{:?}", lowered.diagnostics);
        let f = lowered.program.functions.get("add").unwrap();
        assert_eq!(f.parameters, vec![IrType::Int, IrType::Int]);
        assert_eq!(f.local_count, 3);
        assert!(matches!(f.body.last(), Some(IrStatement::Return { .. })));
    }
    #[test]
    fn lowers_integer_compound_assignment_operators() {
        for (operator, expected) in [
            ("+=", IrBinaryOp::Add),
            ("-=", IrBinaryOp::Sub),
            ("*=", IrBinaryOp::Mul),
            ("//=", IrBinaryOp::IntDiv),
            ("%=", IrBinaryOp::Rem),
        ] {
            let source =
                format!("fn update() -> Int {{ var total = 40\n total {operator} 2\n total }}");
            let parsed = parse(&source);
            assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
            let lowered = lower(&parsed.module);
            assert!(
                lowered.diagnostics.is_empty(),
                "{operator}: {:?}",
                lowered.diagnostics
            );
            let function = lowered.program.functions.get("update").unwrap();
            assert!(
                matches!(function.body.get(1), Some(IrStatement::Assign { value: TypedExpr { kind: IrExprKind::Binary { op, .. }, .. }, .. }) if *op == expected)
            );
        }
    }

    #[test]
    fn lowers_float_compound_assignment_operators() {
        for (operator, expected) in [
            ("+=", IrBinaryOp::Add),
            ("-=", IrBinaryOp::Sub),
            ("*=", IrBinaryOp::Mul),
            ("/=", IrBinaryOp::Div),
            ("%=", IrBinaryOp::Rem),
        ] {
            let source = format!(
                "fn update() -> Float {{ var total = 40.0\n total {operator} 2.0\n total }}"
            );
            let parsed = parse(&source);
            assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
            let lowered = lower(&parsed.module);
            assert!(
                lowered.diagnostics.is_empty(),
                "{operator}: {:?}",
                lowered.diagnostics
            );
            let function = lowered.program.functions.get("update").unwrap();
            assert!(matches!(
                function.body.get(1),
                Some(IrStatement::Assign {
                    value: TypedExpr {
                        kind: IrExprKind::Binary { op, .. },
                        ..
                    },
                    ..
                }) if *op == expected
            ));
        }
    }

    #[test]
    fn rejects_unsupported_compound_assignment_targets_and_types() {
        for source in [
            "fn invalid() -> Int { let total = 40\n total += 2\n total }",
            "fn invalid() -> Float { var total = 4.0\n total //= 2.0\n total }",
            "fn invalid() -> Int { var total = 40\n total /= 2\n total }",
            "fn invalid() { var values = [1, 2]\n values[0] += 1 }",
        ] {
            let parsed = parse(source);
            assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
            let lowered = lower(&parsed.module);
            assert!(
                !lowered.diagnostics.is_empty(),
                "source unexpectedly lowered: {source}"
            );
        }
    }

    #[test]
    fn rejects_assignment_to_immutable_local() {
        let parsed = parse("fn invalid() -> Int { let total = 40\n total = 42\n total }");
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        let lowered = lower(&parsed.module);
        assert!(
            lowered
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "E3006")
        );
    }

    #[test]
    fn lowers_branch_local_bindings_into_distinct_slots() {
        let parsed = parse(
            "fn choose(flag: Bool) -> Int { if flag { let value = 1\n value } else { let value = 2\n value } }",
        );
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        let lowered = lower(&parsed.module);
        assert!(lowered.diagnostics.is_empty(), "{:?}", lowered.diagnostics);
        let function = lowered.program.functions.get("choose").unwrap();
        assert_eq!(function.local_count, 3);
        let Some(IrStatement::Return {
            value: Some(value), ..
        }) = function.body.last()
        else {
            panic!("expected return");
        };
        let IrExprKind::If {
            then_statements,
            else_statements,
            ..
        } = &value.kind
        else {
            panic!("expected if");
        };
        let IrStatement::Let {
            slot: then_slot, ..
        } = &then_statements[0]
        else {
            panic!("expected then let");
        };
        let IrStatement::Let {
            slot: else_slot, ..
        } = &else_statements[0]
        else {
            panic!("expected else let");
        };
        assert_ne!(then_slot, else_slot);
    }

    #[test]
    fn evaluates_pure_comptime_expression_during_lowering() {
        let parsed = parse("fn answer() -> Int { comptime { 40 + 2 } }");
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        let lowered = lower(&parsed.module);
        assert!(lowered.diagnostics.is_empty(), "{:?}", lowered.diagnostics);
        let function = lowered.program.functions.get("answer").unwrap();
        let Some(IrStatement::Return {
            value: Some(value), ..
        }) = function.body.last()
        else {
            panic!("expected return");
        };
        assert_eq!(value.kind, IrExprKind::Int(42));
    }

    #[test]
    fn rejects_non_constant_comptime_expressions() {
        let parsed = parse("fn answer(x: Int) -> Int { comptime { x + 1 } }");
        let lowered = lower(&parsed.module);
        assert!(lowered.diagnostics.iter().any(|d| d.code == "E3007"));
    }

    #[test]
    fn lowers_value_producing_if_expression() {
        let parsed = parse("fn choose(flag: Bool) -> Int { if flag { 1 } else { 2 } }");
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        let lowered = lower(&parsed.module);
        assert!(lowered.diagnostics.is_empty(), "{:?}", lowered.diagnostics);
        let function = lowered.program.functions.get("choose").unwrap();
        let Some(IrStatement::Return {
            value: Some(value), ..
        }) = function.body.last()
        else {
            panic!("expected return");
        };
        assert!(matches!(value.kind, IrExprKind::If { .. }));
    }
    #[test]
    fn lowers_list_iteration_with_typed_loop_binding() {
        let parsed = parse(
            "fn sum(values: List<Int>) -> Int { var total = 0\n for value in values { total = total + value }\n total }",
        );
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        let lowered = lower(&parsed.module);
        assert!(lowered.diagnostics.is_empty(), "{:?}", lowered.diagnostics);
        let function = lowered.program.functions.get("sum").unwrap();
        assert!(
            function
                .body
                .iter()
                .any(|statement| matches!(statement, IrStatement::ForEach { .. }))
        );
    }

    #[test]
    fn lowers_set_iteration_to_a_typed_sorted_snapshot() {
        let parsed =
            parse("fn visit(values: Set<Int>) { for value in values { let copy = value } }");
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        let lowered = lower(&parsed.module);
        assert!(lowered.diagnostics.is_empty(), "{:?}", lowered.diagnostics);
        let function = lowered.program.functions.get("visit").unwrap();
        let Some(IrStatement::ForEach { iterable, .. }) = function
            .body
            .iter()
            .find(|s| matches!(s, IrStatement::ForEach { .. }))
        else {
            panic!("expected set foreach");
        };
        assert!(matches!(iterable.kind, IrExprKind::SetValues(_)));
        assert_eq!(iterable.ty, IrType::List(Box::new(IrType::Int)));
    }

    #[test]
    fn lowers_typed_map_assignment_through_mutable_binding() {
        let parsed =
            parse("fn update() { var values: Map<Str, Int> = [:]\n values[\"answer\"] = 42 }");
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        let lowered = lower(&parsed.module);
        assert!(lowered.diagnostics.is_empty(), "{:?}", lowered.diagnostics);
        assert!(
            lowered.program.functions["update"]
                .body
                .iter()
                .any(|statement| matches!(statement, IrStatement::MapSet { .. }))
        );
    }

    #[test]
    fn rejects_mutating_map_through_immutable_binding() {
        let parsed =
            parse("fn invalid() { let values: Map<Str, Int> = [:]\n values[\"answer\"] = 42 }");
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        let lowered = lower(&parsed.module);
        assert!(
            lowered
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "E3006")
        );
    }

    #[test]
    fn rejects_map_assignment_with_mismatched_key_or_value_type() {
        for source in [
            "fn invalid() { var values: Map<Str, Int> = [:]\n values[1] = 42 }",
            "fn invalid() { var values: Map<Str, Int> = [:]\n values[\"answer\"] = true }",
        ] {
            let parsed = parse(source);
            assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
            let lowered = lower(&parsed.module);
            assert_eq!(lowered.diagnostics.len(), 1);
        }
    }

    #[test]
    fn rejects_mutating_list_through_immutable_binding() {
        let parsed = parse("fn invalid() { let values = [1, 2]\n values[0] = 3 }");
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        let lowered = lower(&parsed.module);
        assert!(
            lowered
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "E3006")
        );
    }

    #[test]
    fn rejects_list_mutation_with_wrong_element_type() {
        let parsed = parse("fn invalid() { var values = [1, 2]\n values[0] = true }");
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        let lowered = lower(&parsed.module);
        assert!(
            lowered
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "E3002")
        );
    }

    #[test]
    fn rejects_mixed_type_list_literals() {
        let parsed = parse("fn invalid() { let values = [1, true] }");
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        let lowered = lower(&parsed.module);
        assert!(
            lowered
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "E3005")
        );
    }

    #[test]
    fn rejects_non_list_non_range_for_loop_iterables() {
        let parsed = parse("fn invalid() { for item in true { } }");
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        let lowered = lower(&parsed.module);
        assert!(
            lowered
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "E3005"),
            "{:?}",
            lowered.diagnostics
        );
    }

    #[test]
    fn rejects_break_and_continue_outside_loops() {
        for (source, expected) in [
            ("fn invalid() { break }", "E3009"),
            ("fn invalid() { continue }", "E3010"),
        ] {
            let parsed = parse(source);
            assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
            let lowered = lower(&parsed.module);
            assert!(
                lowered
                    .diagnostics
                    .iter()
                    .any(|diagnostic| diagnostic.code == expected),
                "{:?}",
                lowered.diagnostics
            );
        }
    }

    #[test]
    fn lowers_record_metadata_and_forward_declared_record_fields() {
        let parsed = parse(
            "type First { second: Second }\ntype Second { value: Int }\nfn build() -> First { First(second: Second(value: 42)) }",
        );
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        let lowered = lower(&parsed.module);
        assert!(lowered.diagnostics.is_empty(), "{:?}", lowered.diagnostics);
        assert_eq!(
            lowered.program.records["First"].fields[0].ty,
            IrType::Record("Second".into())
        );
        assert_eq!(lowered.program.records["Second"].fields[0].name, "value");
    }

    #[test]
    fn lowers_record_field_defaults_and_explicit_overrides_in_declaration_order() {
        let parsed = parse(
            "type Point { x: Int = 40 + 2, label: Str = \"origin\", y: Int }\nfn make() -> Point { Point(y: 9) }\nfn override_default() -> Point { Point(x: 7, label: \"custom\", y: 9) }",
        );
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        let lowered = lower(&parsed.module);
        assert!(lowered.diagnostics.is_empty(), "{:?}", lowered.diagnostics);
        let info = &lowered.program.records["Point"];
        assert_eq!(info.defaults.len(), 3);
        assert_eq!(info.defaults[0].as_ref().unwrap().kind, IrExprKind::Int(42));
        assert_eq!(
            info.defaults[1].as_ref().unwrap().kind,
            IrExprKind::Str("origin".into())
        );
        let function = &lowered.program.functions["make"];
        let Some(IrStatement::Return {
            value: Some(value), ..
        }) = function.body.last()
        else {
            panic!("expected record return");
        };
        let IrExprKind::RecordValue { fields, .. } = &value.kind else {
            panic!("expected record value");
        };
        assert_eq!(fields[0].kind, IrExprKind::Int(42));
        assert_eq!(fields[1].kind, IrExprKind::Str("origin".into()));
        assert_eq!(fields[2].kind, IrExprKind::Int(9));
        let override_function = &lowered.program.functions["override_default"];
        let Some(IrStatement::Return {
            value: Some(value), ..
        }) = override_function.body.last()
        else {
            panic!("expected record return");
        };
        let IrExprKind::RecordValue { fields, .. } = &value.kind else {
            panic!("expected record value");
        };
        assert_eq!(fields[0].kind, IrExprKind::Int(7));
        assert_eq!(fields[1].kind, IrExprKind::Str("custom".into()));
    }

    #[test]
    fn supports_generic_record_defaults_after_type_substitution() {
        let parsed = parse(
            "type Box<T> { value: T = 42, label: Str = \"box\" }\nfn make() -> Box<Int> { Box() }",
        );
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        let lowered = lower(&parsed.module);
        assert!(lowered.diagnostics.is_empty(), "{:?}", lowered.diagnostics);
        let info = &lowered.program.records["Box<Int>"];
        assert_eq!(info.fields[0].ty, IrType::Int);
        assert_eq!(info.defaults[0].as_ref().unwrap().ty, IrType::Int);
    }

    #[test]
    fn rejects_missing_required_fields_and_invalid_defaults() {
        for source in [
            "type Point { x: Int = 1, y: Int }\nfn bad() -> Point { Point() }",
            "type Point { x: Int = unknown }\nfn bad() -> Point { Point() }",
            "type Point { x: Int = helper() }\nfn helper() -> Int { 1 }\nfn bad() -> Point { Point() }",
            "type Point { x: Int = true }\nfn bad() -> Point { Point() }",
        ] {
            let parsed = parse(source);
            assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
            let lowered = lower(&parsed.module);
            assert!(
                !lowered.diagnostics.is_empty(),
                "invalid default or missing required field was accepted: {source}"
            );
        }
    }

    #[test]
    fn rejects_invalid_record_constructor_field_sets_and_types() {
        for source in [
            "type Point { x: Int, y: Int }\nfn bad() -> Point { Point(x: 1) }",
            "type Point { x: Int, y: Int }\nfn bad() -> Point { Point(x: 1, x: 2) }",
            "type Point { x: Int, y: Int }\nfn bad() -> Point { Point(x: 1, other: 2) }",
            "type Point { x: Int, y: Int }\nfn bad() -> Point { Point(x: 1, y: true) }",
            "type Point { x: Int, y: Int }\nfn bad() -> Point { Point(1, 2) }",
            "type Point { x: Int, y: Int }\nfn bad() -> Point { Point(x: 1, 2) }",
        ] {
            let parsed = parse(source);
            assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
            let lowered = lower(&parsed.module);
            assert!(
                !lowered.diagnostics.is_empty(),
                "invalid record constructor was accepted: {source}"
            );
        }
    }

    #[test]
    fn rejects_unknown_record_field_access() {
        let parsed =
            parse("type Point { x: Int }\nfn bad() -> Int { let point = Point(x: 42)\n point.y }");
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        let lowered = lower(&parsed.module);
        assert!(
            lowered
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "E3004"),
            "{:?}",
            lowered.diagnostics
        );
    }

    #[test]
    fn infers_and_substitutes_nested_generic_record_compositions() {
        let parsed = parse(
            "type Box<T> { value: T }\ntype Envelope<T> { payload: Box<List<T>> }\nfn main() -> Int { let inner = Box(value: [42]) let outer = Envelope(payload: inner) outer.payload.value[0] }",
        );
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        let lowered = lower(&parsed.module);
        assert!(lowered.diagnostics.is_empty(), "{:?}", lowered.diagnostics);
        assert_eq!(
            lowered.program.records["Envelope<Int>"].fields[0].ty,
            IrType::Record("Box<List<Int>>".into())
        );

        let contextual = parse(
            "type Box<T> { value: T }\ntype Envelope<T> { payload: Box<List<T>> }\nfn main() -> Int { let outer: Envelope<Int> = Envelope(payload: Box(value: [42])) outer.payload.value[0] }",
        );
        assert!(
            contextual.diagnostics.is_empty(),
            "{:?}",
            contextual.diagnostics
        );
        let contextual_lowered = lower(&contextual.module);
        assert!(
            contextual_lowered.diagnostics.is_empty(),
            "{:?}",
            contextual_lowered.diagnostics
        );
        assert_eq!(
            contextual_lowered.program.records["Envelope<Int>"].fields[0].ty,
            IrType::Record("Box<List<Int>>".into())
        );
    }

    #[test]
    fn lowers_recursive_generic_record_metadata_without_unbounded_expansion() {
        let parsed = parse(
            "type Node<T> { value: T, next: Node<T> }\nfn read(node: Node<Int>) -> Int { node.value }",
        );
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        let lowered = lower(&parsed.module);
        assert!(lowered.diagnostics.is_empty(), "{:?}", lowered.diagnostics);
        let node = &lowered.program.records["Node<Int>"];
        assert_eq!(node.generic_arguments, vec![IrType::Int]);
        assert_eq!(node.fields[1].ty, IrType::Record("Node<Int>".into()));
    }

    #[test]
    fn lowers_generic_record_instantiations_with_concrete_field_types() {
        let parsed = parse(
            "type Box<T> { value: T }\nfn read(item: Box<Int>) -> Int { item.value }\nfn main() -> Int { let item = Box(value: 42) item.value }",
        );
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        let lowered = lower(&parsed.module);
        assert!(lowered.diagnostics.is_empty(), "{:?}", lowered.diagnostics);
        assert_eq!(
            lowered.program.records["Box<Int>"].fields[0].ty,
            IrType::Int
        );
        assert_eq!(
            lowered.program.functions["read"].parameters[0],
            IrType::Record("Box<Int>".into())
        );
    }

    #[test]
    fn mismatched_call_arguments_are_rejected() {
        let parsed = parse("fn one(x: Int) -> Int { x } fn bad() -> Int { one(true) }");
        let lowered = lower(&parsed.module);
        assert!(lowered.diagnostics.iter().any(|d| d.code == "E3005"));
    }
    #[test]
    fn lowers_external_function_metadata_and_calls() {
        let parsed = parse(
            "extern \"C\" link \"sample\" { fn add(a: Int, b: Float) -> Int fn ready(value: Bool) -> Bool fn reset() }\nfn main() -> Int { add(2, 3.0) }",
        );
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        let lowered = lower(&parsed.module);
        assert!(lowered.diagnostics.is_empty(), "{:?}", lowered.diagnostics);
        let external = &lowered.program.external_functions["add"];
        assert_eq!(external.abi, "C");
        assert_eq!(external.library.as_deref(), Some("sample"));
        assert_eq!(external.symbol, "add");
        assert_eq!(external.parameters, vec![IrType::Int, IrType::Float]);
        assert_eq!(external.result, IrType::Int);
        assert_eq!(
            lowered.program.external_functions["ready"].parameters,
            vec![IrType::Bool]
        );
        assert_eq!(
            lowered.program.external_functions["reset"].result,
            IrType::Unit
        );
        let Some(IrStatement::Return {
            value: Some(value), ..
        }) = lowered.program.functions["main"].body.last()
        else {
            panic!("expected a return value in main");
        };
        assert!(matches!(value.kind, IrExprKind::Call { ref function, .. } if function == "add"));
    }

    #[test]
    fn rejects_unsupported_external_types_during_ir_lowering() {
        let parsed = parse("extern \"C\" { fn consume(value: Str) -> Int }");
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        let lowered = lower(&parsed.module);
        assert!(
            lowered
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "E3012")
        );
        assert!(lowered.program.external_functions.is_empty());
    }
    #[test]
    fn lowers_external_call_inside_unsafe_expression_block() {
        let parsed = parse(
            "extern \"C\" link \"sample\" { fn add(a: Int, b: Int) -> Int }\nfn main() -> Int uses native { unsafe { add(20, 22) } }",
        );
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        let lowered = lower(&parsed.module);
        assert!(lowered.diagnostics.is_empty(), "{:?}", lowered.diagnostics);
        let Some(IrStatement::Return {
            value: Some(value), ..
        }) = lowered.program.functions["main"].body.last()
        else {
            panic!("expected the unsafe FFI call to become main's return value");
        };
        assert!(matches!(value.kind, IrExprKind::Call { ref function, .. } if function == "add"));
    }
    #[test]
    fn canonical_function_identity_is_independent_of_local_link_name() {
        let parsed = parse("fn linked_answer() -> Int { 42 }");
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        let lowered = lower_with_canonical_functions(
            &parsed.module,
            &[(
                "linked_answer".to_owned(),
                "pkg:calc@1::lib::answer".to_owned(),
            )],
        );
        assert!(lowered.diagnostics.is_empty(), "{:?}", lowered.diagnostics);
        assert_eq!(
            lowered.program.functions["linked_answer"]
                .canonical_id
                .as_deref(),
            Some("pkg:calc@1::lib::answer")
        );
        assert_eq!(
            lowered.program.functions["linked_answer"].name,
            "linked_answer"
        );
    }

    #[test]
    fn canonical_function_identity_rejects_duplicate_ids_and_missing_links() {
        let parsed = parse("fn one() {}\nfn two() {}");
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        let lowered = lower_with_canonical_functions(
            &parsed.module,
            &[
                ("one".to_owned(), "pkg:calc@1::lib::same".to_owned()),
                ("two".to_owned(), "pkg:calc@1::lib::same".to_owned()),
                ("missing".to_owned(), "pkg:calc@1::lib::missing".to_owned()),
            ],
        );
        assert!(
            lowered
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "E3013")
        );
        assert!(
            lowered
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "E3014")
        );
    }
    #[test]
    fn canonical_function_ids_keep_side_by_side_major_versions_distinct() {
        let parsed = parse("fn v1() -> Int { 1 }\nfn v2() -> Int { 2 }");
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        let lowered = lower_with_canonical_functions(
            &parsed.module,
            &[
                ("v1".to_owned(), "pkg:calc@1::lib::answer".to_owned()),
                ("v2".to_owned(), "pkg:calc@2::lib::answer".to_owned()),
            ],
        );
        assert!(lowered.diagnostics.is_empty(), "{:?}", lowered.diagnostics);
        assert_ne!(
            lowered.program.functions["v1"].canonical_id,
            lowered.program.functions["v2"].canonical_id
        );
    }
    #[test]
    fn canonical_nominal_type_ids_are_package_and_major_aware() {
        let parsed = parse("type Point { x: Int }\nenum Color { Red }");
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        let lowered = lower_with_canonical_nominal_types(
            &parsed.module,
            &[
                ("Point".to_owned(), "pkg:geo@1::lib::Point".to_owned()),
                ("Color".to_owned(), "pkg:geo@2::lib::Color".to_owned()),
            ],
        );
        assert!(lowered.diagnostics.is_empty(), "{:?}", lowered.diagnostics);
        assert_eq!(
            lowered.program.canonical_nominal_types["Point"],
            "pkg:geo@1::lib::Point"
        );
        assert_eq!(
            lowered.program.canonical_nominal_types["Color"],
            "pkg:geo@2::lib::Color"
        );
        assert_ne!(
            lowered.program.canonical_nominal_types["Point"],
            lowered.program.canonical_nominal_types["Color"]
        );
    }

    #[test]
    fn canonical_nominal_type_ids_reject_duplicate_and_missing_bindings() {
        let parsed = parse("type Point { x: Int }");
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        let lowered = lower_with_canonical_nominal_types(
            &parsed.module,
            &[
                ("Point".to_owned(), "pkg:geo@1::lib::Point".to_owned()),
                ("Missing".to_owned(), "pkg:geo@1::lib::Missing".to_owned()),
                ("Point".to_owned(), "pkg:geo@1::lib::Point".to_owned()),
            ],
        );
        assert!(
            lowered
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "E3015")
        );
        assert!(
            lowered
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "E3016")
        );
    }
}
