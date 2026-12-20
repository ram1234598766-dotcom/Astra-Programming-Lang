use std::collections::BTreeMap;
use std::path::Path;

use astra_ir::{IrBinaryOp, IrExprKind, IrFunction, IrStatement, IrType, Program, TypedExpr};
use inkwell::{
    IntPredicate, OptimizationLevel,
    basic_block::BasicBlock,
    builder::Builder,
    context::Context,
    module::Module,
    targets::{CodeModel, FileType, InitializationConfig, RelocMode, Target, TargetMachine},
    types::{BasicMetadataTypeEnum, BasicType, BasicTypeEnum},
    values::{BasicMetadataValueEnum, BasicValue, BasicValueEnum, FunctionValue, PointerValue},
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
/// Supported initially: Int, Bool, unit-returning functions, local variables,
/// direct calls, integer arithmetic/comparisons, boolean operations, and straight-line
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

fn compile_module<'ctx>(
    context: &'ctx Context,
    program: &Program,
) -> Result<Module<'ctx>, CodegenError> {
    let module = context.create_module("astra");
    let builder = context.create_builder();
    let mut functions = BTreeMap::new();

    for function in program.functions.values() {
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
        IrType::Bool => Ok(context.bool_type().into()),
        other => Err(CodegenError::Unsupported(format!("type {other:?}"))),
    }
}

#[allow(clippy::too_many_lines)]
fn compile_function<'ctx>(
    context: &'ctx Context,
    _module: &Module<'ctx>,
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
            IrStatement::ListSet { index, value, .. } => {
                collect_expression_slot_types(function_name, index, slot_types)?;
                collect_expression_slot_types(function_name, value, slot_types)?;
            }
            IrStatement::MapSet { key, value, .. } => {
                collect_expression_slot_types(function_name, key, slot_types)?;
                collect_expression_slot_types(function_name, value, slot_types)?;
            }
            IrStatement::ForEach { iterable, body, .. } => {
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
        IrExprKind::Neg(value) | IrExprKind::Not(value) => {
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
fn compile_statements<'ctx>(
    context: &'ctx Context,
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
                let result =
                    compile_expression(context, builder, value, slots, functions, loop_targets)?;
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
                        compile_expression(context, builder, value, slots, functions, loop_targets)
                    })
                    .transpose()?;
                let return_value = result.as_ref().map(|value| value as &dyn BasicValue);
                builder.build_return(return_value).map_err(builder_error)?;
            }
            IrStatement::Evaluate { value, .. } => {
                let _ =
                    compile_expression(context, builder, value, slots, functions, loop_targets)?;
            }
            IrStatement::Assert { condition, .. } => {
                let value = compile_expression(
                    context,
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
            IrStatement::ForRange {
                binding_slot,
                end_slot,
                start,
                end,
                inclusive,
                body,
                ..
            } => {
                let start_value =
                    compile_expression(context, builder, start, slots, functions, loop_targets)?
                        .into_int_value();
                let end_value =
                    compile_expression(context, builder, end, slots, functions, loop_targets)?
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

#[allow(clippy::too_many_lines)]
fn compile_expression<'ctx>(
    context: &'ctx Context,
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
        IrExprKind::Bool(value) => Ok(context
            .bool_type()
            .const_int(u64::from(*value), false)
            .into()),
        IrExprKind::Local(slot) => {
            let pointer = slots.get(*slot).and_then(|slot| *slot).ok_or_else(|| {
                CodegenError::InvalidIr(format!("local slot {slot} is not allocated"))
            })?;
            builder
                .build_load(llvm_type(context, &expression.ty)?, pointer, "load")
                .map_err(builder_error)
        }
        IrExprKind::Neg(value) => {
            let value =
                compile_expression(context, builder, value, slots, functions, loop_targets)?
                    .into_int_value();
            builder
                .build_int_neg(value, "neg")
                .map(Into::into)
                .map_err(builder_error)
        }
        IrExprKind::Not(value) => {
            let value =
                compile_expression(context, builder, value, slots, functions, loop_targets)?
                    .into_int_value();
            builder
                .build_not(value, "not")
                .map(Into::into)
                .map_err(builder_error)
        }
        IrExprKind::Binary { op, left, right } => {
            let left = compile_expression(context, builder, left, slots, functions, loop_targets)?
                .into_int_value();
            if matches!(op, IrBinaryOp::And | IrBinaryOp::Or) {
                return compile_short_circuit(
                    context,
                    builder,
                    *op,
                    left,
                    right,
                    slots,
                    functions,
                    loop_targets,
                );
            }
            let right =
                compile_expression(context, builder, right, slots, functions, loop_targets)?
                    .into_int_value();
            let value = match op {
                IrBinaryOp::Add => builder.build_int_add(left, right, "add"),
                IrBinaryOp::Sub => builder.build_int_sub(left, right, "sub"),
                IrBinaryOp::Mul => builder.build_int_mul(left, right, "mul"),
                IrBinaryOp::Div | IrBinaryOp::IntDiv => {
                    builder.build_int_signed_div(left, right, "div")
                }
                IrBinaryOp::Rem => builder.build_int_signed_rem(left, right, "rem"),
                IrBinaryOp::Eq => builder.build_int_compare(IntPredicate::EQ, left, right, "eq"),
                IrBinaryOp::Ne => builder.build_int_compare(IntPredicate::NE, left, right, "ne"),
                IrBinaryOp::Lt => builder.build_int_compare(IntPredicate::SLT, left, right, "lt"),
                IrBinaryOp::Le => builder.build_int_compare(IntPredicate::SLE, left, right, "le"),
                IrBinaryOp::Gt => builder.build_int_compare(IntPredicate::SGT, left, right, "gt"),
                IrBinaryOp::Ge => builder.build_int_compare(IntPredicate::SGE, left, right, "ge"),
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
            let condition =
                compile_expression(context, builder, condition, slots, functions, loop_targets)?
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
            let then_result =
                compile_expression(context, builder, then_value, slots, functions, loop_targets)?;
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
            let else_result =
                compile_expression(context, builder, else_value, slots, functions, loop_targets)?;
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
                    compile_expression(context, builder, argument, slots, functions, loop_targets)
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

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn compile_short_circuit<'ctx>(
    context: &'ctx Context,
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
    let right_value = compile_expression(context, builder, right, slots, functions, loop_targets)?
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

    fn boolean(value: bool) -> TypedExpr {
        TypedExpr {
            kind: IrExprKind::Bool(value),
            ty: IrType::Bool,
            span: Span::default(),
        }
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
    fn reports_unsupported_types_without_panicking() {
        let function = IrFunction {
            name: "main".to_owned(),
            parameters: Vec::new(),
            result: IrType::Float,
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
