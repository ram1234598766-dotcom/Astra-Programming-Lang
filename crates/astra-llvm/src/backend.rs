use std::collections::BTreeMap;
use std::path::Path;

use astra_ir::{IrBinaryOp, IrExprKind, IrFunction, IrStatement, IrType, Program, TypedExpr};
use inkwell::{
    AddressSpace, FloatPredicate, IntPredicate, OptimizationLevel,
    basic_block::BasicBlock,
    builder::Builder,
    context::Context,
    module::Module,
    targets::{CodeModel, FileType, InitializationConfig, RelocMode, Target, TargetMachine},
    types::{BasicMetadataTypeEnum, BasicType, BasicTypeEnum},
    values::{
        AggregateValueEnum, BasicMetadataValueEnum, BasicValue, BasicValueEnum, FunctionValue,
        PointerValue,
    },
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CodegenError {
    Unsupported(String),
    InvalidIr(String),
    Llvm(String),
}

impl std::fmt::Display for CodegenError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unsupported(message) => write!(formatter, "unsupported LLVM lowering: {message}"),
            Self::InvalidIr(message) => write!(formatter, "invalid typed IR: {message}"),
            Self::Llvm(message) => write!(formatter, "LLVM error: {message}"),
        }
    }
}

impl std::error::Error for CodegenError {}

/// Lowers the current scalar IR subset to verified LLVM IR text.
///
/// Supported initially: Int, Float, Bool, unit-returning functions, local variables,
/// direct calls, scalar arithmetic/comparisons, boolean operations, and straight-line
/// let, assignment, assert, and return statements.
///
/// # Errors
///
/// Returns an error when the typed IR contains unsupported constructs, invalid local
/// references, or when LLVM rejects the generated module.
/// Lowers the supported scalar IR subset to verified LLVM IR text.
///
/// # Errors
///
/// Returns an error when the IR contains unsupported constructs or LLVM rejects the module.
pub fn emit_ir(program: &Program) -> Result<String, CodegenError> {
    let context = Context::create();
    let module = compile_module(&context, program)?;
    Ok(module.print_to_string().to_string())
}

/// Emits a native object file for the host target from the supported scalar IR subset.
///
/// # Errors
///
/// Returns an error when native target initialization, IR lowering, or object emission fails.
pub fn emit_object(program: &Program, output: &Path) -> Result<(), CodegenError> {
    let context = Context::create();
    let module = compile_module(&context, program)?;
    Target::initialize_native(&InitializationConfig::default()).map_err(CodegenError::Llvm)?;
    let triple = TargetMachine::get_default_triple();
    let target =
        Target::from_triple(&triple).map_err(|error| CodegenError::Llvm(error.to_string()))?;
    let target_machine = target
        .create_target_machine(
            &triple,
            "generic",
            "",
            OptimizationLevel::Default,
            RelocMode::Default,
            CodeModel::Default,
        )
        .ok_or_else(|| CodegenError::Llvm("could not create host target machine".to_owned()))?;
    if output.to_str().is_none() {
        return Err(CodegenError::InvalidIr(
            "object output path must be valid UTF-8".to_owned(),
        ));
    }
    module.set_triple(&triple);
    module.set_data_layout(&target_machine.get_target_data().get_data_layout());
    target_machine
        .write_to_file(&module, FileType::Object, output)
        .map_err(|error| CodegenError::Llvm(error.to_string()))
}

fn contains_stack_backed_list(ty: &IrType) -> bool {
    match ty {
        IrType::List(_) => true,
        IrType::Tuple(elements) => elements.iter().any(contains_stack_backed_list),
        _ => false,
    }
}

fn compile_module<'ctx>(
    context: &'ctx Context,
    program: &Program,
) -> Result<Module<'ctx>, CodegenError> {
    let module = context.create_module("astra");
    let builder = context.create_builder();
    let mut functions = BTreeMap::new();

    for function in program.functions.values() {
        if contains_stack_backed_list(&function.result) {
            return Err(CodegenError::Unsupported(format!(
                "function '{}' returns a value containing list storage that cannot escape its stack frame",
                function.name
            )));
        }
        let parameters = function
            .parameters
            .iter()
            .map(|ty| llvm_type(context, ty).map(BasicTypeEnum::into))
            .collect::<Result<Vec<BasicMetadataTypeEnum>, _>>()?;
        let function_type = match &function.result {
            IrType::Unit => context.void_type().fn_type(&parameters, false),
            result => llvm_type(context, result)?.fn_type(&parameters, false),
        };
        let value = module.add_function(&function.name, function_type, None);
        functions.insert(function.name.clone(), value);
    }

    for function in program.functions.values() {
        let value = functions.get(&function.name).ok_or_else(|| {
            CodegenError::InvalidIr(format!("missing declaration for '{}'", function.name))
        })?;
        compile_function(context, &module, &builder, *value, function, &functions)?;
    }

    module
        .verify()
        .map_err(|error| CodegenError::Llvm(error.to_string()))?;
    Ok(module)
}
fn llvm_type<'ctx>(
    context: &'ctx Context,
    ty: &IrType,
) -> Result<BasicTypeEnum<'ctx>, CodegenError> {
    match ty {
        IrType::Int => Ok(context.i64_type().into()),
        IrType::Float => Ok(context.f64_type().into()),
        IrType::Bool => Ok(context.bool_type().into()),
        IrType::Str => Ok(context.ptr_type(AddressSpace::default()).into()),
        IrType::Optional(inner) => {
            let inner_type = llvm_type(context, inner)?;
            Ok(context
                .struct_type(&[context.bool_type().into(), inner_type], false)
                .into())
        }
        IrType::List(element) => {
            let _ = llvm_type(context, element)?;
            let node_pointer = context.ptr_type(AddressSpace::default());
            Ok(context
                .struct_type(&[node_pointer.into(), context.i64_type().into()], false)
                .into())
        }
        IrType::Tuple(elements) => {
            let fields = elements
                .iter()
                .map(|element| llvm_type(context, element))
                .collect::<Result<Vec<_>, _>>()?;
            Ok(context.struct_type(&fields, false).into())
        }
        other => Err(CodegenError::Unsupported(format!("type {other:?}"))),
    }
}

fn llvm_list_node_type<'ctx>(
    context: &'ctx Context,
    element_type: &IrType,
) -> Result<inkwell::types::StructType<'ctx>, CodegenError> {
    let element_type = llvm_type(context, element_type)?;
    let next_pointer = context.ptr_type(AddressSpace::default());
    Ok(context.struct_type(&[element_type, next_pointer.into()], false))
}

fn build_entry_alloca<'ctx>(
    context: &'ctx Context,
    function_value: FunctionValue<'ctx>,
    ty: BasicTypeEnum<'ctx>,
    name: &str,
) -> Result<PointerValue<'ctx>, CodegenError> {
    let entry = function_value.get_first_basic_block().ok_or_else(|| {
        CodegenError::InvalidIr("function has no entry block for local allocation".to_owned())
    })?;
    let alloca_builder = context.create_builder();
    if let Some(first_instruction) = entry.get_first_instruction() {
        alloca_builder.position_before(&first_instruction);
    } else {
        alloca_builder.position_at_end(entry);
    }
    alloca_builder.build_alloca(ty, name).map_err(builder_error)
}

#[allow(clippy::too_many_lines)]
fn compile_function<'ctx>(
    context: &'ctx Context,
    module: &Module<'ctx>,
    builder: &Builder<'ctx>,
    function_value: FunctionValue<'ctx>,
    function: &IrFunction,
    functions: &BTreeMap<String, FunctionValue<'ctx>>,
) -> Result<(), CodegenError> {
    let entry = context.append_basic_block(function_value, "entry");
    builder.position_at_end(entry);

    let mut slot_types = vec![None; function.local_count];
    for (index, ty) in function.parameters.iter().enumerate() {
        if let Some(slot) = slot_types.get_mut(index) {
            *slot = Some(ty.clone());
        }
    }
    collect_slot_types(&function.name, &function.body, &mut slot_types)?;

    let mut slots: Vec<Option<PointerValue<'ctx>>> = vec![None; function.local_count];
    for (index, ty) in slot_types.iter().enumerate() {
        if let Some(ty) = ty {
            let llvm_type = llvm_type(context, ty)?;
            slots[index] = Some(
                builder
                    .build_alloca(llvm_type, &format!("slot{index}"))
                    .map_err(builder_error)?,
            );
        }
    }
    for (index, _) in function.parameters.iter().enumerate() {
        let parameter = function_value
            .get_nth_param(u32::try_from(index).map_err(|_| {
                CodegenError::InvalidIr("too many parameters in function".to_owned())
            })?)
            .ok_or_else(|| {
                CodegenError::InvalidIr(format!("missing parameter {index} in '{}'", function.name))
            })?;
        let pointer = slots[index].ok_or_else(|| {
            CodegenError::InvalidIr(format!(
                "parameter slot {index} is missing in '{}'",
                function.name
            ))
        })?;
        builder
            .build_store(pointer, parameter)
            .map_err(builder_error)?;
    }

    compile_statements(
        context,
        module,
        builder,
        function_value,
        &function.name,
        &function.body,
        &slots,
        functions,
        &mut Vec::new(),
    )?;

    if builder
        .get_insert_block()
        .is_some_and(|block| block.get_terminator().is_none())
    {
        if function.result == IrType::Unit {
            builder.build_return(None).map_err(builder_error)?;
        } else {
            return Err(CodegenError::InvalidIr(format!(
                "function '{}' can reach its end without returning",
                function.name
            )));
        }
    }
    Ok(())
}

#[allow(clippy::too_many_lines)]
fn collect_slot_types(
    function_name: &str,
    statements: &[IrStatement],
    slot_types: &mut [Option<IrType>],
) -> Result<(), CodegenError> {
    for statement in statements {
        match statement {
            IrStatement::Let { slot, value, .. } | IrStatement::Assign { slot, value, .. } => {
                let Some(slot_type) = slot_types.get_mut(*slot) else {
                    return Err(CodegenError::InvalidIr(format!(
                        "local slot {slot} is outside function '{function_name}'"
                    )));
                };
                if slot_type
                    .as_ref()
                    .is_some_and(|existing| existing != &value.ty)
                {
                    return Err(CodegenError::InvalidIr(format!(
                        "local slot {slot} changes type in '{function_name}'"
                    )));
                }
                *slot_type = Some(value.ty.clone());
                collect_expression_slot_types(function_name, value, slot_types)?;
            }
            IrStatement::Return {
                value: Some(value), ..
            }
            | IrStatement::Fail { value, .. }
            | IrStatement::Evaluate { value, .. }
            | IrStatement::Defer { value, .. }
            | IrStatement::RecordSet { value, .. } => {
                collect_expression_slot_types(function_name, value, slot_types)?;
            }
            IrStatement::Assert { condition, .. } => {
                collect_expression_slot_types(function_name, condition, slot_types)?;
            }
            IrStatement::If {
                condition,
                then_body,
                else_body,
                ..
            } => {
                collect_expression_slot_types(function_name, condition, slot_types)?;
                collect_slot_types(function_name, then_body, slot_types)?;
                collect_slot_types(function_name, else_body, slot_types)?;
            }
            IrStatement::While {
                condition, body, ..
            } => {
                collect_expression_slot_types(function_name, condition, slot_types)?;
                collect_slot_types(function_name, body, slot_types)?;
            }
            IrStatement::Scope { body, .. } => {
                collect_slot_types(function_name, body, slot_types)?;
            }
            IrStatement::ListSet {
                slot, index, value, ..
            } => {
                let expected_list_type = IrType::List(Box::new(value.ty.clone()));
                let Some(slot_type) = slot_types.get_mut(*slot) else {
                    return Err(CodegenError::InvalidIr(format!(
                        "list mutation slot {slot} is outside function '{function_name}'"
                    )));
                };
                if slot_type
                    .as_ref()
                    .is_some_and(|existing| existing != &expected_list_type)
                {
                    return Err(CodegenError::InvalidIr(format!(
                        "list mutation slot {slot} has an incompatible element type in '{function_name}'"
                    )));
                }
                *slot_type = Some(expected_list_type);
                collect_expression_slot_types(function_name, index, slot_types)?;
                collect_expression_slot_types(function_name, value, slot_types)?;
            }
            IrStatement::MapSet { key, value, .. } => {
                collect_expression_slot_types(function_name, key, slot_types)?;
                collect_expression_slot_types(function_name, value, slot_types)?;
            }
            IrStatement::ForEach {
                binding_slot,
                list_slot,
                index_slot,
                iterable,
                body,
                ..
            } => {
                let IrType::List(element_type) = &iterable.ty else {
                    return Err(CodegenError::Unsupported(format!(
                        "for-each iteration over type {:?} in '{function_name}'",
                        iterable.ty
                    )));
                };
                for (slot, expected_type) in [
                    (list_slot, iterable.ty.clone()),
                    (binding_slot, element_type.as_ref().clone()),
                    (index_slot, IrType::Int),
                ] {
                    let Some(slot_type) = slot_types.get_mut(*slot) else {
                        return Err(CodegenError::InvalidIr(format!(
                            "for-each local slot {slot} is outside function '{function_name}'"
                        )));
                    };
                    if slot_type
                        .as_ref()
                        .is_some_and(|existing| existing != &expected_type)
                    {
                        return Err(CodegenError::InvalidIr(format!(
                            "for-each local slot {slot} has an incompatible type in '{function_name}'"
                        )));
                    }
                    *slot_type = Some(expected_type);
                }
                collect_expression_slot_types(function_name, iterable, slot_types)?;
                collect_slot_types(function_name, body, slot_types)?;
            }
            IrStatement::ForRange {
                binding_slot,
                end_slot,
                start,
                end,
                body,
                ..
            } => {
                for slot in [binding_slot, end_slot] {
                    let Some(slot_type) = slot_types.get_mut(*slot) else {
                        return Err(CodegenError::InvalidIr(format!(
                            "for-range local slot {slot} is outside function '{function_name}'"
                        )));
                    };
                    if slot_type
                        .as_ref()
                        .is_some_and(|existing| existing != &IrType::Int)
                    {
                        return Err(CodegenError::InvalidIr(format!(
                            "for-range local slot {slot} is not Int in '{function_name}'"
                        )));
                    }
                    *slot_type = Some(IrType::Int);
                }
                collect_expression_slot_types(function_name, start, slot_types)?;
                collect_expression_slot_types(function_name, end, slot_types)?;
                collect_slot_types(function_name, body, slot_types)?;
            }
            IrStatement::Return { value: None, .. }
            | IrStatement::Break { .. }
            | IrStatement::Continue { .. } => {}
        }
    }
    Ok(())
}

fn collect_expression_slot_types(
    function_name: &str,
    expression: &TypedExpr,
    slot_types: &mut [Option<IrType>],
) -> Result<(), CodegenError> {
    match &expression.kind {
        IrExprKind::Neg(value)
        | IrExprKind::Not(value)
        | IrExprKind::OptionalSome(value)
        | IrExprKind::OptionalIsSome(value)
        | IrExprKind::OptionalPayload(value)
        | IrExprKind::OptionalPropagate(value) => {
            collect_expression_slot_types(function_name, value, slot_types)?;
        }
        IrExprKind::Binary { left, right, .. } => {
            collect_expression_slot_types(function_name, left, slot_types)?;
            collect_expression_slot_types(function_name, right, slot_types)?;
        }
        IrExprKind::If {
            condition,
            then_statements,
            then_value,
            else_statements,
            else_value,
        } => {
            collect_expression_slot_types(function_name, condition, slot_types)?;
            collect_slot_types(function_name, then_statements, slot_types)?;
            collect_expression_slot_types(function_name, then_value, slot_types)?;
            collect_slot_types(function_name, else_statements, slot_types)?;
            collect_expression_slot_types(function_name, else_value, slot_types)?;
        }
        IrExprKind::List(items) | IrExprKind::Tuple(items) => {
            for item in items {
                collect_expression_slot_types(function_name, item, slot_types)?;
            }
        }
        IrExprKind::Index { base, index } => {
            collect_expression_slot_types(function_name, base, slot_types)?;
            collect_expression_slot_types(function_name, index, slot_types)?;
        }
        IrExprKind::TupleIndex { tuple, .. } => {
            collect_expression_slot_types(function_name, tuple, slot_types)?;
        }
        IrExprKind::TupleDynamicIndex { tuple, index } => {
            collect_expression_slot_types(function_name, tuple, slot_types)?;
            collect_expression_slot_types(function_name, index, slot_types)?;
        }
        IrExprKind::Let { slot, value, body } => {
            let Some(slot_type) = slot_types.get_mut(*slot) else {
                return Err(CodegenError::InvalidIr(format!(
                    "expression local slot {slot} is outside function '{function_name}'"
                )));
            };
            if slot_type
                .as_ref()
                .is_some_and(|existing| existing != &value.ty)
            {
                return Err(CodegenError::InvalidIr(format!(
                    "expression local slot {slot} changes type in '{function_name}'"
                )));
            }
            *slot_type = Some(value.ty.clone());
            collect_expression_slot_types(function_name, value, slot_types)?;
            collect_expression_slot_types(function_name, body, slot_types)?;
        }
        IrExprKind::Call { arguments, .. } => {
            for argument in arguments {
                collect_expression_slot_types(function_name, argument, slot_types)?;
            }
        }
        _ => {}
    }
    Ok(())
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn compile_list_set<'ctx>(
    context: &'ctx Context,
    module: &Module<'ctx>,
    builder: &Builder<'ctx>,
    function_value: FunctionValue<'ctx>,
    function_name: &str,
    slot: usize,
    index: &TypedExpr,
    value: &TypedExpr,
    slots: &[Option<PointerValue<'ctx>>],
    functions: &BTreeMap<String, FunctionValue<'ctx>>,
    loop_targets: &mut Vec<(BasicBlock<'ctx>, BasicBlock<'ctx>)>,
) -> Result<(), CodegenError> {
    if index.ty != IrType::Int {
        return Err(CodegenError::InvalidIr(format!(
            "list mutation index is not Int in '{function_name}'"
        )));
    }

    let list_pointer = slots.get(slot).and_then(|slot| *slot).ok_or_else(|| {
        CodegenError::InvalidIr(format!(
            "list mutation slot {slot} is not allocated in '{function_name}'"
        ))
    })?;
    let index_value = compile_expression(
        context,
        module,
        builder,
        index,
        slots,
        functions,
        loop_targets,
    )?
    .into_int_value();
    let replacement_value = compile_expression(
        context,
        module,
        builder,
        value,
        slots,
        functions,
        loop_targets,
    )?;

    let list_type = IrType::List(Box::new(value.ty.clone()));
    let list_struct_type = llvm_type(context, &list_type)?.into_struct_type();
    let list_value = builder
        .build_load(list_struct_type, list_pointer, "list.set.list")
        .map_err(builder_error)?
        .into_struct_value();
    let head = builder
        .build_extract_value(list_value, 0, "list.set.head")
        .map_err(builder_error)?
        .into_pointer_value();
    let length = builder
        .build_extract_value(list_value, 1, "list.set.length")
        .map_err(builder_error)?
        .into_int_value();

    let negative = builder
        .build_int_compare(
            IntPredicate::SLT,
            index_value,
            context.i64_type().const_zero(),
            "list.set.negative",
        )
        .map_err(builder_error)?;
    let out_of_bounds = builder
        .build_int_compare(IntPredicate::SGE, index_value, length, "list.set.oob")
        .map_err(builder_error)?;
    let invalid = builder
        .build_or(negative, out_of_bounds, "list.set.invalid")
        .map_err(builder_error)?;
    emit_trap_if(context, module, builder, invalid, "list.set.bounds")?;

    let node_type = llvm_list_node_type(
        context,
        match &list_type {
            IrType::List(element) => element,
            _ => unreachable!(),
        },
    )?;
    let cursor_pointer = build_entry_alloca(
        context,
        function_value,
        context.ptr_type(AddressSpace::default()).into(),
        "list.set.cursor",
    )?;
    let counter_pointer = build_entry_alloca(
        context,
        function_value,
        context.i64_type().into(),
        "list.set.counter",
    )?;
    builder
        .build_store(cursor_pointer, head)
        .map_err(builder_error)?;
    builder
        .build_store(counter_pointer, context.i64_type().const_zero())
        .map_err(builder_error)?;

    let condition_block = context.append_basic_block(function_value, "list.set.cond");
    let body_block = context.append_basic_block(function_value, "list.set.body");
    let exit_block = context.append_basic_block(function_value, "list.set.exit");
    builder
        .build_unconditional_branch(condition_block)
        .map_err(builder_error)?;

    builder.position_at_end(condition_block);
    let counter = builder
        .build_load(
            context.i64_type(),
            counter_pointer,
            "list.set.counter.value",
        )
        .map_err(builder_error)?
        .into_int_value();
    let condition = builder
        .build_int_compare(IntPredicate::SLT, counter, index_value, "list.set.walk")
        .map_err(builder_error)?;
    builder
        .build_conditional_branch(condition, body_block, exit_block)
        .map_err(builder_error)?;

    builder.position_at_end(body_block);
    let cursor = builder
        .build_load(
            context.ptr_type(AddressSpace::default()),
            cursor_pointer,
            "list.set.cursor.value",
        )
        .map_err(builder_error)?
        .into_pointer_value();
    let next_pointer = builder
        .build_struct_gep(node_type, cursor, 1, "list.set.next.ptr")
        .map_err(builder_error)?;
    let next = builder
        .build_load(
            context.ptr_type(AddressSpace::default()),
            next_pointer,
            "list.set.next",
        )
        .map_err(builder_error)?
        .into_pointer_value();
    builder
        .build_store(cursor_pointer, next)
        .map_err(builder_error)?;
    let next_counter = builder
        .build_int_add(
            counter,
            context.i64_type().const_int(1, false),
            "list.set.next.counter",
        )
        .map_err(builder_error)?;
    builder
        .build_store(counter_pointer, next_counter)
        .map_err(builder_error)?;
    builder
        .build_unconditional_branch(condition_block)
        .map_err(builder_error)?;

    builder.position_at_end(exit_block);
    let cursor = builder
        .build_load(
            context.ptr_type(AddressSpace::default()),
            cursor_pointer,
            "list.set.cursor.value",
        )
        .map_err(builder_error)?
        .into_pointer_value();
    let element_pointer = builder
        .build_struct_gep(node_type, cursor, 0, "list.set.element.ptr")
        .map_err(builder_error)?;
    builder
        .build_store(element_pointer, replacement_value)
        .map_err(builder_error)?;
    Ok(())
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn compile_statements<'ctx>(
    context: &'ctx Context,
    module: &Module<'ctx>,
    builder: &Builder<'ctx>,
    function_value: FunctionValue<'ctx>,
    function_name: &str,
    statements: &[IrStatement],
    slots: &[Option<PointerValue<'ctx>>],
    functions: &BTreeMap<String, FunctionValue<'ctx>>,
    loop_targets: &mut Vec<(BasicBlock<'ctx>, BasicBlock<'ctx>)>,
) -> Result<(), CodegenError> {
    for statement in statements {
        let current_block = builder.get_insert_block().ok_or_else(|| {
            CodegenError::InvalidIr(format!("function '{function_name}' has no insertion block"))
        })?;
        if current_block.get_terminator().is_some() {
            break;
        }

        match statement {
            IrStatement::Let { slot, value, .. } | IrStatement::Assign { slot, value, .. } => {
                let result = compile_expression(
                    context,
                    module,
                    builder,
                    value,
                    slots,
                    functions,
                    loop_targets,
                )?;
                let pointer = slots.get(*slot).and_then(|slot| *slot).ok_or_else(|| {
                    CodegenError::InvalidIr(format!(
                        "local slot {slot} is not allocated in '{function_name}'"
                    ))
                })?;
                builder
                    .build_store(pointer, result)
                    .map_err(builder_error)?;
            }
            IrStatement::Return { value, .. } => {
                let result = value
                    .as_ref()
                    .map(|value| {
                        compile_expression(
                            context,
                            module,
                            builder,
                            value,
                            slots,
                            functions,
                            loop_targets,
                        )
                    })
                    .transpose()?;
                let return_value = result.as_ref().map(|value| value as &dyn BasicValue);
                builder.build_return(return_value).map_err(builder_error)?;
            }
            IrStatement::Evaluate { value, .. } => {
                let _ = compile_expression(
                    context,
                    module,
                    builder,
                    value,
                    slots,
                    functions,
                    loop_targets,
                )?;
            }
            IrStatement::Assert { condition, .. } => {
                let value = compile_expression(
                    context,
                    module,
                    builder,
                    condition,
                    slots,
                    functions,
                    loop_targets,
                )?
                .into_int_value();
                let pass = context.append_basic_block(function_value, "assert.pass");
                let fail = context.append_basic_block(function_value, "assert.fail");
                builder
                    .build_conditional_branch(value, pass, fail)
                    .map_err(builder_error)?;
                builder.position_at_end(fail);
                builder.build_unreachable().map_err(builder_error)?;
                builder.position_at_end(pass);
            }
            IrStatement::If {
                condition,
                then_body,
                else_body,
                ..
            } => {
                let condition = compile_expression(
                    context,
                    module,
                    builder,
                    condition,
                    slots,
                    functions,
                    loop_targets,
                )?
                .into_int_value();
                let then_block = context.append_basic_block(function_value, "if.then");
                let else_block = context.append_basic_block(function_value, "if.else");
                let merge_block = context.append_basic_block(function_value, "if.merge");
                builder
                    .build_conditional_branch(condition, then_block, else_block)
                    .map_err(builder_error)?;

                builder.position_at_end(then_block);
                compile_statements(
                    context,
                    module,
                    builder,
                    function_value,
                    function_name,
                    then_body,
                    slots,
                    functions,
                    loop_targets,
                )?;
                let then_end = builder.get_insert_block().ok_or_else(|| {
                    CodegenError::InvalidIr("if then branch has no insertion block".to_owned())
                })?;
                let then_reaches_merge = then_end.get_terminator().is_none();
                if then_reaches_merge {
                    builder
                        .build_unconditional_branch(merge_block)
                        .map_err(builder_error)?;
                }

                builder.position_at_end(else_block);
                compile_statements(
                    context,
                    module,
                    builder,
                    function_value,
                    function_name,
                    else_body,
                    slots,
                    functions,
                    loop_targets,
                )?;
                let else_end = builder.get_insert_block().ok_or_else(|| {
                    CodegenError::InvalidIr("if else branch has no insertion block".to_owned())
                })?;
                let else_reaches_merge = else_end.get_terminator().is_none();
                if else_reaches_merge {
                    builder
                        .build_unconditional_branch(merge_block)
                        .map_err(builder_error)?;
                }

                builder.position_at_end(merge_block);
                if !then_reaches_merge && !else_reaches_merge {
                    builder.build_unreachable().map_err(builder_error)?;
                }
            }
            IrStatement::While {
                condition, body, ..
            } => {
                let condition_block = context.append_basic_block(function_value, "while.cond");
                let body_block = context.append_basic_block(function_value, "while.body");
                let exit_block = context.append_basic_block(function_value, "while.exit");
                builder
                    .build_unconditional_branch(condition_block)
                    .map_err(builder_error)?;

                builder.position_at_end(condition_block);
                let condition = compile_expression(
                    context,
                    module,
                    builder,
                    condition,
                    slots,
                    functions,
                    loop_targets,
                )?
                .into_int_value();
                builder
                    .build_conditional_branch(condition, body_block, exit_block)
                    .map_err(builder_error)?;

                builder.position_at_end(body_block);
                loop_targets.push((exit_block, condition_block));
                let body_result = compile_statements(
                    context,
                    module,
                    builder,
                    function_value,
                    function_name,
                    body,
                    slots,
                    functions,
                    loop_targets,
                );
                loop_targets.pop();
                body_result?;
                let body_end = builder.get_insert_block().ok_or_else(|| {
                    CodegenError::InvalidIr("while body has no insertion block".to_owned())
                })?;
                if body_end.get_terminator().is_none() {
                    builder
                        .build_unconditional_branch(condition_block)
                        .map_err(builder_error)?;
                }
                builder.position_at_end(exit_block);
            }
            IrStatement::ForEach {
                binding_slot,
                list_slot,
                index_slot,
                iterable,
                body,
                ..
            } => {
                let IrType::List(element_type) = &iterable.ty else {
                    return Err(CodegenError::Unsupported(format!(
                        "for-each iteration over type {:?} in '{function_name}'",
                        iterable.ty
                    )));
                };
                let list_value = compile_expression(
                    context,
                    module,
                    builder,
                    iterable,
                    slots,
                    functions,
                    loop_targets,
                )?;
                let list_pointer = slots.get(*list_slot).and_then(|slot| *slot).ok_or_else(
                    || {
                        CodegenError::InvalidIr(format!(
                            "for-each list slot {list_slot} is not allocated in '{function_name}'"
                        ))
                    },
                )?;
                let binding_pointer = slots
                    .get(*binding_slot)
                    .and_then(|slot| *slot)
                    .ok_or_else(|| {
                        CodegenError::InvalidIr(format!(
                            "for-each binding slot {binding_slot} is not allocated in '{function_name}'"
                        ))
                    })?;
                let index_pointer = slots.get(*index_slot).and_then(|slot| *slot).ok_or_else(
                    || {
                        CodegenError::InvalidIr(format!(
                            "for-each index slot {index_slot} is not allocated in '{function_name}'"
                        ))
                    },
                )?;
                builder
                    .build_store(list_pointer, list_value)
                    .map_err(builder_error)?;

                let list_struct_type = llvm_type(context, &iterable.ty)?.into_struct_type();
                let list_value = builder
                    .build_load(list_struct_type, list_pointer, "for.each.list")
                    .map_err(builder_error)?
                    .into_struct_value();
                let head = builder
                    .build_extract_value(list_value, 0, "for.each.head")
                    .map_err(builder_error)?
                    .into_pointer_value();
                let cursor_pointer = build_entry_alloca(
                    context,
                    function_value,
                    context.ptr_type(AddressSpace::default()).into(),
                    "for.each.cursor",
                )?;
                builder
                    .build_store(cursor_pointer, head)
                    .map_err(builder_error)?;
                builder
                    .build_store(index_pointer, context.i64_type().const_zero())
                    .map_err(builder_error)?;

                let condition_block = context.append_basic_block(function_value, "for.each.cond");
                let body_block = context.append_basic_block(function_value, "for.each.body");
                let increment_block =
                    context.append_basic_block(function_value, "for.each.increment");
                let exit_block = context.append_basic_block(function_value, "for.each.exit");
                builder
                    .build_unconditional_branch(condition_block)
                    .map_err(builder_error)?;

                builder.position_at_end(condition_block);
                let list_value = builder
                    .build_load(list_struct_type, list_pointer, "for.each.list")
                    .map_err(builder_error)?
                    .into_struct_value();
                let length = builder
                    .build_extract_value(list_value, 1, "for.each.length")
                    .map_err(builder_error)?
                    .into_int_value();
                let index = builder
                    .build_load(context.i64_type(), index_pointer, "for.each.index")
                    .map_err(builder_error)?
                    .into_int_value();
                let condition = builder
                    .build_int_compare(IntPredicate::SLT, index, length, "for.each.test")
                    .map_err(builder_error)?;
                builder
                    .build_conditional_branch(condition, body_block, exit_block)
                    .map_err(builder_error)?;

                builder.position_at_end(body_block);
                let cursor = builder
                    .build_load(
                        context.ptr_type(AddressSpace::default()),
                        cursor_pointer,
                        "for.each.cursor.value",
                    )
                    .map_err(builder_error)?
                    .into_pointer_value();
                let node_type = llvm_list_node_type(context, element_type)?;
                let value_pointer = builder
                    .build_struct_gep(node_type, cursor, 0, "for.each.value.ptr")
                    .map_err(builder_error)?;
                let element = builder
                    .build_load(
                        llvm_type(context, element_type)?,
                        value_pointer,
                        "for.each.value",
                    )
                    .map_err(builder_error)?;
                builder
                    .build_store(binding_pointer, element)
                    .map_err(builder_error)?;

                loop_targets.push((exit_block, increment_block));
                let body_result = compile_statements(
                    context,
                    module,
                    builder,
                    function_value,
                    function_name,
                    body,
                    slots,
                    functions,
                    loop_targets,
                );
                loop_targets.pop();
                body_result?;
                let body_end = builder.get_insert_block().ok_or_else(|| {
                    CodegenError::InvalidIr("for-each body has no insertion block".to_owned())
                })?;
                if body_end.get_terminator().is_none() {
                    builder
                        .build_unconditional_branch(increment_block)
                        .map_err(builder_error)?;
                }

                builder.position_at_end(increment_block);
                let cursor = builder
                    .build_load(
                        context.ptr_type(AddressSpace::default()),
                        cursor_pointer,
                        "for.each.cursor.value",
                    )
                    .map_err(builder_error)?
                    .into_pointer_value();
                let next_pointer = builder
                    .build_struct_gep(node_type, cursor, 1, "for.each.next.ptr")
                    .map_err(builder_error)?;
                let next = builder
                    .build_load(
                        context.ptr_type(AddressSpace::default()),
                        next_pointer,
                        "for.each.next",
                    )
                    .map_err(builder_error)?
                    .into_pointer_value();
                builder
                    .build_store(cursor_pointer, next)
                    .map_err(builder_error)?;
                let index = builder
                    .build_load(context.i64_type(), index_pointer, "for.each.index")
                    .map_err(builder_error)?
                    .into_int_value();
                let next_index = builder
                    .build_int_add(
                        index,
                        context.i64_type().const_int(1, false),
                        "for.each.next.index",
                    )
                    .map_err(builder_error)?;
                builder
                    .build_store(index_pointer, next_index)
                    .map_err(builder_error)?;
                builder
                    .build_unconditional_branch(condition_block)
                    .map_err(builder_error)?;
                builder.position_at_end(exit_block);
            }
            IrStatement::ForRange {
                binding_slot,
                end_slot,
                start,
                end,
                inclusive,
                body,
                ..
            } => {
                let start_value = compile_expression(
                    context,
                    module,
                    builder,
                    start,
                    slots,
                    functions,
                    loop_targets,
                )?
                .into_int_value();
                let end_value = compile_expression(
                    context,
                    module,
                    builder,
                    end,
                    slots,
                    functions,
                    loop_targets,
                )?
                .into_int_value();
                let binding_pointer = slots
                    .get(*binding_slot)
                    .and_then(|slot| *slot)
                    .ok_or_else(|| {
                        CodegenError::InvalidIr(format!(
                            "for-range binding slot {binding_slot} is not allocated in '{function_name}'"
                        ))
                    })?;
                let end_pointer = slots.get(*end_slot).and_then(|slot| *slot).ok_or_else(|| {
                    CodegenError::InvalidIr(format!(
                        "for-range end slot {end_slot} is not allocated in '{function_name}'"
                    ))
                })?;
                builder
                    .build_store(binding_pointer, start_value)
                    .map_err(builder_error)?;
                builder
                    .build_store(end_pointer, end_value)
                    .map_err(builder_error)?;

                let condition_block = context.append_basic_block(function_value, "for.range.cond");
                let body_block = context.append_basic_block(function_value, "for.range.body");
                let increment_block =
                    context.append_basic_block(function_value, "for.range.increment");
                let exit_block = context.append_basic_block(function_value, "for.range.exit");
                builder
                    .build_unconditional_branch(condition_block)
                    .map_err(builder_error)?;

                builder.position_at_end(condition_block);
                let current = builder
                    .build_load(context.i64_type(), binding_pointer, "for.range.current")
                    .map_err(builder_error)?
                    .into_int_value();
                let end_value = builder
                    .build_load(context.i64_type(), end_pointer, "for.range.end")
                    .map_err(builder_error)?
                    .into_int_value();
                let condition = builder
                    .build_int_compare(
                        if *inclusive {
                            IntPredicate::SLE
                        } else {
                            IntPredicate::SLT
                        },
                        current,
                        end_value,
                        "for.range.test",
                    )
                    .map_err(builder_error)?;
                builder
                    .build_conditional_branch(condition, body_block, exit_block)
                    .map_err(builder_error)?;

                builder.position_at_end(body_block);
                loop_targets.push((exit_block, increment_block));
                let body_result = compile_statements(
                    context,
                    module,
                    builder,
                    function_value,
                    function_name,
                    body,
                    slots,
                    functions,
                    loop_targets,
                );
                loop_targets.pop();
                body_result?;
                let body_end = builder.get_insert_block().ok_or_else(|| {
                    CodegenError::InvalidIr("for-range body has no insertion block".to_owned())
                })?;
                if body_end.get_terminator().is_none() {
                    builder
                        .build_unconditional_branch(increment_block)
                        .map_err(builder_error)?;
                }

                builder.position_at_end(increment_block);
                if *inclusive {
                    let current = builder
                        .build_load(context.i64_type(), binding_pointer, "for.range.current")
                        .map_err(builder_error)?
                        .into_int_value();
                    let end_value = builder
                        .build_load(context.i64_type(), end_pointer, "for.range.end")
                        .map_err(builder_error)?
                        .into_int_value();
                    let is_final = builder
                        .build_int_compare(IntPredicate::EQ, current, end_value, "for.range.final")
                        .map_err(builder_error)?;
                    let step_block = context.append_basic_block(function_value, "for.range.step");
                    builder
                        .build_conditional_branch(is_final, exit_block, step_block)
                        .map_err(builder_error)?;
                    builder.position_at_end(step_block);
                }
                let current = builder
                    .build_load(context.i64_type(), binding_pointer, "for.range.current")
                    .map_err(builder_error)?
                    .into_int_value();
                let next = builder
                    .build_int_add(
                        current,
                        context.i64_type().const_int(1, false),
                        "for.range.next",
                    )
                    .map_err(builder_error)?;
                builder
                    .build_store(binding_pointer, next)
                    .map_err(builder_error)?;
                builder
                    .build_unconditional_branch(condition_block)
                    .map_err(builder_error)?;
                builder.position_at_end(exit_block);
            }
            IrStatement::ListSet {
                slot, index, value, ..
            } => compile_list_set(
                context,
                module,
                builder,
                function_value,
                function_name,
                *slot,
                index,
                value,
                slots,
                functions,
                loop_targets,
            )?,
            IrStatement::Break { .. } => {
                let Some((break_target, _)) = loop_targets.last() else {
                    return Err(CodegenError::InvalidIr(format!(
                        "break outside a loop in '{function_name}'"
                    )));
                };
                builder
                    .build_unconditional_branch(*break_target)
                    .map_err(builder_error)?;
            }
            IrStatement::Continue { .. } => {
                let Some((_, continue_target)) = loop_targets.last() else {
                    return Err(CodegenError::InvalidIr(format!(
                        "continue outside a loop in '{function_name}'"
                    )));
                };
                builder
                    .build_unconditional_branch(*continue_target)
                    .map_err(builder_error)?;
            }
            IrStatement::Scope { body, .. } => compile_statements(
                context,
                module,
                builder,
                function_value,
                function_name,
                body,
                slots,
                functions,
                loop_targets,
            )?,
            other => {
                return Err(CodegenError::Unsupported(format!(
                    "statement {other:?} in function '{function_name}'"
                )));
            }
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn compile_tuple_index<'ctx>(
    context: &'ctx Context,
    module: &Module<'ctx>,
    builder: &Builder<'ctx>,
    tuple: &TypedExpr,
    index: usize,
    result_type: &IrType,
    slots: &[Option<PointerValue<'ctx>>],
    functions: &BTreeMap<String, FunctionValue<'ctx>>,
    loop_targets: &mut Vec<(BasicBlock<'ctx>, BasicBlock<'ctx>)>,
) -> Result<BasicValueEnum<'ctx>, CodegenError> {
    let IrType::Tuple(element_types) = &tuple.ty else {
        return Err(CodegenError::InvalidIr(
            "tuple index base has a non-tuple type".to_owned(),
        ));
    };
    let field_type = element_types.get(index).ok_or_else(|| {
        CodegenError::InvalidIr(format!(
            "tuple index {index} is outside tuple length {}",
            element_types.len()
        ))
    })?;
    if field_type != result_type {
        return Err(CodegenError::InvalidIr(format!(
            "tuple index {index} result type does not match its field type"
        )));
    }
    let tuple_value = compile_expression(
        context,
        module,
        builder,
        tuple,
        slots,
        functions,
        loop_targets,
    )?
    .into_struct_value();
    let index = u32::try_from(index)
        .map_err(|_| CodegenError::InvalidIr("tuple has too many elements".to_owned()))?;
    builder
        .build_extract_value(tuple_value, index, "tuple.index")
        .map_err(builder_error)
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn compile_tuple_dynamic_index<'ctx>(
    context: &'ctx Context,
    module: &Module<'ctx>,
    builder: &Builder<'ctx>,
    tuple: &TypedExpr,
    index: &TypedExpr,
    result_type: &IrType,
    slots: &[Option<PointerValue<'ctx>>],
    functions: &BTreeMap<String, FunctionValue<'ctx>>,
    loop_targets: &mut Vec<(BasicBlock<'ctx>, BasicBlock<'ctx>)>,
) -> Result<BasicValueEnum<'ctx>, CodegenError> {
    let IrType::Tuple(element_types) = &tuple.ty else {
        return Err(CodegenError::InvalidIr(
            "dynamic tuple index base has a non-tuple type".to_owned(),
        ));
    };
    let Some(element_type) = element_types.first() else {
        return Err(CodegenError::Unsupported(
            "dynamic indexing into an empty tuple".to_owned(),
        ));
    };
    if element_types.iter().any(|ty| ty != element_type) {
        return Err(CodegenError::Unsupported(
            "dynamic indexing requires a homogeneous tuple".to_owned(),
        ));
    }
    if result_type != element_type || index.ty != IrType::Int {
        return Err(CodegenError::InvalidIr(
            "dynamic tuple index has an inconsistent element or index type".to_owned(),
        ));
    }

    let tuple_value = compile_expression(
        context,
        module,
        builder,
        tuple,
        slots,
        functions,
        loop_targets,
    )?
    .into_struct_value();
    let index_value = compile_expression(
        context,
        module,
        builder,
        index,
        slots,
        functions,
        loop_targets,
    )?
    .into_int_value();
    let negative = builder
        .build_int_compare(
            IntPredicate::SLT,
            index_value,
            context.i64_type().const_zero(),
            "tuple.index.negative",
        )
        .map_err(builder_error)?;
    let length = context.i64_type().const_int(
        u64::try_from(element_types.len())
            .map_err(|_| CodegenError::InvalidIr("tuple is too large".to_owned()))?,
        false,
    );
    let out_of_bounds = builder
        .build_int_compare(
            IntPredicate::SGE,
            index_value,
            length,
            "tuple.index.out.of.bounds",
        )
        .map_err(builder_error)?;
    let invalid = builder
        .build_or(negative, out_of_bounds, "tuple.index.invalid")
        .map_err(builder_error)?;
    emit_trap_if(context, module, builder, invalid, "tuple.index.bounds")?;

    let mut selected = llvm_type(context, result_type)?.const_zero();
    for field_index in 0..element_types.len() {
        let field = builder
            .build_extract_value(
                tuple_value,
                u32::try_from(field_index)
                    .map_err(|_| CodegenError::InvalidIr("tuple is too large".to_owned()))?,
                "tuple.dynamic.field",
            )
            .map_err(builder_error)?;
        let matches = builder
            .build_int_compare(
                IntPredicate::EQ,
                index_value,
                context.i64_type().const_int(
                    u64::try_from(field_index)
                        .map_err(|_| CodegenError::InvalidIr("tuple is too large".to_owned()))?,
                    false,
                ),
                "tuple.dynamic.matches",
            )
            .map_err(builder_error)?;
        selected = builder
            .build_select(matches, field, selected, "tuple.dynamic.select")
            .map_err(builder_error)?;
    }
    Ok(selected)
}

#[allow(clippy::too_many_lines)]
fn compile_expression<'ctx>(
    context: &'ctx Context,
    module: &Module<'ctx>,
    builder: &Builder<'ctx>,
    expression: &TypedExpr,
    slots: &[Option<PointerValue<'ctx>>],
    functions: &BTreeMap<String, FunctionValue<'ctx>>,
    loop_targets: &mut Vec<(BasicBlock<'ctx>, BasicBlock<'ctx>)>,
) -> Result<BasicValueEnum<'ctx>, CodegenError> {
    match &expression.kind {
        IrExprKind::Int(value) => Ok(context
            .i64_type()
            .const_int(u64::from_ne_bytes(value.to_ne_bytes()), true)
            .into()),
        IrExprKind::Float(value) => {
            let parsed = value.replace('_', "").parse::<f64>().map_err(|_| {
                CodegenError::InvalidIr(format!("invalid floating-point literal '{value}'"))
            })?;
            Ok(context.f64_type().const_float(parsed).into())
        }
        IrExprKind::Bool(value) => Ok(context
            .bool_type()
            .const_int(u64::from(*value), false)
            .into()),
        IrExprKind::Str(value) => {
            if value.contains('\0') {
                return Err(CodegenError::Unsupported(
                    "Str literals containing NUL bytes are not supported by the native backend"
                        .to_owned(),
                ));
            }
            builder
                .build_global_string_ptr(value, "str.literal")
                .map(|global| global.as_pointer_value().into())
                .map_err(builder_error)
        }
        IrExprKind::OptionalNone => Ok(llvm_type(context, &expression.ty)?.const_zero()),
        IrExprKind::OptionalSome(value) => {
            let IrType::Optional(inner_type) = &expression.ty else {
                return Err(CodegenError::InvalidIr(
                    "Some expression has a non-optional result type".to_owned(),
                ));
            };
            if value.ty != **inner_type {
                return Err(CodegenError::InvalidIr(
                    "Some payload type does not match its optional result type".to_owned(),
                ));
            }
            let optional_type = llvm_type(context, &expression.ty)?.into_struct_type();
            let aggregate: AggregateValueEnum<'ctx> = optional_type.const_zero().into();
            let aggregate = builder
                .build_insert_value(
                    aggregate,
                    context.bool_type().const_int(1, false),
                    0,
                    "optional.some.tag",
                )
                .map_err(builder_error)?;
            let payload = compile_expression(
                context,
                module,
                builder,
                value,
                slots,
                functions,
                loop_targets,
            )?;
            builder
                .build_insert_value(aggregate, payload, 1, "optional.some.payload")
                .map(|value| value.into_struct_value().into())
                .map_err(builder_error)
        }
        IrExprKind::OptionalIsSome(value) => {
            let IrType::Optional(_) = &value.ty else {
                return Err(CodegenError::InvalidIr(
                    "optional presence test has a non-optional operand".to_owned(),
                ));
            };
            let optional = compile_expression(
                context,
                module,
                builder,
                value,
                slots,
                functions,
                loop_targets,
            )?
            .into_struct_value();
            builder
                .build_extract_value(optional, 0, "optional.is.some")
                .map_err(builder_error)
        }
        IrExprKind::OptionalPayload(value) => {
            let IrType::Optional(inner_type) = &value.ty else {
                return Err(CodegenError::InvalidIr(
                    "optional payload extraction has a non-optional operand".to_owned(),
                ));
            };
            if expression.ty != **inner_type {
                return Err(CodegenError::InvalidIr(
                    "optional payload result type does not match its operand".to_owned(),
                ));
            }
            let optional = compile_expression(
                context,
                module,
                builder,
                value,
                slots,
                functions,
                loop_targets,
            )?
            .into_struct_value();
            builder
                .build_extract_value(optional, 1, "optional.payload")
                .map_err(builder_error)
        }
        IrExprKind::OptionalPropagate(value) => {
            let IrType::Optional(inner_type) = &value.ty else {
                return Err(CodegenError::InvalidIr(
                    "optional propagation operand has a non-optional type".to_owned(),
                ));
            };
            if expression.ty != **inner_type {
                return Err(CodegenError::InvalidIr(
                    "optional propagation result type does not match its payload".to_owned(),
                ));
            }
            let optional_value = compile_expression(
                context,
                module,
                builder,
                value,
                slots,
                functions,
                loop_targets,
            )?;
            let optional_struct = optional_value.into_struct_value();
            let present = builder
                .build_extract_value(optional_struct, 0, "optional.propagate.present")
                .map_err(builder_error)?
                .into_int_value();
            let current_block = builder.get_insert_block().ok_or_else(|| {
                CodegenError::InvalidIr("optional propagation has no insertion block".to_owned())
            })?;
            let function = current_block.get_parent().ok_or_else(|| {
                CodegenError::InvalidIr("optional propagation is outside a function".to_owned())
            })?;
            let expected_return = llvm_type(context, &value.ty)?;
            if function.get_type().get_return_type() != Some(expected_return) {
                return Err(CodegenError::InvalidIr(
                    "optional propagation requires a matching Optional function result".to_owned(),
                ));
            }
            let present_block = context.append_basic_block(function, "optional.propagate.some");
            let absent_block = context.append_basic_block(function, "optional.propagate.none");
            builder
                .build_conditional_branch(present, present_block, absent_block)
                .map_err(builder_error)?;
            builder.position_at_end(absent_block);
            builder
                .build_return(Some(&optional_value))
                .map_err(builder_error)?;
            builder.position_at_end(present_block);
            builder
                .build_extract_value(optional_struct, 1, "optional.propagate.payload")
                .map_err(builder_error)
        }
        IrExprKind::Trap => {
            let trap = module.get_function("llvm.trap").unwrap_or_else(|| {
                module.add_function("llvm.trap", context.void_type().fn_type(&[], false), None)
            });
            builder
                .build_call(trap, &[], "unreachable.trap")
                .map_err(builder_error)?;
            Ok(llvm_type(context, &expression.ty)?.const_zero())
        }
        IrExprKind::List(items) => {
            let IrType::List(element_type) = &expression.ty else {
                return Err(CodegenError::InvalidIr(
                    "list literal has a non-list expression type".to_owned(),
                ));
            };
            compile_list_literal(
                context,
                module,
                builder,
                items,
                element_type,
                &expression.ty,
                slots,
                functions,
                loop_targets,
            )
        }
        IrExprKind::Tuple(items) => {
            let IrType::Tuple(element_types) = &expression.ty else {
                return Err(CodegenError::InvalidIr(
                    "tuple literal has a non-tuple expression type".to_owned(),
                ));
            };
            if items.len() != element_types.len() {
                return Err(CodegenError::InvalidIr(
                    "tuple literal element count does not match its type".to_owned(),
                ));
            }
            let mut tuple_value: AggregateValueEnum<'ctx> = llvm_type(context, &expression.ty)?
                .into_struct_type()
                .const_zero()
                .into();
            for (index, (item, expected_type)) in items.iter().zip(element_types).enumerate() {
                if &item.ty != expected_type {
                    return Err(CodegenError::InvalidIr(format!(
                        "tuple element {index} has an incompatible type"
                    )));
                }
                let value = compile_expression(
                    context,
                    module,
                    builder,
                    item,
                    slots,
                    functions,
                    loop_targets,
                )?;
                let index = u32::try_from(index).map_err(|_| {
                    CodegenError::InvalidIr("tuple has too many elements".to_owned())
                })?;
                tuple_value = builder
                    .build_insert_value(tuple_value, value, index, "tuple.insert")
                    .map_err(builder_error)?;
            }
            Ok(tuple_value.into_struct_value().into())
        }
        IrExprKind::TupleIndex { tuple, index } => compile_tuple_index(
            context,
            module,
            builder,
            tuple,
            *index,
            &expression.ty,
            slots,
            functions,
            loop_targets,
        ),
        IrExprKind::TupleDynamicIndex { tuple, index } => compile_tuple_dynamic_index(
            context,
            module,
            builder,
            tuple,
            index,
            &expression.ty,
            slots,
            functions,
            loop_targets,
        ),
        IrExprKind::Index { base, index } => match &base.ty {
            IrType::List(_) => compile_list_index(
                context,
                module,
                builder,
                base,
                index,
                &expression.ty,
                slots,
                functions,
                loop_targets,
            ),
            other => Err(CodegenError::Unsupported(format!(
                "indexing into type {other:?}"
            ))),
        },
        IrExprKind::Local(slot) => {
            let pointer = slots.get(*slot).and_then(|slot| *slot).ok_or_else(|| {
                CodegenError::InvalidIr(format!("local slot {slot} is not allocated"))
            })?;
            builder
                .build_load(llvm_type(context, &expression.ty)?, pointer, "load")
                .map_err(builder_error)
        }
        IrExprKind::Neg(value) => {
            let compiled = compile_expression(
                context,
                module,
                builder,
                value,
                slots,
                functions,
                loop_targets,
            )?;
            if value.ty == IrType::Float {
                builder
                    .build_float_neg(compiled.into_float_value(), "fneg")
                    .map(Into::into)
                    .map_err(builder_error)
            } else {
                builder
                    .build_int_neg(compiled.into_int_value(), "neg")
                    .map(Into::into)
                    .map_err(builder_error)
            }
        }
        IrExprKind::Not(value) => {
            let value = compile_expression(
                context,
                module,
                builder,
                value,
                slots,
                functions,
                loop_targets,
            )?
            .into_int_value();
            builder
                .build_not(value, "not")
                .map(Into::into)
                .map_err(builder_error)
        }
        IrExprKind::Binary { op, left, right } => {
            if matches!(op, IrBinaryOp::And | IrBinaryOp::Or) {
                let left_value = compile_expression(
                    context,
                    module,
                    builder,
                    left,
                    slots,
                    functions,
                    loop_targets,
                )?
                .into_int_value();
                return compile_short_circuit(
                    context,
                    module,
                    builder,
                    *op,
                    left_value,
                    right,
                    slots,
                    functions,
                    loop_targets,
                );
            }

            if left.ty == IrType::Str || right.ty == IrType::Str {
                if left.ty != IrType::Str
                    || right.ty != IrType::Str
                    || !matches!(op, IrBinaryOp::Eq | IrBinaryOp::Ne)
                {
                    return Err(CodegenError::Unsupported(format!("operator {op:?} on Str")));
                }
                if functions.contains_key("strcmp") {
                    return Err(CodegenError::InvalidIr(
                        "function name 'strcmp' is reserved by the LLVM string comparison helper"
                            .to_owned(),
                    ));
                }
                let left_value = compile_expression(
                    context,
                    module,
                    builder,
                    left,
                    slots,
                    functions,
                    loop_targets,
                )?
                .into_pointer_value();
                let right_value = compile_expression(
                    context,
                    module,
                    builder,
                    right,
                    slots,
                    functions,
                    loop_targets,
                )?
                .into_pointer_value();
                let pointer_type = context.ptr_type(AddressSpace::default());
                let strcmp_type = context
                    .i32_type()
                    .fn_type(&[pointer_type.into(), pointer_type.into()], false);
                let strcmp = module
                    .get_function("strcmp")
                    .unwrap_or_else(|| module.add_function("strcmp", strcmp_type, None));
                let call = builder
                    .build_call(
                        strcmp,
                        &[left_value.into(), right_value.into()],
                        "str.compare",
                    )
                    .map_err(builder_error)?;
                let comparison = match call.try_as_basic_value() {
                    inkwell::values::ValueKind::Basic(value) => value.into_int_value(),
                    inkwell::values::ValueKind::Instruction(_) => {
                        return Err(CodegenError::InvalidIr(
                            "strcmp did not produce a result".to_owned(),
                        ));
                    }
                };
                return builder
                    .build_int_compare(
                        if *op == IrBinaryOp::Eq {
                            IntPredicate::EQ
                        } else {
                            IntPredicate::NE
                        },
                        comparison,
                        context.i32_type().const_zero(),
                        "str.equal",
                    )
                    .map(Into::into)
                    .map_err(builder_error);
            }

            if left.ty == IrType::Float || right.ty == IrType::Float {
                if left.ty != IrType::Float || right.ty != IrType::Float {
                    return Err(CodegenError::InvalidIr(
                        "mixed integer/float binary operands reached LLVM lowering".to_owned(),
                    ));
                }
                let left_value = compile_expression(
                    context,
                    module,
                    builder,
                    left,
                    slots,
                    functions,
                    loop_targets,
                )?
                .into_float_value();
                let right_value = compile_expression(
                    context,
                    module,
                    builder,
                    right,
                    slots,
                    functions,
                    loop_targets,
                )?
                .into_float_value();
                let value = match op {
                    IrBinaryOp::Add => builder
                        .build_float_add(left_value, right_value, "fadd")
                        .map(Into::into)
                        .map_err(builder_error)?,
                    IrBinaryOp::Sub => builder
                        .build_float_sub(left_value, right_value, "fsub")
                        .map(Into::into)
                        .map_err(builder_error)?,
                    IrBinaryOp::Mul => builder
                        .build_float_mul(left_value, right_value, "fmul")
                        .map(Into::into)
                        .map_err(builder_error)?,
                    IrBinaryOp::Div => {
                        let divisor_is_zero = builder
                            .build_float_compare(
                                FloatPredicate::OEQ,
                                right_value,
                                context.f64_type().const_float(0.0),
                                "fdiv.zero",
                            )
                            .map_err(builder_error)?;
                        emit_trap_if(context, module, builder, divisor_is_zero, "fdiv.zero.guard")?;
                        builder
                            .build_float_div(left_value, right_value, "fdiv")
                            .map(Into::into)
                            .map_err(builder_error)?
                    }
                    IrBinaryOp::Rem => {
                        return Err(CodegenError::Unsupported(
                            "floating-point remainder is not supported by the VM".to_owned(),
                        ));
                    }
                    IrBinaryOp::Eq => builder
                        .build_float_compare(FloatPredicate::OEQ, left_value, right_value, "feq")
                        .map(Into::into)
                        .map_err(builder_error)?,
                    IrBinaryOp::Ne => builder
                        .build_float_compare(FloatPredicate::UNE, left_value, right_value, "fne")
                        .map(Into::into)
                        .map_err(builder_error)?,
                    IrBinaryOp::Lt => builder
                        .build_float_compare(FloatPredicate::OLT, left_value, right_value, "flt")
                        .map(Into::into)
                        .map_err(builder_error)?,
                    IrBinaryOp::Le => builder
                        .build_float_compare(FloatPredicate::OLE, left_value, right_value, "fle")
                        .map(Into::into)
                        .map_err(builder_error)?,
                    IrBinaryOp::Gt => builder
                        .build_float_compare(FloatPredicate::OGT, left_value, right_value, "fgt")
                        .map(Into::into)
                        .map_err(builder_error)?,
                    IrBinaryOp::Ge => builder
                        .build_float_compare(FloatPredicate::OGE, left_value, right_value, "fge")
                        .map(Into::into)
                        .map_err(builder_error)?,
                    IrBinaryOp::IntDiv | IrBinaryOp::And | IrBinaryOp::Or => {
                        return Err(CodegenError::Unsupported(format!(
                            "operator {op:?} on Float"
                        )));
                    }
                };
                return Ok(value);
            }

            let left_value = compile_expression(
                context,
                module,
                builder,
                left,
                slots,
                functions,
                loop_targets,
            )?
            .into_int_value();
            let right_value = compile_expression(
                context,
                module,
                builder,
                right,
                slots,
                functions,
                loop_targets,
            )?
            .into_int_value();
            let value = match op {
                IrBinaryOp::Add => builder.build_int_add(left_value, right_value, "add"),
                IrBinaryOp::Sub => builder.build_int_sub(left_value, right_value, "sub"),
                IrBinaryOp::Mul => builder.build_int_mul(left_value, right_value, "mul"),
                IrBinaryOp::Div | IrBinaryOp::IntDiv => {
                    builder.build_int_signed_div(left_value, right_value, "div")
                }
                IrBinaryOp::Rem => builder.build_int_signed_rem(left_value, right_value, "rem"),
                IrBinaryOp::Eq => {
                    builder.build_int_compare(IntPredicate::EQ, left_value, right_value, "eq")
                }
                IrBinaryOp::Ne => {
                    builder.build_int_compare(IntPredicate::NE, left_value, right_value, "ne")
                }
                IrBinaryOp::Lt => {
                    builder.build_int_compare(IntPredicate::SLT, left_value, right_value, "lt")
                }
                IrBinaryOp::Le => {
                    builder.build_int_compare(IntPredicate::SLE, left_value, right_value, "le")
                }
                IrBinaryOp::Gt => {
                    builder.build_int_compare(IntPredicate::SGT, left_value, right_value, "gt")
                }
                IrBinaryOp::Ge => {
                    builder.build_int_compare(IntPredicate::SGE, left_value, right_value, "ge")
                }
                IrBinaryOp::And | IrBinaryOp::Or => {
                    unreachable!("short-circuit operators handled above")
                }
            }
            .map(Into::into)
            .map_err(builder_error)?;
            Ok(value)
        }
        IrExprKind::If {
            condition,
            then_statements,
            then_value,
            else_statements,
            else_value,
        } => {
            let condition = compile_expression(
                context,
                module,
                builder,
                condition,
                slots,
                functions,
                loop_targets,
            )?
            .into_int_value();
            let function = builder
                .get_insert_block()
                .and_then(inkwell::basic_block::BasicBlock::get_parent)
                .ok_or_else(|| {
                    CodegenError::InvalidIr("if expression has no parent function".to_owned())
                })?;
            let function_name = function.get_name().to_string_lossy().into_owned();
            let then_block = context.append_basic_block(function, "if.then");
            let else_block = context.append_basic_block(function, "if.else");
            let merge_block = context.append_basic_block(function, "if.merge");
            builder
                .build_conditional_branch(condition, then_block, else_block)
                .map_err(builder_error)?;

            builder.position_at_end(then_block);
            let mut then_loop_targets = loop_targets.clone();
            compile_statements(
                context,
                module,
                builder,
                function,
                &function_name,
                then_statements,
                slots,
                functions,
                &mut then_loop_targets,
            )?;
            if builder
                .get_insert_block()
                .is_some_and(|block| block.get_terminator().is_some())
            {
                return Err(CodegenError::InvalidIr(
                    "if expression then branch terminates before producing a value".to_owned(),
                ));
            }
            let then_result = compile_expression(
                context,
                module,
                builder,
                then_value,
                slots,
                functions,
                loop_targets,
            )?;
            let then_end = builder
                .get_insert_block()
                .ok_or_else(|| CodegenError::InvalidIr("if then branch has no block".to_owned()))?;
            builder
                .build_unconditional_branch(merge_block)
                .map_err(builder_error)?;

            builder.position_at_end(else_block);
            let mut else_loop_targets = loop_targets.clone();
            compile_statements(
                context,
                module,
                builder,
                function,
                &function_name,
                else_statements,
                slots,
                functions,
                &mut else_loop_targets,
            )?;
            if builder
                .get_insert_block()
                .is_some_and(|block| block.get_terminator().is_some())
            {
                return Err(CodegenError::InvalidIr(
                    "if expression else branch terminates before producing a value".to_owned(),
                ));
            }
            let else_result = compile_expression(
                context,
                module,
                builder,
                else_value,
                slots,
                functions,
                loop_targets,
            )?;
            let else_end = builder
                .get_insert_block()
                .ok_or_else(|| CodegenError::InvalidIr("if else branch has no block".to_owned()))?;
            builder
                .build_unconditional_branch(merge_block)
                .map_err(builder_error)?;

            builder.position_at_end(merge_block);
            let phi = builder
                .build_phi(llvm_type(context, &expression.ty)?, "if.result")
                .map_err(builder_error)?;
            phi.add_incoming(&[(&then_result, then_end), (&else_result, else_end)]);
            Ok(phi.as_basic_value())
        }
        IrExprKind::Let { slot, value, body } => {
            let value = compile_expression(
                context,
                module,
                builder,
                value,
                slots,
                functions,
                loop_targets,
            )?;
            let pointer = slots.get(*slot).and_then(|slot| *slot).ok_or_else(|| {
                CodegenError::InvalidIr(format!("expression local slot {slot} is not allocated"))
            })?;
            builder.build_store(pointer, value).map_err(builder_error)?;
            compile_expression(
                context,
                module,
                builder,
                body,
                slots,
                functions,
                loop_targets,
            )
        }
        IrExprKind::Call {
            function,
            arguments,
        } => {
            let callee = functions.get(function).ok_or_else(|| {
                CodegenError::InvalidIr(format!("call to unknown function '{function}'"))
            })?;
            let arguments = arguments
                .iter()
                .map(|argument| {
                    compile_expression(
                        context,
                        module,
                        builder,
                        argument,
                        slots,
                        functions,
                        loop_targets,
                    )
                    .map(BasicMetadataValueEnum::from)
                })
                .collect::<Result<Vec<_>, _>>()?;
            let call = builder
                .build_call(*callee, &arguments, "call")
                .map_err(builder_error)?;
            match call.try_as_basic_value() {
                inkwell::values::ValueKind::Basic(value) => Ok(value),
                inkwell::values::ValueKind::Instruction(_) => Err(CodegenError::Unsupported(
                    format!("unit-valued call to '{function}' used as an expression"),
                )),
            }
        }
        other => Err(CodegenError::Unsupported(format!("expression {other:?}"))),
    }
}

#[allow(clippy::too_many_arguments)]
fn compile_list_literal<'ctx>(
    context: &'ctx Context,
    module: &Module<'ctx>,
    builder: &Builder<'ctx>,
    items: &[TypedExpr],
    element_type: &IrType,
    list_ir_type: &IrType,
    slots: &[Option<PointerValue<'ctx>>],
    functions: &BTreeMap<String, FunctionValue<'ctx>>,
    loop_targets: &mut Vec<(BasicBlock<'ctx>, BasicBlock<'ctx>)>,
) -> Result<BasicValueEnum<'ctx>, CodegenError> {
    let current_block = builder
        .get_insert_block()
        .ok_or_else(|| CodegenError::InvalidIr("list literal has no insertion block".to_owned()))?;
    let function = current_block
        .get_parent()
        .ok_or_else(|| CodegenError::InvalidIr("list literal has no parent function".to_owned()))?;
    let node_type = llvm_list_node_type(context, element_type)?;
    let mut nodes = Vec::with_capacity(items.len());
    for _ in items {
        nodes.push(build_entry_alloca(
            context,
            function,
            node_type.into(),
            "list.node",
        )?);
    }

    for (index, item) in items.iter().enumerate() {
        if item.ty != *element_type {
            return Err(CodegenError::InvalidIr(
                "list literal contains an element with an inconsistent type".to_owned(),
            ));
        }
        let value = compile_expression(
            context,
            module,
            builder,
            item,
            slots,
            functions,
            loop_targets,
        )?;
        let node = nodes[index];
        let value_pointer = builder
            .build_struct_gep(node_type, node, 0, "list.node.value")
            .map_err(builder_error)?;
        builder
            .build_store(value_pointer, value)
            .map_err(builder_error)?;
        let next = nodes
            .get(index + 1)
            .copied()
            .unwrap_or_else(|| context.ptr_type(AddressSpace::default()).const_null());
        let next_pointer = builder
            .build_struct_gep(node_type, node, 1, "list.node.next")
            .map_err(builder_error)?;
        builder
            .build_store(next_pointer, next)
            .map_err(builder_error)?;
    }

    let head = nodes
        .first()
        .copied()
        .unwrap_or_else(|| context.ptr_type(AddressSpace::default()).const_null());
    let length = u64::try_from(items.len()).map_err(|_| {
        CodegenError::InvalidIr("list literal is too large for the native target".to_owned())
    })?;
    let list_type = llvm_type(context, list_ir_type)?.into_struct_type();
    let with_head = builder
        .build_insert_value(list_type.const_zero(), head, 0, "list.with.head")
        .map_err(builder_error)?
        .into_struct_value();
    let with_length = builder
        .build_insert_value(
            with_head,
            context.i64_type().const_int(length, false),
            1,
            "list.with.length",
        )
        .map_err(builder_error)?
        .into_struct_value();
    Ok(with_length.into())
}

fn emit_trap_if<'ctx>(
    context: &'ctx Context,
    module: &Module<'ctx>,
    builder: &Builder<'ctx>,
    condition: inkwell::values::IntValue<'ctx>,
    name: &str,
) -> Result<(), CodegenError> {
    let function = builder
        .get_insert_block()
        .and_then(BasicBlock::get_parent)
        .ok_or_else(|| CodegenError::InvalidIr("runtime trap has no parent function".to_owned()))?;
    let trap = module.get_function("llvm.trap").unwrap_or_else(|| {
        module.add_function("llvm.trap", context.void_type().fn_type(&[], false), None)
    });
    let trap_block = context.append_basic_block(function, &format!("{name}.trap"));
    let continue_block = context.append_basic_block(function, &format!("{name}.continue"));
    builder
        .build_conditional_branch(condition, trap_block, continue_block)
        .map_err(builder_error)?;
    builder.position_at_end(trap_block);
    builder.build_call(trap, &[], name).map_err(builder_error)?;
    builder.build_unreachable().map_err(builder_error)?;
    builder.position_at_end(continue_block);
    Ok(())
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn compile_list_index<'ctx>(
    context: &'ctx Context,
    module: &Module<'ctx>,
    builder: &Builder<'ctx>,
    base: &TypedExpr,
    index: &TypedExpr,
    result_type: &IrType,
    slots: &[Option<PointerValue<'ctx>>],
    functions: &BTreeMap<String, FunctionValue<'ctx>>,
    loop_targets: &mut Vec<(BasicBlock<'ctx>, BasicBlock<'ctx>)>,
) -> Result<BasicValueEnum<'ctx>, CodegenError> {
    let IrType::List(element_type) = &base.ty else {
        return Err(CodegenError::Unsupported(format!(
            "native indexing of type {:?}",
            base.ty
        )));
    };
    if result_type != element_type.as_ref() || index.ty != IrType::Int {
        return Err(CodegenError::InvalidIr(
            "list index expression has inconsistent element or index type".to_owned(),
        ));
    }

    let list_value = compile_expression(
        context,
        module,
        builder,
        base,
        slots,
        functions,
        loop_targets,
    )?
    .into_struct_value();
    let index_value = compile_expression(
        context,
        module,
        builder,
        index,
        slots,
        functions,
        loop_targets,
    )?
    .into_int_value();
    let head = builder
        .build_extract_value(list_value, 0, "list.index.head")
        .map_err(builder_error)?
        .into_pointer_value();
    let length = builder
        .build_extract_value(list_value, 1, "list.index.length")
        .map_err(builder_error)?
        .into_int_value();
    let non_negative = builder
        .build_int_compare(
            IntPredicate::SGE,
            index_value,
            context.i64_type().const_zero(),
            "list.index.nonnegative",
        )
        .map_err(builder_error)?;
    let below_length = builder
        .build_int_compare(
            IntPredicate::SLT,
            index_value,
            length,
            "list.index.below.length",
        )
        .map_err(builder_error)?;
    let in_bounds = builder
        .build_and(non_negative, below_length, "list.index.in.bounds")
        .map_err(builder_error)?;

    let current_block = builder
        .get_insert_block()
        .ok_or_else(|| CodegenError::InvalidIr("list index has no insertion block".to_owned()))?;
    let function = current_block
        .get_parent()
        .ok_or_else(|| CodegenError::InvalidIr("list index has no parent function".to_owned()))?;
    let trap_type = context.void_type().fn_type(&[], false);
    let trap = module
        .get_function("llvm.trap")
        .unwrap_or_else(|| module.add_function("llvm.trap", trap_type, None));

    let trap_block = context.append_basic_block(function, "list.index.trap");
    let valid_block = context.append_basic_block(function, "list.index.valid");
    builder
        .build_conditional_branch(in_bounds, valid_block, trap_block)
        .map_err(builder_error)?;

    builder.position_at_end(trap_block);
    builder
        .build_call(trap, &[], "list.index.out.of.bounds")
        .map_err(builder_error)?;
    builder.build_unreachable().map_err(builder_error)?;

    builder.position_at_end(valid_block);
    let cursor_pointer = build_entry_alloca(
        context,
        function,
        context.ptr_type(AddressSpace::default()).into(),
        "list.index.cursor",
    )?;
    let counter_pointer = build_entry_alloca(
        context,
        function,
        context.i64_type().into(),
        "list.index.counter",
    )?;
    builder
        .build_store(cursor_pointer, head)
        .map_err(builder_error)?;
    builder
        .build_store(counter_pointer, context.i64_type().const_zero())
        .map_err(builder_error)?;

    let condition_block = context.append_basic_block(function, "list.index.cond");
    let body_block = context.append_basic_block(function, "list.index.body");
    let exit_block = context.append_basic_block(function, "list.index.exit");
    builder
        .build_unconditional_branch(condition_block)
        .map_err(builder_error)?;

    builder.position_at_end(condition_block);
    let counter = builder
        .build_load(
            context.i64_type(),
            counter_pointer,
            "list.index.counter.value",
        )
        .map_err(builder_error)?
        .into_int_value();
    let keep_walking = builder
        .build_int_compare(
            IntPredicate::SLT,
            counter,
            index_value,
            "list.index.more.nodes",
        )
        .map_err(builder_error)?;
    builder
        .build_conditional_branch(keep_walking, body_block, exit_block)
        .map_err(builder_error)?;

    builder.position_at_end(body_block);
    let cursor = builder
        .build_load(
            context.ptr_type(AddressSpace::default()),
            cursor_pointer,
            "list.index.cursor.value",
        )
        .map_err(builder_error)?
        .into_pointer_value();
    let node_type = llvm_list_node_type(context, element_type)?;
    let next_pointer = builder
        .build_struct_gep(node_type, cursor, 1, "list.index.next.pointer")
        .map_err(builder_error)?;
    let next = builder
        .build_load(
            context.ptr_type(AddressSpace::default()),
            next_pointer,
            "list.index.next",
        )
        .map_err(builder_error)?
        .into_pointer_value();
    builder
        .build_store(cursor_pointer, next)
        .map_err(builder_error)?;
    let next_counter = builder
        .build_int_add(
            counter,
            context.i64_type().const_int(1, false),
            "list.index.next.counter",
        )
        .map_err(builder_error)?;
    builder
        .build_store(counter_pointer, next_counter)
        .map_err(builder_error)?;
    builder
        .build_unconditional_branch(condition_block)
        .map_err(builder_error)?;

    builder.position_at_end(exit_block);
    let cursor = builder
        .build_load(
            context.ptr_type(AddressSpace::default()),
            cursor_pointer,
            "list.index.result.cursor",
        )
        .map_err(builder_error)?
        .into_pointer_value();
    let value_pointer = builder
        .build_struct_gep(node_type, cursor, 0, "list.index.value.pointer")
        .map_err(builder_error)?;
    builder
        .build_load(
            llvm_type(context, result_type)?,
            value_pointer,
            "list.index.value",
        )
        .map_err(builder_error)
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn compile_short_circuit<'ctx>(
    context: &'ctx Context,
    module: &Module<'ctx>,
    builder: &Builder<'ctx>,
    op: IrBinaryOp,
    left: inkwell::values::IntValue<'ctx>,
    right: &TypedExpr,
    slots: &[Option<PointerValue<'ctx>>],
    functions: &BTreeMap<String, FunctionValue<'ctx>>,
    loop_targets: &mut Vec<(BasicBlock<'ctx>, BasicBlock<'ctx>)>,
) -> Result<BasicValueEnum<'ctx>, CodegenError> {
    let left_end = builder.get_insert_block().ok_or_else(|| {
        CodegenError::InvalidIr("logical expression has no insertion block".to_owned())
    })?;
    let function = left_end.get_parent().ok_or_else(|| {
        CodegenError::InvalidIr("logical expression has no parent function".to_owned())
    })?;
    let right_block = context.append_basic_block(function, "logic.rhs");
    let merge_block = context.append_basic_block(function, "logic.merge");
    let short_value = context
        .bool_type()
        .const_int(u64::from(op == IrBinaryOp::Or), false);
    if op == IrBinaryOp::And {
        builder
            .build_conditional_branch(left, right_block, merge_block)
            .map_err(builder_error)?;
    } else if op == IrBinaryOp::Or {
        builder
            .build_conditional_branch(left, merge_block, right_block)
            .map_err(builder_error)?;
    } else {
        return Err(CodegenError::InvalidIr(
            "non-logical operator passed to short-circuit lowering".to_owned(),
        ));
    }

    builder.position_at_end(right_block);
    let right_value = compile_expression(
        context,
        module,
        builder,
        right,
        slots,
        functions,
        loop_targets,
    )?
    .into_int_value();
    let right_end = builder
        .get_insert_block()
        .ok_or_else(|| CodegenError::InvalidIr("logical right operand has no block".to_owned()))?;
    builder
        .build_unconditional_branch(merge_block)
        .map_err(builder_error)?;

    builder.position_at_end(merge_block);
    let phi = builder
        .build_phi(context.bool_type(), "logic.result")
        .map_err(builder_error)?;
    phi.add_incoming(&[(&short_value, left_end), (&right_value, right_end)]);
    Ok(phi.as_basic_value())
}
fn builder_error(error: impl std::fmt::Display) -> CodegenError {
    CodegenError::Llvm(error.to_string())
}

#[cfg(test)]
mod tests {
    use astra_diagnostics::Span;
    use astra_ir::{IrBinaryOp, IrExprKind, IrFunction, IrStatement, IrType, Program, TypedExpr};
    use std::collections::BTreeMap;

    use super::{CodegenError, emit_ir, emit_object};

    fn local(slot: usize) -> TypedExpr {
        TypedExpr {
            kind: IrExprKind::Local(slot),
            ty: IrType::Int,
            span: Span::default(),
        }
    }

    fn list_local(slot: usize) -> TypedExpr {
        TypedExpr {
            kind: IrExprKind::Local(slot),
            ty: IrType::List(Box::new(IrType::Int)),
            span: Span::default(),
        }
    }

    fn float_list_local(slot: usize) -> TypedExpr {
        TypedExpr {
            kind: IrExprKind::Local(slot),
            ty: IrType::List(Box::new(IrType::Float)),
            span: Span::default(),
        }
    }

    fn binary(op: IrBinaryOp, left: TypedExpr, right: TypedExpr, ty: IrType) -> TypedExpr {
        TypedExpr {
            kind: IrExprKind::Binary {
                op,
                left: Box::new(left),
                right: Box::new(right),
            },
            ty,
            span: Span::default(),
        }
    }

    fn int(value: i64) -> TypedExpr {
        TypedExpr {
            kind: IrExprKind::Int(value),
            ty: IrType::Int,
            span: Span::default(),
        }
    }

    fn float(value: &str) -> TypedExpr {
        TypedExpr {
            kind: IrExprKind::Float(value.to_owned()),
            ty: IrType::Float,
            span: Span::default(),
        }
    }

    fn float_local(slot: usize) -> TypedExpr {
        TypedExpr {
            kind: IrExprKind::Local(slot),
            ty: IrType::Float,
            span: Span::default(),
        }
    }

    fn boolean(value: bool) -> TypedExpr {
        TypedExpr {
            kind: IrExprKind::Bool(value),
            ty: IrType::Bool,
            span: Span::default(),
        }
    }

    fn string(value: &str) -> TypedExpr {
        TypedExpr {
            kind: IrExprKind::Str(value.to_owned()),
            ty: IrType::Str,
            span: Span::default(),
        }
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn lowers_optional_construction_and_match_payload_extraction() {
        let optional_type = IrType::Optional(Box::new(IrType::Int));
        let some_value = TypedExpr {
            kind: IrExprKind::OptionalSome(Box::new(TypedExpr {
                kind: IrExprKind::Local(0),
                ty: IrType::Int,
                span: Span::default(),
            })),
            ty: optional_type.clone(),
            span: Span::default(),
        };
        let none_value = TypedExpr {
            kind: IrExprKind::OptionalNone,
            ty: optional_type.clone(),
            span: Span::default(),
        };
        let include = TypedExpr {
            kind: IrExprKind::Local(1),
            ty: IrType::Bool,
            span: Span::default(),
        };
        let make = IrFunction {
            name: "make".to_owned(),
            parameters: vec![IrType::Int, IrType::Bool],
            result: optional_type.clone(),
            local_count: 2,
            body: vec![IrStatement::Return {
                value: Some(TypedExpr {
                    kind: IrExprKind::If {
                        condition: Box::new(include),
                        then_statements: Vec::new(),
                        then_value: Box::new(some_value),
                        else_statements: Vec::new(),
                        else_value: Box::new(none_value),
                    },
                    ty: optional_type.clone(),
                    span: Span::default(),
                }),
                span: Span::default(),
            }],
            span: Span::default(),
        };
        let optional_local = TypedExpr {
            kind: IrExprKind::Local(0),
            ty: optional_type.clone(),
            span: Span::default(),
        };
        let read = IrFunction {
            name: "read".to_owned(),
            parameters: vec![optional_type.clone()],
            result: IrType::Int,
            local_count: 2,
            body: vec![IrStatement::Return {
                value: Some(TypedExpr {
                    kind: IrExprKind::If {
                        condition: Box::new(TypedExpr {
                            kind: IrExprKind::OptionalIsSome(Box::new(optional_local.clone())),
                            ty: IrType::Bool,
                            span: Span::default(),
                        }),
                        then_statements: vec![IrStatement::Let {
                            slot: 1,
                            value: TypedExpr {
                                kind: IrExprKind::OptionalPayload(Box::new(optional_local)),
                                ty: IrType::Int,
                                span: Span::default(),
                            },
                            span: Span::default(),
                        }],
                        then_value: Box::new(TypedExpr {
                            kind: IrExprKind::Local(1),
                            ty: IrType::Int,
                            span: Span::default(),
                        }),
                        else_statements: Vec::new(),
                        else_value: Box::new(int(0)),
                    },
                    ty: IrType::Int,
                    span: Span::default(),
                }),
                span: Span::default(),
            }],
            span: Span::default(),
        };
        let propagated_local = TypedExpr {
            kind: IrExprKind::Local(0),
            ty: optional_type.clone(),
            span: Span::default(),
        };
        let propagate = IrFunction {
            name: "propagate".to_owned(),
            parameters: vec![optional_type.clone()],
            result: optional_type.clone(),
            local_count: 1,
            body: vec![IrStatement::Return {
                value: Some(TypedExpr {
                    kind: IrExprKind::OptionalSome(Box::new(TypedExpr {
                        kind: IrExprKind::OptionalPropagate(Box::new(propagated_local)),
                        ty: IrType::Int,
                        span: Span::default(),
                    })),
                    ty: optional_type.clone(),
                    span: Span::default(),
                }),
                span: Span::default(),
            }],
            span: Span::default(),
        };
        let make_call = TypedExpr {
            kind: IrExprKind::Call {
                function: "make".to_owned(),
                arguments: vec![int(42), boolean(true)],
            },
            ty: optional_type.clone(),
            span: Span::default(),
        };
        let propagate_call = TypedExpr {
            kind: IrExprKind::Call {
                function: "propagate".to_owned(),
                arguments: vec![make_call],
            },
            ty: optional_type,
            span: Span::default(),
        };
        let read_call = TypedExpr {
            kind: IrExprKind::Call {
                function: "read".to_owned(),
                arguments: vec![propagate_call],
            },
            ty: IrType::Int,
            span: Span::default(),
        };
        let main = IrFunction {
            name: "main".to_owned(),
            parameters: Vec::new(),
            result: IrType::Int,
            local_count: 0,
            body: vec![IrStatement::Return {
                value: Some(read_call),
                span: Span::default(),
            }],
            span: Span::default(),
        };
        let program = Program {
            functions: BTreeMap::from([
                ("main".to_owned(), main),
                ("make".to_owned(), make),
                ("propagate".to_owned(), propagate),
                ("read".to_owned(), read),
            ]),
            ..Program::default()
        };

        let ir = emit_ir(&program).expect("optional construction and matching should lower");
        assert!(ir.contains("insertvalue"));
        assert!(ir.contains("extractvalue"));
        assert!(ir.contains("optional.propagate.none"));
        assert!(ir.contains("optional.propagate.payload"));
    }

    #[test]
    fn lowers_dynamic_indexing_for_homogeneous_tuples_with_bounds_checks() {
        let tuple_type = IrType::Tuple(vec![IrType::Int, IrType::Int, IrType::Int]);
        let tuple = TypedExpr {
            kind: IrExprKind::Tuple(vec![int(10), int(20), int(42)]),
            ty: tuple_type,
            span: Span::default(),
        };
        let selected = TypedExpr {
            kind: IrExprKind::TupleDynamicIndex {
                tuple: Box::new(tuple),
                index: Box::new(local(0)),
            },
            ty: IrType::Int,
            span: Span::default(),
        };
        let function = IrFunction {
            name: "main".to_owned(),
            parameters: vec![IrType::Int],
            result: IrType::Int,
            local_count: 1,
            body: vec![IrStatement::Return {
                value: Some(selected),
                span: Span::default(),
            }],
            span: Span::default(),
        };
        let program = Program {
            functions: BTreeMap::from([("main".to_owned(), function)]),
            ..Program::default()
        };

        let ir = emit_ir(&program).expect("homogeneous tuple indexing should lower");
        assert!(ir.contains("tuple.index.negative"));
        assert!(ir.contains("tuple.index.out.of.bounds"));
        assert!(ir.contains("tuple.dynamic.select"));
        assert!(ir.contains("llvm.trap"));
    }

    #[test]
    fn lowers_string_literals_and_equality_operators() {
        let equal = binary(
            IrBinaryOp::Eq,
            string("Astra"),
            string("Astra"),
            IrType::Bool,
        );
        let not_equal = binary(
            IrBinaryOp::Ne,
            string("Astra"),
            string("LLVM"),
            IrType::Bool,
        );
        let condition = binary(IrBinaryOp::And, equal, not_equal, IrType::Bool);
        let function = IrFunction {
            name: "main".to_owned(),
            parameters: Vec::new(),
            result: IrType::Bool,
            local_count: 0,
            body: vec![IrStatement::Return {
                value: Some(condition),
                span: Span::default(),
            }],
            span: Span::default(),
        };
        let program = Program {
            functions: BTreeMap::from([("main".to_owned(), function)]),
            ..Program::default()
        };

        let ir = emit_ir(&program).expect("string comparisons should lower");
        assert!(ir.contains("@strcmp"));
        assert!(ir.contains("str.compare"));
        assert!(ir.contains("str.equal"));
        assert!(ir.contains("Astra"));
    }

    #[test]
    fn rejects_string_literals_containing_nul_bytes() {
        let condition = binary(
            IrBinaryOp::Eq,
            string("Astra\0Lang"),
            string("Astra"),
            IrType::Bool,
        );
        let function = IrFunction {
            name: "main".to_owned(),
            parameters: Vec::new(),
            result: IrType::Bool,
            local_count: 0,
            body: vec![IrStatement::Return {
                value: Some(condition),
                span: Span::default(),
            }],
            span: Span::default(),
        };
        let program = Program {
            functions: BTreeMap::from([("main".to_owned(), function)]),
            ..Program::default()
        };

        assert!(matches!(
            emit_ir(&program),
            Err(CodegenError::Unsupported(message)) if message.contains("NUL")
        ));
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn lowers_float_arithmetic_comparisons_and_function_parameters() {
        let primary = binary(
            IrBinaryOp::Add,
            binary(
                IrBinaryOp::Mul,
                TypedExpr {
                    kind: IrExprKind::Neg(Box::new(float_local(0))),
                    ty: IrType::Float,
                    span: Span::default(),
                },
                float("2.0"),
                IrType::Float,
            ),
            float("39.0"),
            IrType::Float,
        );
        let quotient_delta = binary(
            IrBinaryOp::Sub,
            binary(IrBinaryOp::Div, float_local(0), float("1.0"), IrType::Float),
            float_local(0),
            IrType::Float,
        );
        let scale = IrFunction {
            name: "scale".to_owned(),
            parameters: vec![IrType::Float],
            result: IrType::Float,
            local_count: 1,
            body: vec![IrStatement::Return {
                value: Some(binary(
                    IrBinaryOp::Add,
                    primary,
                    quotient_delta,
                    IrType::Float,
                )),
                span: Span::default(),
            }],
            span: Span::default(),
        };
        let computed = TypedExpr {
            kind: IrExprKind::Call {
                function: "scale".to_owned(),
                arguments: vec![TypedExpr {
                    kind: IrExprKind::Neg(Box::new(float("1.5"))),
                    ty: IrType::Float,
                    span: Span::default(),
                }],
            },
            ty: IrType::Float,
            span: Span::default(),
        };
        let comparisons = [
            (IrBinaryOp::Eq, "42.0"),
            (IrBinaryOp::Gt, "41.0"),
            (IrBinaryOp::Lt, "43.0"),
            (IrBinaryOp::Le, "42.0"),
            (IrBinaryOp::Ge, "42.0"),
            (IrBinaryOp::Ne, "0.0"),
        ];
        let condition = comparisons
            .into_iter()
            .map(|(op, value)| binary(op, computed.clone(), float(value), IrType::Bool))
            .reduce(|left, right| binary(IrBinaryOp::And, left, right, IrType::Bool))
            .expect("float comparisons should be present");
        let main = IrFunction {
            name: "main".to_owned(),
            parameters: Vec::new(),
            result: IrType::Int,
            local_count: 0,
            body: vec![IrStatement::Return {
                value: Some(TypedExpr {
                    kind: IrExprKind::If {
                        condition: Box::new(condition),
                        then_statements: Vec::new(),
                        then_value: Box::new(int(42)),
                        else_statements: Vec::new(),
                        else_value: Box::new(int(0)),
                    },
                    ty: IrType::Int,
                    span: Span::default(),
                }),
                span: Span::default(),
            }],
            span: Span::default(),
        };
        let program = Program {
            functions: BTreeMap::from([("main".to_owned(), main), ("scale".to_owned(), scale)]),
            ..Program::default()
        };

        let ir = emit_ir(&program).expect("float arithmetic and function calls should lower");
        assert!(ir.contains("define double @scale(double"));
        assert!(ir.contains("fneg"));
        assert!(ir.contains("fmul"));
        assert!(ir.contains("fadd"));
        assert!(ir.contains("fsub"));
        assert!(ir.contains("fdiv"));
        assert!(ir.contains("fcmp oeq"));
        assert!(ir.contains("fcmp ogt"));
        assert!(ir.contains("fcmp olt"));
        assert!(ir.contains("fcmp ole"));
        assert!(ir.contains("fcmp oge"));
        assert!(ir.contains("fcmp une"));
        assert!(ir.contains("ret double"));
    }

    #[test]
    fn emits_and_verifies_integer_arithmetic_function() {
        let expression = TypedExpr {
            kind: IrExprKind::If {
                condition: Box::new(binary(IrBinaryOp::Lt, local(0), local(1), IrType::Bool)),
                then_statements: Vec::new(),
                then_value: Box::new(binary(IrBinaryOp::Add, local(0), local(1), IrType::Int)),
                else_statements: Vec::new(),
                else_value: Box::new(binary(IrBinaryOp::Sub, local(0), local(1), IrType::Int)),
            },
            ty: IrType::Int,
            span: Span::default(),
        };
        let function = IrFunction {
            name: "main".to_owned(),
            parameters: vec![IrType::Int, IrType::Int],
            result: IrType::Int,
            local_count: 2,
            body: vec![IrStatement::Return {
                value: Some(expression),
                span: Span::default(),
            }],
            span: Span::default(),
        };
        let program = Program {
            functions: BTreeMap::from([("main".to_owned(), function)]),
            ..Program::default()
        };

        let ir = emit_ir(&program).expect("valid scalar IR should lower and verify");
        assert!(ir.contains("define i64 @main(i64"));
        assert!(ir.contains("add"));
        assert!(ir.contains("icmp slt"));
        assert!(ir.contains("phi i64"));
        assert!(ir.contains("ret i64"));
        let object_path = std::env::temp_dir().join(format!("astra-llvm-{}.o", std::process::id()));
        emit_object(&program, &object_path).expect("valid scalar IR should emit a native object");
        assert!(
            std::fs::metadata(&object_path)
                .expect("object file should exist")
                .len()
                > 0
        );
        std::fs::remove_file(object_path).expect("temporary object file should be removable");
    }

    #[test]
    fn lowers_list_indexing_with_signed_bounds_checks() {
        let list = TypedExpr {
            kind: IrExprKind::List(vec![int(10), int(20), int(30)]),
            ty: IrType::List(Box::new(IrType::Int)),
            span: Span::default(),
        };
        let indexed = |index| TypedExpr {
            kind: IrExprKind::Index {
                base: Box::new(list_local(0)),
                index: Box::new(int(index)),
            },
            ty: IrType::Int,
            span: Span::default(),
        };
        let function = IrFunction {
            name: "main".to_owned(),
            parameters: Vec::new(),
            result: IrType::Int,
            local_count: 1,
            body: vec![
                IrStatement::Let {
                    slot: 0,
                    value: list,
                    span: Span::default(),
                },
                IrStatement::Return {
                    value: Some(binary(IrBinaryOp::Add, indexed(0), indexed(2), IrType::Int)),
                    span: Span::default(),
                },
            ],
            span: Span::default(),
        };
        let program = Program {
            functions: BTreeMap::from([("main".to_owned(), function)]),
            ..Program::default()
        };

        let ir = emit_ir(&program).expect("valid list indexing should lower and verify");
        assert!(ir.contains("@llvm.trap"));
        assert!(ir.contains("list.index.in.bounds"));
        assert!(ir.contains("list.index.next"));
        assert!(ir.contains("list.index.value"));
    }

    #[test]
    fn lowers_bounds_checked_list_element_mutation() {
        let list = TypedExpr {
            kind: IrExprKind::List(vec![float("1.5"), float("2.5"), float("3.0")]),
            ty: IrType::List(Box::new(IrType::Float)),
            span: Span::default(),
        };
        let selected = TypedExpr {
            kind: IrExprKind::Index {
                base: Box::new(float_list_local(0)),
                index: Box::new(int(1)),
            },
            ty: IrType::Float,
            span: Span::default(),
        };
        let result = TypedExpr {
            kind: IrExprKind::If {
                condition: Box::new(binary(IrBinaryOp::Eq, selected, float("3.5"), IrType::Bool)),
                then_statements: Vec::new(),
                then_value: Box::new(int(42)),
                else_statements: Vec::new(),
                else_value: Box::new(int(0)),
            },
            ty: IrType::Int,
            span: Span::default(),
        };
        let function = IrFunction {
            name: "main".to_owned(),
            parameters: Vec::new(),
            result: IrType::Int,
            local_count: 1,
            body: vec![
                IrStatement::Let {
                    slot: 0,
                    value: list,
                    span: Span::default(),
                },
                IrStatement::ListSet {
                    slot: 0,
                    index: int(1),
                    value: float("3.5"),
                    span: Span::default(),
                },
                IrStatement::Return {
                    value: Some(result),
                    span: Span::default(),
                },
            ],
            span: Span::default(),
        };
        let program = Program {
            functions: BTreeMap::from([("main".to_owned(), function)]),
            ..Program::default()
        };

        let ir = emit_ir(&program).expect("bounds-checked Float list mutation should lower");
        assert!(ir.contains("list.set.invalid"));
        assert!(ir.contains("list.set.element.ptr"));
        assert!(ir.contains("store double 3.500000e+00"));
        assert!(ir.contains("list.index.value"));
    }

    #[test]
    fn lowers_heterogeneous_tuple_values_parameters_returns_and_indexes() {
        let tuple_type = IrType::Tuple(vec![IrType::Int, IrType::Float, IrType::Bool]);
        let tuple_local = TypedExpr {
            kind: IrExprKind::Local(0),
            ty: tuple_type.clone(),
            span: Span::default(),
        };
        let make = IrFunction {
            name: "make".to_owned(),
            parameters: vec![IrType::Int],
            result: tuple_type.clone(),
            local_count: 1,
            body: vec![IrStatement::Return {
                value: Some(TypedExpr {
                    kind: IrExprKind::Tuple(vec![local(0), float("2.5"), boolean(true)]),
                    ty: tuple_type.clone(),
                    span: Span::default(),
                }),
                span: Span::default(),
            }],
            span: Span::default(),
        };
        let second = IrFunction {
            name: "second".to_owned(),
            parameters: vec![tuple_type.clone()],
            result: IrType::Float,
            local_count: 1,
            body: vec![IrStatement::Return {
                value: Some(TypedExpr {
                    kind: IrExprKind::TupleIndex {
                        tuple: Box::new(tuple_local),
                        index: 1,
                    },
                    ty: IrType::Float,
                    span: Span::default(),
                }),
                span: Span::default(),
            }],
            span: Span::default(),
        };
        let returned_tuple = TypedExpr {
            kind: IrExprKind::Call {
                function: "make".to_owned(),
                arguments: vec![int(40)],
            },
            ty: tuple_type,
            span: Span::default(),
        };
        let selected = TypedExpr {
            kind: IrExprKind::Call {
                function: "second".to_owned(),
                arguments: vec![returned_tuple],
            },
            ty: IrType::Float,
            span: Span::default(),
        };
        let main = IrFunction {
            name: "main".to_owned(),
            parameters: Vec::new(),
            result: IrType::Int,
            local_count: 0,
            body: vec![IrStatement::Return {
                value: Some(TypedExpr {
                    kind: IrExprKind::If {
                        condition: Box::new(binary(
                            IrBinaryOp::Eq,
                            selected,
                            float("2.5"),
                            IrType::Bool,
                        )),
                        then_statements: Vec::new(),
                        then_value: Box::new(int(42)),
                        else_statements: Vec::new(),
                        else_value: Box::new(int(0)),
                    },
                    ty: IrType::Int,
                    span: Span::default(),
                }),
                span: Span::default(),
            }],
            span: Span::default(),
        };
        let program = Program {
            functions: BTreeMap::from([
                ("main".to_owned(), main),
                ("make".to_owned(), make),
                ("second".to_owned(), second),
            ]),
            ..Program::default()
        };

        let ir = emit_ir(&program).expect("heterogeneous tuple lowering should verify");
        assert!(ir.contains("define { i64, double, i1 } @make"));
        assert!(ir.contains("define double @second({ i64, double, i1 }"));
        assert!(ir.contains("tuple.insert"));
        assert!(ir.contains("tuple.index"));
    }

    #[test]
    fn lowers_bounds_checked_list_indexing_and_list_parameters() {
        let list_type = IrType::List(Box::new(IrType::Int));
        let index_function = IrFunction {
            name: "at".to_owned(),
            parameters: vec![list_type.clone(), IrType::Int],
            result: IrType::Int,
            local_count: 2,
            body: vec![IrStatement::Return {
                value: Some(TypedExpr {
                    kind: IrExprKind::Index {
                        base: Box::new(list_local(0)),
                        index: Box::new(local(1)),
                    },
                    ty: IrType::Int,
                    span: Span::default(),
                }),
                span: Span::default(),
            }],
            span: Span::default(),
        };
        let main_function = IrFunction {
            name: "main".to_owned(),
            parameters: Vec::new(),
            result: IrType::Int,
            local_count: 1,
            body: vec![
                IrStatement::Let {
                    slot: 0,
                    value: TypedExpr {
                        kind: IrExprKind::List(vec![int(40), int(41), int(42)]),
                        ty: list_type,
                        span: Span::default(),
                    },
                    span: Span::default(),
                },
                IrStatement::Return {
                    value: Some(TypedExpr {
                        kind: IrExprKind::Call {
                            function: "at".to_owned(),
                            arguments: vec![list_local(0), int(2)],
                        },
                        ty: IrType::Int,
                        span: Span::default(),
                    }),
                    span: Span::default(),
                },
            ],
            span: Span::default(),
        };
        let program = Program {
            functions: BTreeMap::from([
                ("at".to_owned(), index_function),
                ("main".to_owned(), main_function),
            ]),
            ..Program::default()
        };

        let ir = emit_ir(&program).expect("bounds-checked list indexing should lower");
        assert!(ir.contains("llvm.trap"));
        assert!(ir.contains("list.index.in.bounds"));
        assert!(ir.contains("list.index.value"));
        assert!(ir.contains("call i64 @at"));
    }

    #[test]
    fn lowers_list_literals_and_for_each_iteration() {
        let list = TypedExpr {
            kind: IrExprKind::List(vec![int(1), int(2), int(3)]),
            ty: IrType::List(Box::new(IrType::Int)),
            span: Span::default(),
        };
        let function = IrFunction {
            name: "main".to_owned(),
            parameters: Vec::new(),
            result: IrType::Int,
            local_count: 5,
            body: vec![
                IrStatement::Let {
                    slot: 0,
                    value: list,
                    span: Span::default(),
                },
                IrStatement::Let {
                    slot: 4,
                    value: int(0),
                    span: Span::default(),
                },
                IrStatement::ForEach {
                    binding_slot: 1,
                    list_slot: 2,
                    index_slot: 3,
                    iterable: list_local(0),
                    body: vec![IrStatement::Assign {
                        slot: 4,
                        value: binary(IrBinaryOp::Add, local(4), local(1), IrType::Int),
                        span: Span::default(),
                    }],
                    span: Span::default(),
                },
                IrStatement::Return {
                    value: Some(local(4)),
                    span: Span::default(),
                },
            ],
            span: Span::default(),
        };
        let program = Program {
            functions: BTreeMap::from([("main".to_owned(), function)]),
            ..Program::default()
        };

        let ir = emit_ir(&program).expect("list literal and for-each IR should lower and verify");
        assert!(ir.contains("list.node.value"));
        assert!(ir.contains("for.each.cond"));
        assert!(ir.contains("for.each.next"));
        assert!(ir.contains("for.each.value"));
    }

    #[test]
    fn lowers_inclusive_and_exclusive_for_range_loops() {
        let function = IrFunction {
            name: "main".to_owned(),
            parameters: Vec::new(),
            result: IrType::Int,
            local_count: 3,
            body: vec![
                IrStatement::Let {
                    slot: 2,
                    value: int(0),
                    span: Span::default(),
                },
                IrStatement::ForRange {
                    binding_slot: 0,
                    end_slot: 1,
                    start: int(1),
                    end: int(3),
                    inclusive: true,
                    body: vec![IrStatement::Evaluate {
                        value: local(0),
                        span: Span::default(),
                    }],
                    span: Span::default(),
                },
                IrStatement::ForRange {
                    binding_slot: 0,
                    end_slot: 1,
                    start: int(1),
                    end: int(3),
                    inclusive: false,
                    body: vec![IrStatement::Evaluate {
                        value: local(0),
                        span: Span::default(),
                    }],
                    span: Span::default(),
                },
                IrStatement::Return {
                    value: Some(local(2)),
                    span: Span::default(),
                },
            ],
            span: Span::default(),
        };
        let program = Program {
            functions: BTreeMap::from([("main".to_owned(), function)]),
            ..Program::default()
        };

        let ir = emit_ir(&program).expect("both for-range forms should lower and verify");
        assert!(ir.contains("icmp sle"));
        assert!(ir.contains("icmp slt"));
        assert!(ir.contains("for.range.increment"));
        assert!(ir.contains("for.range.final"));
    }

    #[test]
    fn lowers_if_expression_branch_statements_and_nested_local_slots() {
        let expression = TypedExpr {
            kind: IrExprKind::If {
                condition: Box::new(boolean(true)),
                then_statements: vec![
                    IrStatement::Let {
                        slot: 1,
                        value: int(40),
                        span: Span::default(),
                    },
                    IrStatement::Assign {
                        slot: 0,
                        value: binary(IrBinaryOp::Add, local(1), int(2), IrType::Int),
                        span: Span::default(),
                    },
                ],
                then_value: Box::new(local(0)),
                else_statements: vec![IrStatement::Assign {
                    slot: 0,
                    value: int(1),
                    span: Span::default(),
                }],
                else_value: Box::new(local(0)),
            },
            ty: IrType::Int,
            span: Span::default(),
        };
        let function = IrFunction {
            name: "main".to_owned(),
            parameters: Vec::new(),
            result: IrType::Int,
            local_count: 2,
            body: vec![
                IrStatement::Let {
                    slot: 0,
                    value: int(0),
                    span: Span::default(),
                },
                IrStatement::Return {
                    value: Some(expression),
                    span: Span::default(),
                },
            ],
            span: Span::default(),
        };
        let program = Program {
            functions: BTreeMap::from([("main".to_owned(), function)]),
            ..Program::default()
        };

        let ir = emit_ir(&program).expect("if expression branch statements should lower");
        assert!(ir.contains("slot1 = alloca i64"));
        assert!(ir.contains("store i64 40"));
        assert!(ir.contains("phi i64"));
        assert!(ir.contains("ret i64"));
    }

    #[test]
    fn lowers_nested_if_while_break_continue_and_scope_statements() {
        let increment = binary(IrBinaryOp::Add, local(0), int(1), IrType::Int);
        let condition = binary(IrBinaryOp::Lt, local(0), int(5), IrType::Bool);
        let skip_two = binary(IrBinaryOp::Eq, local(0), int(2), IrType::Bool);
        let stop_at_five = binary(IrBinaryOp::Eq, local(0), int(5), IrType::Bool);
        let function = IrFunction {
            name: "main".to_owned(),
            parameters: Vec::new(),
            result: IrType::Int,
            local_count: 2,
            body: vec![
                IrStatement::Let {
                    slot: 0,
                    value: int(0),
                    span: Span::default(),
                },
                IrStatement::Scope {
                    body: vec![
                        IrStatement::Let {
                            slot: 1,
                            value: int(9),
                            span: Span::default(),
                        },
                        IrStatement::If {
                            condition: binary(IrBinaryOp::Eq, local(0), int(0), IrType::Bool),
                            then_body: vec![IrStatement::Assign {
                                slot: 0,
                                value: int(0),
                                span: Span::default(),
                            }],
                            else_body: Vec::new(),
                            span: Span::default(),
                        },
                    ],
                    span: Span::default(),
                },
                IrStatement::While {
                    condition,
                    body: vec![
                        IrStatement::Assign {
                            slot: 0,
                            value: increment,
                            span: Span::default(),
                        },
                        IrStatement::If {
                            condition: skip_two,
                            then_body: vec![IrStatement::Continue {
                                span: Span::default(),
                            }],
                            else_body: Vec::new(),
                            span: Span::default(),
                        },
                        IrStatement::If {
                            condition: stop_at_five,
                            then_body: vec![IrStatement::Break {
                                span: Span::default(),
                            }],
                            else_body: Vec::new(),
                            span: Span::default(),
                        },
                        IrStatement::Scope {
                            body: vec![IrStatement::Evaluate {
                                value: local(0),
                                span: Span::default(),
                            }],
                            span: Span::default(),
                        },
                    ],
                    span: Span::default(),
                },
                IrStatement::Return {
                    value: Some(local(0)),
                    span: Span::default(),
                },
            ],
            span: Span::default(),
        };
        let program = Program {
            functions: BTreeMap::from([("main".to_owned(), function)]),
            ..Program::default()
        };

        let ir = emit_ir(&program).expect("structured control flow should lower and verify");
        assert!(ir.contains("slot1 = alloca i64"));
        assert!(ir.contains("while.cond"));
        assert!(ir.contains("while.body"));
        assert!(ir.contains("while.exit"));
        assert!(ir.contains("if.then"));
        assert!(ir.contains("if.merge"));
        assert!(ir.contains("br label"));
        assert!(ir.contains("ret i64"));
    }

    #[test]
    fn rejects_break_outside_loop_in_invalid_ir() {
        let function = IrFunction {
            name: "main".to_owned(),
            parameters: Vec::new(),
            result: IrType::Unit,
            local_count: 0,
            body: vec![IrStatement::Break {
                span: Span::default(),
            }],
            span: Span::default(),
        };
        let program = Program {
            functions: BTreeMap::from([("main".to_owned(), function)]),
            ..Program::default()
        };

        assert!(matches!(emit_ir(&program), Err(CodegenError::InvalidIr(_))));
    }

    #[test]
    fn rejects_returning_tuples_that_contain_stack_backed_lists() {
        let function = IrFunction {
            name: "main".to_owned(),
            parameters: Vec::new(),
            result: IrType::Tuple(vec![IrType::Int, IrType::List(Box::new(IrType::Int))]),
            local_count: 0,
            body: Vec::new(),
            span: Span::default(),
        };
        let program = Program {
            functions: BTreeMap::from([("main".to_owned(), function)]),
            ..Program::default()
        };

        assert!(matches!(
            emit_ir(&program),
            Err(CodegenError::Unsupported(_))
        ));
    }

    #[test]
    fn reports_unsupported_types_without_panicking() {
        let function = IrFunction {
            name: "main".to_owned(),
            parameters: Vec::new(),
            result: IrType::Error,
            local_count: 0,
            body: Vec::new(),
            span: Span::default(),
        };
        let program = Program {
            functions: BTreeMap::from([("main".to_owned(), function)]),
            ..Program::default()
        };

        assert!(matches!(
            emit_ir(&program),
            Err(CodegenError::Unsupported(_))
        ));
    }
}
