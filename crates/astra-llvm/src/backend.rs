use std::collections::BTreeMap;
use std::path::Path;

use astra_diagnostics::SourceFile;
use astra_ir::{IrBinaryOp, IrExprKind, IrFunction, IrStatement, IrType, Program, TypedExpr};
use inkwell::{
    FloatPredicate, IntPredicate, OptimizationLevel,
    basic_block::BasicBlock,
    builder::Builder,
    context::Context,
    module::Module,
    targets::{CodeModel, FileType, InitializationConfig, RelocMode, Target, TargetMachine},
    types::{BasicMetadataTypeEnum, BasicType, BasicTypeEnum},
    values::{
        BasicMetadataValueEnum, BasicValue, BasicValueEnum, FunctionValue, GlobalValue,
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
    emit_ir_internal(program, None)
}

/// Lowers the scalar subset while embedding source-aware native runtime diagnostics.
///
/// # Errors
///
/// Returns an error when the IR is unsupported or LLVM rejects the generated module.
pub fn emit_ir_with_source(
    program: &Program,
    source_name: &str,
    source: &str,
) -> Result<String, CodegenError> {
    emit_ir_internal(program, Some((source_name, source)))
}

fn emit_ir_internal(
    program: &Program,
    source: Option<(&str, &str)>,
) -> Result<String, CodegenError> {
    let context = Context::create();
    let module = compile_module(&context, program, source)?;
    Ok(module.print_to_string().to_string())
}

/// Emits a native object file for the host target from the supported scalar IR subset.
///
/// # Errors
///
/// Returns an error when native target initialization, IR lowering, or object emission fails.
pub fn emit_object(program: &Program, output: &Path) -> Result<(), CodegenError> {
    emit_object_internal(program, output, None)
}

/// Emits an object with source-aware native runtime diagnostics.
///
/// # Errors
///
/// Returns an error when native target initialization, lowering, or object emission fails.
pub fn emit_object_with_source(
    program: &Program,
    output: &Path,
    source_name: &str,
    source: &str,
) -> Result<(), CodegenError> {
    emit_object_internal(program, output, Some((source_name, source)))
}

fn emit_object_internal(
    program: &Program,
    output: &Path,
    source: Option<(&str, &str)>,
) -> Result<(), CodegenError> {
    let context = Context::create();
    let module = compile_module(&context, program, source)?;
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

/// Stable error categories used by the versioned native failure-reporting ABI.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
enum RuntimeFailureKind {
    Assertion = 1,
    IntegerOverflow = 2,
    DivisionByZero = 3,
}

impl RuntimeFailureKind {
    const fn message(self) -> &'static str {
        match self {
            Self::Assertion => "assertion failed",
            Self::IntegerOverflow => "integer overflow",
            Self::DivisionByZero => "division by zero",
        }
    }
}

/// Version 1 native failure ABI: source metadata plus the C runtime reporting functions.
struct RuntimeFailureAbiV1<'ctx> {
    source: SourceFile,
    fprintf: FunctionValue<'ctx>,
    exit: FunctionValue<'ctx>,
    stderr: GlobalValue<'ctx>,
}

fn emit_runtime_failure<'ctx>(
    context: &'ctx Context,
    builder: &Builder<'ctx>,
    trap: FunctionValue<'ctx>,
    runtime: Option<&RuntimeFailureAbiV1<'ctx>>,
    span: astra_diagnostics::Span,
    kind: RuntimeFailureKind,
    trap_name: &str,
) -> Result<(), CodegenError> {
    if let Some(runtime) = runtime {
        let pointer_type = context.ptr_type(inkwell::AddressSpace::default());
        let stderr = builder
            .build_load(
                pointer_type,
                runtime.stderr.as_pointer_value(),
                "runtime.stderr",
            )
            .map_err(builder_error)?
            .into_pointer_value();
        let format = builder
            .build_global_string_ptr("runtime error: %s\n --> %s:%u:%u\n", "runtime.error.format")
            .map_err(builder_error)?;
        let message = builder
            .build_global_string_ptr(kind.message(), "runtime.error.message")
            .map_err(builder_error)?;
        let file = builder
            .build_global_string_ptr(runtime.source.name(), "runtime.error.file")
            .map_err(builder_error)?;
        let (line, column) = runtime.source.line_column(span.start);
        let arguments = [
            stderr.into(),
            format.as_pointer_value().into(),
            message.as_pointer_value().into(),
            file.as_pointer_value().into(),
            context
                .i32_type()
                .const_int(u64::try_from(line).unwrap_or(u64::MAX), false)
                .into(),
            context
                .i32_type()
                .const_int(u64::try_from(column).unwrap_or(u64::MAX), false)
                .into(),
        ];
        builder
            .build_call(runtime.fprintf, &arguments, "runtime.error.write")
            .map_err(builder_error)?;
        builder
            .build_call(
                runtime.exit,
                &[context.i32_type().const_int(1, false).into()],
                "runtime.error.exit",
            )
            .map_err(builder_error)?;
    } else {
        builder
            .build_call(trap, &[], trap_name)
            .map_err(builder_error)?;
    }
    builder.build_unreachable().map_err(builder_error)?;
    Ok(())
}

fn compile_module<'ctx>(
    context: &'ctx Context,
    program: &Program,
    source: Option<(&str, &str)>,
) -> Result<Module<'ctx>, CodegenError> {
    let module = context.create_module("astra");
    let builder = context.create_builder();
    let runtime = source.map(|(name, text)| {
        let pointer_type = context.ptr_type(inkwell::AddressSpace::default());
        let fprintf = module.add_function(
            "fprintf",
            context
                .i32_type()
                .fn_type(&[pointer_type.into(), pointer_type.into()], true),
            Some(inkwell::module::Linkage::External),
        );
        let exit = module.add_function(
            "exit",
            context
                .void_type()
                .fn_type(&[context.i32_type().into()], false),
            Some(inkwell::module::Linkage::External),
        );
        let stderr = module.add_global(pointer_type, None, "stderr");
        stderr.set_linkage(inkwell::module::Linkage::External);
        RuntimeFailureAbiV1 {
            source: SourceFile::new(name, text),
            fprintf,
            exit,
            stderr,
        }
    });
    let trap = module.add_function(
        "llvm.trap",
        context.void_type().fn_type(&[], false),
        Some(inkwell::module::Linkage::External),
    );
    let mut functions = BTreeMap::new();
    functions.insert("llvm.trap".to_owned(), trap);

    for (name, external) in &program.external_functions {
        if external.abi.starts_with("AstraBuiltin.") {
            return Err(CodegenError::Unsupported(format!(
                "VM-only standard-library intrinsic '{name}' is not supported by the scalar native backend"
            )));
        }
        let parameters = external
            .parameters
            .iter()
            .map(|ty| ffi_llvm_type(context, ty).map(BasicTypeEnum::into))
            .collect::<Result<Vec<BasicMetadataTypeEnum>, _>>()?;
        let function_type = match &external.result {
            IrType::Unit => context.void_type().fn_type(&parameters, false),
            result => ffi_llvm_type(context, result)?.fn_type(&parameters, false),
        };
        let value = module.add_function(
            &external.symbol,
            function_type,
            Some(inkwell::module::Linkage::External),
        );
        functions.insert(name.clone(), value);
    }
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
        compile_function(
            context,
            &module,
            &builder,
            *value,
            function,
            &functions,
            runtime.as_ref(),
        )?;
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
        other => Err(CodegenError::Unsupported(format!("type {other:?}"))),
    }
}

fn ffi_llvm_type<'ctx>(
    context: &'ctx Context,
    ty: &IrType,
) -> Result<BasicTypeEnum<'ctx>, CodegenError> {
    match ty {
        IrType::Bool => Ok(context.i8_type().into()),
        other => llvm_type(context, other),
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
    runtime: Option<&RuntimeFailureAbiV1<'ctx>>,
) -> Result<(), CodegenError> {
    let entry = context.append_basic_block(function_value, "entry");
    builder.position_at_end(entry);

    let mut slot_types = vec![None; function.local_count];
    for (index, ty) in function.parameters.iter().enumerate() {
        if let Some(slot) = slot_types.get_mut(index) {
            *slot = Some(ty.clone());
        }
    }
    collect_slot_types(&function.body, &mut slot_types, &function.name)?;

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

    let mut loop_targets = Vec::new();
    compile_statements(
        context,
        builder,
        function_value,
        &function.body,
        &slots,
        functions,
        &function.name,
        &mut loop_targets,
        runtime,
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

#[allow(clippy::too_many_arguments)]
fn collect_slot_types(
    statements: &[IrStatement],
    slot_types: &mut [Option<IrType>],
    function_name: &str,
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
            }
            IrStatement::If {
                then_body,
                else_body,
                ..
            } => {
                collect_slot_types(then_body, slot_types, function_name)?;
                collect_slot_types(else_body, slot_types, function_name)?;
            }
            IrStatement::While { body, .. } | IrStatement::Scope { body, .. } => {
                collect_slot_types(body, slot_types, function_name)?;
            }
            IrStatement::ForRange {
                binding_slot,
                end_slot,
                start,
                end,
                body,
                ..
            } => {
                for (slot, ty) in [(*binding_slot, &start.ty), (*end_slot, &end.ty)] {
                    let Some(slot_type) = slot_types.get_mut(slot) else {
                        return Err(CodegenError::InvalidIr(format!(
                            "range slot {slot} is outside function '{function_name}'"
                        )));
                    };
                    if slot_type.as_ref().is_some_and(|existing| existing != ty) {
                        return Err(CodegenError::InvalidIr(format!(
                            "range slot {slot} changes type in '{function_name}'"
                        )));
                    }
                    *slot_type = Some(ty.clone());
                }
                collect_slot_types(body, slot_types, function_name)?;
            }
            _ => {}
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
#[allow(clippy::too_many_lines)]
fn compile_statements<'ctx>(
    context: &'ctx Context,
    builder: &Builder<'ctx>,
    function_value: FunctionValue<'ctx>,
    statements: &[IrStatement],
    slots: &[Option<PointerValue<'ctx>>],
    functions: &BTreeMap<String, FunctionValue<'ctx>>,
    function_name: &str,
    loop_targets: &mut Vec<(BasicBlock<'ctx>, BasicBlock<'ctx>)>,
    runtime: Option<&RuntimeFailureAbiV1<'ctx>>,
) -> Result<(), CodegenError> {
    for statement in statements {
        if builder
            .get_insert_block()
            .is_some_and(|block| block.get_terminator().is_some())
        {
            break;
        }
        match statement {
            IrStatement::Let { slot, value, .. } | IrStatement::Assign { slot, value, .. } => {
                let result =
                    compile_expression(context, builder, value, slots, functions, runtime)?;
                let pointer = slots.get(*slot).and_then(|slot| *slot).ok_or_else(|| {
                    CodegenError::InvalidIr(format!("local slot {slot} is not allocated"))
                })?;
                builder
                    .build_store(pointer, result)
                    .map_err(builder_error)?;
            }
            IrStatement::Return { value, .. } => {
                let result = value
                    .as_ref()
                    .map(|value| {
                        compile_expression(context, builder, value, slots, functions, runtime)
                    })
                    .transpose()?;
                let return_value = result.as_ref().map(|value| value as &dyn BasicValue);
                builder.build_return(return_value).map_err(builder_error)?;
            }
            IrStatement::Evaluate { value, .. } => {
                let _ = compile_expression(context, builder, value, slots, functions, runtime)?;
            }
            IrStatement::Assert { condition, span } => {
                let value =
                    compile_expression(context, builder, condition, slots, functions, runtime)?
                        .into_int_value();
                let pass = context.append_basic_block(function_value, "assert.pass");
                let fail = context.append_basic_block(function_value, "assert.fail");
                builder
                    .build_conditional_branch(value, pass, fail)
                    .map_err(builder_error)?;
                builder.position_at_end(fail);
                let trap = functions.get("llvm.trap").copied().ok_or_else(|| {
                    CodegenError::InvalidIr("missing LLVM trap declaration".to_owned())
                })?;
                emit_runtime_failure(
                    context,
                    builder,
                    trap,
                    runtime,
                    *span,
                    RuntimeFailureKind::Assertion,
                    "assert.trap",
                )?;
                builder.position_at_end(pass);
            }
            IrStatement::If {
                condition,
                then_body,
                else_body,
                ..
            } => {
                let condition =
                    compile_expression(context, builder, condition, slots, functions, runtime)?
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
                    then_body,
                    slots,
                    functions,
                    function_name,
                    loop_targets,
                    runtime,
                )?;
                let then_reaches_merge = builder
                    .get_insert_block()
                    .is_some_and(|block| block.get_terminator().is_none());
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
                    else_body,
                    slots,
                    functions,
                    function_name,
                    loop_targets,
                    runtime,
                )?;
                let else_reaches_merge = builder
                    .get_insert_block()
                    .is_some_and(|block| block.get_terminator().is_none());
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
                let condition_block = context.append_basic_block(function_value, "while.condition");
                let body_block = context.append_basic_block(function_value, "while.body");
                let exit_block = context.append_basic_block(function_value, "while.exit");
                builder
                    .build_unconditional_branch(condition_block)
                    .map_err(builder_error)?;
                builder.position_at_end(condition_block);
                let condition =
                    compile_expression(context, builder, condition, slots, functions, runtime)?
                        .into_int_value();
                builder
                    .build_conditional_branch(condition, body_block, exit_block)
                    .map_err(builder_error)?;
                loop_targets.push((condition_block, exit_block));
                builder.position_at_end(body_block);
                compile_statements(
                    context,
                    builder,
                    function_value,
                    body,
                    slots,
                    functions,
                    function_name,
                    loop_targets,
                    runtime,
                )?;
                loop_targets.pop();
                if builder
                    .get_insert_block()
                    .is_some_and(|block| block.get_terminator().is_none())
                {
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
                    compile_expression(context, builder, start, slots, functions, runtime)?;
                let binding_pointer =
                    slots
                        .get(*binding_slot)
                        .and_then(|slot| *slot)
                        .ok_or_else(|| {
                            CodegenError::InvalidIr(format!(
                                "range binding slot {binding_slot} is not allocated"
                            ))
                        })?;
                builder
                    .build_store(binding_pointer, start_value)
                    .map_err(builder_error)?;

                let end_value =
                    compile_expression(context, builder, end, slots, functions, runtime)?;
                let end_pointer = slots.get(*end_slot).and_then(|slot| *slot).ok_or_else(|| {
                    CodegenError::InvalidIr(format!("range end slot {end_slot} is not allocated"))
                })?;
                builder
                    .build_store(end_pointer, end_value)
                    .map_err(builder_error)?;

                let condition_block =
                    context.append_basic_block(function_value, "for.range.condition");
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
                let bound = builder
                    .build_load(context.i64_type(), end_pointer, "for.range.end")
                    .map_err(builder_error)?
                    .into_int_value();
                let predicate = if *inclusive {
                    IntPredicate::SLE
                } else {
                    IntPredicate::SLT
                };
                let in_range = builder
                    .build_int_compare(predicate, current, bound, "for.range.test")
                    .map_err(builder_error)?;
                builder
                    .build_conditional_branch(in_range, body_block, exit_block)
                    .map_err(builder_error)?;

                loop_targets.push((increment_block, exit_block));
                builder.position_at_end(body_block);
                compile_statements(
                    context,
                    builder,
                    function_value,
                    body,
                    slots,
                    functions,
                    function_name,
                    loop_targets,
                    runtime,
                )?;
                loop_targets.pop();
                if builder
                    .get_insert_block()
                    .is_some_and(|block| block.get_terminator().is_none())
                {
                    builder
                        .build_unconditional_branch(increment_block)
                        .map_err(builder_error)?;
                }

                builder.position_at_end(increment_block);
                if *inclusive {
                    let current = builder
                        .build_load(
                            context.i64_type(),
                            binding_pointer,
                            "for.range.final.current",
                        )
                        .map_err(builder_error)?
                        .into_int_value();
                    let bound = builder
                        .build_load(context.i64_type(), end_pointer, "for.range.final.end")
                        .map_err(builder_error)?
                        .into_int_value();
                    let is_final = builder
                        .build_int_compare(IntPredicate::EQ, current, bound, "for.range.is.final")
                        .map_err(builder_error)?;
                    let advance_block =
                        context.append_basic_block(function_value, "for.range.advance");
                    builder
                        .build_conditional_branch(is_final, exit_block, advance_block)
                        .map_err(builder_error)?;
                    builder.position_at_end(advance_block);
                }
                let current = builder
                    .build_load(context.i64_type(), binding_pointer, "for.range.next")
                    .map_err(builder_error)?
                    .into_int_value();
                let next = builder
                    .build_int_add(
                        current,
                        context.i64_type().const_int(1, false),
                        "for.range.incremented",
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
                let Some((_, exit_block)) = loop_targets.last() else {
                    return Err(CodegenError::InvalidIr("break outside loop".to_owned()));
                };
                builder
                    .build_unconditional_branch(*exit_block)
                    .map_err(builder_error)?;
            }
            IrStatement::Continue { .. } => {
                let Some((condition_block, _)) = loop_targets.last() else {
                    return Err(CodegenError::InvalidIr("continue outside loop".to_owned()));
                };
                builder
                    .build_unconditional_branch(*condition_block)
                    .map_err(builder_error)?;
            }
            IrStatement::Scope { body, .. } => {
                compile_statements(
                    context,
                    builder,
                    function_value,
                    body,
                    slots,
                    functions,
                    function_name,
                    loop_targets,
                    runtime,
                )?;
            }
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
    runtime: Option<&RuntimeFailureAbiV1<'ctx>>,
) -> Result<BasicValueEnum<'ctx>, CodegenError> {
    match &expression.kind {
        IrExprKind::Int(value) => Ok(context
            .i64_type()
            .const_int(u64::from_ne_bytes(value.to_ne_bytes()), true)
            .into()),
        IrExprKind::Float(value) => {
            let parsed = value.parse::<f64>().map_err(|error| {
                CodegenError::InvalidIr(format!("invalid Float literal '{value}': {error}"))
            })?;
            if !parsed.is_finite() {
                return Err(CodegenError::InvalidIr(
                    "non-finite Float literals are not supported by native code generation"
                        .to_owned(),
                ));
            }
            Ok(context.f64_type().const_float(parsed).into())
        }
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
            let compiled = compile_expression(context, builder, value, slots, functions, runtime)?;
            if value.ty == IrType::Float {
                builder
                    .build_float_neg(compiled.into_float_value(), "fneg")
                    .map(Into::into)
                    .map_err(builder_error)
            } else {
                let trap = functions.get("llvm.trap").copied().ok_or_else(|| {
                    CodegenError::InvalidIr("missing LLVM trap declaration".to_owned())
                })?;
                let value = compiled.into_int_value();
                let wide = builder
                    .build_int_s_extend(value, context.i128_type(), "neg.wide")
                    .map_err(builder_error)?;
                let negated = builder
                    .build_int_neg(wide, "neg.wide.result")
                    .map_err(builder_error)?;
                let negated = guard_integer_overflow(
                    context,
                    builder,
                    negated,
                    trap,
                    runtime,
                    expression.span,
                )?;
                builder
                    .build_int_truncate(negated, context.i64_type(), "neg")
                    .map(Into::into)
                    .map_err(builder_error)
            }
        }
        IrExprKind::Not(value) => {
            let value = compile_expression(context, builder, value, slots, functions, runtime)?
                .into_int_value();
            builder
                .build_not(value, "not")
                .map(Into::into)
                .map_err(builder_error)
        }
        IrExprKind::Binary { op, left, right } => {
            let left_value = compile_expression(context, builder, left, slots, functions, runtime)?;
            if matches!(op, IrBinaryOp::And | IrBinaryOp::Or) {
                return compile_short_circuit(
                    context,
                    builder,
                    *op,
                    left_value.into_int_value(),
                    right,
                    slots,
                    functions,
                    runtime,
                );
            }
            let right_value =
                compile_expression(context, builder, right, slots, functions, runtime)?;
            if left.ty == IrType::Float {
                let left_float = left_value.into_float_value();
                let right_float = right_value.into_float_value();
                if *op == IrBinaryOp::Div {
                    let trap = functions.get("llvm.trap").copied().ok_or_else(|| {
                        CodegenError::InvalidIr("missing LLVM trap declaration".to_owned())
                    })?;
                    guard_float_division_by_zero(
                        context,
                        builder,
                        right_float,
                        trap,
                        runtime,
                        expression.span,
                    )?;
                }
                let value = match op {
                    IrBinaryOp::Add => builder
                        .build_float_add(left_float, right_float, "fadd")
                        .map(Into::into),
                    IrBinaryOp::Sub => builder
                        .build_float_sub(left_float, right_float, "fsub")
                        .map(Into::into),
                    IrBinaryOp::Mul => builder
                        .build_float_mul(left_float, right_float, "fmul")
                        .map(Into::into),
                    IrBinaryOp::Div => builder
                        .build_float_div(left_float, right_float, "fdiv")
                        .map(Into::into),
                    IrBinaryOp::Rem => builder
                        .build_float_rem(left_float, right_float, "frem")
                        .map(Into::into),
                    IrBinaryOp::Eq => builder
                        .build_float_compare(
                            FloatPredicate::OEQ,
                            left_float,
                            right_float,
                            "fcmp.eq",
                        )
                        .map(Into::into),
                    IrBinaryOp::Ne => builder
                        .build_float_compare(
                            FloatPredicate::UNE,
                            left_float,
                            right_float,
                            "fcmp.ne",
                        )
                        .map(Into::into),
                    IrBinaryOp::Lt => builder
                        .build_float_compare(
                            FloatPredicate::OLT,
                            left_float,
                            right_float,
                            "fcmp.lt",
                        )
                        .map(Into::into),
                    IrBinaryOp::Le => builder
                        .build_float_compare(
                            FloatPredicate::OLE,
                            left_float,
                            right_float,
                            "fcmp.le",
                        )
                        .map(Into::into),
                    IrBinaryOp::Gt => builder
                        .build_float_compare(
                            FloatPredicate::OGT,
                            left_float,
                            right_float,
                            "fcmp.gt",
                        )
                        .map(Into::into),
                    IrBinaryOp::Ge => builder
                        .build_float_compare(
                            FloatPredicate::OGE,
                            left_float,
                            right_float,
                            "fcmp.ge",
                        )
                        .map(Into::into),
                    IrBinaryOp::IntDiv | IrBinaryOp::And | IrBinaryOp::Or => {
                        return Err(CodegenError::InvalidIr(format!(
                            "operator {op:?} is invalid for Float operands"
                        )));
                    }
                }
                .map_err(builder_error)?;
                return Ok(value);
            }
            let left = left_value.into_int_value();
            let right = right_value.into_int_value();
            if *op == IrBinaryOp::Div {
                let trap = functions.get("llvm.trap").copied().ok_or_else(|| {
                    CodegenError::InvalidIr("missing LLVM trap declaration".to_owned())
                })?;
                guard_integer_division_by_zero(
                    context,
                    builder,
                    right,
                    trap,
                    runtime,
                    expression.span,
                )?;
                let left_float = builder
                    .build_signed_int_to_float(left, context.f64_type(), "integer.dividend.float")
                    .map_err(builder_error)?;
                let right_float = builder
                    .build_signed_int_to_float(right, context.f64_type(), "integer.divisor.float")
                    .map_err(builder_error)?;
                return builder
                    .build_float_div(left_float, right_float, "integer.division")
                    .map(Into::into)
                    .map_err(builder_error);
            }
            if matches!(op, IrBinaryOp::IntDiv | IrBinaryOp::Rem) {
                let trap = functions.get("llvm.trap").copied().ok_or_else(|| {
                    CodegenError::InvalidIr("missing LLVM trap declaration".to_owned())
                })?;
                guard_signed_division(
                    context,
                    builder,
                    left,
                    right,
                    trap,
                    runtime,
                    expression.span,
                )?;
            }
            if matches!(op, IrBinaryOp::Add | IrBinaryOp::Sub | IrBinaryOp::Mul) {
                let trap = functions.get("llvm.trap").copied().ok_or_else(|| {
                    CodegenError::InvalidIr("missing LLVM trap declaration".to_owned())
                })?;
                let wide_type = context.i128_type();
                let left_wide = builder
                    .build_int_s_extend(left, wide_type, "integer.left.wide")
                    .map_err(builder_error)?;
                let right_wide = builder
                    .build_int_s_extend(right, wide_type, "integer.right.wide")
                    .map_err(builder_error)?;
                let wide_result = match op {
                    IrBinaryOp::Add => builder.build_int_add(left_wide, right_wide, "add.wide"),
                    IrBinaryOp::Sub => builder.build_int_sub(left_wide, right_wide, "sub.wide"),
                    IrBinaryOp::Mul => builder.build_int_mul(left_wide, right_wide, "mul.wide"),
                    _ => unreachable!("checked arithmetic operators handled above"),
                }
                .map_err(builder_error)?;
                let checked = guard_integer_overflow(
                    context,
                    builder,
                    wide_result,
                    trap,
                    runtime,
                    expression.span,
                )?;
                let value = builder
                    .build_int_truncate(checked, context.i64_type(), "integer.checked")
                    .map_err(builder_error)?;
                return Ok(value.into());
            }
            let value = match op {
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
                IrBinaryOp::Add | IrBinaryOp::Sub | IrBinaryOp::Mul => {
                    unreachable!("checked arithmetic operators handled above")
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
            if !then_statements.is_empty() || !else_statements.is_empty() {
                return Err(CodegenError::Unsupported(
                    "if expressions with branch statements are not supported yet".to_owned(),
                ));
            }
            let condition =
                compile_expression(context, builder, condition, slots, functions, runtime)?
                    .into_int_value();
            let function = builder
                .get_insert_block()
                .and_then(inkwell::basic_block::BasicBlock::get_parent)
                .ok_or_else(|| {
                    CodegenError::InvalidIr("if expression has no parent function".to_owned())
                })?;
            let then_block = context.append_basic_block(function, "if.then");
            let else_block = context.append_basic_block(function, "if.else");
            let merge_block = context.append_basic_block(function, "if.merge");
            builder
                .build_conditional_branch(condition, then_block, else_block)
                .map_err(builder_error)?;

            builder.position_at_end(then_block);
            let then_result =
                compile_expression(context, builder, then_value, slots, functions, runtime)?;
            let then_end = builder
                .get_insert_block()
                .ok_or_else(|| CodegenError::InvalidIr("if then branch has no block".to_owned()))?;
            builder
                .build_unconditional_branch(merge_block)
                .map_err(builder_error)?;

            builder.position_at_end(else_block);
            let else_result =
                compile_expression(context, builder, else_value, slots, functions, runtime)?;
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
            let parameter_types = callee.get_type().get_param_types();
            if parameter_types.len() != arguments.len() {
                return Err(CodegenError::InvalidIr(format!(
                    "call to '{function}' has {} arguments but its declaration expects {}",
                    arguments.len(),
                    parameter_types.len()
                )));
            }
            let mut compiled_arguments = Vec::with_capacity(arguments.len());
            for (argument, expected_type) in arguments.iter().zip(parameter_types) {
                let value =
                    compile_expression(context, builder, argument, slots, functions, runtime)?;
                let value = match (value, expected_type) {
                    (
                        BasicValueEnum::IntValue(actual),
                        BasicMetadataTypeEnum::IntType(expected),
                    ) if actual.get_type().get_bit_width() < expected.get_bit_width() => builder
                        .build_int_z_extend(actual, expected, "ffi.bool.argument")
                        .map_err(builder_error)?
                        .into(),
                    (value, _) => value,
                };
                compiled_arguments.push(BasicMetadataValueEnum::from(value));
            }
            let arguments = compiled_arguments;
            let call = builder
                .build_call(*callee, &arguments, "call")
                .map_err(builder_error)?;
            match call.try_as_basic_value() {
                inkwell::values::ValueKind::Basic(BasicValueEnum::IntValue(value))
                    if expression.ty == IrType::Bool && value.get_type().get_bit_width() == 8 =>
                {
                    builder
                        .build_int_truncate(value, context.bool_type(), "ffi.bool.result")
                        .map(Into::into)
                        .map_err(builder_error)
                }
                inkwell::values::ValueKind::Basic(value) => Ok(value),
                inkwell::values::ValueKind::Instruction(_) if expression.ty == IrType::Unit => {
                    Ok(context.bool_type().const_zero().into())
                }
                inkwell::values::ValueKind::Instruction(_) => Err(CodegenError::Unsupported(
                    format!("unit-valued call to '{function}' used as a non-unit expression"),
                )),
            }
        }
        other => Err(CodegenError::Unsupported(format!("expression {other:?}"))),
    }
}

#[allow(clippy::too_many_lines)]
fn guard_integer_overflow<'ctx>(
    context: &'ctx Context,
    builder: &Builder<'ctx>,
    wide_result: inkwell::values::IntValue<'ctx>,
    trap: FunctionValue<'ctx>,
    runtime: Option<&RuntimeFailureAbiV1<'ctx>>,
    span: astra_diagnostics::Span,
) -> Result<inkwell::values::IntValue<'ctx>, CodegenError> {
    let wide_type = context.i128_type();
    // Sign-extend bit 63 into i128 to represent i64::MIN, not positive 2^63.
    let minimum = wide_type.const_int(1_u64 << 63, true);
    let maximum = wide_type.const_int(i64::MAX as u64, false);
    let below_minimum = builder
        .build_int_compare(IntPredicate::SLT, wide_result, minimum, "integer.below.min")
        .map_err(builder_error)?;
    let above_maximum = builder
        .build_int_compare(IntPredicate::SGT, wide_result, maximum, "integer.above.max")
        .map_err(builder_error)?;
    let overflow = builder
        .build_or(below_minimum, above_maximum, "integer.overflow")
        .map_err(builder_error)?;
    let function = builder
        .get_insert_block()
        .and_then(inkwell::basic_block::BasicBlock::get_parent)
        .ok_or_else(|| {
            CodegenError::InvalidIr("integer arithmetic has no parent function".to_owned())
        })?;
    let fail = context.append_basic_block(function, "integer.overflow.fail");
    let valid = context.append_basic_block(function, "integer.overflow.valid");
    builder
        .build_conditional_branch(overflow, fail, valid)
        .map_err(builder_error)?;
    builder.position_at_end(fail);
    emit_runtime_failure(
        context,
        builder,
        trap,
        runtime,
        span,
        RuntimeFailureKind::IntegerOverflow,
        "integer.overflow.trap",
    )?;
    builder.position_at_end(valid);
    Ok(wide_result)
}

fn guard_integer_division_by_zero<'ctx>(
    context: &'ctx Context,
    builder: &Builder<'ctx>,
    divisor: inkwell::values::IntValue<'ctx>,
    trap: FunctionValue<'ctx>,
    runtime: Option<&RuntimeFailureAbiV1<'ctx>>,
    span: astra_diagnostics::Span,
) -> Result<(), CodegenError> {
    let zero = context.i64_type().const_zero();
    let is_zero = builder
        .build_int_compare(IntPredicate::EQ, divisor, zero, "integer.divisor.is.zero")
        .map_err(builder_error)?;
    let function = builder
        .get_insert_block()
        .and_then(inkwell::basic_block::BasicBlock::get_parent)
        .ok_or_else(|| {
            CodegenError::InvalidIr("integer division has no parent function".to_owned())
        })?;
    let fail = context.append_basic_block(function, "integer.division.zero");
    let valid = context.append_basic_block(function, "integer.division.valid");
    builder
        .build_conditional_branch(is_zero, fail, valid)
        .map_err(builder_error)?;
    builder.position_at_end(fail);
    emit_runtime_failure(
        context,
        builder,
        trap,
        runtime,
        span,
        RuntimeFailureKind::DivisionByZero,
        "integer.division.trap",
    )?;
    builder.position_at_end(valid);
    Ok(())
}

fn guard_float_division_by_zero<'ctx>(
    context: &'ctx Context,
    builder: &Builder<'ctx>,
    divisor: inkwell::values::FloatValue<'ctx>,
    trap: FunctionValue<'ctx>,
    runtime: Option<&RuntimeFailureAbiV1<'ctx>>,
    span: astra_diagnostics::Span,
) -> Result<(), CodegenError> {
    let zero = context.f64_type().const_float(0.0);
    let is_zero = builder
        .build_float_compare(FloatPredicate::OEQ, divisor, zero, "float.divisor.is.zero")
        .map_err(builder_error)?;
    let function = builder
        .get_insert_block()
        .and_then(inkwell::basic_block::BasicBlock::get_parent)
        .ok_or_else(|| {
            CodegenError::InvalidIr("Float division has no parent function".to_owned())
        })?;
    let fail = context.append_basic_block(function, "float.division.zero");
    let valid = context.append_basic_block(function, "float.division.valid");
    builder
        .build_conditional_branch(is_zero, fail, valid)
        .map_err(builder_error)?;
    builder.position_at_end(fail);
    emit_runtime_failure(
        context,
        builder,
        trap,
        runtime,
        span,
        RuntimeFailureKind::DivisionByZero,
        "float.division.trap",
    )?;
    builder.position_at_end(valid);
    Ok(())
}

fn guard_signed_division<'ctx>(
    context: &'ctx Context,
    builder: &Builder<'ctx>,
    dividend: inkwell::values::IntValue<'ctx>,
    divisor: inkwell::values::IntValue<'ctx>,
    trap: FunctionValue<'ctx>,
    runtime: Option<&RuntimeFailureAbiV1<'ctx>>,
    span: astra_diagnostics::Span,
) -> Result<(), CodegenError> {
    let zero = context.i64_type().const_zero();
    let minus_one = context.i64_type().const_int(u64::MAX, true);
    let min_value = context
        .i64_type()
        .const_int(u64::from_ne_bytes(i64::MIN.to_ne_bytes()), true);
    let divisor_is_zero = builder
        .build_int_compare(IntPredicate::EQ, divisor, zero, "divisor.is.zero")
        .map_err(builder_error)?;
    let dividend_is_min = builder
        .build_int_compare(IntPredicate::EQ, dividend, min_value, "dividend.is.min")
        .map_err(builder_error)?;
    let divisor_is_minus_one = builder
        .build_int_compare(IntPredicate::EQ, divisor, minus_one, "divisor.is.minus.one")
        .map_err(builder_error)?;
    let is_overflow = builder
        .build_and(dividend_is_min, divisor_is_minus_one, "division.overflow")
        .map_err(builder_error)?;
    let function = builder
        .get_insert_block()
        .and_then(inkwell::basic_block::BasicBlock::get_parent)
        .ok_or_else(|| {
            CodegenError::InvalidIr("integer division has no parent function".to_owned())
        })?;
    let zero_fail = context.append_basic_block(function, "division.zero.fail");
    let overflow_check = context.append_basic_block(function, "division.overflow.check");
    let overflow_fail = context.append_basic_block(function, "division.overflow.fail");
    let valid = context.append_basic_block(function, "division.valid");
    builder
        .build_conditional_branch(divisor_is_zero, zero_fail, overflow_check)
        .map_err(builder_error)?;
    builder.position_at_end(zero_fail);
    emit_runtime_failure(
        context,
        builder,
        trap,
        runtime,
        span,
        RuntimeFailureKind::DivisionByZero,
        "division.zero.trap",
    )?;
    builder.position_at_end(overflow_check);
    builder
        .build_conditional_branch(is_overflow, overflow_fail, valid)
        .map_err(builder_error)?;
    builder.position_at_end(overflow_fail);
    emit_runtime_failure(
        context,
        builder,
        trap,
        runtime,
        span,
        RuntimeFailureKind::IntegerOverflow,
        "division.overflow.trap",
    )?;
    builder.position_at_end(valid);
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn compile_short_circuit<'ctx>(
    context: &'ctx Context,
    builder: &Builder<'ctx>,
    op: IrBinaryOp,
    left: inkwell::values::IntValue<'ctx>,
    right: &TypedExpr,
    slots: &[Option<PointerValue<'ctx>>],
    functions: &BTreeMap<String, FunctionValue<'ctx>>,
    runtime: Option<&RuntimeFailureAbiV1<'ctx>>,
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
    let right_value =
        compile_expression(context, builder, right, slots, functions, runtime)?.into_int_value();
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
    use astra_ir::{
        ExternalFunction, IrBinaryOp, IrExprKind, IrFunction, IrStatement, IrType, Program,
        TypedExpr,
    };
    use std::collections::BTreeMap;

    use super::{CodegenError, RuntimeFailureKind, emit_ir, emit_object};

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
    #[test]
    fn native_runtime_failure_abi_v1_uses_stable_category_ids() {
        assert_eq!(RuntimeFailureKind::Assertion as u32, 1);
        assert_eq!(RuntimeFailureKind::IntegerOverflow as u32, 2);
        assert_eq!(RuntimeFailureKind::DivisionByZero as u32, 3);
        assert_eq!(RuntimeFailureKind::Assertion.message(), "assertion failed");
        assert_eq!(
            RuntimeFailureKind::IntegerOverflow.message(),
            "integer overflow"
        );
        assert_eq!(
            RuntimeFailureKind::DivisionByZero.message(),
            "division by zero"
        );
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
    fn lowers_failed_assert_to_a_defined_trap() {
        let function = IrFunction {
            name: "main".to_owned(),
            parameters: Vec::new(),
            result: IrType::Int,
            local_count: 0,
            body: vec![
                IrStatement::Assert {
                    condition: TypedExpr {
                        kind: IrExprKind::Bool(false),
                        ty: IrType::Bool,
                        span: Span::default(),
                    },
                    span: Span::default(),
                },
                IrStatement::Return {
                    value: Some(TypedExpr {
                        kind: IrExprKind::Int(42),
                        ty: IrType::Int,
                        span: Span::default(),
                    }),
                    span: Span::default(),
                },
            ],
            span: Span::default(),
        };
        let program = Program {
            functions: BTreeMap::from([("main".to_owned(), function)]),
            ..Program::default()
        };

        let ir = emit_ir(&program).expect("failed assert must lower to a valid trap path");
        assert!(ir.contains("assert.fail"));
        assert!(ir.contains("call void @llvm.trap()"));
        assert!(ir.contains("unreachable"));
    }

    #[test]
    fn emits_source_located_assertion_diagnostics_when_source_is_available() {
        let source = "assert false\n";
        let function = IrFunction {
            name: "main".to_owned(),
            parameters: Vec::new(),
            result: IrType::Int,
            local_count: 0,
            body: vec![
                IrStatement::Assert {
                    condition: TypedExpr {
                        kind: IrExprKind::Bool(false),
                        ty: IrType::Bool,
                        span: Span::new(0, 12),
                    },
                    span: Span::new(0, 12),
                },
                IrStatement::Return {
                    value: Some(TypedExpr {
                        kind: IrExprKind::Int(42),
                        ty: IrType::Int,
                        span: Span::default(),
                    }),
                    span: Span::default(),
                },
            ],
            span: Span::default(),
        };
        let program = Program {
            functions: BTreeMap::from([("main".to_owned(), function)]),
            ..Program::default()
        };

        let ir = crate::emit_ir_with_source(&program, "assert.astra", source)
            .expect("source-aware assertion failure should lower");
        assert!(ir.contains("@fprintf"));
        assert!(ir.contains("@stderr"));
        assert!(ir.contains("@exit"));
        assert!(ir.contains("runtime error: %s"));
        assert!(ir.contains("assertion failed"));
        assert!(ir.contains("assert.astra"));
    }

    #[test]
    fn emits_source_located_integer_overflow_diagnostics_when_source_is_available() {
        let mut expression = binary(IrBinaryOp::Add, local(0), local(1), IrType::Int);
        expression.span = Span::new(20, 45);
        let function = IrFunction {
            name: "main".to_owned(),
            parameters: vec![IrType::Int, IrType::Int],
            result: IrType::Int,
            local_count: 2,
            body: vec![IrStatement::Return {
                value: Some(expression),
                span: Span::new(20, 45),
            }],
            span: Span::default(),
        };
        let program = Program {
            functions: BTreeMap::from([("main".to_owned(), function)]),
            ..Program::default()
        };

        let ir = crate::emit_ir_with_source(
            &program,
            "overflow.astra",
            "fn main(a: Int, b: Int) -> Int { a + b }\n",
        )
        .expect("source-aware integer overflow should lower");
        assert!(ir.contains("integer overflow"));
        assert!(ir.contains("overflow.astra"));
        assert!(ir.contains("@fprintf"));
        assert!(ir.contains("@exit"));
    }
    #[test]
    fn lowers_nested_statement_if_with_early_returns() {
        let condition = |slot| TypedExpr {
            kind: IrExprKind::Local(slot),
            ty: IrType::Bool,
            span: Span::default(),
        };
        let return_int = |value| IrStatement::Return {
            value: Some(TypedExpr {
                kind: IrExprKind::Int(value),
                ty: IrType::Int,
                span: Span::default(),
            }),
            span: Span::default(),
        };
        let nested = IrStatement::If {
            condition: condition(1),
            then_body: vec![return_int(11)],
            else_body: vec![return_int(22)],
            span: Span::default(),
        };
        let function = IrFunction {
            name: "main".to_owned(),
            parameters: vec![IrType::Bool, IrType::Bool],
            result: IrType::Int,
            local_count: 2,
            body: vec![IrStatement::If {
                condition: condition(0),
                then_body: vec![nested],
                else_body: vec![return_int(33)],
                span: Span::default(),
            }],
            span: Span::default(),
        };
        let program = Program {
            functions: BTreeMap::from([("main".to_owned(), function)]),
            ..Program::default()
        };

        let ir = emit_ir(&program).expect("nested statement if should lower and verify");
        assert!(ir.contains("if.then"));
        assert!(ir.contains("if.else"));
        assert!(ir.contains("if.merge"));
        assert!(ir.contains("ret i64 11"));
        assert!(ir.contains("ret i64 22"));
        assert!(ir.contains("ret i64 33"));
    }

    #[test]
    fn lowers_statement_if_with_one_early_return_and_fallthrough() {
        let condition = TypedExpr {
            kind: IrExprKind::Local(0),
            ty: IrType::Bool,
            span: Span::default(),
        };
        let function = IrFunction {
            name: "main".to_owned(),
            parameters: vec![IrType::Bool],
            result: IrType::Int,
            local_count: 1,
            body: vec![
                IrStatement::If {
                    condition,
                    then_body: vec![IrStatement::Return {
                        value: Some(TypedExpr {
                            kind: IrExprKind::Int(7),
                            ty: IrType::Int,
                            span: Span::default(),
                        }),
                        span: Span::default(),
                    }],
                    else_body: Vec::new(),
                    span: Span::default(),
                },
                IrStatement::Return {
                    value: Some(TypedExpr {
                        kind: IrExprKind::Int(9),
                        ty: IrType::Int,
                        span: Span::default(),
                    }),
                    span: Span::default(),
                },
            ],
            span: Span::default(),
        };
        let program = Program {
            functions: BTreeMap::from([("main".to_owned(), function)]),
            ..Program::default()
        };

        let ir = emit_ir(&program).expect("early-return if should preserve fallthrough");
        assert!(ir.contains("ret i64 7"));
        assert!(ir.contains("ret i64 9"));
    }

    #[test]
    fn lowers_while_with_nested_break_and_continue() {
        let condition = TypedExpr {
            kind: IrExprKind::Local(0),
            ty: IrType::Bool,
            span: Span::default(),
        };
        let branch_condition = TypedExpr {
            kind: IrExprKind::Local(1),
            ty: IrType::Bool,
            span: Span::default(),
        };
        let function = IrFunction {
            name: "main".to_owned(),
            parameters: vec![IrType::Bool, IrType::Bool],
            result: IrType::Int,
            local_count: 2,
            body: vec![
                IrStatement::While {
                    condition,
                    body: vec![IrStatement::If {
                        condition: branch_condition,
                        then_body: vec![IrStatement::Break {
                            span: Span::default(),
                        }],
                        else_body: vec![IrStatement::Continue {
                            span: Span::default(),
                        }],
                        span: Span::default(),
                    }],
                    span: Span::default(),
                },
                IrStatement::Return {
                    value: Some(TypedExpr {
                        kind: IrExprKind::Int(42),
                        ty: IrType::Int,
                        span: Span::default(),
                    }),
                    span: Span::default(),
                },
            ],
            span: Span::default(),
        };
        let program = Program {
            functions: BTreeMap::from([("main".to_owned(), function)]),
            ..Program::default()
        };

        let ir = emit_ir(&program).expect("while with nested loop control should verify");
        assert!(ir.contains("while.condition"));
        assert!(ir.contains("while.body"));
        assert!(ir.contains("while.exit"));
        assert!(ir.contains("ret i64 42"));
    }

    #[test]
    fn guards_integer_division_and_remainder_with_llvm_trap() {
        for op in [IrBinaryOp::IntDiv, IrBinaryOp::Rem] {
            let expression = binary(op, local(0), local(1), IrType::Int);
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
            let ir = emit_ir(&program).expect("checked integer division should verify");
            assert!(ir.contains("icmp eq i64"));
            assert!(ir.contains("divisor.is.zero"));
            assert!(ir.contains("division.overflow"));
            assert!(ir.contains("llvm.trap"));
            assert!(ir.contains("unreachable"));
            assert!(ir.contains("sdiv") || op == IrBinaryOp::Rem);
            assert!(ir.contains("srem") || op != IrBinaryOp::Rem);
        }
    }

    #[test]
    fn lowers_integer_true_division_to_float_and_guards_zero() {
        let dividend = local(0);
        let divisor = local(1);
        let expression = binary(IrBinaryOp::Div, dividend, divisor, IrType::Float);
        let function = IrFunction {
            name: "main".to_owned(),
            parameters: vec![IrType::Int, IrType::Int],
            result: IrType::Float,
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

        let ir = emit_ir(&program).expect("integer true division should lower to Float");
        assert!(ir.contains("sitofp i64"));
        assert!(ir.contains("fdiv double"));
        assert!(ir.contains("integer.division.zero"));
        assert!(ir.contains("call void @llvm.trap()"));
        assert!(!ir.contains("division.overflow"));
    }

    #[test]
    fn guards_float_division_by_positive_or_negative_zero() {
        let dividend = TypedExpr {
            kind: IrExprKind::Local(0),
            ty: IrType::Float,
            span: Span::default(),
        };
        let divisor = TypedExpr {
            kind: IrExprKind::Local(1),
            ty: IrType::Float,
            span: Span::default(),
        };
        let expression = binary(IrBinaryOp::Div, dividend, divisor, IrType::Float);
        let function = IrFunction {
            name: "main".to_owned(),
            parameters: vec![IrType::Float, IrType::Float],
            result: IrType::Float,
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

        let ir = emit_ir(&program).expect("Float division should guard a zero divisor");
        assert!(ir.contains("fcmp oeq double"));
        assert!(ir.contains("float.division.zero"));
        assert!(ir.contains("call void @llvm.trap()"));
    }

    #[test]
    fn lowers_float_arithmetic_negation_comparison_and_phi_values() {
        let float_local = |slot| TypedExpr {
            kind: IrExprKind::Local(slot),
            ty: IrType::Float,
            span: Span::default(),
        };
        // Use function parameters rather than constants: LLVM may constant-fold
        // literal-only expressions and erase the instructions this test inspects.
        let add = binary(
            IrBinaryOp::Add,
            float_local(0),
            float_local(1),
            IrType::Float,
        );
        let negated = TypedExpr {
            kind: IrExprKind::Neg(Box::new(add)),
            ty: IrType::Float,
            span: Span::default(),
        };
        let divided = binary(
            IrBinaryOp::Div,
            float_local(0),
            float_local(1),
            IrType::Float,
        );
        let expression = TypedExpr {
            kind: IrExprKind::If {
                condition: Box::new(binary(
                    IrBinaryOp::Lt,
                    float_local(0),
                    float_local(1),
                    IrType::Bool,
                )),
                then_statements: Vec::new(),
                then_value: Box::new(negated),
                else_statements: Vec::new(),
                else_value: Box::new(divided),
            },
            ty: IrType::Float,
            span: Span::default(),
        };
        let function = IrFunction {
            name: "main".to_owned(),
            parameters: vec![IrType::Float, IrType::Float],
            result: IrType::Float,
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

        let ir = emit_ir(&program).expect("Float expressions should lower and verify");
        assert!(ir.contains("fadd"));
        assert!(ir.contains("fneg"));
        assert!(ir.contains("fdiv"));
        assert!(ir.contains("fcmp olt"));
        assert!(ir.contains("phi double"));
        assert!(ir.contains("ret double"));
    }

    #[test]
    fn lowers_float_remainder_to_llvm_frem() {
        let local = |slot| TypedExpr {
            kind: IrExprKind::Local(slot),
            ty: IrType::Float,
            span: Span::default(),
        };
        let expression = binary(IrBinaryOp::Rem, local(0), local(1), IrType::Float);
        let function = IrFunction {
            name: "main".to_owned(),
            parameters: vec![IrType::Float, IrType::Float],
            result: IrType::Float,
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

        let ir = emit_ir(&program).expect("Float remainder should lower and verify in LLVM");
        assert!(ir.contains("frem"));
    }

    #[test]
    fn evaluates_integer_range_bounds_once_in_source_order() {
        let start_bound = IrFunction {
            name: "start_bound".to_owned(),
            parameters: Vec::new(),
            result: IrType::Int,
            local_count: 0,
            body: vec![IrStatement::Return {
                value: Some(TypedExpr {
                    kind: IrExprKind::Int(1),
                    ty: IrType::Int,
                    span: Span::default(),
                }),
                span: Span::default(),
            }],
            span: Span::default(),
        };
        let end_bound = IrFunction {
            name: "end_bound".to_owned(),
            parameters: Vec::new(),
            result: IrType::Int,
            local_count: 0,
            body: vec![IrStatement::Return {
                value: Some(TypedExpr {
                    kind: IrExprKind::Int(4),
                    ty: IrType::Int,
                    span: Span::default(),
                }),
                span: Span::default(),
            }],
            span: Span::default(),
        };
        let main = IrFunction {
            name: "main".to_owned(),
            parameters: Vec::new(),
            result: IrType::Int,
            local_count: 2,
            body: vec![
                IrStatement::ForRange {
                    binding_slot: 0,
                    end_slot: 1,
                    start: TypedExpr {
                        kind: IrExprKind::Call {
                            function: "start_bound".to_owned(),
                            arguments: Vec::new(),
                        },
                        ty: IrType::Int,
                        span: Span::default(),
                    },
                    end: TypedExpr {
                        kind: IrExprKind::Call {
                            function: "end_bound".to_owned(),
                            arguments: Vec::new(),
                        },
                        ty: IrType::Int,
                        span: Span::default(),
                    },
                    inclusive: false,
                    body: Vec::new(),
                    span: Span::default(),
                },
                IrStatement::Return {
                    value: Some(TypedExpr {
                        kind: IrExprKind::Int(42),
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
                ("end_bound".to_owned(), end_bound),
                ("main".to_owned(), main),
                ("start_bound".to_owned(), start_bound),
            ]),
            ..Program::default()
        };

        let ir = emit_ir(&program).expect("range-bound calls should lower to valid IR");
        let start_call = ir
            .find("call i64 @start_bound()")
            .expect("start bound call");
        let end_call = ir.find("call i64 @end_bound()").expect("end bound call");
        assert_eq!(ir.matches("call i64 @start_bound()").count(), 1);
        assert_eq!(ir.matches("call i64 @end_bound()").count(), 1);
        assert!(
            start_call < end_call,
            "range start must evaluate before range end"
        );
    }

    #[test]
    fn lowers_integer_range_loops_with_nested_break_and_continue() {
        let int = |value| TypedExpr {
            kind: IrExprKind::Int(value),
            ty: IrType::Int,
            span: Span::default(),
        };
        let condition = TypedExpr {
            kind: IrExprKind::Local(0),
            ty: IrType::Bool,
            span: Span::default(),
        };
        let loop_body = vec![IrStatement::If {
            condition,
            then_body: vec![IrStatement::Break {
                span: Span::default(),
            }],
            else_body: vec![IrStatement::Continue {
                span: Span::default(),
            }],
            span: Span::default(),
        }];
        let function = IrFunction {
            name: "main".to_owned(),
            parameters: vec![IrType::Bool],
            result: IrType::Int,
            local_count: 3,
            body: vec![
                IrStatement::ForRange {
                    binding_slot: 1,
                    end_slot: 2,
                    start: int(0),
                    end: int(7),
                    inclusive: false,
                    body: loop_body,
                    span: Span::default(),
                },
                IrStatement::ForRange {
                    binding_slot: 1,
                    end_slot: 2,
                    start: int(1),
                    end: int(3),
                    inclusive: true,
                    body: Vec::new(),
                    span: Span::default(),
                },
                IrStatement::Return {
                    value: Some(int(42)),
                    span: Span::default(),
                },
            ],
            span: Span::default(),
        };
        let program = Program {
            functions: BTreeMap::from([("main".to_owned(), function)]),
            ..Program::default()
        };

        let ir = emit_ir(&program).expect("integer range loops should lower and verify");
        assert!(ir.contains("for.range.condition"));
        assert!(ir.contains("for.range.body"));
        assert!(ir.contains("for.range.increment"));
        assert!(ir.contains("for.range.exit"));
        assert!(ir.contains("icmp slt i64"));
        assert!(ir.contains("icmp sle i64"));
        assert!(ir.contains("for.range.is.final"));
        assert!(ir.contains("if.then"));
        assert!(ir.contains("if.else"));
    }

    #[test]
    fn guards_integer_add_subtract_multiply_and_negation_overflow() {
        let local = |slot| TypedExpr {
            kind: IrExprKind::Local(slot),
            ty: IrType::Int,
            span: Span::default(),
        };
        let add = binary(IrBinaryOp::Add, local(0), local(1), IrType::Int);
        let subtract = binary(IrBinaryOp::Sub, local(0), local(1), IrType::Int);
        let multiply = binary(IrBinaryOp::Mul, add, subtract, IrType::Int);
        let expression = TypedExpr {
            kind: IrExprKind::Neg(Box::new(multiply)),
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

        let ir = emit_ir(&program).expect("checked integer arithmetic should verify");
        assert!(ir.contains("sext i64"));
        assert!(ir.contains("add i128"));
        assert!(ir.contains("sub i128"));
        assert!(ir.contains("mul i128"));
        assert!(ir.contains("sub i128 0,"));
        assert!(ir.contains("icmp slt i128"));
        assert!(
            ir.contains(", -9223372036854775808"),
            "unexpected widened minimum constant in LLVM IR:\n{ir}"
        );
        assert!(ir.contains("icmp sgt i128"));
        assert!(ir.contains("integer.overflow"));
        assert!(ir.contains("llvm.trap"));
        assert!(ir.contains("unreachable"));
    }

    #[test]
    fn reports_unsupported_types_without_panicking() {
        let function = IrFunction {
            name: "main".to_owned(),
            parameters: Vec::new(),
            result: IrType::Str,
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
    fn rejects_vm_only_standard_library_intrinsics_in_native_backend() {
        let program = Program {
            external_functions: BTreeMap::from([(
                "text_trim".to_owned(),
                ExternalFunction {
                    abi: "AstraBuiltin.text".to_owned(),
                    library: None,
                    symbol: "trim".to_owned(),
                    parameters: vec![IrType::Str],
                    result: IrType::Str,
                },
            )]),
            ..Program::default()
        };

        let error =
            emit_ir(&program).expect_err("VM-only intrinsics must not be linked as C symbols");
        assert!(matches!(
            error,
            CodegenError::Unsupported(message) if message.contains("VM-only standard-library intrinsic")
        ));
    }
    #[test]
    fn declares_external_c_abi_functions_and_marshals_bool_as_i8() {
        let external = ExternalFunction {
            abi: "C".to_owned(),
            library: Some("sample".to_owned()),
            symbol: "is_ready".to_owned(),
            parameters: vec![IrType::Bool],
            result: IrType::Bool,
        };
        let reset = ExternalFunction {
            abi: "C".to_owned(),
            library: Some("sample".to_owned()),
            symbol: "reset".to_owned(),
            parameters: Vec::new(),
            result: IrType::Unit,
        };
        let call = TypedExpr {
            kind: IrExprKind::Call {
                function: "is_ready".to_owned(),
                arguments: vec![TypedExpr {
                    kind: IrExprKind::Local(0),
                    ty: IrType::Bool,
                    span: Span::default(),
                }],
            },
            ty: IrType::Bool,
            span: Span::default(),
        };
        let main = IrFunction {
            name: "main".to_owned(),
            parameters: vec![IrType::Bool],
            result: IrType::Bool,
            local_count: 1,
            body: vec![IrStatement::Return {
                value: Some(call),
                span: Span::default(),
            }],
            span: Span::default(),
        };
        let program = Program {
            functions: BTreeMap::from([("main".to_owned(), main)]),
            external_functions: BTreeMap::from([
                ("is_ready".to_owned(), external),
                ("reset".to_owned(), reset),
            ]),
            ..Program::default()
        };

        let ir = emit_ir(&program).expect("supported external scalar declarations should verify");
        assert!(ir.contains("declare i8 @is_ready(i8)"), "{ir}");
        assert!(ir.contains("declare void @reset()"), "{ir}");
        assert!(ir.contains("zext i1"), "{ir}");
        assert!(ir.contains("trunc i8"), "{ir}");
    }

    #[test]
    fn rejects_vm_only_standard_library_builtins_explicitly() {
        let builtin = ExternalFunction {
            abi: "AstraBuiltin.text".to_owned(),
            library: None,
            symbol: "trim".to_owned(),
            parameters: vec![IrType::Str],
            result: IrType::Str,
        };
        let program = Program {
            external_functions: BTreeMap::from([("text_trim".to_owned(), builtin)]),
            ..Program::default()
        };
        let error = emit_ir(&program).unwrap_err();
        assert!(error.to_string().contains("standard-library built-in"));
        assert!(error.to_string().contains("VM, not the LLVM backend"));
    }
}
