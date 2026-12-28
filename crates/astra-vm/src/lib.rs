//! Bytecode compiler and interpreter for Astra's initial Phase 3 subset.
mod shared;
use astra_diagnostics::Span;
use astra_ffi::{AbiType, AbiValue};
use astra_ir::{IrBinaryOp, IrExprKind, IrFunction, IrStatement, Program as IrProgram};
pub use shared::{
    CollectionError, CollectionResult, ShareError, SharedArena, SharedHandle, WeakHandle,
};
use std::io::Write as _;
use std::{
    collections::{BTreeMap, BTreeSet},
    ops::{Deref, DerefMut},
    panic::{AssertUnwindSafe, catch_unwind, resume_unwind},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicIsize, Ordering},
    },
};

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum MapKey {
    Int(i64),
    Bool(bool),
    Str(String),
}

/// A task-local copy-on-write VM collection handle with optional execution lifetime tracking.
/// The `Rc` backing never crosses a task boundary. Values created by host code use
/// `Tracked::untracked`; VM-created containers attach the current execution tracker.
#[derive(Debug)]
pub struct Tracked<T> {
    value: Rc<T>,
    tracker: Option<Arc<AtomicIsize>>,
}

impl<T> Tracked<T> {
    #[must_use]
    pub fn untracked(value: T) -> Self {
        Self {
            value: Rc::new(value),
            tracker: None,
        }
    }

    fn with_tracker(value: T, tracker: &Arc<AtomicIsize>) -> Self {
        tracker.fetch_add(1, Ordering::Relaxed);
        Self {
            value: Rc::new(value),
            tracker: Some(Arc::clone(tracker)),
        }
    }
}

impl<T> Clone for Tracked<T> {
    fn clone(&self) -> Self {
        if let Some(tracker) = &self.tracker {
            tracker.fetch_add(1, Ordering::Relaxed);
        }
        Self {
            value: Rc::clone(&self.value),
            tracker: self.tracker.clone(),
        }
    }
}

impl<T: PartialEq> PartialEq for Tracked<T> {
    fn eq(&self, other: &Self) -> bool {
        self.value == other.value
    }
}

impl<T> Deref for Tracked<T> {
    type Target = T;

    fn deref(&self) -> &Self::Target {
        self.value.as_ref()
    }
}

impl<T: Clone> DerefMut for Tracked<T> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        Rc::make_mut(&mut self.value)
    }
}

impl<T> Drop for Tracked<T> {
    fn drop(&mut self) {
        if let Some(tracker) = &self.tracker {
            tracker.fetch_sub(1, Ordering::Relaxed);
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ErrorValue {
    message: String,
    cause: Option<Box<ErrorValue>>,
}

impl ErrorValue {
    #[must_use]
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            cause: None,
        }
    }

    #[must_use]
    pub fn with_cause(message: impl Into<String>, cause: ErrorValue) -> Self {
        Self {
            message: message.into(),
            cause: Some(Box::new(cause)),
        }
    }

    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }

    #[must_use]
    pub fn cause(&self) -> Option<&ErrorValue> {
        self.cause.as_deref()
    }
}

impl From<String> for ErrorValue {
    fn from(message: String) -> Self {
        Self::new(message)
    }
}

impl From<&str> for ErrorValue {
    fn from(message: &str) -> Self {
        Self::new(message)
    }
}

impl std::fmt::Display for ErrorValue {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Unit,
    Int(i64),
    Float(f64),
    Bool(bool),
    Str(String),
    Optional(Option<Box<Value>>),
    Error(ErrorValue),
    Fallible(Result<Box<Value>, ErrorValue>),
    Enum {
        enum_name: String,
        variant: String,
        payload: Vec<Value>,
    },
    Record {
        record_name: String,
        fields: Vec<Value>,
    },
    List(Tracked<Vec<Value>>),
    Map(Tracked<BTreeMap<MapKey, Value>>),
    Set(Tracked<BTreeSet<MapKey>>),
    Tuple(Tracked<Vec<Value>>),
    Shared(SharedHandle),
    Weak(WeakHandle),
    Closure(ClosureValue),
}

#[derive(Clone, Debug, PartialEq)]
pub struct ClosureValue {
    function: String,
    captures: Vec<Value>,
    parameters: Vec<astra_ir::IrType>,
    result: Box<astra_ir::IrType>,
}

impl Value {
    #[must_use]
    pub fn list(values: Vec<Value>) -> Self {
        Self::List(Tracked::untracked(values))
    }

    #[must_use]
    pub fn map(values: BTreeMap<MapKey, Value>) -> Self {
        Self::Map(Tracked::untracked(values))
    }

    #[must_use]
    pub fn set(values: BTreeSet<MapKey>) -> Self {
        Self::Set(Tracked::untracked(values))
    }

    #[must_use]
    pub fn tuple(values: Vec<Value>) -> Self {
        Self::Tuple(Tracked::untracked(values))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinaryOp {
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

#[cfg(test)]
static PANIC_INSTRUCTION_COUNT: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);

#[cfg(test)]
static PANIC_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[derive(Clone, Debug, PartialEq)]
pub enum Instruction {
    Push(Value),
    BuildString(usize),
    Load(usize),
    Store(usize),
    SetIndex(usize),
    SetMapIndex(usize),
    SetRecordField {
        slot: usize,
        record_name: String,
        index: usize,
    },
    Neg,
    Not,
    Binary(BinaryOp),
    Call {
        function: String,
        arguments: usize,
    },
    MakeClosure {
        function: String,
        captures: usize,
        parameters: Vec<astra_ir::IrType>,
        result: Box<astra_ir::IrType>,
    },
    CallValue {
        arguments: usize,
    },
    JumpIfFalse(usize),
    Jump(usize),
    Pop,
    MakeList(usize),
    MakeMap(usize),
    MapIndex,
    MapEntries,
    MakeSet(usize),
    SetInsert(usize),
    SetContains,
    SetRemove(usize),
    SetValues,
    SetFromList,
    MakeShared,
    SharedGet,
    SharedSet,
    SharedUpdate,
    SharedDowngrade,
    WeakUpgrade,
    MakeSome,
    MakeFallibleOk,
    MakeFallibleErr,
    PropagateFallible,
    PropagateOptional,
    FallibleIsOk,
    FalliblePayload,
    FallibleError,
    OptionalIsSome,
    OptionalPayload,
    MakeEnum {
        enum_name: String,
        variant: String,
        payload: usize,
    },
    EnumPayload(usize),
    MakeRecord {
        record_name: String,
        fields: usize,
    },
    RecordField {
        record_name: String,
        index: usize,
    },
    EnumIs {
        enum_name: String,
        variant: String,
    },
    MakeTuple(usize),
    TupleIndex(usize),
    TupleDynamicIndex,
    Index,
    ListLen,
    Assert,
    Trap,
    ScopeEnter,
    ScopeExit,
    DeferRegister(DeferredCode),
    #[cfg(test)]
    PanicForTest(&'static str),
    Return,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DeferredCode {
    instructions: Vec<Instruction>,
    instruction_spans: Vec<Span>,
    span: Span,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BytecodeFunction {
    pub name: String,
    pub parameter_types: Vec<astra_ir::IrType>,
    pub result_type: astra_ir::IrType,
    pub local_count: usize,
    pub code: Vec<Instruction>,
    /// Source span for each instruction, aligned with `code`.
    pub instruction_spans: Vec<Span>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BytecodeProgram {
    pub functions: BTreeMap<String, BytecodeFunction>,
    /// Local source/linker names mapped to canonical package function IDs.
    pub function_aliases: BTreeMap<String, String>,
    pub external_functions: BTreeMap<String, astra_ir::ExternalFunction>,
    pub enums: BTreeMap<String, BTreeMap<String, astra_ir::EnumVariantInfo>>,
    pub records: BTreeMap<String, astra_ir::RecordInfo>,
    /// Canonical nominal identities retained from typed IR.
    pub canonical_nominal_types: BTreeMap<String, String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VmRunStats {
    /// Number of bytecode instructions executed across the complete call tree.
    pub instructions_executed: usize,
    /// Number of collection elements admitted by the per-run construction budget.
    pub collection_elements_allocated: usize,
    /// Number of VM-owned collection handles still live when execution returns.
    /// Multiple handles may share one copy-on-write allocation.
    pub live_collection_allocations: usize,
    /// Estimated bytes admitted for VM-created string and collection buffers in this run.
    pub allocation_bytes: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VmError(pub String, pub Option<Span>, pub Vec<VmStackFrame>);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VmStackFrame {
    pub function: String,
    /// Call-site span in the caller, or the function span when no call-site exists.
    pub span: Option<Span>,
}

impl VmError {
    #[must_use]
    pub fn new(message: String) -> Self {
        Self(message, None, Vec::new())
    }

    #[must_use]
    pub fn with_location(mut self, span: Option<Span>) -> Self {
        if self.1.is_none() {
            self.1 = span;
        }
        self
    }

    #[must_use]
    pub fn with_frame(mut self, function: String, span: Option<Span>) -> Self {
        self.2.push(VmStackFrame { function, span });
        self
    }
}

impl std::fmt::Display for VmError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for VmError {}

/// Compile typed IR while replacing package-local nominal names with canonical IDs.
#[must_use]
pub fn compile(program: &IrProgram) -> BytecodeProgram {
    let identities = &program.canonical_nominal_types;
    let mut output = BytecodeProgram {
        canonical_nominal_types: identities.clone(),
        ..BytecodeProgram::default()
    };
    for (name, variants) in &program.enums {
        let canonical_name = identities.get(name).unwrap_or(name).clone();
        let mut canonical_variants = variants.clone();
        for variant in canonical_variants.values_mut() {
            for payload in &mut variant.payload {
                canonicalize_type(&mut payload.ty, identities);
            }
        }
        output.enums.insert(canonical_name, canonical_variants);
    }
    for (name, info) in &program.records {
        let canonical_name = identities.get(name).unwrap_or(name).clone();
        let mut canonical_info = info.clone();
        canonicalize_record_info(&mut canonical_info, identities);
        output.records.insert(canonical_name, canonical_info);
    }
    for (name, external) in &program.external_functions {
        let mut canonical_external = external.clone();
        for parameter in &mut canonical_external.parameters {
            canonicalize_type(parameter, identities);
        }
        canonicalize_type(&mut canonical_external.result, identities);
        output
            .external_functions
            .insert(name.clone(), canonical_external);
    }
    for function in program.functions.values() {
        let key = function.canonical_id.as_deref().unwrap_or(&function.name);
        let mut bytecode = compile_function(function);
        for parameter in &mut bytecode.parameter_types {
            canonicalize_type(parameter, identities);
        }
        canonicalize_type(&mut bytecode.result_type, identities);
        canonicalize_instructions(&mut bytecode.code, identities);
        output.functions.insert(key.to_owned(), bytecode);
        if key != function.name {
            output
                .function_aliases
                .insert(function.name.clone(), key.to_owned());
        }
    }
    output
}

fn canonicalize_type(ty: &mut astra_ir::IrType, identities: &BTreeMap<String, String>) {
    use astra_ir::IrType;
    match ty {
        IrType::Record(name) | IrType::Enum(name) => {
            if let Some(canonical) = identities.get(name) {
                *name = canonical.clone();
            }
        }
        IrType::Optional(inner)
        | IrType::Fallible(inner)
        | IrType::List(inner)
        | IrType::Set(inner)
        | IrType::Shared(inner)
        | IrType::Weak(inner) => canonicalize_type(inner, identities),
        IrType::Map(key, value) => {
            canonicalize_type(key, identities);
            canonicalize_type(value, identities);
        }
        IrType::Tuple(items) => {
            for item in items {
                canonicalize_type(item, identities);
            }
        }
        IrType::Function { parameters, result } => {
            for parameter in parameters {
                canonicalize_type(parameter, identities);
            }
            canonicalize_type(result, identities);
        }
        IrType::Unit | IrType::Int | IrType::Float | IrType::Bool | IrType::Str | IrType::Error => {
        }
    }
}

fn canonicalize_record_info(
    info: &mut astra_ir::RecordInfo,
    identities: &BTreeMap<String, String>,
) {
    for field in &mut info.fields {
        canonicalize_type(&mut field.ty, identities);
    }
    for argument in &mut info.generic_arguments {
        canonicalize_type(argument, identities);
    }
}

fn canonicalize_instructions(
    instructions: &mut [Instruction],
    identities: &BTreeMap<String, String>,
) {
    for instruction in instructions {
        match instruction {
            Instruction::MakeRecord { record_name, .. }
            | Instruction::RecordField { record_name, .. }
            | Instruction::SetRecordField { record_name, .. } => {
                if let Some(canonical) = identities.get(record_name) {
                    *record_name = canonical.clone();
                }
            }
            Instruction::MakeEnum { enum_name, .. } | Instruction::EnumIs { enum_name, .. } => {
                if let Some(canonical) = identities.get(enum_name) {
                    *enum_name = canonical.clone();
                }
            }
            Instruction::MakeClosure {
                parameters, result, ..
            } => {
                for parameter in parameters {
                    canonicalize_type(parameter, identities);
                }
                canonicalize_type(result, identities);
            }
            Instruction::DeferRegister(deferred) => {
                canonicalize_instructions(&mut deferred.instructions, identities);
            }
            Instruction::Push(Value::Record {
                record_name,
                fields,
            }) => {
                if let Some(canonical) = identities.get(record_name) {
                    *record_name = canonical.clone();
                }
                for field in fields {
                    canonicalize_value(field, identities);
                }
            }
            Instruction::Push(Value::Enum {
                enum_name, payload, ..
            }) => {
                if let Some(canonical) = identities.get(enum_name) {
                    *enum_name = canonical.clone();
                }
                for value in payload {
                    canonicalize_value(value, identities);
                }
            }
            Instruction::Push(Value::Optional(Some(value)) | Value::Fallible(Ok(value))) => {
                canonicalize_value(value, identities);
            }
            _ => {}
        }
    }
}

fn canonicalize_value(value: &mut Value, identities: &BTreeMap<String, String>) {
    match value {
        Value::Record {
            record_name,
            fields,
        } => {
            if let Some(canonical) = identities.get(record_name) {
                *record_name = canonical.clone();
            }
            for field in fields {
                canonicalize_value(field, identities);
            }
        }
        Value::Enum {
            enum_name, payload, ..
        } => {
            if let Some(canonical) = identities.get(enum_name) {
                *enum_name = canonical.clone();
            }
            for value in payload {
                canonicalize_value(value, identities);
            }
        }
        Value::List(values) | Value::Tuple(values) => {
            for value in values.iter_mut() {
                canonicalize_value(value, identities);
            }
        }
        Value::Map(values) => {
            for value in values.values_mut() {
                canonicalize_value(value, identities);
            }
        }
        Value::Closure(closure) => {
            for capture in &mut closure.captures {
                canonicalize_value(capture, identities);
            }
            for parameter in &mut closure.parameters {
                canonicalize_type(parameter, identities);
            }
            canonicalize_type(&mut closure.result, identities);
        }
        Value::Optional(Some(inner)) | Value::Fallible(Ok(inner)) => {
            canonicalize_value(inner, identities);
        }
        _ => {}
    }
}
fn compile_function(function: &IrFunction) -> BytecodeFunction {
    let mut code = Vec::new();
    let mut instruction_spans = Vec::new();
    let mut loops = Vec::new();
    for statement in &function.body {
        compile_statement(statement, &mut code, &mut loops, 0, &mut instruction_spans);
        instruction_spans.resize(code.len(), function.span);
    }
    if !matches!(code.last(), Some(Instruction::Return)) {
        code.push(Instruction::Push(Value::Unit));
        instruction_spans.push(function.span);
        code.push(Instruction::Return);
        instruction_spans.push(function.span);
    }
    BytecodeFunction {
        name: function.name.clone(),
        parameter_types: function.parameters.clone(),
        result_type: function.result.clone(),
        local_count: function.local_count,
        code,
        instruction_spans,
    }
}

fn statement_span(statement: &IrStatement) -> Span {
    match statement {
        IrStatement::Let { span, .. }
        | IrStatement::Return { span, .. }
        | IrStatement::Fail { span, .. }
        | IrStatement::Evaluate { span, .. }
        | IrStatement::Assert { span, .. }
        | IrStatement::Assign { span, .. }
        | IrStatement::ListSet { span, .. }
        | IrStatement::MapSet { span, .. }
        | IrStatement::RecordSet { span, .. }
        | IrStatement::While { span, .. }
        | IrStatement::ForEach { span, .. }
        | IrStatement::ForRange { span, .. }
        | IrStatement::Break { span }
        | IrStatement::Continue { span }
        | IrStatement::If { span, .. }
        | IrStatement::Scope { span, .. }
        | IrStatement::Defer { span, .. } => *span,
    }
}

struct LoopPatches {
    continue_target: usize,
    continue_jumps: Vec<usize>,
    breaks: Vec<usize>,
    scope_depth: usize,
}

// Keep instruction emission centralized so loop jump patching stays consistent.
#[allow(clippy::too_many_lines)]
fn compile_statement(
    statement: &IrStatement,
    code: &mut Vec<Instruction>,
    loops: &mut Vec<LoopPatches>,
    scope_depth: usize,
    instruction_spans: &mut Vec<Span>,
) {
    match statement {
        IrStatement::Let { slot, value, .. } | IrStatement::Assign { slot, value, .. } => {
            compile_expr_with_spans(value, code, instruction_spans);
            code.push(Instruction::Store(*slot));
        }
        IrStatement::ListSet {
            slot, index, value, ..
        } => {
            compile_expr_with_spans(index, code, instruction_spans);
            compile_expr_with_spans(value, code, instruction_spans);
            code.push(Instruction::SetIndex(*slot));
        }
        IrStatement::MapSet {
            slot, key, value, ..
        } => {
            compile_expr_with_spans(key, code, instruction_spans);
            compile_expr_with_spans(value, code, instruction_spans);
            code.push(Instruction::SetMapIndex(*slot));
        }
        IrStatement::RecordSet {
            slot,
            record_name,
            index,
            value,
            ..
        } => {
            compile_expr_with_spans(value, code, instruction_spans);
            code.push(Instruction::SetRecordField {
                slot: *slot,
                record_name: record_name.clone(),
                index: *index,
            });
        }
        IrStatement::Return { value, .. } => {
            if let Some(value) = value {
                compile_expr_with_spans(value, code, instruction_spans);
            } else {
                code.push(Instruction::Push(Value::Unit));
            }
            code.push(Instruction::Return);
        }
        IrStatement::Fail { value, .. } => {
            compile_expr_with_spans(value, code, instruction_spans);
            code.push(Instruction::MakeFallibleErr);
            code.push(Instruction::Return);
        }
        IrStatement::Evaluate { value, .. } => {
            compile_expr_with_spans(value, code, instruction_spans);
            code.push(Instruction::Pop);
        }
        IrStatement::Assert { condition, .. } => {
            compile_expr_with_spans(condition, code, instruction_spans);
            code.push(Instruction::Assert);
        }
        IrStatement::While {
            condition, body, ..
        } => {
            let loop_start = code.len();
            compile_expr_with_spans(condition, code, instruction_spans);
            let exit_jump = code.len();
            code.push(Instruction::JumpIfFalse(usize::MAX));
            loops.push(LoopPatches {
                continue_target: loop_start,
                continue_jumps: Vec::new(),
                breaks: Vec::new(),
                scope_depth,
            });
            for statement in body {
                compile_statement(statement, code, loops, scope_depth, instruction_spans);
            }
            code.push(Instruction::Jump(loop_start));
            let loop_end = code.len();
            code[exit_jump] = Instruction::JumpIfFalse(loop_end);
            let patches = loops.pop().expect("loop patch context");
            for jump in patches.breaks {
                code[jump] = Instruction::Jump(loop_end);
            }
        }
        IrStatement::ForEach {
            binding_slot,
            list_slot,
            index_slot,
            iterable,
            body,
            ..
        } => {
            compile_expr_with_spans(iterable, code, instruction_spans);
            code.push(Instruction::Store(*list_slot));
            code.push(Instruction::Push(Value::Int(0)));
            code.push(Instruction::Store(*index_slot));
            let loop_start = code.len();
            code.push(Instruction::Load(*index_slot));
            code.push(Instruction::Load(*list_slot));
            code.push(Instruction::ListLen);
            code.push(Instruction::Binary(BinaryOp::Lt));
            let exit_jump = code.len();
            code.push(Instruction::JumpIfFalse(usize::MAX));
            code.push(Instruction::Load(*list_slot));
            code.push(Instruction::Load(*index_slot));
            code.push(Instruction::Index);
            code.push(Instruction::Store(*binding_slot));
            loops.push(LoopPatches {
                continue_target: usize::MAX,
                continue_jumps: Vec::new(),
                breaks: Vec::new(),
                scope_depth,
            });
            for statement in body {
                compile_statement(statement, code, loops, scope_depth, instruction_spans);
            }
            let increment_target = code.len();
            let patches = loops.last_mut().expect("list-loop patch context");
            for jump in &patches.continue_jumps {
                code[*jump] = Instruction::Jump(increment_target);
            }
            code.push(Instruction::Load(*index_slot));
            code.push(Instruction::Push(Value::Int(1)));
            code.push(Instruction::Binary(BinaryOp::Add));
            code.push(Instruction::Store(*index_slot));
            code.push(Instruction::Jump(loop_start));
            let loop_end = code.len();
            code[exit_jump] = Instruction::JumpIfFalse(loop_end);
            let patches = loops.pop().expect("list-loop patch context");
            for jump in patches.breaks {
                code[jump] = Instruction::Jump(loop_end);
            }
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
            compile_expr_with_spans(start, code, instruction_spans);
            code.push(Instruction::Store(*binding_slot));
            compile_expr_with_spans(end, code, instruction_spans);
            code.push(Instruction::Store(*end_slot));
            let loop_start = code.len();
            code.push(Instruction::Load(*binding_slot));
            code.push(Instruction::Load(*end_slot));
            code.push(Instruction::Binary(if *inclusive {
                BinaryOp::Le
            } else {
                BinaryOp::Lt
            }));
            let exit_jump = code.len();
            code.push(Instruction::JumpIfFalse(usize::MAX));
            loops.push(LoopPatches {
                continue_target: usize::MAX,
                continue_jumps: Vec::new(),
                breaks: Vec::new(),
                scope_depth,
            });
            for statement in body {
                compile_statement(statement, code, loops, scope_depth, instruction_spans);
            }
            let increment_target = code.len();
            let patches = loops.last_mut().expect("for-loop patch context");
            for jump in &patches.continue_jumps {
                code[*jump] = Instruction::Jump(increment_target);
            }
            if *inclusive {
                code.push(Instruction::Load(*binding_slot));
                code.push(Instruction::Load(*end_slot));
                code.push(Instruction::Binary(BinaryOp::Eq));
                let not_final = code.len();
                code.push(Instruction::JumpIfFalse(usize::MAX));
                let finish = code.len();
                code.push(Instruction::Jump(usize::MAX));
                let increment = code.len();
                code[not_final] = Instruction::JumpIfFalse(increment);
                code.push(Instruction::Load(*binding_slot));
                code.push(Instruction::Push(Value::Int(1)));
                code.push(Instruction::Binary(BinaryOp::Add));
                code.push(Instruction::Store(*binding_slot));
                code.push(Instruction::Jump(loop_start));
                let loop_end = code.len();
                code[finish] = Instruction::Jump(loop_end);
                code[exit_jump] = Instruction::JumpIfFalse(loop_end);
                let patches = loops.pop().expect("for-loop patch context");
                for jump in patches.breaks {
                    code[jump] = Instruction::Jump(loop_end);
                }
                instruction_spans.resize(code.len(), statement_span(statement));
                return;
            }
            code.push(Instruction::Load(*binding_slot));
            code.push(Instruction::Push(Value::Int(1)));
            code.push(Instruction::Binary(BinaryOp::Add));
            code.push(Instruction::Store(*binding_slot));
            code.push(Instruction::Jump(loop_start));
            let loop_end = code.len();
            code[exit_jump] = Instruction::JumpIfFalse(loop_end);
            let patches = loops.pop().expect("for-loop patch context");
            for jump in patches.breaks {
                code[jump] = Instruction::Jump(loop_end);
            }
        }
        IrStatement::Break { .. } => {
            if let Some(context) = loops.last() {
                for _ in context.scope_depth..scope_depth {
                    code.push(Instruction::ScopeExit);
                }
            }
            let jump = code.len();
            code.push(Instruction::Jump(usize::MAX));
            if let Some(context) = loops.last_mut() {
                context.breaks.push(jump);
            }
        }
        IrStatement::Continue { .. } => {
            if let Some(context) = loops.last() {
                for _ in context.scope_depth..scope_depth {
                    code.push(Instruction::ScopeExit);
                }
            }
            if let Some(context) = loops.last_mut() {
                if context.continue_target == usize::MAX {
                    let jump = code.len();
                    code.push(Instruction::Jump(usize::MAX));
                    context.continue_jumps.push(jump);
                } else {
                    code.push(Instruction::Jump(context.continue_target));
                }
            }
        }
        IrStatement::Scope { body, .. } => {
            code.push(Instruction::ScopeEnter);
            for statement in body {
                compile_statement(statement, code, loops, scope_depth, instruction_spans);
            }
            code.push(Instruction::ScopeExit);
        }
        IrStatement::Defer { value, .. } => {
            // Compile the deferred expression out-of-line so registration never evaluates it.
            let mut deferred_code = Vec::new();
            let mut deferred_spans = Vec::new();
            compile_expr_with_spans(value, &mut deferred_code, &mut deferred_spans);
            deferred_code.push(Instruction::Pop);
            deferred_spans.push(value.span);
            code.push(Instruction::DeferRegister(DeferredCode {
                instructions: deferred_code,
                instruction_spans: deferred_spans,
                span: value.span,
            }));
        }
        IrStatement::If {
            condition,
            then_body,
            else_body,
            ..
        } => {
            compile_expr_with_spans(condition, code, instruction_spans);
            let branch_to_else = code.len();
            code.push(Instruction::JumpIfFalse(usize::MAX));
            for statement in then_body {
                compile_statement(statement, code, loops, scope_depth, instruction_spans);
            }
            let branch_to_end = code.len();
            code.push(Instruction::Jump(usize::MAX));
            let else_start = code.len();
            code[branch_to_else] = Instruction::JumpIfFalse(else_start);
            for statement in else_body {
                compile_statement(statement, code, loops, scope_depth, instruction_spans);
            }
            let end = code.len();
            code[branch_to_end] = Instruction::Jump(end);
        }
    }
    instruction_spans.resize(code.len(), statement_span(statement));
}

#[allow(clippy::too_many_lines)]
fn compile_expr_with_spans(
    expression: &astra_ir::TypedExpr,
    code: &mut Vec<Instruction>,
    instruction_spans: &mut Vec<Span>,
) {
    match &expression.kind {
        IrExprKind::Int(v) => code.push(Instruction::Push(Value::Int(*v))),
        IrExprKind::Float(v) => code.push(Instruction::Push(Value::Float(
            v.parse().unwrap_or(f64::NAN),
        ))),
        IrExprKind::Bool(v) => code.push(Instruction::Push(Value::Bool(*v))),
        IrExprKind::Str(v) => code.push(Instruction::Push(Value::Str(v.clone()))),
        IrExprKind::Interpolate(parts) => {
            for part in parts {
                compile_expr_with_spans(part, code, instruction_spans);
            }
            code.push(Instruction::BuildString(parts.len()));
        }
        IrExprKind::OptionalNone => code.push(Instruction::Push(Value::Optional(None))),
        IrExprKind::OptionalSome(value) => {
            compile_expr_with_spans(value, code, instruction_spans);
            code.push(Instruction::MakeSome);
        }
        IrExprKind::FallibleOk(value) => {
            compile_expr_with_spans(value, code, instruction_spans);
            code.push(Instruction::MakeFallibleOk);
        }
        IrExprKind::FallibleErr(value) => {
            compile_expr_with_spans(value, code, instruction_spans);
            code.push(Instruction::MakeFallibleErr);
        }
        IrExprKind::FalliblePropagate(value) => {
            compile_expr_with_spans(value, code, instruction_spans);
            code.push(Instruction::PropagateFallible);
        }
        IrExprKind::OptionalPropagate(value) => {
            compile_expr_with_spans(value, code, instruction_spans);
            code.push(Instruction::PropagateOptional);
        }
        IrExprKind::Catch {
            value,
            value_slot,
            error_slot,
            handler_statements,
            handler_value,
        } => {
            compile_expr_with_spans(value, code, instruction_spans);
            code.push(Instruction::Store(*value_slot));
            code.push(Instruction::Load(*value_slot));
            code.push(Instruction::FallibleIsOk);
            let handler_jump = code.len();
            code.push(Instruction::JumpIfFalse(usize::MAX));
            instruction_spans.resize(code.len(), expression.span);
            code.push(Instruction::Load(*value_slot));
            code.push(Instruction::FalliblePayload);
            let end_jump = code.len();
            code.push(Instruction::Jump(usize::MAX));
            let handler_start = code.len();
            code[handler_jump] = Instruction::JumpIfFalse(handler_start);
            code.push(Instruction::Load(*value_slot));
            code.push(Instruction::FallibleError);
            code.push(Instruction::Store(*error_slot));
            instruction_spans.resize(code.len(), expression.span);
            let mut loops = Vec::new();
            for statement in handler_statements {
                compile_statement(statement, code, &mut loops, 0, instruction_spans);
                instruction_spans.resize(code.len(), expression.span);
            }
            compile_expr_with_spans(handler_value, code, instruction_spans);
            let end = code.len();
            code[end_jump] = Instruction::Jump(end);
        }
        IrExprKind::OptionalIsSome(value) => {
            compile_expr_with_spans(value, code, instruction_spans);
            code.push(Instruction::OptionalIsSome);
        }
        IrExprKind::OptionalPayload(value) => {
            compile_expr_with_spans(value, code, instruction_spans);
            code.push(Instruction::OptionalPayload);
        }
        IrExprKind::EnumValue {
            enum_name,
            variant,
            payload,
        } => {
            for item in payload {
                compile_expr_with_spans(item, code, instruction_spans);
            }
            code.push(Instruction::MakeEnum {
                enum_name: enum_name.clone(),
                variant: variant.clone(),
                payload: payload.len(),
            });
        }
        IrExprKind::EnumPayload { value, index } => {
            compile_expr_with_spans(value, code, instruction_spans);
            code.push(Instruction::EnumPayload(*index));
        }
        IrExprKind::RecordValue {
            record_name,
            fields,
        } => {
            for field in fields {
                compile_expr_with_spans(field, code, instruction_spans);
            }
            code.push(Instruction::MakeRecord {
                record_name: record_name.clone(),
                fields: fields.len(),
            });
        }
        IrExprKind::RecordField { value, index } => {
            let astra_ir::IrType::Record(record_name) = &value.ty else {
                unreachable!("record field IR always has a record receiver");
            };
            compile_expr_with_spans(value, code, instruction_spans);
            code.push(Instruction::RecordField {
                record_name: record_name.clone(),
                index: *index,
            });
        }
        IrExprKind::EnumIs {
            value,
            enum_name,
            variant,
        } => {
            compile_expr_with_spans(value, code, instruction_spans);
            code.push(Instruction::EnumIs {
                enum_name: enum_name.clone(),
                variant: variant.clone(),
            });
        }
        IrExprKind::List(items) => {
            for item in items {
                compile_expr_with_spans(item, code, instruction_spans);
            }
            code.push(Instruction::MakeList(items.len()));
        }
        IrExprKind::Map(entries) => {
            for (key, value) in entries {
                compile_expr_with_spans(key, code, instruction_spans);
                compile_expr_with_spans(value, code, instruction_spans);
            }
            code.push(Instruction::MakeMap(entries.len()));
        }
        IrExprKind::MapIndex { map, key } => {
            compile_expr_with_spans(map, code, instruction_spans);
            compile_expr_with_spans(key, code, instruction_spans);
            code.push(Instruction::MapIndex);
        }
        IrExprKind::MapEntries(map) => {
            compile_expr_with_spans(map, code, instruction_spans);
            code.push(Instruction::MapEntries);
        }
        IrExprKind::SetValues(set) => {
            compile_expr_with_spans(set, code, instruction_spans);
            code.push(Instruction::SetValues);
        }
        IrExprKind::SetFromList(list) => {
            compile_expr_with_spans(list, code, instruction_spans);
            code.push(Instruction::SetFromList);
        }
        IrExprKind::SharedGet(value) => {
            compile_expr_with_spans(value, code, instruction_spans);
            code.push(Instruction::SharedGet);
        }
        IrExprKind::SharedSet { shared, value } => {
            compile_expr_with_spans(shared, code, instruction_spans);
            compile_expr_with_spans(value, code, instruction_spans);
            code.push(Instruction::SharedSet);
        }
        IrExprKind::SharedUpdate { shared, update } => {
            compile_expr_with_spans(shared, code, instruction_spans);
            compile_expr_with_spans(update, code, instruction_spans);
            code.push(Instruction::SharedUpdate);
        }
        IrExprKind::SharedDowngrade(value) => {
            compile_expr_with_spans(value, code, instruction_spans);
            code.push(Instruction::SharedDowngrade);
        }
        IrExprKind::WeakUpgrade(value) => {
            compile_expr_with_spans(value, code, instruction_spans);
            code.push(Instruction::WeakUpgrade);
        }
        IrExprKind::SharedNew(value) => {
            compile_expr_with_spans(value, code, instruction_spans);
            code.push(Instruction::MakeShared);
        }
        IrExprKind::SetInsert { slot, value } => {
            compile_expr_with_spans(value, code, instruction_spans);
            code.push(Instruction::SetInsert(*slot));
        }
        IrExprKind::SetContains { set, value } => {
            compile_expr_with_spans(set, code, instruction_spans);
            compile_expr_with_spans(value, code, instruction_spans);
            code.push(Instruction::SetContains);
        }
        IrExprKind::SetRemove { slot, value } => {
            compile_expr_with_spans(value, code, instruction_spans);
            code.push(Instruction::SetRemove(*slot));
        }
        IrExprKind::Tuple(items) => {
            for item in items {
                compile_expr_with_spans(item, code, instruction_spans);
            }
            code.push(Instruction::MakeTuple(items.len()));
        }
        IrExprKind::TupleIndex { tuple, index } => {
            compile_expr_with_spans(tuple, code, instruction_spans);
            code.push(Instruction::TupleIndex(*index));
        }
        IrExprKind::TupleDynamicIndex { tuple, index } => {
            compile_expr_with_spans(tuple, code, instruction_spans);
            compile_expr_with_spans(index, code, instruction_spans);
            code.push(Instruction::TupleDynamicIndex);
        }
        IrExprKind::Index { base, index } => {
            compile_expr_with_spans(base, code, instruction_spans);
            compile_expr_with_spans(index, code, instruction_spans);
            code.push(Instruction::Index);
        }
        IrExprKind::Local(slot) => code.push(Instruction::Load(*slot)),
        IrExprKind::Neg(value) => {
            compile_expr_with_spans(value, code, instruction_spans);
            code.push(Instruction::Neg);
        }
        IrExprKind::Not(value) => {
            compile_expr_with_spans(value, code, instruction_spans);
            code.push(Instruction::Not);
        }
        IrExprKind::Binary { op, left, right } => match op {
            IrBinaryOp::And => {
                compile_expr_with_spans(left, code, instruction_spans);
                let skip_right = code.len();
                code.push(Instruction::JumpIfFalse(usize::MAX));
                compile_expr_with_spans(right, code, instruction_spans);
                let finish = code.len();
                code.push(Instruction::Jump(usize::MAX));
                let false_branch = code.len();
                code.push(Instruction::Push(Value::Bool(false)));
                let end = code.len();
                code[skip_right] = Instruction::JumpIfFalse(false_branch);
                code[finish] = Instruction::Jump(end);
            }
            IrBinaryOp::Or => {
                compile_expr_with_spans(left, code, instruction_spans);
                let evaluate_right = code.len();
                code.push(Instruction::JumpIfFalse(usize::MAX));
                code.push(Instruction::Push(Value::Bool(true)));
                let finish = code.len();
                code.push(Instruction::Jump(usize::MAX));
                let right_start = code.len();
                code[evaluate_right] = Instruction::JumpIfFalse(right_start);
                compile_expr_with_spans(right, code, instruction_spans);
                let end = code.len();
                code[finish] = Instruction::Jump(end);
            }
            _ => {
                compile_expr_with_spans(left, code, instruction_spans);
                compile_expr_with_spans(right, code, instruction_spans);
                code.push(Instruction::Binary(map_binary(*op)));
            }
        },
        IrExprKind::Let { slot, value, body } => {
            compile_expr_with_spans(value, code, instruction_spans);
            code.push(Instruction::Store(*slot));
            compile_expr_with_spans(body, code, instruction_spans);
        }
        IrExprKind::Trap => code.push(Instruction::Trap),
        IrExprKind::If {
            condition,
            then_statements,
            then_value,
            else_statements,
            else_value,
        } => {
            compile_expr_with_spans(condition, code, instruction_spans);
            let branch_to_else = code.len();
            code.push(Instruction::JumpIfFalse(usize::MAX));
            instruction_spans.resize(code.len(), expression.span);
            for statement in then_statements {
                compile_statement(statement, code, &mut Vec::new(), 0, instruction_spans);
                instruction_spans.resize(code.len(), expression.span);
            }
            compile_expr_with_spans(then_value, code, instruction_spans);
            let branch_to_end = code.len();
            code.push(Instruction::Jump(usize::MAX));
            instruction_spans.resize(code.len(), expression.span);
            let else_start = code.len();
            code[branch_to_else] = Instruction::JumpIfFalse(else_start);
            for statement in else_statements {
                compile_statement(statement, code, &mut Vec::new(), 0, instruction_spans);
                instruction_spans.resize(code.len(), expression.span);
            }
            compile_expr_with_spans(else_value, code, instruction_spans);
            let end = code.len();
            code[branch_to_end] = Instruction::Jump(end);
        }
        IrExprKind::Closure { function, captures } => {
            for slot in captures {
                code.push(Instruction::Load(*slot));
            }
            let astra_ir::IrType::Function { parameters, result } = &expression.ty else {
                unreachable!("closure expression has function type")
            };
            code.push(Instruction::MakeClosure {
                function: function.clone(),
                captures: captures.len(),
                parameters: parameters.clone(),
                result: result.clone(),
            });
        }
        IrExprKind::CallValue { callee, arguments } => {
            compile_expr_with_spans(callee, code, instruction_spans);
            for argument in arguments {
                compile_expr_with_spans(argument, code, instruction_spans);
            }
            code.push(Instruction::CallValue {
                arguments: arguments.len(),
            });
        }
        IrExprKind::Call {
            function,
            arguments,
        } => {
            for argument in arguments {
                compile_expr_with_spans(argument, code, instruction_spans);
            }
            code.push(Instruction::Call {
                function: function.clone(),
                arguments: arguments.len(),
            });
        }
    }
    instruction_spans.resize(code.len(), expression.span);
}
fn map_binary(op: IrBinaryOp) -> BinaryOp {
    match op {
        IrBinaryOp::Add => BinaryOp::Add,
        IrBinaryOp::Sub => BinaryOp::Sub,
        IrBinaryOp::Mul => BinaryOp::Mul,
        IrBinaryOp::Div => BinaryOp::Div,
        IrBinaryOp::IntDiv => BinaryOp::IntDiv,
        IrBinaryOp::Rem => BinaryOp::Rem,
        IrBinaryOp::Eq => BinaryOp::Eq,
        IrBinaryOp::Ne => BinaryOp::Ne,
        IrBinaryOp::Lt => BinaryOp::Lt,
        IrBinaryOp::Le => BinaryOp::Le,
        IrBinaryOp::Gt => BinaryOp::Gt,
        IrBinaryOp::Ge => BinaryOp::Ge,
        IrBinaryOp::And => BinaryOp::And,
        IrBinaryOp::Or => BinaryOp::Or,
    }
}

pub struct Vm {
    program: BytecodeProgram,
    call_limit: usize,
    local_slot_limit: usize,
    stack_value_limit: usize,
    instruction_limit: usize,
    collection_element_limit: usize,
    allocation_byte_limit: usize,
}
fn value_kind(value: &Value) -> &'static str {
    match value {
        Value::Unit => "Unit",
        Value::Int(_) => "Int",
        Value::Float(_) => "Float",
        Value::Bool(_) => "Bool",
        Value::Str(_) => "Str",
        Value::Optional(_) => "Optional",
        Value::Error(_) => "Error",
        Value::Fallible(_) => "Fallible",
        Value::Enum { .. } => "Enum",
        Value::Record { .. } => "Record",
        Value::List(_) => "List",
        Value::Map(_) => "Map",
        Value::Set(_) => "Set",
        Value::Tuple(_) => "Tuple",
        Value::Shared(_) => "Shared",
        Value::Weak(_) => "Weak",
        Value::Closure(_) => "Closure",
    }
}
#[allow(clippy::too_many_lines)] // Keep the built-in ABI dispatch and its argument validation together.
fn execute_builtin(abi: &str, symbol: &str, arguments: &[Value]) -> Result<Value, VmError> {
    let namespace = abi.strip_prefix("AstraBuiltin.").unwrap_or("");
    let arity_error = || {
        VmError::new(format!(
            "standard-library function '{namespace}.{symbol}' received an incorrect number of arguments"
        ))
    };
    let string_argument = |index: usize| -> Result<&str, VmError> {
        match arguments.get(index) {
            Some(Value::Str(value)) => Ok(value),
            Some(other) => Err(VmError::new(format!(
                "standard-library function '{namespace}.{symbol}' expected a string at argument {}, found {}",
                index + 1,
                value_kind(other)
            ))),
            None => Err(arity_error()),
        }
    };
    let int_argument = |index: usize| -> Result<i64, VmError> {
        match arguments.get(index) {
            Some(Value::Int(value)) => Ok(*value),
            Some(other) => Err(VmError::new(format!(
                "standard-library function '{namespace}.{symbol}' expected an integer at argument {}, found {}",
                index + 1,
                value_kind(other)
            ))),
            None => Err(arity_error()),
        }
    };

    match (namespace, symbol) {
        ("prelude", "print" | "println") => {
            if arguments.len() != 1 {
                return Err(arity_error());
            }
            let value = string_argument(0)?;
            let mut stdout = std::io::stdout().lock();
            stdout.write_all(value.as_bytes()).map_err(|error| {
                VmError::new(format!("could not write standard output: {error}"))
            })?;
            if symbol == "println" {
                stdout.write_all(b"\n").map_err(|error| {
                    VmError::new(format!("could not write standard output: {error}"))
                })?;
            }
            stdout.flush().map_err(|error| {
                VmError::new(format!("could not flush standard output: {error}"))
            })?;
            Ok(Value::Unit)
        }
        ("text", "trim") => {
            if arguments.len() != 1 {
                return Err(arity_error());
            }
            Ok(Value::Str(string_argument(0)?.trim().to_owned()))
        }
        ("text", "split") => {
            if arguments.len() != 2 {
                return Err(arity_error());
            }
            let source = string_argument(0)?;
            let separator = string_argument(1)?;
            if separator.is_empty() {
                return Err(VmError::new(
                    "text.split separator must not be empty".to_owned(),
                ));
            }
            Ok(Value::list(
                source
                    .split(separator)
                    .map(|part| Value::Str(part.to_owned()))
                    .collect(),
            ))
        }
        ("text", "join") => {
            if arguments.len() != 2 {
                return Err(arity_error());
            }
            let Value::List(values) = &arguments[0] else {
                return Err(VmError::new(
                    "text.join expected a list of strings".to_owned(),
                ));
            };
            let separator = string_argument(1)?;
            let parts = values
                .iter()
                .enumerate()
                .map(|(index, value)| match value {
                    Value::Str(text) => Ok(text.as_str()),
                    other => Err(VmError::new(format!(
                        "text.join expected a string at list index {index}, found {}",
                        value_kind(other)
                    ))),
                })
                .collect::<Result<Vec<_>, _>>()?;
            Ok(Value::Str(parts.join(separator)))
        }
        ("text", "len") => {
            if arguments.len() != 1 {
                return Err(arity_error());
            }
            let length = i64::try_from(string_argument(0)?.chars().count())
                .map_err(|_| VmError::new("text.len result exceeds Int range".to_owned()))?;
            Ok(Value::Int(length))
        }
        ("text", "includes") => {
            if arguments.len() != 2 {
                return Err(arity_error());
            }
            Ok(Value::Bool(
                string_argument(0)?.contains(string_argument(1)?),
            ))
        }
        ("text", "to_int") => {
            if arguments.len() != 1 {
                return Err(arity_error());
            }
            let source = string_argument(0)?;
            let value = source.parse::<i64>().map_err(|_| {
                VmError::new(format!("text.to_int could not parse '{source}' as Int"))
            })?;
            Ok(Value::Int(value))
        }
        ("text", "from_int") => {
            if arguments.len() != 1 {
                return Err(arity_error());
            }
            Ok(Value::Str(int_argument(0)?.to_string()))
        }
        ("csv", "parse") => {
            if arguments.len() != 1 {
                return Err(arity_error());
            }
            let rows = parse_csv(string_argument(0)?).map_err(VmError::new)?;
            Ok(Value::list(
                rows.into_iter()
                    .map(|row| Value::list(row.into_iter().map(Value::Str).collect()))
                    .collect(),
            ))
        }
        ("csv", "stringify") => {
            if arguments.len() != 1 {
                return Err(arity_error());
            }
            let Value::List(rows) = &arguments[0] else {
                return Err(VmError::new(
                    "csv.stringify expected a list of rows".to_owned(),
                ));
            };
            let mut output = String::new();
            for (row_index, row) in rows.iter().enumerate() {
                let Value::List(fields) = row else {
                    return Err(VmError::new(format!(
                        "csv.stringify expected a list at row {row_index}"
                    )));
                };
                if row_index > 0 {
                    output.push('\n');
                }
                for (field_index, field) in fields.iter().enumerate() {
                    let Value::Str(field) = field else {
                        return Err(VmError::new(format!(
                            "csv.stringify expected a string at row {row_index}, column {field_index}"
                        )));
                    };
                    if field_index > 0 {
                        output.push(',');
                    }
                    if field.contains([',', '"', '\r', '\n']) {
                        output.push('"');
                        output.push_str(&field.replace('"', "\"\""));
                        output.push('"');
                    } else {
                        output.push_str(field);
                    }
                }
            }
            Ok(Value::Str(output))
        }
        ("json", "parse" | "stringify") => {
            if arguments.len() != 1 {
                return Err(arity_error());
            }
            let source = string_argument(0)?;
            let value: serde_json::Value = serde_json::from_str(source).map_err(|error| {
                VmError::new(format!("json.{symbol} could not parse JSON: {error}"))
            })?;
            let canonical = serde_json::to_string(&value).map_err(|error| {
                VmError::new(format!("json.{symbol} could not serialize JSON: {error}"))
            })?;
            Ok(Value::Str(canonical))
        }
        ("json", "is_valid") => {
            if arguments.len() != 1 {
                return Err(arity_error());
            }
            Ok(Value::Bool(
                serde_json::from_str::<serde_json::Value>(string_argument(0)?).is_ok(),
            ))
        }
        ("math", "abs") => {
            if arguments.len() != 1 {
                return Err(arity_error());
            }
            Ok(Value::Int(int_argument(0)?.checked_abs().ok_or_else(
                || VmError::new("math.abs overflowed Int".to_owned()),
            )?))
        }
        ("math", "min" | "max") => {
            if arguments.len() != 2 {
                return Err(arity_error());
            }
            let left = int_argument(0)?;
            let right = int_argument(1)?;
            Ok(Value::Int(if symbol == "min" {
                left.min(right)
            } else {
                left.max(right)
            }))
        }
        ("math", "clamp") => {
            if arguments.len() != 3 {
                return Err(arity_error());
            }
            let value = int_argument(0)?;
            let minimum = int_argument(1)?;
            let maximum = int_argument(2)?;
            if minimum > maximum {
                return Err(VmError::new(
                    "math.clamp minimum must not exceed maximum".to_owned(),
                ));
            }
            Ok(Value::Int(value.clamp(minimum, maximum)))
        }
        _ => Err(VmError::new(format!(
            "unknown standard-library function '{namespace}.{symbol}'"
        ))),
    }
}

fn parse_csv(source: &str) -> Result<Vec<Vec<String>>, String> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut characters = source.chars().peekable();
    let mut in_quotes = false;
    let mut after_quote = false;
    let mut record_started = false;

    while let Some(character) = characters.next() {
        if in_quotes {
            if character == '"' {
                if characters.peek() == Some(&'"') {
                    characters.next();
                    field.push('"');
                } else {
                    in_quotes = false;
                    after_quote = true;
                }
            } else {
                field.push(character);
            }
            continue;
        }

        if after_quote {
            match character {
                ',' => {
                    row.push(std::mem::take(&mut field));
                    after_quote = false;
                    record_started = true;
                }
                '\n' => {
                    row.push(std::mem::take(&mut field));
                    rows.push(std::mem::take(&mut row));
                    after_quote = false;
                    record_started = false;
                }
                '\r' => {
                    if characters.peek() == Some(&'\n') {
                        characters.next();
                    }
                    row.push(std::mem::take(&mut field));
                    rows.push(std::mem::take(&mut row));
                    after_quote = false;
                    record_started = false;
                }
                _ => {
                    return Err(
                        "CSV contains an unexpected character after a closing quote".to_owned()
                    );
                }
            }
            continue;
        }

        match character {
            '"' if field.is_empty() => {
                in_quotes = true;
                record_started = true;
            }
            '"' => return Err("CSV contains a quote inside an unquoted field".to_owned()),
            ',' => {
                row.push(std::mem::take(&mut field));
                record_started = true;
            }
            '\n' => {
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
                record_started = false;
            }
            '\r' => {
                if characters.peek() == Some(&'\n') {
                    characters.next();
                }
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
                record_started = false;
            }
            other => {
                field.push(other);
                record_started = true;
            }
        }
    }

    if in_quotes {
        return Err("CSV contains an unterminated quoted field".to_owned());
    }
    if record_started || after_quote || !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    Ok(rows)
}
fn execute_external(
    external: &astra_ir::ExternalFunction,
    arguments: Vec<Value>,
) -> Result<Value, VmError> {
    if external.abi.starts_with("AstraBuiltin.") {
        return execute_builtin(&external.abi, &external.symbol, &arguments);
    }
    if external.abi != "C" {
        return Err(VmError::new(format!(
            "foreign function '{}' uses unsupported ABI '{}'; only the C ABI is supported",
            external.symbol, external.abi
        )));
    }
    let library = external.library.as_deref().ok_or_else(|| {
        VmError::new(format!(
            "foreign function '{}' has no explicit library path; declare it with `extern \"C\" link \"absolute-path\"`",
            external.symbol
        ))
    })?;
    if arguments.len() != external.parameters.len() {
        return Err(VmError::new(format!(
            "foreign function '{}' received {} arguments but expects {}",
            external.symbol,
            arguments.len(),
            external.parameters.len()
        )));
    }
    let parameter_types = external
        .parameters
        .iter()
        .map(|ty| match ty {
            astra_ir::IrType::Int => Ok(AbiType::Int),
            astra_ir::IrType::Float => Ok(AbiType::Float),
            astra_ir::IrType::Bool => Ok(AbiType::Bool),
            other => Err(VmError::new(format!(
                "foreign function '{}' has unsupported parameter type {other:?}",
                external.symbol
            ))),
        })
        .collect::<Result<Vec<_>, _>>()?;
    let ffi_arguments = arguments
        .into_iter()
        .zip(&parameter_types)
        .map(|(value, expected)| match (expected, value) {
            (AbiType::Int, Value::Int(value)) => Ok(AbiValue::Int(value)),
            (AbiType::Float, Value::Float(value)) => Ok(AbiValue::Float(value)),
            (AbiType::Bool, Value::Bool(value)) => Ok(AbiValue::Bool(value)),
            (_, _) => Err(VmError::new(format!(
                "foreign function '{}' received an argument with an invalid runtime type",
                external.symbol
            ))),
        })
        .collect::<Result<Vec<_>, _>>()?;
    let result_type = match external.result {
        astra_ir::IrType::Int => AbiType::Int,
        astra_ir::IrType::Float => AbiType::Float,
        astra_ir::IrType::Bool => AbiType::Bool,
        astra_ir::IrType::Unit => AbiType::Unit,
        ref other => {
            return Err(VmError::new(format!(
                "foreign function '{}' has unsupported result type {other:?}",
                external.symbol
            )));
        }
    };
    #[cfg(feature = "native-ffi")]
    {
        let result = astra_ffi::call(
            std::path::Path::new(library),
            &external.symbol,
            &parameter_types,
            result_type,
            &ffi_arguments,
        )
        .map_err(VmError::new)?;
        match result {
            AbiValue::Int(value) => Ok(Value::Int(value)),
            AbiValue::Float(value) => Ok(Value::Float(value)),
            AbiValue::Bool(value) => Ok(Value::Bool(value)),
            AbiValue::Unit => Ok(Value::Unit),
        }
    }
    #[cfg(not(feature = "native-ffi"))]
    {
        let _ = (library, parameter_types, result_type, ffi_arguments);
        Err(VmError::new(format!(
            "foreign function '{}' requires Astra to be built with the optional `native-ffi` feature",
            external.symbol
        )))
    }
}
impl Vm {
    fn resolve_function_name<'a>(&'a self, name: &'a str) -> &'a str {
        self.program
            .function_aliases
            .get(name)
            .map_or(name, String::as_str)
    }
    #[must_use]
    pub fn new(program: BytecodeProgram) -> Self {
        Self {
            program,
            call_limit: 1024,
            local_slot_limit: 65_536,
            stack_value_limit: 65_536,
            instruction_limit: 1_000_000,
            collection_element_limit: 1_000_000,
            allocation_byte_limit: 64 * 1024 * 1024,
        }
    }
    #[must_use]
    pub fn with_call_limit(mut self, limit: usize) -> Self {
        self.call_limit = limit;
        self
    }
    #[must_use]
    pub fn with_local_slot_limit(mut self, limit: usize) -> Self {
        self.local_slot_limit = limit;
        self
    }
    #[must_use]
    pub fn with_stack_value_limit(mut self, limit: usize) -> Self {
        self.stack_value_limit = limit;
        self
    }
    #[must_use]
    pub fn with_instruction_limit(mut self, limit: usize) -> Self {
        self.instruction_limit = limit;
        self
    }
    #[must_use]
    pub fn with_collection_element_limit(mut self, limit: usize) -> Self {
        self.collection_element_limit = limit;
        self
    }
    /// Set the cumulative per-run estimated allocation budget in bytes.
    #[must_use]
    pub fn with_allocation_byte_limit(mut self, limit: usize) -> Self {
        self.allocation_byte_limit = limit;
        self
    }
    /// Execute a named function with runtime argument validation.
    ///
    /// # Errors
    /// Returns an error for invalid function names, arguments, bytecode, or resource limits.
    pub fn run(&self, function: &str, arguments: Vec<Value>) -> Result<Value, VmError> {
        self.run_with_stats(function, arguments)
            .map(|(value, _)| value)
    }

    /// Execute a function and report deterministic per-run resource accounting.
    ///
    /// Collection accounting includes admitted elements and live VM-owned containers.
    /// `allocation_bytes` is a cumulative estimate for string and collection buffers, not
    /// allocator-exact or live-heap accounting. A fresh tracker and budgets are created per run.
    ///
    /// # Errors
    /// Returns an error for invalid functions, arguments, bytecode, or exhausted limits.
    pub fn run_with_stats(
        &self,
        function: &str,
        arguments: Vec<Value>,
    ) -> Result<(Value, VmRunStats), VmError> {
        let (result, stats, _) = self.run_tracked(function, arguments);
        result.map(|value| (value, stats))
    }

    /// Execute a function, discard its result, and verify that VM-owned collection
    /// containers have all been released. This is useful for runtime leak tests.
    ///
    /// # Errors
    /// Returns the program's runtime error, or a leak error if tracked containers remain.
    pub fn run_and_drop_with_stats(
        &self,
        function: &str,
        arguments: Vec<Value>,
    ) -> Result<VmRunStats, VmError> {
        let (result, mut stats, tracker) = self.run_tracked(function, arguments);
        match result {
            Ok(value) => drop(value),
            Err(error) => {
                let live = tracker.load(Ordering::Relaxed);
                if live != 0 {
                    let mut wrapped = VmError::new(format!(
                        "VM leaked {live} collection handles after runtime failure: {error}"
                    ));
                    wrapped.1 = error.1;
                    wrapped.2 = error.2;
                    return Err(wrapped);
                }
                return Err(error);
            }
        }
        let live = tracker.load(Ordering::Relaxed);
        stats.live_collection_allocations = usize::try_from(live).unwrap_or(usize::MAX);
        if live != 0 {
            return Err(VmError::new(format!(
                "VM leaked {live} collection handles after result drop"
            )));
        }
        Ok(stats)
    }

    fn run_tracked(
        &self,
        function: &str,
        arguments: Vec<Value>,
    ) -> (Result<Value, VmError>, VmRunStats, Arc<AtomicIsize>) {
        let tracker = Arc::new(AtomicIsize::new(0));
        let mut remaining_instructions = self.instruction_limit;
        let mut remaining_collection_elements = self.collection_element_limit;
        let mut remaining_allocation_bytes = self.allocation_byte_limit;
        let result = self.execute(
            function,
            arguments,
            0,
            0,
            &mut remaining_instructions,
            &mut remaining_collection_elements,
            &mut remaining_allocation_bytes,
            &tracker,
            None,
            None,
        );
        let live = tracker.load(Ordering::Relaxed);
        let stats = VmRunStats {
            instructions_executed: self.instruction_limit - remaining_instructions,
            collection_elements_allocated: self.collection_element_limit
                - remaining_collection_elements,
            live_collection_allocations: usize::try_from(live).unwrap_or(usize::MAX),
            allocation_bytes: self.allocation_byte_limit - remaining_allocation_bytes,
        };
        (result, stats, tracker)
    }
    // Keep the instruction loop in one place so shared resource limits cover every opcode.
    // The shared counters and tracker are explicit so recursive calls share one execution budget.
    #[allow(clippy::too_many_lines, clippy::too_many_arguments)]
    fn execute(
        &self,
        name: &str,
        arguments: Vec<Value>,
        depth: usize,
        active_local_slots: usize,
        remaining_instructions: &mut usize,
        remaining_collection_elements: &mut usize,
        remaining_allocation_bytes: &mut usize,
        tracker: &Arc<AtomicIsize>,
        function_override: Option<&BytecodeFunction>,
        locals_override: Option<Vec<Value>>,
    ) -> Result<Value, VmError> {
        if function_override.is_none() && depth >= self.call_limit {
            return Err(VmError::new("maximum VM call depth exceeded".into()));
        }
        if function_override.is_none() {
            if let Some(external) = self.program.external_functions.get(name) {
                return execute_external(external, arguments);
            }
        }
        let mut current_span = None;
        let mut scopes: Vec<Vec<DeferredCode>> = vec![Vec::new()];
        let mut locals = Vec::new();
        let result = catch_unwind(AssertUnwindSafe(|| {
            if depth >= self.call_limit {
                return Err(VmError::new("maximum VM call depth exceeded".into()));
            }
            let function = if let Some(function) = function_override {
                function
            } else {
                self.program
                    .functions
                    .get(self.resolve_function_name(name))
                    .ok_or_else(|| VmError::new(format!("unknown function '{name}'")))?
            };
            validate_arguments(
                name,
                function,
                &arguments,
                &self.program.enums,
                &self.program.records,
            )?;
            let requested_slots = active_local_slots.saturating_add(function.local_count);
            if requested_slots > self.local_slot_limit {
                return Err(VmError::new(
                    "VM local-slot allocation limit exceeded".into(),
                ));
            }
            locals = locals_override.unwrap_or_else(|| vec![Value::Unit; function.local_count]);
            if locals.len() < function.local_count {
                return Err(VmError::new(
                    "deferred local frame is smaller than its bytecode frame".into(),
                ));
            }
            if function_override.is_none() {
                for (slot, value) in arguments.into_iter().enumerate() {
                    locals[slot] = value;
                }
            }
            let mut stack = Vec::new();
            // Deferred bytecode is stored per lexical scope and consumed at scope exit.
            let mut ip = 0;
            while let Some(instruction) = function.code.get(ip) {
                current_span = function.instruction_spans.get(ip).copied();
                *remaining_instructions =
                    remaining_instructions.checked_sub(1).ok_or_else(|| {
                        VmError::new("VM instruction execution limit exceeded".into())
                    })?;
                ip += 1;
                match instruction {
                    Instruction::Push(value) => {
                        if let Value::Str(text) = value {
                            consume_allocation_bytes(remaining_allocation_bytes, text.len())?;
                        }
                        stack.push(value.clone());
                    }
                    Instruction::BuildString(count) => {
                        if *count > stack.len() {
                            return Err(VmError::new(
                                "invalid string interpolation stack state".into(),
                            ));
                        }
                        let values = stack.split_off(stack.len() - count);
                        let mut output = String::new();
                        for value in values {
                            match value {
                                Value::Str(text) => output.push_str(&text),
                                Value::Int(number) => output.push_str(&number.to_string()),
                                Value::Float(number) => output.push_str(&number.to_string()),
                                Value::Bool(boolean) => {
                                    output.push_str(if boolean { "true" } else { "false" });
                                }
                                _ => {
                                    return Err(VmError::new(
                                        "unsupported value reached string interpolation".into(),
                                    ));
                                }
                            }
                        }
                        consume_allocation_bytes(remaining_allocation_bytes, output.len())?;
                        stack.push(Value::Str(output));
                    }
                    Instruction::MakeSome => {
                        let value = pop(&mut stack)?;
                        stack.push(Value::Optional(Some(Box::new(value))));
                    }
                    Instruction::MakeFallibleOk => {
                        let value = pop(&mut stack)?;
                        stack.push(Value::Fallible(Ok(Box::new(value))));
                    }
                    Instruction::MakeFallibleErr => {
                        let error = match pop(&mut stack)? {
                            Value::Str(message) => ErrorValue::new(message),
                            Value::Error(error) => error,
                            _ => {
                                return Err(VmError::new(
                                    "fail expects a Str or Error value".into(),
                                ));
                            }
                        };
                        stack.push(Value::Fallible(Err(error)));
                    }
                    Instruction::PropagateFallible => match pop(&mut stack)? {
                        Value::Fallible(Ok(value)) => stack.push(*value),
                        Value::Fallible(Err(error)) => {
                            let pending = std::mem::take(&mut scopes);
                            self.run_deferred_scopes(
                                name,
                                function,
                                pending,
                                &locals,
                                depth,
                                requested_slots,
                                remaining_instructions,
                                remaining_collection_elements,
                                remaining_allocation_bytes,
                                tracker,
                                current_span,
                            )?;
                            return Ok(Value::Fallible(Err(error)));
                        }
                        _ => return Err(VmError::new("? applied to a non-fallible value".into())),
                    },
                    Instruction::PropagateOptional => match pop(&mut stack)? {
                        Value::Optional(Some(value)) => stack.push(*value),
                        Value::Optional(None) => {
                            let pending = std::mem::take(&mut scopes);
                            self.run_deferred_scopes(
                                name,
                                function,
                                pending,
                                &locals,
                                depth,
                                requested_slots,
                                remaining_instructions,
                                remaining_collection_elements,
                                remaining_allocation_bytes,
                                tracker,
                                current_span,
                            )?;
                            return Ok(Value::Optional(None));
                        }
                        _ => return Err(VmError::new("? applied to a non-optional value".into())),
                    },
                    Instruction::FallibleIsOk => {
                        let is_ok = matches!(pop(&mut stack)?, Value::Fallible(Ok(_)));
                        stack.push(Value::Bool(is_ok));
                    }
                    Instruction::FalliblePayload => {
                        let Value::Fallible(Ok(value)) = pop(&mut stack)? else {
                            return Err(VmError::new(
                                "fallible payload requested from an error".into(),
                            ));
                        };
                        stack.push(*value);
                    }
                    Instruction::FallibleError => {
                        let Value::Fallible(Err(error)) = pop(&mut stack)? else {
                            return Err(VmError::new(
                                "fallible error requested from a success".into(),
                            ));
                        };
                        stack.push(Value::Error(error));
                    }
                    Instruction::OptionalIsSome => {
                        let value = pop(&mut stack)?;
                        let Value::Optional(inner) = value else {
                            return Err(VmError::new("optional test on non-optional value".into()));
                        };
                        stack.push(Value::Bool(inner.is_some()));
                    }
                    Instruction::OptionalPayload => {
                        let value = pop(&mut stack)?;
                        let Value::Optional(Some(inner)) = value else {
                            return Err(VmError::new(
                                "optional payload extraction from None".into(),
                            ));
                        };
                        stack.push(*inner);
                    }
                    Instruction::Load(slot) => stack.push(
                        locals
                            .get(*slot)
                            .cloned()
                            .ok_or_else(|| VmError::new("invalid local slot".into()))?,
                    ),
                    Instruction::Store(slot) => {
                        let value = pop(&mut stack)?;
                        *locals
                            .get_mut(*slot)
                            .ok_or_else(|| VmError::new("invalid local slot".into()))? = value;
                    }
                    Instruction::SetIndex(slot) => {
                        let value = pop(&mut stack)?;
                        let index = usize::try_from(as_int(&pop(&mut stack)?)?)
                            .map_err(|_| VmError::new("list index out of bounds".into()))?;
                        let local = locals
                            .get_mut(*slot)
                            .ok_or_else(|| VmError::new("invalid local slot".into()))?;
                        let Value::List(values) = local else {
                            return Err(VmError::new(
                                "indexed assignment on non-list value".into(),
                            ));
                        };
                        let target = values
                            .get_mut(index)
                            .ok_or_else(|| VmError::new("list index out of bounds".into()))?;
                        *target = value;
                    }
                    Instruction::SetMapIndex(slot) => {
                        let value = pop(&mut stack)?;
                        let key = map_key(pop(&mut stack)?)?;
                        let local = locals
                            .get_mut(*slot)
                            .ok_or_else(|| VmError::new("invalid local slot".into()))?;
                        let Value::Map(entries) = local else {
                            return Err(VmError::new("indexed assignment on non-map value".into()));
                        };
                        if !entries.contains_key(&key) {
                            consume_collection_elements(remaining_collection_elements, 1)?;
                            let key_bytes = match &key {
                                MapKey::Str(text) => text.len(),
                                _ => 0,
                            };
                            let bytes = std::mem::size_of::<(MapKey, Value)>() + 32 + key_bytes;
                            consume_allocation_bytes(remaining_allocation_bytes, bytes)?;
                        }
                        entries.insert(key, value);
                    }
                    Instruction::SetInsert(slot) => {
                        let value = map_key(pop(&mut stack)?)?;
                        let local = locals
                            .get_mut(*slot)
                            .ok_or_else(|| VmError::new("invalid local slot".into()))?;
                        let Value::Set(values) = local else {
                            return Err(VmError::new("set insertion on non-set value".into()));
                        };
                        if !values.contains(&value) {
                            consume_collection_elements(remaining_collection_elements, 1)?;
                            let bytes = std::mem::size_of::<MapKey>()
                                + 32
                                + match &value {
                                    MapKey::Str(text) => text.len(),
                                    _ => 0,
                                };
                            consume_allocation_bytes(remaining_allocation_bytes, bytes)?;
                            values.insert(value);
                        }
                        stack.push(Value::Unit);
                    }
                    Instruction::SetRemove(slot) => {
                        let value = map_key(pop(&mut stack)?)?;
                        let local = locals
                            .get_mut(*slot)
                            .ok_or_else(|| VmError::new("invalid local slot".into()))?;
                        let Value::Set(values) = local else {
                            return Err(VmError::new("set removal on non-set value".into()));
                        };
                        stack.push(Value::Bool(values.remove(&value)));
                    }
                    Instruction::SetRecordField {
                        slot,
                        record_name,
                        index,
                    } => {
                        let replacement = pop(&mut stack)?;
                        let local = locals
                            .get_mut(*slot)
                            .ok_or_else(|| VmError::new("invalid local slot".into()))?;
                        if !matches!(local, Value::Record { record_name: actual, .. } if actual == record_name)
                        {
                            return Err(VmError::new(
                                "record field assignment used the wrong nominal record type".into(),
                            ));
                        }
                        validate_value_with_records(
                            local,
                            &astra_ir::IrType::Record(record_name.clone()),
                            &self.program.enums,
                            &self.program.records,
                        )?;
                        let field_type = self
                            .program
                            .records
                            .get(record_name)
                            .and_then(|info| info.fields.get(*index))
                            .map(|field| field.ty.clone())
                            .ok_or_else(|| {
                                VmError::new("record field assignment index out of bounds".into())
                            })?;
                        validate_value_with_records(
                            &replacement,
                            &field_type,
                            &self.program.enums,
                            &self.program.records,
                        )?;
                        let Value::Record { fields, .. } = local else {
                            unreachable!("record identity checked above");
                        };
                        *fields.get_mut(*index).ok_or_else(|| {
                            VmError::new("record field assignment index out of bounds".into())
                        })? = replacement;
                    }
                    Instruction::Neg => {
                        let value = pop(&mut stack)?;
                        stack.push(match value {
                            Value::Int(v) => Value::Int(
                                v.checked_neg()
                                    .ok_or_else(|| VmError::new("integer overflow".into()))?,
                            ),
                            Value::Float(v) => Value::Float(-v),
                            _ => {
                                return Err(VmError::new(
                                    "unary minus on non-numeric value".into(),
                                ));
                            }
                        });
                    }
                    Instruction::Not => {
                        let value = pop(&mut stack)?;
                        stack.push(Value::Bool(!as_bool(&value)?));
                    }
                    Instruction::Binary(op) => {
                        let right = pop(&mut stack)?;
                        let left = pop(&mut stack)?;
                        stack.push(apply(*op, left, right)?);
                    }
                    Instruction::MakeClosure {
                        function,
                        captures,
                        parameters,
                        result,
                    } => {
                        if stack.len() < *captures {
                            return Err(VmError::new(
                                "bytecode stack underflow creating closure".into(),
                            ));
                        }
                        let start = stack.len() - captures;
                        let values = stack.drain(start..).collect::<Vec<_>>();
                        let closure = ClosureValue {
                            function: function.clone(),
                            captures: values,
                            parameters: parameters.clone(),
                            result: result.clone(),
                        };
                        validate_closure_target(&self.program, &closure)?;
                        stack.push(Value::Closure(closure));
                    }
                    Instruction::CallValue { arguments } => {
                        if stack.len() < arguments.saturating_add(1) {
                            return Err(VmError::new(
                                "bytecode stack underflow calling function value".into(),
                            ));
                        }
                        let start = stack.len() - arguments;
                        let mut args = stack.drain(start..).collect::<Vec<_>>();
                        let callee = pop(&mut stack)?;
                        let Value::Closure(closure) = callee else {
                            return Err(VmError::new(
                                "attempted to call a non-closure value".into(),
                            ));
                        };
                        if args.len() != closure.parameters.len() {
                            return Err(VmError::new("wrong number of closure arguments".into()));
                        }
                        validate_closure_target(&self.program, &closure)?;
                        let mut combined = closure.captures;
                        combined.append(&mut args);
                        let result = self.execute(
                            &closure.function,
                            combined,
                            depth + 1,
                            requested_slots,
                            remaining_instructions,
                            remaining_collection_elements,
                            remaining_allocation_bytes,
                            tracker,
                            None,
                            None,
                        )?;
                        stack.push(result);
                    }
                    Instruction::Call {
                        function,
                        arguments,
                    } => {
                        if stack.len() < *arguments {
                            return Err(VmError::new("bytecode stack underflow in call".into()));
                        }
                        let start = stack.len() - arguments;
                        let args = stack.drain(start..).collect();
                        let result = self.execute(
                            function,
                            args,
                            depth + 1,
                            requested_slots,
                            remaining_instructions,
                            remaining_collection_elements,
                            remaining_allocation_bytes,
                            tracker,
                            None,
                            None,
                        )?;
                        stack.push(result);
                    }
                    Instruction::JumpIfFalse(target) => {
                        if !as_bool(&pop(&mut stack)?)? {
                            ip = *target;
                        }
                    }
                    Instruction::Jump(target) => {
                        ip = *target;
                    }
                    Instruction::Pop => {
                        let _ = pop(&mut stack)?;
                    }
                    Instruction::MakeList(count) => {
                        if stack.len() < *count {
                            return Err(VmError::new(
                                "bytecode stack underflow building list".into(),
                            ));
                        }
                        consume_collection_elements(remaining_collection_elements, *count)?;
                        let bytes = count
                            .checked_mul(std::mem::size_of::<Value>())
                            .ok_or_else(|| VmError::new("VM allocation size overflow".into()))?;
                        consume_allocation_bytes(remaining_allocation_bytes, bytes)?;
                        let start = stack.len() - count;
                        let values = stack.drain(start..).collect();
                        stack.push(Value::List(Tracked::with_tracker(values, tracker)));
                    }
                    Instruction::MakeMap(count) => {
                        let required = count
                            .checked_mul(2)
                            .ok_or_else(|| VmError::new("map construction size overflow".into()))?;
                        if stack.len() < required {
                            return Err(VmError::new(
                                "bytecode stack underflow building map".into(),
                            ));
                        }
                        consume_collection_elements(remaining_collection_elements, *count)?;
                        let bytes = count
                            .checked_mul(std::mem::size_of::<(MapKey, Value)>() + 32)
                            .ok_or_else(|| VmError::new("VM allocation size overflow".into()))?;
                        consume_allocation_bytes(remaining_allocation_bytes, bytes)?;
                        let start = stack.len() - required;
                        let entries = stack.drain(start..).collect::<Vec<_>>();
                        let mut map = BTreeMap::new();
                        for pair in entries.chunks_exact(2) {
                            let key = map_key(pair[0].clone())?;
                            map.insert(key, pair[1].clone());
                        }
                        stack.push(Value::Map(Tracked::with_tracker(map, tracker)));
                    }
                    Instruction::MapIndex => {
                        let key = map_key(pop(&mut stack)?)?;
                        let map = pop(&mut stack)?;
                        let Value::Map(entries) = map else {
                            return Err(VmError::new("map indexing on non-map value".into()));
                        };
                        stack.push(
                            entries
                                .get(&key)
                                .cloned()
                                .ok_or_else(|| VmError::new("map key not found".into()))?,
                        );
                    }
                    Instruction::MakeSet(count) => {
                        if stack.len() < *count {
                            return Err(VmError::new(
                                "bytecode stack underflow building set".into(),
                            ));
                        }
                        let start = stack.len() - count;
                        let items = stack.drain(start..).collect::<Vec<_>>();
                        let mut values = BTreeSet::new();
                        for item in items {
                            values.insert(map_key(item)?);
                        }
                        consume_collection_elements(remaining_collection_elements, values.len())?;
                        let bytes = values
                            .iter()
                            .try_fold(0usize, |total, value| {
                                let item_bytes = std::mem::size_of::<MapKey>()
                                    + 32
                                    + match value {
                                        MapKey::Str(text) => text.len(),
                                        _ => 0,
                                    };
                                total.checked_add(item_bytes)
                            })
                            .ok_or_else(|| VmError::new("VM allocation size overflow".into()))?;
                        consume_allocation_bytes(remaining_allocation_bytes, bytes)?;
                        stack.push(Value::Set(Tracked::with_tracker(values, tracker)));
                    }
                    Instruction::SetFromList => {
                        let list = pop(&mut stack)?;
                        let Value::List(items) = list else {
                            return Err(VmError::new("Set.from requires a list value".into()));
                        };
                        let mut values = BTreeSet::new();
                        for item in items.iter().cloned() {
                            values.insert(map_key(item)?);
                        }
                        consume_collection_elements(remaining_collection_elements, values.len())?;
                        let bytes = values
                            .iter()
                            .try_fold(0usize, |total, value| {
                                let item_bytes = std::mem::size_of::<MapKey>()
                                    + 32
                                    + match value {
                                        MapKey::Str(text) => text.len(),
                                        _ => 0,
                                    };
                                total.checked_add(item_bytes)
                            })
                            .ok_or_else(|| VmError::new("VM allocation size overflow".into()))?;
                        consume_allocation_bytes(remaining_allocation_bytes, bytes)?;
                        stack.push(Value::Set(Tracked::with_tracker(values, tracker)));
                    }
                    Instruction::SharedGet => {
                        let value = pop(&mut stack)?;
                        let Value::Shared(handle) = value else {
                            return Err(VmError::new(
                                "Shared.get receiver is not a Shared value".to_string(),
                            ));
                        };
                        stack.push(
                            handle
                                .get()
                                .map_err(|error| VmError::new(error.to_string()))?,
                        );
                    }
                    Instruction::SharedSet => {
                        let value = pop(&mut stack)?;
                        let shared = pop(&mut stack)?;
                        let Value::Shared(handle) = shared else {
                            return Err(VmError::new(
                                "Shared.set receiver is not a Shared value".into(),
                            ));
                        };
                        handle
                            .set(value)
                            .map_err(|error| VmError::new(error.to_string()))?;
                        stack.push(Value::Unit);
                    }
                    Instruction::SharedUpdate => {
                        let callback = pop(&mut stack)?;
                        let Value::Closure(closure) = callback else {
                            return Err(VmError::new(
                                "Shared.update callback is not a closure".into(),
                            ));
                        };
                        let shared = pop(&mut stack)?;
                        let Value::Shared(handle) = shared else {
                            return Err(VmError::new(
                                "Shared.update receiver is not a Shared value".into(),
                            ));
                        };
                        handle
                            .update(|snapshot| {
                                let mut combined = closure.captures.clone();
                                combined.push(snapshot);
                                self.execute(
                                    &closure.function,
                                    combined,
                                    depth + 1,
                                    requested_slots,
                                    remaining_instructions,
                                    remaining_collection_elements,
                                    remaining_allocation_bytes,
                                    tracker,
                                    None,
                                    None,
                                )
                                .map_err(|_| ShareError::UpdateFailed)
                            })
                            .map_err(|error| VmError::new(error.to_string()))?;
                        stack.push(Value::Unit);
                    }
                    Instruction::SharedDowngrade => {
                        let shared = pop(&mut stack)?;
                        let Value::Shared(handle) = shared else {
                            return Err(VmError::new(
                                "Shared.downgrade receiver is not a Shared value".into(),
                            ));
                        };
                        stack.push(Value::Weak(handle.downgrade()));
                    }
                    Instruction::WeakUpgrade => {
                        let weak = pop(&mut stack)?;
                        let Value::Weak(handle) = weak else {
                            return Err(VmError::new(
                                "Weak.upgrade receiver is not a Weak value".into(),
                            ));
                        };
                        stack.push(Value::Optional(
                            handle.upgrade().map(|value| Box::new(Value::Shared(value))),
                        ));
                    }
                    Instruction::MakeShared => {
                        let value = pop(&mut stack)?;
                        let arena = SharedArena::new(10_000);
                        let handle = arena
                            .share(value)
                            .map_err(|error| VmError::new(error.to_string()))?;
                        stack.push(Value::Shared(handle));
                    }
                    Instruction::SetContains => {
                        let value = map_key(pop(&mut stack)?)?;
                        let set = pop(&mut stack)?;
                        let Value::Set(values) = set else {
                            return Err(VmError::new("set membership on non-set value".into()));
                        };
                        stack.push(Value::Bool(values.contains(&value)));
                    }
                    Instruction::SetValues => {
                        let set = pop(&mut stack)?;
                        let Value::Set(values) = set else {
                            return Err(VmError::new("set iteration on non-set value".into()));
                        };
                        let count = values.len();
                        consume_collection_elements(remaining_collection_elements, count)?;
                        let bytes = count
                            .checked_mul(std::mem::size_of::<Value>())
                            .ok_or_else(|| VmError::new("VM allocation size overflow".into()))?;
                        consume_allocation_bytes(remaining_allocation_bytes, bytes)?;
                        let snapshot = values.iter().cloned().map(map_key_value).collect();
                        stack.push(Value::List(Tracked::with_tracker(snapshot, tracker)));
                    }
                    Instruction::MapEntries => {
                        let map = pop(&mut stack)?;
                        let Value::Map(entries) = map else {
                            return Err(VmError::new("map iteration on non-map value".into()));
                        };
                        let count = entries.len();
                        let budget = count.checked_mul(3).ok_or_else(|| {
                            VmError::new("map iteration collection budget overflow".into())
                        })?;
                        consume_collection_elements(remaining_collection_elements, budget)?;
                        let bytes = count
                            .checked_mul(
                                3 * std::mem::size_of::<Value>()
                                    + 2 * std::mem::size_of::<(Value, Value)>(),
                            )
                            .ok_or_else(|| VmError::new("VM allocation size overflow".into()))?;
                        consume_allocation_bytes(remaining_allocation_bytes, bytes)?;
                        let pairs = entries
                            .iter()
                            .map(|(key, value)| {
                                let key = match key {
                                    MapKey::Int(value) => Value::Int(*value),
                                    MapKey::Bool(value) => Value::Bool(*value),
                                    MapKey::Str(value) => Value::Str(value.clone()),
                                };
                                Value::Tuple(Tracked::with_tracker(
                                    vec![key, value.clone()],
                                    tracker,
                                ))
                            })
                            .collect();
                        stack.push(Value::List(Tracked::with_tracker(pairs, tracker)));
                    }
                    Instruction::MakeEnum {
                        enum_name,
                        variant,
                        payload,
                    } => {
                        if stack.len() < *payload {
                            return Err(VmError::new(
                                "bytecode stack underflow building enum payload".into(),
                            ));
                        }
                        let metadata = self
                            .program
                            .enums
                            .get(enum_name)
                            .and_then(|variants| variants.get(variant))
                            .ok_or_else(|| {
                                VmError::new("unknown enum constructor in bytecode".into())
                            })?;
                        if metadata.payload.len() != *payload {
                            return Err(VmError::new(
                                "enum constructor payload arity does not match metadata".into(),
                            ));
                        }
                        let start = stack.len() - payload;
                        let values = stack.drain(start..).collect::<Vec<_>>();
                        for (value, field) in values.iter().zip(&metadata.payload) {
                            validate_value_with_records(
                                value,
                                &field.ty,
                                &self.program.enums,
                                &self.program.records,
                            )?;
                        }
                        stack.push(Value::Enum {
                            enum_name: enum_name.clone(),
                            variant: variant.clone(),
                            payload: values,
                        });
                    }
                    Instruction::EnumPayload(index) => {
                        let value = pop(&mut stack)?;
                        let Value::Enum { payload, .. } = value else {
                            return Err(VmError::new(
                                "enum payload extraction on non-enum value".into(),
                            ));
                        };
                        stack.push(payload.get(*index).cloned().ok_or_else(|| {
                            VmError::new("enum payload index out of bounds".into())
                        })?);
                    }
                    Instruction::MakeRecord {
                        record_name,
                        fields,
                    } => {
                        if stack.len() < *fields {
                            return Err(VmError::new(
                                "bytecode stack underflow building record".into(),
                            ));
                        }
                        let metadata = self.program.records.get(record_name).ok_or_else(|| {
                            VmError::new("unknown record constructor in bytecode".into())
                        })?;
                        if metadata.fields.len() != *fields {
                            return Err(VmError::new(
                                "record field count does not match metadata".into(),
                            ));
                        }
                        let start = stack.len() - fields;
                        let values = stack.drain(start..).collect::<Vec<_>>();
                        for (value, field) in values.iter().zip(&metadata.fields) {
                            validate_value_with_records(
                                value,
                                &field.ty,
                                &self.program.enums,
                                &self.program.records,
                            )?;
                        }
                        stack.push(Value::Record {
                            record_name: record_name.clone(),
                            fields: values,
                        });
                    }
                    Instruction::RecordField { record_name, index } => {
                        let value = pop(&mut stack)?;
                        if !matches!(
                            &value,
                            Value::Record { record_name: actual, .. } if actual == record_name
                        ) {
                            return Err(VmError::new(
                                "record field access used the wrong nominal record type".into(),
                            ));
                        }
                        validate_value_with_records(
                            &value,
                            &astra_ir::IrType::Record(record_name.clone()),
                            &self.program.enums,
                            &self.program.records,
                        )?;
                        let Value::Record { fields, .. } = value else {
                            unreachable!("record value validated above");
                        };
                        stack.push(fields.get(*index).cloned().ok_or_else(|| {
                            VmError::new("record field index out of bounds".into())
                        })?);
                    }
                    Instruction::EnumIs { enum_name, variant } => {
                        let value = pop(&mut stack)?;
                        let matches = matches!(value, Value::Enum { enum_name: actual_enum, variant: actual_variant, .. } if actual_enum == *enum_name && actual_variant == *variant);
                        stack.push(Value::Bool(matches));
                    }
                    Instruction::MakeTuple(count) => {
                        if stack.len() < *count {
                            return Err(VmError::new(
                                "bytecode stack underflow building tuple".into(),
                            ));
                        }
                        consume_collection_elements(remaining_collection_elements, *count)?;
                        consume_allocation_bytes(
                            remaining_allocation_bytes,
                            count
                                .checked_mul(std::mem::size_of::<Value>())
                                .ok_or_else(|| {
                                    VmError::new("VM allocation size overflow".into())
                                })?,
                        )?;
                        let start = stack.len() - count;
                        let values = stack.drain(start..).collect();
                        stack.push(Value::Tuple(Tracked::with_tracker(values, tracker)));
                    }
                    Instruction::TupleIndex(index) => {
                        let tuple = pop(&mut stack)?;
                        let Value::Tuple(values) = tuple else {
                            return Err(VmError::new("tuple indexing on non-tuple value".into()));
                        };
                        stack.push(
                            values
                                .get(*index)
                                .cloned()
                                .ok_or_else(|| VmError::new("tuple index out of bounds".into()))?,
                        );
                    }
                    Instruction::TupleDynamicIndex => {
                        let index = usize::try_from(as_int(&pop(&mut stack)?)?)
                            .map_err(|_| VmError::new("tuple index out of bounds".into()))?;
                        let tuple = pop(&mut stack)?;
                        let Value::Tuple(values) = tuple else {
                            return Err(VmError::new("tuple indexing on non-tuple value".into()));
                        };
                        stack.push(
                            values
                                .get(index)
                                .cloned()
                                .ok_or_else(|| VmError::new("tuple index out of bounds".into()))?,
                        );
                    }
                    Instruction::Index => {
                        let index = as_int(&pop(&mut stack)?)?;
                        let list = pop(&mut stack)?;
                        let Value::List(values) = list else {
                            return Err(VmError::new("indexing non-list value".into()));
                        };
                        let index = usize::try_from(index)
                            .map_err(|_| VmError::new("list index out of bounds".into()))?;
                        stack.push(
                            values
                                .get(index)
                                .cloned()
                                .ok_or_else(|| VmError::new("list index out of bounds".into()))?,
                        );
                    }
                    Instruction::ListLen => {
                        let list = pop(&mut stack)?;
                        let Value::List(values) = list else {
                            return Err(VmError::new("length requested for non-list value".into()));
                        };
                        let len = i64::try_from(values.len())
                            .map_err(|_| VmError::new("list length exceeds Int range".into()))?;
                        stack.push(Value::Int(len));
                    }
                    Instruction::Assert => {
                        if !as_bool(&pop(&mut stack)?)? {
                            return Err(VmError::new("assertion failed".into()));
                        }
                    }
                    Instruction::Trap => {
                        return Err(VmError::new(
                            "non-exhaustive match reached at runtime".into(),
                        ));
                    }
                    Instruction::ScopeEnter => scopes.push(Vec::new()),
                    Instruction::ScopeExit => {
                        if scopes.len() <= 1 {
                            return Err(VmError::new("invalid lexical scope exit".into()));
                        }
                        let deferred = scopes.pop().expect("scope depth checked");
                        if let Err(mut cleanup_error) = self.run_deferred(
                            name,
                            function,
                            &deferred,
                            &locals,
                            depth,
                            requested_slots,
                            remaining_instructions,
                            remaining_collection_elements,
                            remaining_allocation_bytes,
                            tracker,
                            current_span,
                        ) {
                            let pending = std::mem::take(&mut scopes);
                            if let Err(outer_error) = self.run_deferred_scopes(
                                name,
                                function,
                                pending,
                                &locals,
                                depth,
                                requested_slots,
                                remaining_instructions,
                                remaining_collection_elements,
                                remaining_allocation_bytes,
                                tracker,
                                current_span,
                            ) {
                                if cleanup_error.0.is_empty() {
                                    cleanup_error = outer_error;
                                }
                            }
                            return Err(cleanup_error);
                        }
                    }
                    Instruction::DeferRegister(deferred_code) => {
                        scopes
                            .last_mut()
                            .expect("function root scope always exists")
                            .push(deferred_code.clone());
                    }
                    #[cfg(test)]
                    Instruction::PanicForTest(message) => {
                        PANIC_INSTRUCTION_COUNT.fetch_add(1, Ordering::SeqCst);
                        panic!("{message}");
                    }
                    Instruction::Return => {
                        let result = pop(&mut stack)?;
                        let pending_scopes = std::mem::take(&mut scopes);
                        self.run_deferred_scopes(
                            name,
                            function,
                            pending_scopes,
                            &locals,
                            depth,
                            requested_slots,
                            remaining_instructions,
                            remaining_collection_elements,
                            remaining_allocation_bytes,
                            tracker,
                            current_span,
                        )?;
                        return Ok(result);
                    }
                }
                if stack.len() > self.stack_value_limit {
                    return Err(VmError::new(
                        "VM operand-stack allocation limit exceeded".into(),
                    ));
                }
            }
            Err(VmError::new(format!(
                "function '{name}' reached end without return"
            )))
        }));
        match result {
            Ok(Ok(value)) => Ok(value),
            Ok(Err(error)) => {
                // Runtime failures must not bypass lexical cleanup. Preserve the
                // original failure even if a deferred expression also fails.
                if let Some(function) = function_override
                    .or_else(|| self.program.functions.get(self.resolve_function_name(name)))
                {
                    let pending_scopes = std::mem::take(&mut scopes);
                    let _ = self.run_deferred_scopes(
                        name,
                        function,
                        pending_scopes,
                        &locals,
                        depth,
                        active_local_slots.saturating_add(function.local_count),
                        remaining_instructions,
                        remaining_collection_elements,
                        remaining_allocation_bytes,
                        tracker,
                        current_span,
                    );
                }
                Err(error
                    .with_location(current_span)
                    .with_frame(name.to_owned(), current_span))
            }
            Err(original_panic) => {
                // Host panics remain panics, not recoverable VM errors. Drain every
                // active lexical scope, ignoring secondary cleanup panics.
                if let Some(function) = function_override
                    .or_else(|| self.program.functions.get(self.resolve_function_name(name)))
                {
                    let pending_scopes = std::mem::take(&mut scopes);
                    let _ = catch_unwind(AssertUnwindSafe(|| {
                        self.run_deferred_scopes(
                            name,
                            function,
                            pending_scopes,
                            &locals,
                            depth,
                            active_local_slots.saturating_add(function.local_count),
                            remaining_instructions,
                            remaining_collection_elements,
                            remaining_allocation_bytes,
                            tracker,
                            current_span,
                        )
                    }));
                }
                resume_unwind(original_panic)
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn run_deferred_scopes(
        &self,
        name: &str,
        parent: &BytecodeFunction,
        scopes: Vec<Vec<DeferredCode>>,
        locals: &[Value],
        depth: usize,
        active_local_slots: usize,
        remaining_instructions: &mut usize,
        remaining_collection_elements: &mut usize,
        remaining_allocation_bytes: &mut usize,
        tracker: &Arc<AtomicIsize>,
        span: Option<Span>,
    ) -> Result<(), VmError> {
        let mut first_error = None;
        let mut first_panic = None;
        for scope in scopes.into_iter().rev() {
            let cleanup = catch_unwind(AssertUnwindSafe(|| {
                self.run_deferred(
                    name,
                    parent,
                    &scope,
                    locals,
                    depth,
                    active_local_slots,
                    remaining_instructions,
                    remaining_collection_elements,
                    remaining_allocation_bytes,
                    tracker,
                    span,
                )
            }));
            match cleanup {
                Ok(Ok(())) => {}
                Ok(Err(error)) => {
                    if first_error.is_none() {
                        first_error = Some(error);
                    }
                }
                Err(payload) => {
                    if first_panic.is_none() {
                        first_panic = Some(payload);
                    }
                }
            }
        }
        if let Some(payload) = first_panic {
            resume_unwind(payload);
        }
        first_error.map_or(Ok(()), Err)
    }

    #[allow(clippy::too_many_arguments)]
    fn run_deferred(
        &self,
        name: &str,
        parent: &BytecodeFunction,
        deferred: &[DeferredCode],
        locals: &[Value],
        depth: usize,
        active_local_slots: usize,
        remaining_instructions: &mut usize,
        remaining_collection_elements: &mut usize,
        remaining_allocation_bytes: &mut usize,
        tracker: &Arc<AtomicIsize>,
        span: Option<Span>,
    ) -> Result<(), VmError> {
        let mut first_error = None;
        let mut first_panic = None;
        let _ = span;
        for expression in deferred.iter().rev() {
            let mut code = expression.instructions.clone();
            code.push(Instruction::Push(Value::Unit));
            code.push(Instruction::Return);
            let mut instruction_spans = expression.instruction_spans.clone();
            instruction_spans.push(expression.span);
            instruction_spans.push(expression.span);
            debug_assert_eq!(code.len(), instruction_spans.len());
            let deferred_function = BytecodeFunction {
                name: format!("{name}::<defer>"),
                parameter_types: Vec::new(),
                result_type: astra_ir::IrType::Unit,
                local_count: 0,
                instruction_spans,
                code,
            };
            let execution = catch_unwind(AssertUnwindSafe(|| {
                self.execute(
                    &deferred_function.name,
                    Vec::new(),
                    depth + 1,
                    active_local_slots,
                    remaining_instructions,
                    remaining_collection_elements,
                    remaining_allocation_bytes,
                    tracker,
                    Some(&deferred_function),
                    Some(locals.to_vec()),
                )
            }));
            match execution {
                Ok(Ok(_)) => {}
                Ok(Err(error)) => {
                    if first_error.is_none() {
                        first_error = Some(error);
                    }
                }
                Err(payload) => {
                    if first_panic.is_none() {
                        first_panic = Some(payload);
                    }
                }
            }
        }
        let _ = parent;
        if let Some(payload) = first_panic {
            resume_unwind(payload);
        }
        first_error.map_or(Ok(()), Err)
    }
}

fn validate_closure_target(
    program: &BytecodeProgram,
    closure: &ClosureValue,
) -> Result<(), VmError> {
    let function = program
        .functions
        .get(&closure.function)
        .ok_or_else(|| VmError::new("closure references an unknown function".into()))?;
    let capture_count = closure.captures.len();
    let Some(explicit_parameters) = function.parameter_types.get(capture_count..) else {
        return Err(VmError::new(
            "closure capture layout does not match its function".into(),
        ));
    };
    if explicit_parameters != closure.parameters || function.result_type != *closure.result {
        return Err(VmError::new(
            "closure signature does not match its function".into(),
        ));
    }
    for (value, expected) in closure
        .captures
        .iter()
        .zip(&function.parameter_types[..capture_count])
    {
        validate_value_with_records(value, expected, &program.enums, &program.records)?;
    }
    Ok(())
}

fn validate_arguments(
    name: &str,
    function: &BytecodeFunction,
    arguments: &[Value],
    enums: &BTreeMap<String, BTreeMap<String, astra_ir::EnumVariantInfo>>,
    records: &BTreeMap<String, astra_ir::RecordInfo>,
) -> Result<(), VmError> {
    if arguments.len() != function.parameter_types.len() {
        return Err(VmError::new(format!(
            "wrong argument count for '{name}': expected {}, got {}",
            function.parameter_types.len(),
            arguments.len()
        )));
    }
    for (value, expected) in arguments.iter().zip(&function.parameter_types) {
        validate_value_with_records(value, expected, enums, records).map_err(|error| {
            if error.0 == "runtime value does not match parameter type" {
                VmError::new(format!("argument type mismatch calling '{name}'"))
            } else {
                error
            }
        })?;
    }
    Ok(())
}

// Validate untrusted host-provided values iteratively so deeply nested values cannot
// exhaust the Rust call stack before the VM begins executing bytecode.
fn ensure_validation_capacity(
    visited: usize,
    pending: usize,
    additional: usize,
    maximum: usize,
) -> Result<(), VmError> {
    let scheduled = visited
        .checked_add(pending)
        .and_then(|count| count.checked_add(additional))
        .ok_or_else(|| VmError::new("VM argument validation node count overflow".into()))?;
    if scheduled > maximum {
        return Err(VmError::new(
            "VM argument validation node limit exceeded".into(),
        ));
    }
    Ok(())
}

#[cfg(test)]
fn validate_value(
    value: &Value,
    expected: &astra_ir::IrType,
    enums: &BTreeMap<String, BTreeMap<String, astra_ir::EnumVariantInfo>>,
) -> Result<(), VmError> {
    validate_value_with_records(value, expected, enums, &BTreeMap::new())
}

#[allow(clippy::too_many_lines)]
fn validate_value_with_records(
    value: &Value,
    expected: &astra_ir::IrType,
    enums: &BTreeMap<String, BTreeMap<String, astra_ir::EnumVariantInfo>>,
    records: &BTreeMap<String, astra_ir::RecordInfo>,
) -> Result<(), VmError> {
    const MAX_VALUE_NODES: usize = 1_000_000;
    const MAX_VALUE_DEPTH: usize = 1_024;
    let mut pending = vec![(value, expected, 0usize)];
    let mut visited = 0usize;
    while let Some((value, expected, depth)) = pending.pop() {
        if depth > MAX_VALUE_DEPTH {
            return Err(VmError::new(
                "VM argument validation depth limit exceeded".into(),
            ));
        }
        visited = visited
            .checked_add(1)
            .ok_or_else(|| VmError::new("VM argument validation node count overflow".into()))?;
        if visited > MAX_VALUE_NODES {
            return Err(VmError::new(
                "VM argument validation node limit exceeded".into(),
            ));
        }
        match (value, expected) {
            (Value::Unit, astra_ir::IrType::Unit)
            | (Value::Int(_), astra_ir::IrType::Int)
            | (Value::Float(_), astra_ir::IrType::Float)
            | (Value::Bool(_), astra_ir::IrType::Bool)
            | (Value::Str(_), astra_ir::IrType::Str)
            | (Value::Error(_), astra_ir::IrType::Error)
            | (Value::Optional(None), astra_ir::IrType::Optional(_))
            | (Value::Fallible(Err(_)), astra_ir::IrType::Fallible(_)) => {}
            (Value::Optional(Some(item)), astra_ir::IrType::Optional(inner))
            | (Value::Fallible(Ok(item)), astra_ir::IrType::Fallible(inner)) => {
                ensure_validation_capacity(visited, pending.len(), 1, MAX_VALUE_NODES)?;
                pending.push((item, inner.as_ref(), depth + 1));
            }
            (Value::List(values), astra_ir::IrType::List(element_type)) => {
                ensure_validation_capacity(visited, pending.len(), values.len(), MAX_VALUE_NODES)?;
                pending.extend(
                    values
                        .iter()
                        .map(|item| (item, element_type.as_ref(), depth + 1)),
                );
            }
            (Value::Closure(closure), astra_ir::IrType::Function { parameters, result })
                if &closure.parameters == parameters && &closure.result == result => {}
            (
                Value::Record {
                    record_name: actual,
                    fields,
                },
                astra_ir::IrType::Record(expected),
            ) if actual == expected => {
                let Some(metadata) = records.get(actual) else {
                    return Err(VmError::new(
                        "runtime record has no declared metadata".into(),
                    ));
                };
                if fields.len() != metadata.fields.len() {
                    return Err(VmError::new(
                        "runtime record field count does not match its declaration".into(),
                    ));
                }
                ensure_validation_capacity(visited, pending.len(), fields.len(), MAX_VALUE_NODES)?;
                pending.extend(
                    fields
                        .iter()
                        .zip(&metadata.fields)
                        .map(|(item, field)| (item, &field.ty, depth + 1)),
                );
            }
            (
                Value::Enum {
                    enum_name: actual,
                    variant,
                    payload,
                },
                astra_ir::IrType::Enum(expected),
            ) if actual == expected => {
                let Some(metadata) = enums.get(actual).and_then(|variants| variants.get(variant))
                else {
                    return Err(VmError::new(
                        "runtime enum value has an unknown variant".into(),
                    ));
                };
                if payload.len() != metadata.payload.len() {
                    return Err(VmError::new(
                        "runtime enum payload arity does not match its declared variant".into(),
                    ));
                }
                ensure_validation_capacity(visited, pending.len(), payload.len(), MAX_VALUE_NODES)?;
                pending.extend(
                    payload
                        .iter()
                        .zip(&metadata.payload)
                        .map(|(item, field)| (item, &field.ty, depth + 1)),
                );
            }
            (Value::Tuple(values), astra_ir::IrType::Tuple(types)) => {
                if values.len() != types.len() {
                    return Err(VmError::new(
                        "runtime value does not match parameter type".into(),
                    ));
                }
                ensure_validation_capacity(visited, pending.len(), values.len(), MAX_VALUE_NODES)?;
                pending.extend(
                    values
                        .iter()
                        .zip(types)
                        .map(|(item, ty)| (item, ty, depth + 1)),
                );
            }
            (Value::Shared(handle), astra_ir::IrType::Shared(inner_type)) => {
                let payload = handle
                    .get()
                    .map_err(|error| VmError::new(error.to_string()))?;
                validate_value_with_records(&payload, inner_type, enums, records)?;
            }
            (Value::Set(values), astra_ir::IrType::Set(element_type)) => {
                ensure_validation_capacity(visited, pending.len(), values.len(), MAX_VALUE_NODES)?;
                if values
                    .iter()
                    .any(|key| !map_key_matches_type(key, element_type))
                {
                    return Err(VmError::new(
                        "runtime value does not match parameter type".into(),
                    ));
                }
            }
            (Value::Map(values), astra_ir::IrType::Map(key_type, value_type)) => {
                ensure_validation_capacity(visited, pending.len(), values.len(), MAX_VALUE_NODES)?;
                for (key, item) in values.iter() {
                    let key_matches = matches!(
                        (key, key_type.as_ref()),
                        (MapKey::Int(_), astra_ir::IrType::Int)
                            | (MapKey::Bool(_), astra_ir::IrType::Bool)
                            | (MapKey::Str(_), astra_ir::IrType::Str)
                    );
                    if !key_matches {
                        return Err(VmError::new(
                            "runtime value does not match parameter type".into(),
                        ));
                    }
                    pending.push((item, value_type.as_ref(), depth + 1));
                }
            }
            _ => {
                return Err(VmError::new(
                    "runtime value does not match parameter type".into(),
                ));
            }
        }
    }
    Ok(())
}

fn pop(stack: &mut Vec<Value>) -> Result<Value, VmError> {
    stack
        .pop()
        .ok_or_else(|| VmError::new("bytecode stack underflow".into()))
}
fn consume_allocation_bytes(remaining: &mut usize, bytes: usize) -> Result<(), VmError> {
    *remaining = remaining
        .checked_sub(bytes)
        .ok_or_else(|| VmError::new("VM allocation byte limit exceeded".into()))?;
    Ok(())
}

fn consume_collection_elements(remaining: &mut usize, count: usize) -> Result<(), VmError> {
    *remaining = remaining
        .checked_sub(count)
        .ok_or_else(|| VmError::new("VM collection element allocation limit exceeded".into()))?;
    Ok(())
}

fn map_key_matches_type(key: &MapKey, ty: &astra_ir::IrType) -> bool {
    matches!(
        (key, ty),
        (MapKey::Int(_), astra_ir::IrType::Int)
            | (MapKey::Bool(_), astra_ir::IrType::Bool)
            | (MapKey::Str(_), astra_ir::IrType::Str)
    )
}

fn map_key_value(key: MapKey) -> Value {
    match key {
        MapKey::Int(value) => Value::Int(value),
        MapKey::Bool(value) => Value::Bool(value),
        MapKey::Str(value) => Value::Str(value),
    }
}

fn map_key(value: Value) -> Result<MapKey, VmError> {
    match value {
        Value::Int(value) => Ok(MapKey::Int(value)),
        Value::Bool(value) => Ok(MapKey::Bool(value)),
        Value::Str(value) => Ok(MapKey::Str(value)),
        _ => Err(VmError::new("map keys must be Int, Bool, or Str".into())),
    }
}

fn as_int(value: &Value) -> Result<i64, VmError> {
    if let Value::Int(v) = value {
        Ok(*v)
    } else {
        Err(VmError::new("expected Int at runtime".into()))
    }
}
fn as_bool(value: &Value) -> Result<bool, VmError> {
    if let Value::Bool(v) = value {
        Ok(*v)
    } else {
        Err(VmError::new("expected Bool at runtime".into()))
    }
}

// Integer division to Float follows the language's IEEE-754 Float representation.
#[allow(clippy::cast_precision_loss)]
fn apply(op: BinaryOp, left: Value, right: Value) -> Result<Value, VmError> {
    if matches!(op, BinaryOp::And | BinaryOp::Or) {
        let a = as_bool(&left)?;
        let b = as_bool(&right)?;
        return Ok(Value::Bool(if op == BinaryOp::And {
            a && b
        } else {
            a || b
        }));
    }
    if matches!(op, BinaryOp::Eq | BinaryOp::Ne) {
        let equal = left == right;
        return Ok(Value::Bool(if op == BinaryOp::Eq { equal } else { !equal }));
    }
    match (left, right) {
        (Value::Int(a), Value::Int(b)) if op == BinaryOp::Div => {
            if b == 0 {
                Err(VmError::new("division by zero".into()))
            } else {
                Ok(Value::Float(a as f64 / b as f64))
            }
        }
        (Value::Int(a), Value::Int(b)) => match op {
            BinaryOp::Add => a
                .checked_add(b)
                .map(Value::Int)
                .ok_or_else(|| VmError::new("integer overflow".into())),
            BinaryOp::Sub => a
                .checked_sub(b)
                .map(Value::Int)
                .ok_or_else(|| VmError::new("integer overflow".into())),
            BinaryOp::Mul => a
                .checked_mul(b)
                .map(Value::Int)
                .ok_or_else(|| VmError::new("integer overflow".into())),
            BinaryOp::IntDiv => {
                if b == 0 {
                    Err(VmError::new("division by zero".into()))
                } else {
                    a.checked_div(b)
                        .map(Value::Int)
                        .ok_or_else(|| VmError::new("integer overflow".into()))
                }
            }
            BinaryOp::Rem => {
                if b == 0 {
                    Err(VmError::new("division by zero".into()))
                } else {
                    a.checked_rem(b)
                        .map(Value::Int)
                        .ok_or_else(|| VmError::new("integer overflow".into()))
                }
            }
            BinaryOp::Lt => Ok(Value::Bool(a < b)),
            BinaryOp::Le => Ok(Value::Bool(a <= b)),
            BinaryOp::Gt => Ok(Value::Bool(a > b)),
            BinaryOp::Ge => Ok(Value::Bool(a >= b)),
            BinaryOp::Div | BinaryOp::And | BinaryOp::Or | BinaryOp::Eq | BinaryOp::Ne => {
                Err(VmError::new("invalid integer operation".into()))
            }
        },
        (Value::Float(a), Value::Float(b)) => match op {
            BinaryOp::Add => Ok(Value::Float(a + b)),
            BinaryOp::Sub => Ok(Value::Float(a - b)),
            BinaryOp::Mul => Ok(Value::Float(a * b)),
            BinaryOp::Div => {
                if b == 0.0 {
                    Err(VmError::new("division by zero".into()))
                } else {
                    Ok(Value::Float(a / b))
                }
            }
            BinaryOp::Rem => Ok(Value::Float(a % b)),
            BinaryOp::Lt => Ok(Value::Bool(a < b)),
            BinaryOp::Le => Ok(Value::Bool(a <= b)),
            BinaryOp::Gt => Ok(Value::Bool(a > b)),
            BinaryOp::Ge => Ok(Value::Bool(a >= b)),
            _ => Err(VmError::new("invalid floating-point operation".into())),
        },
        _ => Err(VmError::new("runtime operand type mismatch".into())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use astra_sema::check;
    use astra_syntax::parse;
    fn run(source: &str, name: &str, args: Vec<Value>) -> Result<Value, VmError> {
        let parsed = parse(source);
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        let checked = check(&parsed.module);
        assert!(!checked.has_errors(), "{:?}", checked.diagnostics);
        let ir = astra_ir::lower(&parsed.module);
        assert!(ir.diagnostics.is_empty(), "{:?}", ir.diagnostics);
        Vm::new(compile(&ir.program)).run(name, args)
    }

    #[test]
    fn panic_unwinding_drains_nested_scopes_and_preserves_original_panic() {
        let _guard = PANIC_TEST_LOCK.lock().expect("panic test lock poisoned");
        PANIC_INSTRUCTION_COUNT.store(0, Ordering::SeqCst);
        let deferred = |message| DeferredCode {
            instructions: vec![Instruction::PanicForTest(message)],
            instruction_spans: vec![Span::default()],
            span: Span::default(),
        };
        let function = BytecodeFunction {
            name: "main".into(),
            parameter_types: Vec::new(),
            result_type: astra_ir::IrType::Unit,
            local_count: 0,
            instruction_spans: vec![Span::default(); 4],
            code: vec![
                Instruction::DeferRegister(deferred("outer cleanup")),
                Instruction::ScopeEnter,
                Instruction::DeferRegister(deferred("inner cleanup")),
                Instruction::PanicForTest("original execution panic"),
            ],
        };
        let program = BytecodeProgram {
            functions: BTreeMap::from([("main".into(), function)]),
            ..BytecodeProgram::default()
        };
        let panic = std::panic::catch_unwind(|| Vm::new(program).run("main", Vec::new()))
            .expect_err("host panic should resume after cleanup");
        let message = panic
            .downcast_ref::<String>()
            .expect("panic payload should remain a string");
        assert_eq!(message, "original execution panic");
        assert_eq!(PANIC_INSTRUCTION_COUNT.load(Ordering::SeqCst), 3);
    }

    #[test]
    fn cleanup_panics_after_runtime_error_drain_all_scopes_and_remain_panics() {
        let _guard = PANIC_TEST_LOCK.lock().expect("panic test lock poisoned");
        PANIC_INSTRUCTION_COUNT.store(0, Ordering::SeqCst);
        let deferred = |message| DeferredCode {
            instructions: vec![Instruction::PanicForTest(message)],
            instruction_spans: vec![Span::default()],
            span: Span::default(),
        };
        let function = BytecodeFunction {
            name: "main".into(),
            parameter_types: Vec::new(),
            result_type: astra_ir::IrType::Unit,
            local_count: 0,
            instruction_spans: vec![Span::default(); 8],
            code: vec![
                Instruction::DeferRegister(deferred("outer cleanup panic")),
                Instruction::ScopeEnter,
                Instruction::DeferRegister(deferred("inner cleanup panic")),
                Instruction::Push(Value::Int(1)),
                Instruction::Push(Value::Int(0)),
                Instruction::Binary(BinaryOp::IntDiv),
                Instruction::Push(Value::Unit),
                Instruction::Return,
            ],
        };
        let program = BytecodeProgram {
            functions: BTreeMap::from([("main".into(), function)]),
            ..BytecodeProgram::default()
        };
        let panic = std::panic::catch_unwind(|| Vm::new(program).run("main", Vec::new()))
            .expect_err("a host panic during cleanup must remain a host panic");
        let message = panic
            .downcast_ref::<String>()
            .expect("cleanup panic payload should remain a string");
        assert_eq!(message, "inner cleanup panic");
        assert_eq!(PANIC_INSTRUCTION_COUNT.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn compiles_defer_as_out_of_line_bytecode_without_evaluating_at_registration() {
        let parsed = parse(
            "fn main() { scope workers { defer cleanup(1 + 2) } }\nfn cleanup(value: Int) {}",
        );
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        let checked = check(&parsed.module);
        assert!(!checked.has_errors(), "{:?}", checked.diagnostics);
        let ir = astra_ir::lower(&parsed.module);
        assert!(ir.diagnostics.is_empty(), "{:?}", ir.diagnostics);
        let bytecode = compile(&ir.program);
        let instructions = &bytecode.functions["main"].code;
        let Some(Instruction::DeferRegister(deferred)) = instructions
            .iter()
            .find(|item| matches!(item, Instruction::DeferRegister(_)))
        else {
            panic!("defer should register a deferred bytecode block");
        };
        assert!(deferred.instructions.iter().any(
            |item| matches!(item, Instruction::Call { function, .. } if function == "cleanup")
        ));
        assert_eq!(deferred.instructions.last(), Some(&Instruction::Pop));
        assert_eq!(
            deferred.instructions.len(),
            deferred.instruction_spans.len()
        );
        assert!(
            deferred
                .instruction_spans
                .iter()
                .any(|span| *span != deferred.span)
        );
        assert_ne!(deferred.span, Span::default());
        assert!(!instructions.iter().any(
            |item| matches!(item, Instruction::Call { function, .. } if function == "cleanup")
        ));
    }

    #[test]
    fn registered_defer_executes_on_scope_exit() {
        let source = "fn cleanup() { assert true }
fn main() { scope workers { defer cleanup() } }";
        assert_eq!(run(source, "main", vec![]), Ok(Value::Unit));
    }

    #[test]
    fn defer_reads_mutated_local_value_when_scope_exits() {
        let source = "fn check(value: Int) { assert value == 2 }
fn main() { scope workers {
 var value = 1
 defer check(value)
 value = 2
 } }";
        let result = run(source, "main", vec![]);
        assert!(
            result.is_ok(),
            "defer should observe the updated local: {result:?}"
        );
    }

    #[test]
    fn defers_execute_in_last_in_first_out_order() {
        let source = r"
fn first() { assert false }
fn second() { let value = 1 // 0 }
fn main() {
    scope workers {
        defer first()
        defer second()
    }
}
";
        let error = run(source, "main", vec![]).expect_err("deferred functions should fail");
        assert_eq!(error.0, "division by zero");
    }

    #[test]
    fn defer_executes_when_function_returns_early() {
        let source = r"
fn verify(value: Int) { assert value == 7 }
fn main() -> Int {
    defer verify(7)
    return 42
}
";
        assert_eq!(run(source, "main", vec![]), Ok(Value::Int(42)));
    }

    #[test]
    fn break_runs_deferred_cleanup_for_loop_body_scope() {
        let source = "fn cleanup() { assert false }\nfn main() {\n while true {\n  defer cleanup()\n  break\n }\n}";
        let error = run(source, "main", vec![]).expect_err("break must run body cleanup");
        assert_eq!(error.0, "assertion failed");
    }

    #[test]
    fn continue_runs_deferred_cleanup_for_loop_body_scope() {
        let source = "fn cleanup() { assert false }\nfn main() {\n var count = 0\n while count < 1 {\n  defer cleanup()\n  count = count + 1\n  continue\n }\n}";
        let error = run(source, "main", vec![]).expect_err("continue must run body cleanup");
        assert_eq!(error.0, "assertion failed");
    }

    #[test]
    fn compiles_explicit_lexical_scopes_to_runtime_boundaries() {
        let parsed = parse("fn main() { scope workers { 1 } }");
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        let checked = check(&parsed.module);
        assert!(!checked.has_errors(), "{:?}", checked.diagnostics);
        let ir = astra_ir::lower(&parsed.module);
        assert!(ir.diagnostics.is_empty(), "{:?}", ir.diagnostics);
        let bytecode = compile(&ir.program);
        let instructions = &bytecode.functions["main"].code;
        assert!(instructions.contains(&Instruction::ScopeEnter));
        assert!(instructions.contains(&Instruction::ScopeExit));
        assert_eq!(
            instructions
                .iter()
                .filter(|item| **item == Instruction::ScopeEnter)
                .count(),
            instructions
                .iter()
                .filter(|item| **item == Instruction::ScopeExit)
                .count(),
        );
    }

    #[test]
    fn runtime_error_remains_primary_when_deferred_cleanup_fails() {
        let source = r"
fn cleanup() { assert false }
fn main() -> Int {
    defer cleanup()
    1 // 0
}
";
        let error = run(source, "main", vec![]).expect_err("division error expected");
        assert_eq!(error.0, "division by zero");
    }

    #[test]
    fn runtime_errors_preserve_instruction_spans_and_call_stack() {
        let source = "fn crash() -> Int { 1 // 0 }\nfn main() -> Int { crash() }";
        let error = run(source, "main", vec![]).unwrap_err();
        assert_eq!(error.0, "division by zero");
        let span = error.1.expect("runtime error should carry a source span");
        let failing_expression = source.find("1 // 0").expect("source expression");
        assert_eq!(span.start, failing_expression);
        assert_eq!(error.2.len(), 2);
        assert_eq!(error.2[0].function, "crash");
        assert_eq!(error.2[1].function, "main");
        assert!(
            error.2[1].span.is_some(),
            "caller frame should retain call-site span"
        );
    }

    #[test]
    fn executes_match_literal_binding_guard_and_wildcard_arms() {
        let source = r"
fn choose(value: Int) -> Int {
    match value {
        0 => 10,
        1 if value == 1 => 20,
        selected if selected > 1 => selected + 40,
        _ => 0
    }
}
";
        assert_eq!(
            run(source, "choose", vec![Value::Int(0)]).unwrap(),
            Value::Int(10)
        );
        assert_eq!(
            run(source, "choose", vec![Value::Int(1)]).unwrap(),
            Value::Int(20)
        );
        assert_eq!(
            run(source, "choose", vec![Value::Int(2)]).unwrap(),
            Value::Int(42)
        );
        assert_eq!(
            run(source, "choose", vec![Value::Int(-1)]).unwrap(),
            Value::Int(0)
        );
    }

    #[test]
    fn executes_boolean_and_string_match_patterns() {
        let source = r#"
fn boolean(flag: Bool) -> Int { match flag { true => 42, false => 0 } }
fn string(value: Str) -> Int { match value { "answer" => 42, _ => 0 } }
"#;
        assert_eq!(
            run(source, "boolean", vec![Value::Bool(true)]).unwrap(),
            Value::Int(42)
        );
        assert_eq!(
            run(source, "boolean", vec![Value::Bool(false)]).unwrap(),
            Value::Int(0)
        );
        assert_eq!(
            run(source, "string", vec![Value::Str("answer".into())]).unwrap(),
            Value::Int(42)
        );
        assert_eq!(
            run(source, "string", vec![Value::Str("other".into())]).unwrap(),
            Value::Int(0)
        );
    }

    #[test]
    fn evaluates_match_subject_call_once_and_supports_float_literals() {
        let source = r"
fn subject() -> Int { 42 }
fn main() -> Int { match subject() { 42 => 42, _ => 0 } }
fn float(value: Float) -> Int { match value { 42.0 => 42, _ => 0 } }
fn hexadecimal(value: Int) -> Int { match value { 0x2A => 42, _ => 0 } }
";
        assert_eq!(run(source, "main", vec![]).unwrap(), Value::Int(42));
        assert_eq!(
            run(source, "float", vec![Value::Float(42.0)]).unwrap(),
            Value::Int(42)
        );
        assert_eq!(
            run(source, "hexadecimal", vec![Value::Int(42)]).unwrap(),
            Value::Int(42)
        );
    }

    #[test]
    fn executes_nested_tuple_match_patterns_with_arm_local_bindings() {
        let source = r"
fn tuple(value: (Int, Int)) -> Int {
    match value {
        (first, 2) => first + 40,
        _ => 0
    }
}
fn nested(value: ((Int, Bool), Int)) -> Int {
    match value {
        ((answer, true), 2) => answer,
        ((_, true), _) => 0,
        ((_, false), _) => 0
    }
}
";
        let pair = Value::Tuple(Tracked::untracked(vec![Value::Int(2), Value::Int(2)]));
        assert_eq!(run(source, "tuple", vec![pair]).unwrap(), Value::Int(42));
        let nested = Value::Tuple(Tracked::untracked(vec![
            Value::Tuple(Tracked::untracked(vec![Value::Int(42), Value::Bool(true)])),
            Value::Int(2),
        ]));
        assert_eq!(run(source, "nested", vec![nested]).unwrap(), Value::Int(42));
    }

    #[test]
    fn rejects_runtime_match_patterns_outside_the_supported_subset() {
        let parsed =
            parse("fn choose(value: Int) -> Int { match value { Some(inner) => inner, _ => 0 } }");
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        let ir = astra_ir::lower(&parsed.module);
        assert!(
            !ir.diagnostics.is_empty(),
            "unsupported variant pattern was accepted"
        );
    }

    #[test]
    fn executes_unit_enum_constructors_and_exhaustive_variant_matches() {
        let source = r"
enum Color { Red, Green, Blue }
fn selected() -> Color { Color.Green() }
fn score(color: Color) -> Int {
    match color {
        Red => 0,
        Green => 42,
        Blue => 1
    }
}
fn main() -> Int { score(selected()) }
";
        assert_eq!(run(source, "main", vec![]).unwrap(), Value::Int(42));
        assert_eq!(
            run(source, "selected", vec![]).unwrap(),
            Value::Enum {
                enum_name: "Color".into(),
                variant: "Green".into(),
                payload: vec![]
            }
        );
    }

    #[test]
    fn rejects_enum_values_from_a_different_nominal_type() {
        let source = "enum Color { Red, Green } fn score(color: Color) -> Int { match color { Red => 1, Green => 2 } }";
        let wrong = Value::Enum {
            enum_name: "Direction".into(),
            variant: "North".into(),
            payload: vec![],
        };
        assert!(run(source, "score", vec![wrong]).is_err());
        let invalid_variant = Value::Enum {
            enum_name: "Color".into(),
            variant: "Purple".into(),
            payload: vec![],
        };
        assert!(run(source, "score", vec![invalid_variant]).is_err());
    }

    #[test]
    fn executes_monomorphized_generic_enum_construction_and_matching() {
        let source = r#"
            enum Option<T> { Some(T), None }
            enum Packet<T> { Items(List<T>), Empty }
            fn make_option() -> Option<Int> {
                let explicit: Option<Int> = Option.Some(42)
                explicit
            }
            fn make_packet() -> Packet<Str> { Packet.Items(["answer"]) }
            fn main() -> Int {
                let option = make_option()
                let packet = make_packet()
                match option {
                    Some(value) => match packet {
                        Items(items) => if items[0] == "answer" { value } else { 0 },
                        Empty => 0
                    },
                    None => 0
                }
            }
        "#;
        assert_eq!(run(source, "main", vec![]).unwrap(), Value::Int(42));
    }

    #[test]
    fn infers_generic_enum_arguments_from_primitive_payloads() {
        let source = "enum Option<T> { Some(T), None } fn main() -> Int { match Option.Some(42) { Some(answer) => answer, None => 0 } }";
        assert_eq!(run(source, "main", vec![]).unwrap(), Value::Int(42));
    }

    #[test]
    fn infers_generic_enum_arguments_from_typed_function_call_results() {
        let source = "enum Option<T> { Some(T), None } fn answer() -> Int { 42 } fn main() -> Int { match Option.Some(answer()) { Some(value) => value, None => 0 } }";
        assert_eq!(run(source, "main", vec![]).unwrap(), Value::Int(42));
    }

    #[test]
    fn infers_generic_enum_arguments_from_named_payload_fields() {
        let source = "enum Box<T> { Value(item: T) } fn main() -> Int { match Box.Value(item: 42) { Value(answer) => answer } }";
        assert_eq!(run(source, "main", vec![]).unwrap(), Value::Int(42));
    }

    #[test]
    fn infers_generic_enum_arguments_through_list_map_and_tuple_payloads() {
        let source = r#"
            enum Packet<T> { Items(List<T>), Pair((T, T)), Lookup(Map<Str, T>) }
            fn main() -> Int {
                let list_value = Packet.Items([42, 7])
                let pair_value = Packet.Pair((21, 21))
                let map_value = Packet.Lookup(["answer": 42])
                match list_value {
                    Items(items) => match pair_value {
                        Pair(pair) => match map_value {
                            Lookup(values) => if items[0] + pair[0] + values["answer"] == 105 { 42 } else { 0 },
                            _ => 0
                        },
                        _ => 0
                    },
                    _ => 0
                }
            }
        "#;
        assert_eq!(run(source, "main", vec![]).unwrap(), Value::Int(42));
    }

    #[test]
    fn rejects_conflicting_generic_enum_payload_inference() {
        let source = "enum Pair<T> { Values(T, T) } fn main() -> Int { let value = Pair.Values(42, \"wrong\") 0 }";
        let parsed = parse(source);
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        let checked = check(&parsed.module);
        assert!(
            checked.has_errors(),
            "conflicting generic payload types must be rejected"
        );
    }

    #[test]
    fn rejects_generic_unit_variants_without_contextual_type() {
        let source =
            "enum Option<T> { Some(T), None } fn main() -> Int { let value = Option.None() 0 }";
        let parsed = parse(source);
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        let checked = check(&parsed.module);
        assert!(!checked.has_errors(), "{:?}", checked.diagnostics);
        let lowered = astra_ir::lower(&parsed.module);
        assert!(
            !lowered.diagnostics.is_empty(),
            "a payload-free generic variant needs a contextual type"
        );
    }

    #[test]
    fn infers_generic_record_identity_and_substitutes_primitive_fields() {
        let source =
            "type Box<T> { value: T } fn main() -> Int { let item = Box(value: 42) item.value }";
        assert_eq!(run(source, "main", vec![]).unwrap(), Value::Int(42));
    }

    #[test]
    fn preserves_distinct_generic_record_identities_and_function_boundaries() {
        let source = "type Box<T> { value: T } fn read(item: Box<Int>) -> Int { item.value } fn main() -> Int { let number = Box(value: 42) let word = Box(value: \"answer\") read(number) }";
        assert_eq!(run(source, "main", vec![]).unwrap(), Value::Int(42));
    }

    #[test]
    fn infers_generic_record_types_inside_collection_fields() {
        let source = "type Box<T> { values: List<T> } fn main() -> Int { let item = Box(values: [42, 7]) item.values[0] }";
        assert_eq!(run(source, "main", vec![]).unwrap(), Value::Int(42));
    }

    #[test]
    fn infers_generic_record_type_from_chained_record_field_expression() {
        let source = "type Point { x: Int }\ntype Outer { point: Point }\ntype ValueBox<T> { value: T }\nfn main() -> Int { let point = Point(x: 42) let outer = Outer(point: point) let wrapped = ValueBox(value: outer.point) wrapped.value.x }";
        assert_eq!(run(source, "main", vec![]).unwrap(), Value::Int(42));
    }

    #[test]
    fn uses_contextual_type_for_generic_records_without_field_evidence() {
        let source = "type Marker<T> {} fn main() -> Int { let marker: Marker<Int> = Marker() 42 }";
        assert_eq!(run(source, "main", vec![]).unwrap(), Value::Int(42));
    }

    #[test]
    fn rejects_generic_records_without_field_evidence_or_context() {
        let source = "type Marker<T> {} fn main() -> Int { let marker = Marker() 42 }";
        let parsed = parse(source);
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        let checked = check(&parsed.module);
        assert!(!checked.has_errors(), "{:?}", checked.diagnostics);
        let lowered = astra_ir::lower(&parsed.module);
        assert!(
            !lowered.diagnostics.is_empty(),
            "generic record with no type evidence needs context"
        );
    }

    #[test]
    fn rejects_conflicting_generic_record_field_inference() {
        let source = "type Pair<T> { left: T, right: T } fn main() -> Int { let pair = Pair(left: 42, right: \"wrong\") 0 }";
        let parsed = parse(source);
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        let checked = check(&parsed.module);
        assert!(
            checked.has_errors(),
            "conflicting generic record fields must be rejected"
        );
    }

    #[test]
    fn constructs_contextually_typed_generic_unit_variants() {
        let source = "enum Option<T> { Some(T), None } fn make_empty() -> Option<Int> { Option.None() } fn main() -> Int { match make_empty() { Some(_) => 0, None => 42 } }";
        assert_eq!(run(source, "main", vec![]).unwrap(), Value::Int(42));
    }

    #[test]
    fn rejects_generic_enum_values_with_mismatched_concrete_identity() {
        let source = "enum Option<T> { Some(T), None }\nenum Packet<T> { Items(List<T>), Empty }\nfn read(value: Option<Int>) -> Int { match value { Some(answer) => answer, None => 0 } }\nfn read_packet(value: Packet<Str>) -> Int { match value { Items(items) => 1, Empty => 0 } }";
        let wrong = Value::Enum {
            enum_name: "Option<Str>".into(),
            variant: "Some".into(),
            payload: vec![Value::Str("42".into())],
        };
        assert!(run(source, "read", vec![wrong]).is_err());
        let malformed_nested_payload = Value::Enum {
            enum_name: "Packet<Str>".into(),
            variant: "Items".into(),
            payload: vec![Value::list(vec![Value::Int(1)])],
        };
        assert!(run(source, "read_packet", vec![malformed_nested_payload]).is_err());
    }

    #[test]
    fn executes_positional_payload_enum_construction_and_pattern_binding() {
        let source = "enum Result { Ok(Int), Error }\nfn unwrap(value: Result) -> Int { match value { Ok(answer) => answer, Error => 0 } }\nfn main() -> Int { unwrap(Result.Ok(42)) }";
        assert_eq!(run(source, "main", vec![]).unwrap(), Value::Int(42));
        assert_eq!(
            run(
                source,
                "unwrap",
                vec![Value::Enum {
                    enum_name: "Result".into(),
                    variant: "Ok".into(),
                    payload: vec![Value::Int(42)]
                }]
            )
            .unwrap(),
            Value::Int(42)
        );
    }

    #[test]
    fn executes_named_payload_construction_in_declared_storage_order() {
        let source = "enum Message { Text(value: Str, code: Int) }\nfn main() -> Int { match Message.Text(code: 42, value: \"answer\") { Text(text, code) if text == \"answer\" => code, Text(_, _) => 0 } }";
        assert_eq!(run(source, "main", vec![]).unwrap(), Value::Int(42));
    }

    #[test]
    fn executes_nested_enum_payload_patterns_and_guard_fallback() {
        let source = "enum Result { Ok(Int), Error }\nenum Maybe { Some(Result), None }\nfn main() -> Int { match Maybe.Some(Result.Ok(42)) { Some(Ok(value)) if value > 50 => 0, Some(Ok(value)) => value, Some(Error) => 1, None => 2 } }";
        assert_eq!(run(source, "main", vec![]).unwrap(), Value::Int(42));
    }

    #[test]
    fn rejects_enum_constructor_arity_and_payload_type_mismatches() {
        for source in [
            "enum Result { Ok(Int) } fn main() -> Result { Result.Ok() }",
            "enum Result { Ok(Int) } fn main() -> Result { Result.Ok(\"wrong\") }",
            "enum Result { Ok(Int) } fn main() -> Result { Result.Ok(1, 2) }",
            "enum Message { Text(value: Str, code: Int) } fn main() -> Message { Message.Text(value: \"x\") }",
            "enum Message { Text(value: Str, code: Int) } fn main() -> Message { Message.Text(value: \"x\", code: 1, code: 2) }",
            "enum Message { Text(value: Str, code: Int) } fn main() -> Message { Message.Text(other: \"x\", code: 1) }",
            "enum Message { Text(value: Str, code: Int) } fn main() -> Message { Message.Text(value: \"x\", 1) }",
        ] {
            let parsed = parse(source);
            assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
            let checked = check(&parsed.module);
            let lowered = astra_ir::lower(&parsed.module);
            assert!(
                checked.has_errors() || !lowered.diagnostics.is_empty(),
                "accepted: {source}"
            );
        }
    }

    #[test]
    fn compares_enum_payloads_containing_nested_collection_values() {
        let source = r#"
enum Data {
    Values(List<Int>),
    Pair((Int, Str)),
    Table(Map<Str, Int>)
}
fn main() -> Int {
    if Data.Values([1, 2]) == Data.Values([1, 2]) and Data.Pair((42, "answer")) == Data.Pair((42, "answer")) and Data.Table(["answer": 42]) == Data.Table(["answer": 42]) { 42 } else { 0 }
}
"#;
        assert_eq!(run(source, "main", vec![]).unwrap(), Value::Int(42));
    }

    #[test]
    fn validates_nested_collection_types_inside_host_enum_payloads() {
        let source = "enum Data { Values(List<Int>) } fn main(value: Data) -> Int { 42 }";
        let valid = Value::Enum {
            enum_name: "Data".into(),
            variant: "Values".into(),
            payload: vec![Value::list(vec![Value::Int(1), Value::Int(2)])],
        };
        assert_eq!(run(source, "main", vec![valid]).unwrap(), Value::Int(42));
        let malformed = Value::Enum {
            enum_name: "Data".into(),
            variant: "Values".into(),
            payload: vec![Value::list(vec![Value::Int(1), Value::Bool(true)])],
        };
        assert!(run(source, "main", vec![malformed]).is_err());
    }

    #[test]
    fn supports_forward_declared_enum_payload_types() {
        let source = r"
enum Outer { Wrapped(Inner) }
enum Inner { Value(Int), Empty }
fn main() -> Int {
    match Outer.Wrapped(Inner.Value(42)) {
        Wrapped(Value(value)) => value,
        Wrapped(Empty) => 0
    }
}
";
        assert_eq!(run(source, "main", vec![]).unwrap(), Value::Int(42));
    }

    #[test]
    fn rejects_payload_variant_used_without_constructor_arguments() {
        let source = "enum Result { Ok(Int), Error } fn main() -> Result { Result.Ok }";
        let parsed = parse(source);
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        let lowered = astra_ir::lower(&parsed.module);
        assert!(
            !lowered.diagnostics.is_empty(),
            "payload-bearing variant was accepted without constructor arguments"
        );
    }

    #[test]
    fn rejects_malformed_host_enum_payloads_at_function_boundaries() {
        let source = "enum Result { Ok(Int), Error } fn main(value: Result) -> Int { 1 }";
        let wrong_type = Value::Enum {
            enum_name: "Result".into(),
            variant: "Ok".into(),
            payload: vec![Value::Bool(true)],
        };
        assert!(run(source, "main", vec![wrong_type]).is_err());
        let wrong_arity = Value::Enum {
            enum_name: "Result".into(),
            variant: "Ok".into(),
            payload: vec![],
        };
        assert!(run(source, "main", vec![wrong_arity]).is_err());
    }

    #[test]
    fn executes_named_record_constructors_and_field_access() {
        let source = r#"
type Point { x: Int, label: Str }
type Box { point: Point, active: Bool }
fn make() -> Point { Point(label: "answer", x: 42) }
fn main() -> Int {
    let point = make()
    let boxed = Box(active: true, point: point)
    if boxed.active { boxed.point.x } else { 0 }
}
"#;
        assert_eq!(run(source, "main", vec![]).unwrap(), Value::Int(42));
        assert_eq!(
            run(source, "make", vec![]).unwrap(),
            Value::Record {
                record_name: "Point".into(),
                fields: vec![Value::Int(42), Value::Str("answer".into())],
            }
        );
    }

    #[test]
    fn supports_forward_declared_and_enum_nested_record_fields() {
        let source = r"
type Envelope { result: Outcome }
enum Outcome { Answer(Int), Empty }
type Payload { envelope: Envelope }
fn main() -> Int {
    let payload = Payload(envelope: Envelope(result: Outcome.Answer(42)))
    match payload.envelope.result {
        Answer(value) => value,
        Empty => 0
    }
}
";
        assert_eq!(run(source, "main", vec![]).unwrap(), Value::Int(42));
    }

    #[test]
    fn interpolates_values_once_in_left_to_right_order() {
        let source = r#"fn main() -> Str { let number = 42 let flag = true "answer={number}, flag={flag}, literal={{ok}}" }"#;
        assert_eq!(
            run(source, "main", vec![]).unwrap(),
            Value::Str("answer=42, flag=true, literal={ok}".into())
        );
    }

    #[test]
    fn decodes_escapes_in_interpolated_text_segments() {
        let source = r#"fn main() -> Str { let name = "Astra" "hello\n{name}\t!" }"#;
        assert_eq!(
            run(source, "main", vec![]).unwrap(),
            Value::Str("hello\nAstra\t!".into())
        );
    }

    #[test]
    fn interpolates_nested_conditional_expression_with_brace_strings() {
        let source = r#"fn main() -> Str { "result={if true { \"}}\" } else { \"{{\" }}" }"#;
        assert_eq!(
            run(source, "main", vec![]).unwrap(),
            Value::Str("result=}".into())
        );
    }

    #[test]
    fn unescapes_braces_without_expression_segments() {
        let source = r#"fn main() -> Str { "{{literal}}" }"#;
        assert_eq!(
            run(source, "main", vec![]).unwrap(),
            Value::Str("{literal}".into())
        );
    }

    #[test]
    fn raw_and_multiline_string_literals_do_not_interpolate() {
        assert_eq!(
            run(r#"fn main() -> Str { r"{name}" }"#, "main", vec![]).unwrap(),
            Value::Str("{name}".into())
        );
        assert_eq!(
            run(r#"fn main() -> Str { """{name}""" }"#, "main", vec![]).unwrap(),
            Value::Str("{name}".into())
        );
    }

    #[test]
    fn rejects_unsupported_interpolation_types() {
        let source =
            "type Point { x: Int }\nfn main() -> Str { let point = Point(x: 1) \"{point}\" }";
        let parsed = astra_syntax::parse(source);
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        let checked = astra_sema::check(&parsed.module);
        assert!(
            checked
                .diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "E2075"),
            "{:?}",
            checked.diagnostics
        );
    }

    #[test]
    fn executes_record_field_defaults_and_generic_default_inference() {
        let source = "type Point { x: Int = 40 + 2, label: Str = \"default\", y: Int }\ntype Box<T> { value: T = 42 }\nfn main() -> Int { let point = Point(y: 0) let box = Box() point.x + box.value }";
        assert_eq!(run(source, "main", vec![]).unwrap(), Value::Int(84));
    }

    #[test]
    fn supports_record_values_inside_collections_and_enum_payloads() {
        let source = r"
type Point { x: Int, y: Int }
enum Shape { Dot(Point), Empty }
fn main() -> Int {
    let points = [Point(y: 22, x: 20), Point(x: 0, y: 0)]
    match Shape.Dot(points[0]) {
        Dot(point) => point.x + point.y,
        Empty => 0
    }
}
";
        assert_eq!(run(source, "main", vec![]).unwrap(), Value::Int(42));
    }

    #[test]
    fn compares_record_values_structurally_after_nominal_type_check() {
        let source = r"
type Point { x: Int, y: Int }
fn main() -> Int {
    if Point(x: 42, y: 0) == Point(y: 0, x: 42) { 42 } else { 0 }
}
";
        assert_eq!(run(source, "main", vec![]).unwrap(), Value::Int(42));
    }

    #[test]
    fn rejects_wrong_nominal_record_type_in_field_projection_bytecode() {
        let mut program = BytecodeProgram::default();
        program.records.insert(
            "Point".into(),
            astra_ir::RecordInfo {
                defaults: Vec::new(),
                fields: vec![astra_ir::RecordFieldInfo {
                    name: "x".into(),
                    ty: astra_ir::IrType::Int,
                }],
                generic_arguments: Vec::new(),
            },
        );
        program.functions.insert(
            "main".into(),
            BytecodeFunction {
                name: "main".into(),
                parameter_types: vec![],
                result_type: astra_ir::IrType::Int,
                local_count: 0,
                code: vec![
                    Instruction::Push(Value::Record {
                        record_name: "Other".into(),
                        fields: vec![Value::Int(42)],
                    }),
                    Instruction::RecordField {
                        record_name: "Point".into(),
                        index: 0,
                    },
                    Instruction::Return,
                ],
                instruction_spans: vec![Span::default(); 3],
            },
        );
        let error = Vm::new(program).run("main", vec![]).unwrap_err();
        assert!(error.0.contains("wrong nominal record type"), "{error}");
    }

    #[test]
    fn validates_host_record_identity_arity_and_nested_field_types() {
        let source = "type Point { x: Int, label: Str }\nfn score(point: Point) -> Int { point.x }";
        let valid = Value::Record {
            record_name: "Point".into(),
            fields: vec![Value::Int(42), Value::Str("answer".into())],
        };
        assert_eq!(run(source, "score", vec![valid]).unwrap(), Value::Int(42));

        for malformed in [
            Value::Record {
                record_name: "Other".into(),
                fields: vec![Value::Int(42), Value::Str("answer".into())],
            },
            Value::Record {
                record_name: "Point".into(),
                fields: vec![Value::Int(42)],
            },
            Value::Record {
                record_name: "Point".into(),
                fields: vec![Value::Bool(true), Value::Str("answer".into())],
            },
        ] {
            assert!(run(source, "score", vec![malformed]).is_err());
        }

        let nested_source = "type Point { x: Int }\ntype Box { point: Point }\nfn score(value: Box) -> Int { value.point.x }";
        let malformed_nested = Value::Record {
            record_name: "Box".into(),
            fields: vec![Value::Record {
                record_name: "Point".into(),
                fields: vec![Value::Bool(true)],
            }],
        };
        assert!(run(nested_source, "score", vec![malformed_nested]).is_err());
    }

    #[test]
    fn executes_closure_with_capture_by_value_snapshot() {
        let source = "fn main() -> Int { var base = 40\n let add = (value: Int) => base + value\n base = 100\n add(2) }";
        assert_eq!(run(source, "main", vec![]).unwrap(), Value::Int(42));
    }

    #[test]
    fn executes_contextually_typed_lambdas_in_arguments_annotations_and_returns() {
        let source = "fn apply(operation: fn(Int) -> Int) -> Int { operation(2) }\nfn make() -> fn(Int) -> Int { (value) => value + 40 }\nfn main() -> Int { let local: fn(Int) -> Int = (value) => value + 1\n let returned = make()\n apply((value) => local(value) + returned(0) - 1) }";
        assert_eq!(run(source, "main", vec![]).unwrap(), Value::Int(42));
    }

    #[test]
    fn return_statements_exit_their_own_lambda() {
        let source = "fn main() -> Int { let direct = (value: Int) => { return value + 40 }\n let branched = (value: Int) => { if value > 0 { return value + 39 } else { return value + 38 } }\n direct(2) + branched(0) - 40 }";
        assert_eq!(run(source, "main", vec![]).unwrap(), Value::Int(40));
    }

    #[test]
    fn infers_lambda_parameters_through_conditional_function_results() {
        let source = "fn choose(flag: Bool) -> fn(Int) -> Int { if flag { (value) => value + 1 } else { (value) => value + 2 } }\nfn main() -> Int { let operation = choose(true)\n operation(41) }";
        assert_eq!(run(source, "main", vec![]).unwrap(), Value::Int(42));
    }

    #[test]
    fn tracked_collection_clones_share_until_mutation_then_detach() {
        let mut original = Tracked::untracked(vec![Value::Int(1), Value::Int(2)]);
        let mut cloned = original.clone();

        assert!(Rc::ptr_eq(&original.value, &cloned.value));
        cloned[0] = Value::Int(99);
        assert!(!Rc::ptr_eq(&original.value, &cloned.value));
        assert_eq!(original[0], Value::Int(1));
        assert_eq!(cloned[0], Value::Int(99));

        original[1] = Value::Int(42);
        assert_eq!(cloned[1], Value::Int(2));
    }

    #[test]
    fn nested_tracked_collection_clones_detach_independently() {
        let original = Tracked::untracked(vec![Value::list(vec![Value::Int(1)])]);
        let mut cloned = original.clone();

        let Value::List(inner) = &mut cloned[0] else {
            panic!("expected nested list");
        };
        inner[0] = Value::Int(42);

        let Value::List(inner_original) = &original[0] else {
            panic!("expected original nested list");
        };
        let Value::List(inner_cloned) = &cloned[0] else {
            panic!("expected cloned nested list");
        };
        assert_eq!(inner_original[0], Value::Int(1));
        assert_eq!(inner_cloned[0], Value::Int(42));
    }
    #[test]
    fn map_set_and_tuple_clones_preserve_value_semantics() {
        let original_map: Tracked<BTreeMap<MapKey, Value>> =
            Tracked::untracked(BTreeMap::from([(MapKey::Int(1), Value::Int(2))]));
        let mut cloned_map = original_map.clone();
        cloned_map.insert(MapKey::Int(1), Value::Int(99));
        assert_eq!(original_map.get(&MapKey::Int(1)), Some(&Value::Int(2)));
        assert_eq!(cloned_map.get(&MapKey::Int(1)), Some(&Value::Int(99)));

        let original_set = Tracked::untracked(BTreeSet::from([MapKey::Int(1)]));
        let mut cloned_set = original_set.clone();
        cloned_set.insert(MapKey::Int(2));
        assert!(!original_set.contains(&MapKey::Int(2)));
        assert!(cloned_set.contains(&MapKey::Int(2)));

        let Value::Tuple(original_tuple) = Value::tuple(vec![Value::Int(1)]) else {
            panic!("expected tuple value");
        };
        let mut cloned_tuple = original_tuple.clone();
        cloned_tuple[0] = Value::Int(42);
        assert_eq!(original_tuple[0], Value::Int(1));
        assert_eq!(cloned_tuple[0], Value::Int(42));
    }
    #[test]
    fn captures_collection_values_as_independent_snapshots() {
        let source = "fn main() -> Int { var values = [40]\n let read = () => values[0] + 2\n values[0] = 100\n read() }";
        assert_eq!(run(source, "main", vec![]).unwrap(), Value::Int(42));
    }

    #[test]
    fn dropping_returned_closure_releases_captured_vm_collections() {
        let source = "fn main() -> fn() -> Int { let values = [42]\n () => values[0] }";
        let parsed = parse(source);
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        let checked = check(&parsed.module);
        assert!(!checked.has_errors(), "{:?}", checked.diagnostics);
        let ir = astra_ir::lower(&parsed.module);
        assert!(ir.diagnostics.is_empty(), "{:?}", ir.diagnostics);
        let vm = Vm::new(compile(&ir.program));
        let stats = vm.run_and_drop_with_stats("main", vec![]).unwrap();
        assert_eq!(stats.live_collection_allocations, 0);
    }

    #[test]
    fn returns_nested_closure_with_independent_value_captures() {
        let source = "fn main() -> Int { let base = 40\n let make = (offset: Int) => { let add = (value: Int) => base + offset + value\n add }\n let add_two = make(1)\n add_two(1) }";
        assert_eq!(run(source, "main", vec![]).unwrap(), Value::Int(42));
    }

    #[test]
    fn passes_captured_closure_through_typed_function_parameter() {
        let source = "fn apply(f: fn(Int) -> Int) -> Int { f(2) }\nfn main() -> Int { let base = 40\n let add = (value: Int) => base + value\n apply(add) }";
        assert_eq!(run(source, "main", vec![]).unwrap(), Value::Int(42));
    }

    #[test]
    fn executes_non_capturing_closure_with_explicit_parameter_type() {
        let parsed = parse("fn main() -> Int { let add = (value: Int) => value + 1\n add(2) }");
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        let checked = check(&parsed.module);
        assert!(!checked.has_errors(), "{:?}", checked.diagnostics);
        let ir = astra_ir::lower(&parsed.module);
        assert!(ir.diagnostics.is_empty(), "{:?}", ir.diagnostics);
        let vm = Vm::new(compile(&ir.program));
        assert_eq!(vm.run("main", vec![]).unwrap(), Value::Int(3));
    }

    #[test]
    fn reports_deterministic_per_run_instruction_and_collection_accounting() {
        let source = "fn main() -> List<Int> { [1, 2, 3] }";
        let parsed = parse(source);
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        let checked = check(&parsed.module);
        assert!(!checked.has_errors(), "{:?}", checked.diagnostics);
        let ir = astra_ir::lower(&parsed.module);
        assert!(ir.diagnostics.is_empty(), "{:?}", ir.diagnostics);
        let vm = Vm::new(compile(&ir.program));

        let (first_value, first_stats) = vm.run_with_stats("main", vec![]).unwrap();
        let (second_value, second_stats) = vm.run_with_stats("main", vec![]).unwrap();
        assert_eq!(
            first_value,
            Value::list(vec![Value::Int(1), Value::Int(2), Value::Int(3)])
        );
        assert_eq!(second_value, first_value);
        assert_eq!(first_stats.collection_elements_allocated, 3);
        assert_eq!(first_stats.live_collection_allocations, 1);
        assert_eq!(
            second_stats, first_stats,
            "each invocation starts with a fresh budget"
        );
        assert!(first_stats.instructions_executed > 0);
        let dropped_stats = vm.run_and_drop_with_stats("main", vec![]).unwrap();
        assert_eq!(dropped_stats.live_collection_allocations, 0);
    }

    #[test]
    fn tracked_vm_collections_are_released_on_success_and_runtime_failure() {
        let source = r#"
fn transient() -> Int {
    let values = [1, 2, 3]
    let lookup = ["a": values[0]]
    let pair = (lookup["a"], values[1])
    pair[0] + pair[1]
}
fn fail_runtime() -> Int {
    let values = [1, 2]
    values[9]
}
"#;
        let parsed = parse(source);
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        let checked = check(&parsed.module);
        assert!(!checked.has_errors(), "{:?}", checked.diagnostics);
        let ir = astra_ir::lower(&parsed.module);
        assert!(ir.diagnostics.is_empty(), "{:?}", ir.diagnostics);
        let vm = Vm::new(compile(&ir.program));

        let stats = vm.run_and_drop_with_stats("transient", vec![]).unwrap();
        assert_eq!(stats.live_collection_allocations, 0);
        assert!(stats.collection_elements_allocated >= 6);

        let error = vm
            .run_and_drop_with_stats("fail_runtime", vec![])
            .unwrap_err();
        assert!(error.0.contains("list index out of bounds"));
    }

    #[test]
    fn validates_generic_record_identity_and_substituted_field_types_at_host_boundary() {
        let records = BTreeMap::from([
            (
                "Box<Int>".into(),
                astra_ir::RecordInfo {
                    defaults: Vec::new(),
                    fields: vec![astra_ir::RecordFieldInfo {
                        name: "value".into(),
                        ty: astra_ir::IrType::Int,
                    }],
                    generic_arguments: vec![astra_ir::IrType::Int],
                },
            ),
            (
                "Box<Str>".into(),
                astra_ir::RecordInfo {
                    defaults: Vec::new(),
                    fields: vec![astra_ir::RecordFieldInfo {
                        name: "value".into(),
                        ty: astra_ir::IrType::Str,
                    }],
                    generic_arguments: vec![astra_ir::IrType::Str],
                },
            ),
        ]);
        let expected = astra_ir::IrType::Record("Box<Int>".into());
        let valid = Value::Record {
            record_name: "Box<Int>".into(),
            fields: vec![Value::Int(42)],
        };
        assert!(validate_value_with_records(&valid, &expected, &BTreeMap::new(), &records).is_ok());
        let wrong_identity = Value::Record {
            record_name: "Box<Str>".into(),
            fields: vec![Value::Str("wrong".into())],
        };
        assert!(
            validate_value_with_records(&wrong_identity, &expected, &BTreeMap::new(), &records)
                .is_err()
        );
        let wrong_payload = Value::Record {
            record_name: "Box<Int>".into(),
            fields: vec![Value::Str("wrong".into())],
        };
        assert!(
            validate_value_with_records(&wrong_payload, &expected, &BTreeMap::new(), &records)
                .is_err()
        );
    }

    #[test]
    fn validates_nested_generic_record_identity_at_host_boundary() {
        let nested_records = BTreeMap::from([
            (
                "Box<List<Int>>".into(),
                astra_ir::RecordInfo {
                    defaults: Vec::new(),
                    fields: vec![astra_ir::RecordFieldInfo {
                        name: "value".into(),
                        ty: astra_ir::IrType::List(Box::new(astra_ir::IrType::Int)),
                    }],
                    generic_arguments: vec![astra_ir::IrType::List(Box::new(
                        astra_ir::IrType::Int,
                    ))],
                },
            ),
            (
                "Envelope<Int>".into(),
                astra_ir::RecordInfo {
                    defaults: Vec::new(),
                    fields: vec![astra_ir::RecordFieldInfo {
                        name: "payload".into(),
                        ty: astra_ir::IrType::Record("Box<List<Int>>".into()),
                    }],
                    generic_arguments: vec![astra_ir::IrType::Int],
                },
            ),
        ]);
        let nested_expected = astra_ir::IrType::Record("Envelope<Int>".into());
        let nested_valid = Value::Record {
            record_name: "Envelope<Int>".into(),
            fields: vec![Value::Record {
                record_name: "Box<List<Int>>".into(),
                fields: vec![Value::list(vec![Value::Int(42)])],
            }],
        };
        assert!(
            validate_value_with_records(
                &nested_valid,
                &nested_expected,
                &BTreeMap::new(),
                &nested_records,
            )
            .is_ok()
        );
        let nested_wrong_identity = Value::Record {
            record_name: "Envelope<Int>".into(),
            fields: vec![Value::Record {
                record_name: "Box<List<Str>>".into(),
                fields: vec![Value::list(vec![Value::Str("wrong".into())])],
            }],
        };
        assert!(
            validate_value_with_records(
                &nested_wrong_identity,
                &nested_expected,
                &BTreeMap::new(),
                &nested_records,
            )
            .is_err()
        );
    }

    #[test]
    fn validates_nested_host_values_without_recursive_calls() {
        let mut value = Value::Int(7);
        let mut ty = astra_ir::IrType::Int;
        for _ in 0..1_024 {
            value = Value::list(vec![value]);
            ty = astra_ir::IrType::List(Box::new(ty));
        }
        assert!(validate_value(&value, &ty, &BTreeMap::new()).is_ok());

        let too_deep_value = Value::list(vec![value]);
        let too_deep_type = astra_ir::IrType::List(Box::new(ty));
        assert!(
            validate_value(&too_deep_value, &too_deep_type, &BTreeMap::new())
                .unwrap_err()
                .0
                .contains("validation depth limit")
        );
    }

    #[test]
    fn enforces_host_value_node_limit_before_expanding_large_collections() {
        let list_type = astra_ir::IrType::List(Box::new(astra_ir::IrType::Int));
        let at_limit = Value::list(vec![Value::Int(1); 999_999]);
        assert!(validate_value(&at_limit, &list_type, &BTreeMap::new()).is_ok());

        let over_limit = Value::list(vec![Value::Int(1); 1_000_000]);
        let error = validate_value(&over_limit, &list_type, &BTreeMap::new()).unwrap_err();
        assert!(
            error.0.contains("validation node limit"),
            "unexpected error: {error}"
        );
    }

    #[test]
    fn validates_nested_map_values_and_rejects_malformed_host_keys() {
        let nested = Value::map(
            [(
                MapKey::Str("items".into()),
                Value::list(vec![Value::Int(1), Value::Int(2)]),
            )]
            .into(),
        );
        let nested_type = astra_ir::IrType::Map(
            Box::new(astra_ir::IrType::Str),
            Box::new(astra_ir::IrType::List(Box::new(astra_ir::IrType::Int))),
        );
        assert!(validate_value(&nested, &nested_type, &BTreeMap::new()).is_ok());

        let malformed = Value::map([(MapKey::Bool(true), Value::Int(1))].into());
        let expected = astra_ir::IrType::Map(
            Box::new(astra_ir::IrType::Str),
            Box::new(astra_ir::IrType::Int),
        );
        assert!(
            validate_value(&malformed, &expected, &BTreeMap::new())
                .unwrap_err()
                .0
                .contains("does not match parameter type")
        );
    }

    #[test]
    fn executes_assertions_and_reports_failed_assertions() {
        assert_eq!(
            run("fn ok() -> Int { assert 6 * 7 == 42\n 42 }", "ok", vec![]).unwrap(),
            Value::Int(42)
        );
        let error = run("fn bad() { assert false }", "bad", vec![]).unwrap_err();
        assert!(error.0.contains("assertion failed"));
    }

    fn run_bytecode(instructions: Vec<Instruction>, local_count: usize) -> Result<Value, VmError> {
        let function = BytecodeFunction {
            name: "main".into(),
            parameter_types: Vec::new(),
            result_type: astra_ir::IrType::Unit,
            local_count,
            instruction_spans: vec![Span::default(); instructions.len()],
            code: instructions,
        };
        Vm::new(BytecodeProgram {
            functions: BTreeMap::from([("main".into(), function)]),
            ..BytecodeProgram::default()
        })
        .run("main", Vec::new())
    }

    #[test]
    fn constructs_sets_with_unique_deterministically_ordered_primitive_values() {
        let value = run_bytecode(
            vec![
                Instruction::Push(Value::Int(3)),
                Instruction::Push(Value::Int(1)),
                Instruction::Push(Value::Int(3)),
                Instruction::Push(Value::Int(2)),
                Instruction::MakeSet(4),
                Instruction::Return,
            ],
            0,
        )
        .unwrap();
        assert_eq!(
            value,
            Value::set(BTreeSet::from([
                MapKey::Int(1),
                MapKey::Int(2),
                MapKey::Int(3),
            ]))
        );
    }

    #[test]
    fn set_insert_is_idempotent_and_remove_reports_membership() {
        let value = run_bytecode(
            vec![
                Instruction::Push(Value::Int(5)),
                Instruction::MakeSet(1),
                Instruction::Store(0),
                Instruction::Push(Value::Int(5)),
                Instruction::SetInsert(0),
                Instruction::Push(Value::Int(5)),
                Instruction::SetRemove(0),
                Instruction::Return,
            ],
            1,
        )
        .unwrap();
        assert_eq!(value, Value::Bool(true));
    }

    #[test]
    fn validates_set_element_types_at_function_boundaries() {
        let function = BytecodeFunction {
            name: "identity".into(),
            parameter_types: vec![astra_ir::IrType::Set(Box::new(astra_ir::IrType::Int))],
            result_type: astra_ir::IrType::Set(Box::new(astra_ir::IrType::Int)),
            local_count: 1,
            code: vec![Instruction::Load(0), Instruction::Return],
            instruction_spans: vec![Span::default(); 2],
        };
        let vm = Vm::new(BytecodeProgram {
            functions: BTreeMap::from([("identity".into(), function)]),
            ..BytecodeProgram::default()
        });
        let valid = Value::set(BTreeSet::from([MapKey::Int(1), MapKey::Int(2)]));
        assert_eq!(vm.run("identity", vec![valid.clone()]).unwrap(), valid);
        let invalid = Value::set(BTreeSet::from([MapKey::Str("not an Int".into())]));
        assert!(vm.run("identity", vec![invalid]).is_err());
    }

    #[test]
    fn set_membership_and_iteration_use_sorted_snapshots() {
        let value = run_bytecode(
            vec![
                Instruction::Push(Value::Int(3)),
                Instruction::Push(Value::Int(1)),
                Instruction::Push(Value::Int(2)),
                Instruction::MakeSet(3),
                Instruction::Push(Value::Int(2)),
                Instruction::SetContains,
                Instruction::Return,
            ],
            0,
        )
        .unwrap();
        assert_eq!(value, Value::Bool(true));

        let snapshot = run_bytecode(
            vec![
                Instruction::Push(Value::Str("z".into())),
                Instruction::Push(Value::Str("a".into())),
                Instruction::Push(Value::Str("m".into())),
                Instruction::MakeSet(3),
                Instruction::SetValues,
                Instruction::Return,
            ],
            0,
        )
        .unwrap();
        assert_eq!(
            snapshot,
            Value::list(vec![
                Value::Str("a".into()),
                Value::Str("m".into()),
                Value::Str("z".into()),
            ])
        );
    }

    #[test]
    fn constructs_sets_from_lists_and_iterates_unique_sorted_members() {
        let source = r"
            fn main() -> Int {
                let values = Set.from([3, 1, 3, 2, 1])
                var total = 0
                for value in values { total += value }
                total
            }
        ";
        assert_eq!(run(source, "main", vec![]).unwrap(), Value::Int(6));
    }

    #[test]
    fn set_instance_methods_insert_check_and_remove_members() {
        let source = r"
            fn main() -> Bool {
                var values = Set.from([2, 3, 2])
                values.insert(1)
                values.contains(1)
            }
        ";
        assert_eq!(run(source, "main", vec![]).unwrap(), Value::Bool(true));
    }

    #[test]
    fn set_from_empty_list_and_immutable_membership_work_at_runtime() {
        let source = r"
            fn main() -> Bool {
                let empty: List<Int> = []
                let values = Set.from(empty)
                values.contains(1) == false
            }
        ";
        assert_eq!(run(source, "main", vec![]).unwrap(), Value::Bool(true));
    }

    #[test]
    fn set_remove_returns_true_only_for_an_existing_member() {
        let source = "fn main() -> Bool { var values = Set.from([2, 3])\n values.remove(2) }";
        assert_eq!(run(source, "main", vec![]).unwrap(), Value::Bool(true));
    }

    #[test]
    fn set_remove_returns_false_for_a_missing_member_and_duplicate_insert_is_a_noop() {
        let source = r"
            fn main() -> Bool {
                var values = Set.from([4])
                values.insert(4)
                values.remove(9) == false
            }
        ";
        let parsed = parse(source);
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        let ir = astra_ir::lower(&parsed.module);
        assert!(ir.diagnostics.is_empty(), "{:?}", ir.diagnostics);
        // One source-list element plus one unique set member; duplicate insertion and
        // removing an absent member must not allocate another collection element.
        let vm = Vm::new(compile(&ir.program)).with_collection_element_limit(2);
        assert_eq!(vm.run("main", vec![]).unwrap(), Value::Bool(true));
    }

    #[test]
    fn set_construction_obeys_allocation_byte_budget_and_releases_partial_values() {
        let parsed = parse("fn build() { let values = Set.from([\"a\", \"bb\"]) }");
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        let ir = astra_ir::lower(&parsed.module);
        assert!(ir.diagnostics.is_empty(), "{:?}", ir.diagnostics);
        let program = compile(&ir.program);
        let (_, stats) = Vm::new(program.clone())
            .run_with_stats("build", vec![])
            .unwrap();
        assert!(stats.allocation_bytes > 0);
        let exact = Vm::new(program.clone()).with_allocation_byte_limit(stats.allocation_bytes);
        let exact_stats = exact.run_and_drop_with_stats("build", vec![]).unwrap();
        assert_eq!(exact_stats.allocation_bytes, stats.allocation_bytes);
        assert_eq!(exact_stats.live_collection_allocations, 0);

        let short = Vm::new(program).with_allocation_byte_limit(stats.allocation_bytes - 1);
        let error = short.run_and_drop_with_stats("build", vec![]).unwrap_err();
        assert!(error.0.contains("allocation byte limit"), "{error}");
        assert!(!error.0.contains("VM leaked"), "{error}");
    }

    #[test]
    fn set_insertion_obeys_allocation_byte_budget_and_releases_values() {
        let parsed = parse(
            "fn build() { let empty: List<Str> = []\n var values = Set.from(empty)\n values.insert(\"new\") }",
        );
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        let ir = astra_ir::lower(&parsed.module);
        assert!(ir.diagnostics.is_empty(), "{:?}", ir.diagnostics);
        let program = compile(&ir.program);
        let (_, stats) = Vm::new(program.clone())
            .run_with_stats("build", vec![])
            .unwrap();
        assert!(stats.allocation_bytes > 0);

        let exact = Vm::new(program.clone()).with_allocation_byte_limit(stats.allocation_bytes);
        let exact_stats = exact.run_and_drop_with_stats("build", vec![]).unwrap();
        assert_eq!(exact_stats.allocation_bytes, stats.allocation_bytes);
        assert_eq!(exact_stats.live_collection_allocations, 0);

        let short = Vm::new(program).with_allocation_byte_limit(stats.allocation_bytes - 1);
        let error = short.run_and_drop_with_stats("build", vec![]).unwrap_err();
        assert!(error.0.contains("allocation byte limit"), "{error}");
        assert!(!error.0.contains("VM leaked"), "{error}");
    }

    #[test]
    fn set_equality_is_independent_of_construction_order() {
        let source = "fn main() -> Bool { Set.from([3, 1, 2]) == Set.from([2, 3, 1]) }";
        assert_eq!(run(source, "main", vec![]).unwrap(), Value::Bool(true));
    }

    #[test]
    fn iterates_map_entries_as_ordered_key_value_tuples() {
        let source = r#"
            fn main() -> Int {
                let values: Map<Str, Int> = ["z": 1, "a": 40, "m": 1]
                var total = 0
                var first = 0
                for entry in values {
                    if first == 0 { first = entry[1] }
                    total += entry[1]
                }
                total + first
            }
        "#;
        assert_eq!(run(source, "main", vec![]).unwrap(), Value::Int(82));
    }

    #[test]
    fn iterates_empty_maps_and_honors_nested_loop_control() {
        let source = r"
            fn main() -> Int {
                let empty: Map<Int, Int> = [:]
                var count = 0
                for entry in empty { count += 100 }
                let values: Map<Int, Int> = [3: 30, 1: 10, 2: 20]
                for entry in values {
                    if entry[0] == 2 { continue }
                    count += entry[1]
                    if entry[0] == 3 { break }
                }
                count
            }
        ";
        assert_eq!(run(source, "main", vec![]).unwrap(), Value::Int(40));
    }

    #[test]
    fn map_iteration_uses_a_snapshot_when_the_map_is_mutated() {
        let source = r"
            fn main() -> Int {
                var values: Map<Int, Int> = [1: 10, 2: 20]
                var total = 0
                for entry in values {
                    total += entry[1]
                    values[entry[0] + 2] = 15
                }
                total + values[3]
            }
        ";
        assert_eq!(run(source, "main", vec![]).unwrap(), Value::Int(45));
    }

    #[test]
    fn builds_and_indexes_maps_with_supported_key_types() {
        let source = "fn lookup() -> Int { let values = [\"answer\": 42, \"other\": 7]\n values[\"answer\"] }";
        assert_eq!(run(source, "lookup", vec![]).unwrap(), Value::Int(42));
        let empty = "fn empty() -> Int { let values: Map<Str, Int> = [:]\n values[\"missing\"] }";
        assert!(
            run(empty, "empty", vec![])
                .unwrap_err()
                .0
                .contains("map key not found")
        );
        assert_eq!(
            run(
                "fn int_key() -> Int { let m = [1: 5]\n m[1] }",
                "int_key",
                vec![]
            )
            .unwrap(),
            Value::Int(5)
        );
        assert_eq!(
            run(
                "fn bool_key() -> Int { let m = [true: 6]\n m[true] }",
                "bool_key",
                vec![]
            )
            .unwrap(),
            Value::Int(6)
        );
        let mixed = parse("fn bad() -> Int { let m = [1: 2, \"two\": 3]\n 0 }");
        assert_eq!(astra_ir::lower(&mixed.module).diagnostics.len(), 1);
        let unsupported_key = parse("fn bad(values: Map<Float, Int>) -> Int { 0 }");
        assert_eq!(
            astra_ir::lower(&unsupported_key.module).diagnostics.len(),
            1
        );
    }

    #[test]
    fn inserts_and_replaces_map_entries_through_mutable_bindings() {
        let source = "fn update() -> Int { var values: Map<Str, Int> = [:]\n values[\"answer\"] = 7\n values[\"answer\"] = 42\n values[\"answer\"] }";
        assert_eq!(run(source, "update", vec![]).unwrap(), Value::Int(42));
        let integer_key =
            "fn update() -> Int { var values: Map<Int, Int> = [:]\n values[1] = 9\n values[1] }";
        assert_eq!(run(integer_key, "update", vec![]).unwrap(), Value::Int(9));
    }

    #[test]
    fn decodes_quoted_and_raw_string_literals() {
        assert_eq!(
            run("fn quoted() -> Str { \"astra\\npath\" }", "quoted", vec![]).unwrap(),
            Value::Str("astra\npath".into())
        );
        assert_eq!(
            run("fn raw() -> Str { r\"a\\nb\" }", "raw", vec![]).unwrap(),
            Value::Str("a\\nb".into())
        );
    }

    #[test]
    fn validates_map_parameter_key_and_value_types() {
        let source = "fn lookup(values: Map<Str, Int>) -> Int { values[\"x\"] }";
        let good = Value::map(
            [(MapKey::Str("x".into()), Value::Int(9))]
                .into_iter()
                .collect(),
        );
        assert_eq!(run(source, "lookup", vec![good]).unwrap(), Value::Int(9));
        let bad = Value::map([(MapKey::Int(1), Value::Bool(true))].into_iter().collect());
        assert!(
            run(source, "lookup", vec![bad])
                .unwrap_err()
                .0
                .contains("argument type mismatch")
        );
    }

    #[test]
    fn builds_and_indexes_heterogeneous_tuples() {
        let source = "fn tuple_value() -> Bool { let pair = (7, true)\n pair[1] }";
        assert_eq!(
            run(source, "tuple_value", vec![]).unwrap(),
            Value::Bool(true)
        );
    }

    #[test]
    fn accepts_and_validates_tuple_parameters() {
        let source = "fn second(pair: (Int, Str)) -> Str { pair[1] }";
        assert_eq!(
            run(
                source,
                "second",
                vec![Value::tuple(vec![Value::Int(1), Value::Str("ok".into())])]
            )
            .unwrap(),
            Value::Str("ok".into())
        );
        assert!(
            run(
                source,
                "second",
                vec![Value::tuple(vec![
                    Value::Str("wrong".into()),
                    Value::Int(2)
                ])]
            )
            .unwrap_err()
            .0
            .contains("argument type mismatch")
        );
    }

    #[test]
    fn supports_dynamic_indexing_for_homogeneous_tuples_only() {
        let homogeneous = "fn get(pair: (Int, Int, Int), i: Int) -> Int { pair[i] }";
        let tuple = Value::tuple(vec![Value::Int(4), Value::Int(8), Value::Int(12)]);
        assert_eq!(
            run(homogeneous, "get", vec![tuple.clone(), Value::Int(1)]).unwrap(),
            Value::Int(8)
        );
        assert!(
            run(homogeneous, "get", vec![tuple.clone(), Value::Int(-1)])
                .unwrap_err()
                .0
                .contains("tuple index out of bounds")
        );
        assert!(
            run(homogeneous, "get", vec![tuple, Value::Int(3)])
                .unwrap_err()
                .0
                .contains("tuple index out of bounds")
        );

        let heterogeneous = "fn get(pair: (Int, Bool), i: Int) -> Int { pair[i] }";
        let parsed = parse(heterogeneous);
        assert_eq!(astra_sema::check(&parsed.module).diagnostics.len(), 1);
    }

    #[test]
    fn rejects_out_of_range_tuple_literal_index() {
        let source = "fn get(pair: (Int, Int)) -> Int { pair[2] }";
        let parsed = parse(source);
        let ir = astra_ir::lower(&parsed.module);
        assert_eq!(ir.diagnostics.len(), 1);
    }

    #[test]
    fn builds_and_indexes_typed_lists() {
        let source = "fn second() -> Int { let values = [10, 20, 30]\n values[1] }";
        assert_eq!(run(source, "second", vec![]).unwrap(), Value::Int(20));
    }

    #[test]
    fn iterates_list_values_and_supports_continue_and_break() {
        let source = "fn sum(values: List<Int>) -> Int { var total = 0\n for value in values { if value == 2 { continue }\n if value == 5 { break }\n total = total + value }\n total }";
        assert_eq!(
            run(
                source,
                "sum",
                vec![Value::list(vec![
                    Value::Int(1),
                    Value::Int(2),
                    Value::Int(3),
                    Value::Int(5),
                    Value::Int(9)
                ])]
            )
            .unwrap(),
            Value::Int(4)
        );
    }

    #[test]
    fn iterates_an_empty_typed_list_without_entering_loop() {
        let source = "fn sum() -> Int { let values: List<Int> = []\n var total = 8\n for value in values { total = total + value }\n total }";
        assert_eq!(run(source, "sum", vec![]).unwrap(), Value::Int(8));
    }

    #[test]
    fn mutates_list_elements_through_mutable_bindings() {
        let source = "fn update() -> Int { var values = [1, 2, 3]\n values[1] = 42\n values[1] }";
        assert_eq!(run(source, "update", vec![]).unwrap(), Value::Int(42));
    }

    #[test]
    fn rejects_out_of_bounds_list_mutation() {
        let source = "fn update() { var values = [1]\n values[1] = 42 }";
        assert!(
            run(source, "update", vec![])
                .unwrap_err()
                .0
                .contains("list index out of bounds")
        );
    }

    #[test]
    fn validates_list_element_types_at_function_boundaries() {
        let source = "fn first(values: List<Int>) -> Int { values[0] }";
        let error = run(
            source,
            "first",
            vec![Value::list(vec![Value::Str("wrong".into())])],
        )
        .unwrap_err();
        assert!(error.0.contains("argument type mismatch"));
    }

    #[test]
    fn supports_nested_list_values() {
        let source = "fn nested() -> Int { let values = [[1, 2], [3, 4]]\n values[1][0] }";
        assert_eq!(run(source, "nested", vec![]).unwrap(), Value::Int(3));
    }

    #[test]
    fn rejects_out_of_bounds_list_index() {
        let source = "fn second() -> Int { let values = [10]\n values[1] }";
        assert!(
            run(source, "second", vec![])
                .unwrap_err()
                .0
                .contains("list index out of bounds")
        );
    }

    #[test]
    fn executes_arithmetic_and_local_bindings() {
        let value = run(
            "fn add(a: Int, b: Int) -> Int { let total = a + b\n total }",
            "add",
            vec![Value::Int(19), Value::Int(23)],
        )
        .unwrap();
        assert_eq!(value, Value::Int(42));
    }
    #[test]
    fn executes_both_if_expression_branches() {
        let source = "fn choose(flag: Bool) -> Int { if flag { 42 } else { 7 } }";
        assert_eq!(
            run(source, "choose", vec![Value::Bool(true)]).unwrap(),
            Value::Int(42)
        );
        assert_eq!(
            run(source, "choose", vec![Value::Bool(false)]).unwrap(),
            Value::Int(7)
        );
    }

    #[test]
    fn stops_unbounded_while_loop_at_instruction_budget() {
        let parsed = parse("fn spin() -> Int { while true { }\n 1 }");
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        let checked = check(&parsed.module);
        assert!(!checked.has_errors(), "{:?}", checked.diagnostics);
        let ir = astra_ir::lower(&parsed.module);
        assert!(ir.diagnostics.is_empty(), "{:?}", ir.diagnostics);
        let vm = Vm::new(compile(&ir.program)).with_instruction_limit(20);
        assert!(
            vm.run("spin", vec![])
                .unwrap_err()
                .0
                .contains("instruction execution limit")
        );
    }

    #[test]
    fn executes_while_loop_with_mutable_counter() {
        let source =
            "fn count() -> Int { var total = 0\n while total < 42 { total = total + 1 }\n total }";
        assert_eq!(run(source, "count", vec![]).unwrap(), Value::Int(42));
    }

    #[test]
    fn executes_exclusive_integer_for_range() {
        let source =
            "fn sum() -> Int { var total = 0\n for i in 0..5 { total = total + i }\n total }";
        assert_eq!(run(source, "sum", vec![]).unwrap(), Value::Int(10));
    }

    #[test]
    fn empty_exclusive_range_skips_body() {
        let source =
            "fn sum() -> Int { var total = 7\n for i in 5..2 { total = total + i }\n total }";
        assert_eq!(run(source, "sum", vec![]).unwrap(), Value::Int(7));
    }

    #[test]
    fn inclusive_range_at_integer_max_does_not_overflow_after_last_item() {
        let source = "fn last() -> Int { var result = 0\n for i in 9223372036854775807..=9223372036854775807 { result = i }\n result }";
        assert_eq!(run(source, "last", vec![]).unwrap(), Value::Int(i64::MAX));
    }

    #[test]
    fn executes_inclusive_integer_for_range() {
        let source =
            "fn sum() -> Int { var total = 0\n for i in 1..=5 { total = total + i }\n total }";
        assert_eq!(run(source, "sum", vec![]).unwrap(), Value::Int(15));
    }

    #[test]
    fn for_loop_continue_runs_increment_and_break_exits_loop() {
        let source = "fn sum() -> Int { var total = 0\n for i in 0..10 { if i == 2 { continue }\n if i == 6 { break }\n total = total + i }\n total }";
        assert_eq!(run(source, "sum", vec![]).unwrap(), Value::Int(13));
    }

    #[test]
    fn nested_for_loop_uses_independent_bindings() {
        let source = "fn count() -> Int { var total = 0\n for i in 0..3 { for j in 0..2 { total = total + i + j } }\n total }";
        assert_eq!(run(source, "count", vec![]).unwrap(), Value::Int(9));
    }

    #[test]
    fn for_loop_binding_is_scoped_to_loop_body() {
        let parsed = parse("fn invalid() -> Int { for i in 0..2 { }\n i }");
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        let ir = astra_ir::lower(&parsed.module);
        assert!(
            ir.diagnostics
                .iter()
                .any(|diagnostic| diagnostic.code == "E3004"),
            "{:?}",
            ir.diagnostics
        );
    }

    #[test]
    fn break_exits_only_the_innermost_loop() {
        let source = "fn count() -> Int { var total = 0\n while total < 100 { total = total + 1\n if total == 42 { break } }\n total }";
        assert_eq!(run(source, "count", vec![]).unwrap(), Value::Int(42));
    }

    #[test]
    fn continue_jumps_to_the_next_loop_condition() {
        let source = "fn sum() -> Int { var i = 0\n var total = 0\n while i < 6 { i = i + 1\n if i == 3 { continue }\n total = total + i }\n total }";
        assert_eq!(run(source, "sum", vec![]).unwrap(), Value::Int(18));
    }

    #[test]
    fn nested_loop_break_does_not_exit_outer_loop() {
        let source = "fn count() -> Int { var outer = 0\n var total = 0\n while outer < 3 { outer = outer + 1\n var inner = 0\n while inner < 5 { inner = inner + 1\n if inner == 2 { break }\n total = total + 1 } }\n total }";
        assert_eq!(run(source, "count", vec![]).unwrap(), Value::Int(3));
    }

    #[test]
    fn executes_mutable_local_reassignment() {
        let source = "fn update() -> Int { var total = 40\n total = total + 2\n total }";
        assert_eq!(run(source, "update", vec![]).unwrap(), Value::Int(42));
    }

    #[test]
    fn executes_integer_compound_assignment_operators() {
        for (operator, expected) in [("+=", 42), ("-=", 38), ("*=", 80), ("//=", 20), ("%=", 0)] {
            let source =
                format!("fn update() -> Int {{ var total = 40\n total {operator} 2\n total }}");
            assert_eq!(
                run(&source, "update", vec![]).unwrap(),
                Value::Int(expected),
                "operator {operator}"
            );
        }
    }

    #[test]
    fn compound_assignment_preserves_checked_integer_failures() {
        for (operator, initial, right, expected_error) in [
            ("+=", i64::MAX.to_string(), "1", "overflow"),
            ("%=", "40".to_owned(), "0", "division by zero"),
        ] {
            let source = format!(
                "fn update() -> Int {{ var total = {initial}\n total {operator} {right}\n total }}"
            );
            let error = run(&source, "update", vec![]).unwrap_err();
            assert!(error.0.contains(expected_error), "{operator}: {error}");
        }
    }

    #[test]
    fn executes_if_branches_with_scoped_local_bindings() {
        let source = "fn choose(flag: Bool) -> Int { if flag { let selected = 40\n selected + 2 } else { let selected = 7\n selected } }";
        assert_eq!(
            run(source, "choose", vec![Value::Bool(true)]).unwrap(),
            Value::Int(42)
        );
        assert_eq!(
            run(source, "choose", vec![Value::Bool(false)]).unwrap(),
            Value::Int(7)
        );
    }

    #[test]
    fn executes_returns_from_both_if_statement_branches() {
        let source = "fn choose(flag: Bool) -> Int { if flag { return 42 } else { return 7 } }";
        assert_eq!(
            run(source, "choose", vec![Value::Bool(true)]).unwrap(),
            Value::Int(42)
        );
        assert_eq!(
            run(source, "choose", vec![Value::Bool(false)]).unwrap(),
            Value::Int(7)
        );
    }

    #[test]
    fn logical_operators_short_circuit_function_calls() {
        let source = "fn boom() -> Bool { (1 // 0) == 0 } fn and_case() -> Bool { false and boom() } fn or_case() -> Bool { true or boom() }";
        assert_eq!(run(source, "and_case", vec![]).unwrap(), Value::Bool(false));
        assert_eq!(run(source, "or_case", vec![]).unwrap(), Value::Bool(true));
    }

    #[test]
    fn logical_operators_evaluate_right_side_when_required() {
        let source = "fn truth() -> Bool { true } fn and_case() -> Bool { true and truth() } fn or_case() -> Bool { false or truth() }";
        assert_eq!(run(source, "and_case", vec![]).unwrap(), Value::Bool(true));
        assert_eq!(run(source, "or_case", vec![]).unwrap(), Value::Bool(true));
    }

    #[test]
    fn executes_nested_function_calls() {
        let value = run(
            "fn twice(x: Int) -> Int { x * 2 } fn answer() -> Int { twice(21) }",
            "answer",
            vec![],
        )
        .unwrap();
        assert_eq!(value, Value::Int(42));
    }
    #[test]
    fn rejects_wrong_entry_argument_count_and_type() {
        let parsed = parse("fn main(value: Int) -> Int { value }");
        let ir = astra_ir::lower(&parsed.module);
        let vm = Vm::new(compile(&ir.program));
        assert!(
            vm.run("main", vec![])
                .unwrap_err()
                .0
                .contains("argument count")
        );
        assert!(
            vm.run("main", vec![Value::Bool(true)])
                .unwrap_err()
                .0
                .contains("type mismatch")
        );
    }

    #[test]
    fn detects_integer_overflow() {
        let result = run(
            "fn overflow() -> Int { 9223372036854775807 + 1 }",
            "overflow",
            vec![],
        );
        assert!(result.unwrap_err().0.contains("overflow"));
    }
    #[test]
    fn enforces_collection_element_budget_across_nested_calls_and_types() {
        for source in [
            "fn build() { let values = [1, 2] }",
            "fn build() { let values = (1, 2) }",
            "fn build() { let values = [1: 2, 3: 4] }",
        ] {
            let parsed = parse(source);
            assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
            let checked = check(&parsed.module);
            assert!(!checked.has_errors(), "{:?}", checked.diagnostics);
            let ir = astra_ir::lower(&parsed.module);
            assert!(ir.diagnostics.is_empty(), "{:?}", ir.diagnostics);
            let vm = Vm::new(compile(&ir.program)).with_collection_element_limit(1);
            assert!(
                vm.run("build", vec![])
                    .unwrap_err()
                    .0
                    .contains("collection element allocation limit")
            );
        }

        let nested = parse("fn build() { let values = [[1, 2], [3]] }");
        assert!(nested.diagnostics.is_empty(), "{:?}", nested.diagnostics);
        let nested_ir = astra_ir::lower(&nested.module);
        assert!(
            nested_ir.diagnostics.is_empty(),
            "{:?}",
            nested_ir.diagnostics
        );
        let exact_budget = Vm::new(compile(&nested_ir.program)).with_collection_element_limit(5);
        assert_eq!(exact_budget.run("build", vec![]).unwrap(), Value::Unit);
        let short_budget = Vm::new(compile(&nested_ir.program)).with_collection_element_limit(4);
        assert!(
            short_budget
                .run("build", vec![])
                .unwrap_err()
                .0
                .contains("collection element allocation limit")
        );

        let empty =
            parse("fn build() { let values: List<Int> = []\n let mapping: Map<Str, Int> = [:] }");
        assert!(empty.diagnostics.is_empty(), "{:?}", empty.diagnostics);
        let empty_ir = astra_ir::lower(&empty.module);
        assert!(
            empty_ir.diagnostics.is_empty(),
            "{:?}",
            empty_ir.diagnostics
        );
        let zero_budget = Vm::new(compile(&empty_ir.program)).with_collection_element_limit(0);
        assert_eq!(zero_budget.run("build", vec![]).unwrap(), Value::Unit);

        let parsed = parse(
            "fn build() -> List<Int> { [1] } fn caller() { let first = build()\n let second = build() }",
        );
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        let ir = astra_ir::lower(&parsed.module);
        assert!(ir.diagnostics.is_empty(), "{:?}", ir.diagnostics);
        let vm = Vm::new(compile(&ir.program)).with_collection_element_limit(1);
        assert!(
            vm.run("caller", vec![])
                .unwrap_err()
                .0
                .contains("collection element allocation limit")
        );
    }

    #[test]
    fn enforces_per_run_allocation_byte_budget_and_reports_usage() {
        let string_source = parse("fn build() -> Str { \"abcdef\" }");
        assert!(
            string_source.diagnostics.is_empty(),
            "{:?}",
            string_source.diagnostics
        );
        let string_ir = astra_ir::lower(&string_source.module);
        assert!(
            string_ir.diagnostics.is_empty(),
            "{:?}",
            string_ir.diagnostics
        );
        let exact_string_budget =
            Vm::new(compile(&string_ir.program)).with_allocation_byte_limit(6);
        let (value, stats) = exact_string_budget.run_with_stats("build", vec![]).unwrap();
        assert_eq!(value, Value::Str("abcdef".into()));
        assert_eq!(stats.allocation_bytes, 6);

        let short_string_budget =
            Vm::new(compile(&string_ir.program)).with_allocation_byte_limit(5);
        assert!(
            short_string_budget
                .run("build", vec![])
                .unwrap_err()
                .0
                .contains("allocation byte limit")
        );

        let collection_source = parse("fn build() { let values = [1, 2] }");
        assert!(
            collection_source.diagnostics.is_empty(),
            "{:?}",
            collection_source.diagnostics
        );
        let collection_ir = astra_ir::lower(&collection_source.module);
        assert!(
            collection_ir.diagnostics.is_empty(),
            "{:?}",
            collection_ir.diagnostics
        );
        let required = 2 * std::mem::size_of::<Value>();
        let exact_collection_budget =
            Vm::new(compile(&collection_ir.program)).with_allocation_byte_limit(required);
        let stats = exact_collection_budget
            .run_and_drop_with_stats("build", vec![])
            .unwrap();
        assert_eq!(stats.allocation_bytes, required);
        assert_eq!(stats.live_collection_allocations, 0);

        let short_collection_budget =
            Vm::new(compile(&collection_ir.program)).with_allocation_byte_limit(required - 1);
        let error = short_collection_budget
            .run_and_drop_with_stats("build", vec![])
            .unwrap_err();
        assert!(error.0.contains("allocation byte limit"));
        assert!(
            !error.0.contains("VM leaked"),
            "tracked allocations were not released: {error}"
        );
    }

    #[test]
    fn releases_partial_nested_collections_when_element_budget_is_exhausted() {
        let parsed = parse("fn build() { let values = [[1, 2], [3]] }");
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        let checked = check(&parsed.module);
        assert!(!checked.has_errors(), "{:?}", checked.diagnostics);
        let ir = astra_ir::lower(&parsed.module);
        assert!(ir.diagnostics.is_empty(), "{:?}", ir.diagnostics);

        // The two inner lists allocate three elements before the outer list exceeds
        // the remaining budget. Their tracked allocations must still be released.
        let vm = Vm::new(compile(&ir.program)).with_collection_element_limit(4);
        let error = vm.run_and_drop_with_stats("build", vec![]).unwrap_err();
        assert!(
            error.0.contains("collection element allocation limit"),
            "unexpected error: {error}"
        );
        assert!(
            !error.0.contains("VM leaked"),
            "partial collection allocations were not released: {error}"
        );
    }

    #[test]
    fn map_replacement_does_not_consume_an_additional_collection_element() {
        let parsed = parse(
            "fn update() -> Int { var values: Map<Str, Int> = [:]\n values[\"x\"] = 1\n values[\"x\"] = 2\n values[\"x\"] }",
        );
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        let ir = astra_ir::lower(&parsed.module);
        assert!(ir.diagnostics.is_empty(), "{:?}", ir.diagnostics);
        let vm = Vm::new(compile(&ir.program)).with_collection_element_limit(1);
        assert_eq!(vm.run("update", vec![]).unwrap(), Value::Int(2));

        let parsed = parse(
            "fn update() { var values: Map<Str, Int> = [:]\n values[\"x\"] = 1\n values[\"y\"] = 2 }",
        );
        let ir = astra_ir::lower(&parsed.module);
        let vm = Vm::new(compile(&ir.program)).with_collection_element_limit(1);
        assert!(
            vm.run("update", vec![])
                .unwrap_err()
                .0
                .contains("collection element allocation limit")
        );
    }

    #[test]
    fn set_construction_and_mutation_obey_collection_element_budget() {
        let parsed = parse(
            "fn build() { var values = Set.from([1, 1, 2])\n values.insert(2)\n values.insert(3) }",
        );
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        let ir = astra_ir::lower(&parsed.module);
        assert!(ir.diagnostics.is_empty(), "{:?}", ir.diagnostics);
        let exact = Vm::new(compile(&ir.program)).with_collection_element_limit(6);
        assert_eq!(exact.run("build", vec![]).unwrap(), Value::Unit);
        let short = Vm::new(compile(&ir.program)).with_collection_element_limit(5);
        assert!(
            short
                .run("build", vec![])
                .unwrap_err()
                .0
                .contains("collection element allocation limit")
        );
    }

    #[test]
    fn set_iteration_snapshot_obeys_collection_element_budget() {
        let parsed = parse(
            "fn build() -> Int { let values = Set.from([1, 2])\n var total = 0\n for value in values { total += value }\n total }",
        );
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        let ir = astra_ir::lower(&parsed.module);
        assert!(ir.diagnostics.is_empty(), "{:?}", ir.diagnostics);
        let exact = Vm::new(compile(&ir.program)).with_collection_element_limit(6);
        assert_eq!(exact.run("build", vec![]).unwrap(), Value::Int(3));
        let short = Vm::new(compile(&ir.program)).with_collection_element_limit(5);
        assert!(
            short
                .run("build", vec![])
                .unwrap_err()
                .0
                .contains("collection element allocation limit")
        );
    }

    #[test]
    fn enforces_local_and_operand_stack_allocation_limits() {
        let parsed = parse("fn recurse(n: Int) -> Int { recurse(n) } fn value() -> Int { 1 }");
        let ir = astra_ir::lower(&parsed.module);
        let vm = Vm::new(compile(&ir.program)).with_local_slot_limit(1);
        assert!(
            vm.run("recurse", vec![Value::Int(1)])
                .unwrap_err()
                .0
                .contains("local-slot")
        );
        let stack_vm = Vm::new(compile(&ir.program)).with_stack_value_limit(0);
        assert!(
            stack_vm
                .run("value", vec![])
                .unwrap_err()
                .0
                .contains("operand-stack")
        );
    }

    #[test]
    fn integer_division_operator_returns_float_as_specified() {
        assert_eq!(
            run("fn quotient() -> Float { 5 / 2 }", "quotient", vec![]).unwrap(),
            Value::Float(2.5)
        );
        assert_eq!(
            run("fn quotient() -> Float { -5 / 2 }", "quotient", vec![]).unwrap(),
            Value::Float(-2.5)
        );
        assert_eq!(
            run("fn quotient() -> Int { -5 // 2 }", "quotient", vec![]).unwrap(),
            Value::Int(-2)
        );
        assert!(
            run("fn quotient() -> Float { 5 / 0 }", "quotient", vec![])
                .unwrap_err()
                .0
                .contains("division by zero")
        );
    }

    #[test]
    fn executes_float_compound_assignments_with_float_results() {
        let source = r"
fn calculate() -> Float {
    var total = 40.0
    total += 5.0
    total *= 2.0
    total -= 6.0
    total /= 2.0
    total %= 5.0
    total
}
";
        assert_eq!(run(source, "calculate", vec![]).unwrap(), Value::Float(2.0));
    }

    #[test]
    fn executes_float_remainder_with_ieee_remainder_semantics() {
        let source = "fn remainder(left: Float, right: Float) -> Float { left % right }";
        assert_eq!(
            run(
                source,
                "remainder",
                vec![Value::Float(7.5), Value::Float(2.0)]
            )
            .unwrap(),
            Value::Float(1.5)
        );
        assert_eq!(
            run(
                source,
                "remainder",
                vec![Value::Float(-7.5), Value::Float(2.0)]
            )
            .unwrap(),
            Value::Float(-1.5)
        );
        let zero_divisor = run(
            source,
            "remainder",
            vec![Value::Float(7.5), Value::Float(0.0)],
        )
        .unwrap();
        assert!(matches!(zero_divisor, Value::Float(value) if value.is_nan()));
    }

    #[test]
    fn executes_optional_some_and_none_match_arms() {
        let source = "fn read(value: Int | none) -> Int { match value { Some(answer) if answer > 50 => 0, Some(answer) => answer, none => -1 } } fn main() -> Int { read(Some(42)) + read(none) }";
        assert_eq!(run(source, "main", vec![]).unwrap(), Value::Int(41));
    }

    #[test]
    fn executes_optional_success_and_early_none_propagation() {
        let source = r"
fn maybe_increment(value: Int | none) -> Int | none {
    value?
}
fn explicit(value: Int | none) -> Int | none {
    return value?
}
fn relay(value: Int | none) -> Int | none {
    maybe_increment(value)?
}
";
        assert_eq!(
            run(source, "maybe_increment", vec![Value::Optional(None)]).unwrap(),
            Value::Optional(None)
        );
        assert_eq!(
            run(
                source,
                "maybe_increment",
                vec![Value::Optional(Some(Box::new(Value::Int(41))))]
            )
            .unwrap(),
            Value::Optional(Some(Box::new(Value::Int(41))))
        );
        assert_eq!(
            run(source, "explicit", vec![Value::Optional(None)]).unwrap(),
            Value::Optional(None)
        );
        assert_eq!(
            run(
                source,
                "explicit",
                vec![Value::Optional(Some(Box::new(Value::Int(42))))]
            )
            .unwrap(),
            Value::Optional(Some(Box::new(Value::Int(42))))
        );
        assert_eq!(
            run(source, "relay", vec![Value::Optional(None)]).unwrap(),
            Value::Optional(None)
        );
        assert_eq!(
            run(
                source,
                "relay",
                vec![Value::Optional(Some(Box::new(Value::Int(42))))]
            )
            .unwrap(),
            Value::Optional(Some(Box::new(Value::Int(42))))
        );
        let invalid = parse("fn invalid(value: Int | none) -> Int { value? }");
        let checked = check(&invalid.module);
        assert!(checked.has_errors(), "{:?}", checked.diagnostics);
    }

    #[test]
    fn validates_optional_values_at_host_function_boundaries() {
        let source = "fn read(value: Int | none) -> Int { match value { Some(answer) => answer, none => 0 } }";
        assert_eq!(
            run(source, "read", vec![Value::Optional(None)]).unwrap(),
            Value::Int(0)
        );
        assert_eq!(
            run(
                source,
                "read",
                vec![Value::Optional(Some(Box::new(Value::Int(42))))]
            )
            .unwrap(),
            Value::Int(42)
        );
        assert!(
            run(
                source,
                "read",
                vec![Value::Optional(Some(Box::new(Value::Bool(true))))]
            )
            .is_err()
        );
        assert!(run(source, "read", vec![Value::Int(42)]).is_err());
    }

    #[test]
    fn executes_fallible_success_failure_propagation_and_catch() {
        let source = r#"
fn succeed(value: Int) -> Int! { value }
fn failer() -> Int! { fail "unavailable" }
fn relay() -> Int! { failer()? }
fn relay_explicit() -> Int! { return failer()? }
fn handled() -> Int { failer() catch err { 42 } }
fn typed_error(value: Int!) -> Int { value catch err { let message: Error = err
 42 } }
fn forward() -> Int! { failer() catch err { fail err } }
fn panic_in_fallible() -> Int! { assert false
 42 }
fn consume(value: Int!) -> Int { value catch err { 0 } }
fn main() -> Int { handled() + (succeed(1) catch err { 0 }) + typed_error(failer()) }
"#;
        assert_eq!(run(source, "main", vec![]).unwrap(), Value::Int(85));
        assert_eq!(
            run(
                source,
                "consume",
                vec![Value::Fallible(Ok(Box::new(Value::Int(42))))]
            )
            .unwrap(),
            Value::Int(42)
        );
        assert_eq!(
            run(source, "consume", vec![Value::Fallible(Err("bad".into()))]).unwrap(),
            Value::Int(0)
        );
        assert!(
            run(
                source,
                "consume",
                vec![Value::Fallible(Ok(Box::new(Value::Bool(true))))]
            )
            .is_err()
        );
        assert_eq!(
            run(source, "relay", vec![]).unwrap(),
            Value::Fallible(Err("unavailable".into()))
        );
        assert_eq!(
            run(source, "relay_explicit", vec![]).unwrap(),
            Value::Fallible(Err("unavailable".into()))
        );
        assert_eq!(
            run(source, "forward", vec![]).unwrap(),
            Value::Fallible(Err("unavailable".into()))
        );
        assert!(
            run(source, "panic_in_fallible", vec![])
                .unwrap_err()
                .0
                .contains("assertion failed")
        );
    }

    #[test]
    fn structured_errors_preserve_causes_through_fail_propagation_and_catch() {
        let root = ErrorValue::new("socket closed");
        let nested = ErrorValue::with_cause("request failed", root.clone());
        assert_eq!(nested.message(), "request failed");
        assert_eq!(nested.cause(), Some(&root));
        assert_eq!(nested.to_string(), "request failed");

        let source = r#"
fn relay() -> Int! { fail "temporary" }
fn relay_nested(value: Int!) -> Int! { value? }
fn forward(value: Error) -> Int! { fail value }
fn catch_error(value: Error!) -> Error { value catch err { err } }
fn main() -> Int { 0 }
"#;
        let forwarded = run(source, "forward", vec![Value::Error(nested.clone())]).unwrap();
        assert_eq!(forwarded, Value::Fallible(Err(nested.clone())));

        let propagated = run(source, "relay", vec![]).unwrap();
        assert_eq!(
            propagated,
            Value::Fallible(Err(ErrorValue::new("temporary")))
        );

        let caught = run(
            source,
            "catch_error",
            vec![Value::Fallible(Err(nested.clone()))],
        )
        .unwrap();
        assert_eq!(caught, Value::Error(nested));
    }

    #[test]
    fn validates_fallible_values_and_nested_payloads_at_host_boundaries() {
        let expected = astra_ir::IrType::Fallible(Box::new(astra_ir::IrType::Int));
        assert!(
            validate_value(
                &Value::Fallible(Ok(Box::new(Value::Int(42)))),
                &expected,
                &BTreeMap::new()
            )
            .is_ok()
        );
        assert!(
            validate_value(
                &Value::Fallible(Err("failure".into())),
                &expected,
                &BTreeMap::new()
            )
            .is_ok()
        );
        assert!(
            validate_value(
                &Value::Fallible(Ok(Box::new(Value::Bool(true)))),
                &expected,
                &BTreeMap::new()
            )
            .is_err()
        );

        let nested_type = astra_ir::IrType::List(Box::new(expected));
        let nested = Value::list(vec![
            Value::Fallible(Ok(Box::new(Value::Int(42)))),
            Value::Fallible(Err("failure".into())),
        ]);
        assert!(validate_value(&nested, &nested_type, &BTreeMap::new()).is_ok());

        let optional_fallible_type = astra_ir::IrType::Fallible(Box::new(
            astra_ir::IrType::Optional(Box::new(astra_ir::IrType::Int)),
        ));
        let optional_fallible = Value::Fallible(Ok(Box::new(Value::Optional(Some(Box::new(
            Value::Int(42),
        ))))));
        assert!(
            validate_value(
                &optional_fallible,
                &optional_fallible_type,
                &BTreeMap::new()
            )
            .is_ok()
        );
        let malformed_optional_fallible = Value::Fallible(Ok(Box::new(Value::Optional(Some(
            Box::new(Value::Bool(true)),
        )))));
        assert!(
            validate_value(
                &malformed_optional_fallible,
                &optional_fallible_type,
                &BTreeMap::new()
            )
            .is_err()
        );
    }

    #[test]
    fn validates_optional_values_nested_inside_host_collections() {
        let expected = astra_ir::IrType::List(Box::new(astra_ir::IrType::Optional(Box::new(
            astra_ir::IrType::Int,
        ))));
        let valid = Value::list(vec![
            Value::Optional(Some(Box::new(Value::Int(42)))),
            Value::Optional(None),
        ]);
        assert!(validate_value(&valid, &expected, &BTreeMap::new()).is_ok());
        let invalid = Value::list(vec![Value::Optional(Some(Box::new(Value::Bool(true))))]);
        assert!(validate_value(&invalid, &expected, &BTreeMap::new()).is_err());
    }

    #[test]
    fn mutates_direct_record_fields_with_local_mutability() {
        let source = r#"
type Point { x: Int, label: Str }
type Box<T> { value: T }
fn main() -> Int {
    var point = Point(x: 1, label: "before")
    point.x = 42
    var wrapped = Box(value: point)
    wrapped.value.x = 7
    point.x
}
"#;
        // Nested paths are deliberately rejected; the supported direct update is tested separately.
        let direct = source.replace(
            "    var wrapped = Box(value: point)\n    wrapped.value.x = 7\n",
            "",
        );
        assert_eq!(run(&direct, "main", vec![]).unwrap(), Value::Int(42));

        let generic = r"
type Box<T> { value: T }
fn main() -> Int {
    var wrapped = Box(value: 1)
    wrapped.value = 42
    wrapped.value
}
";
        assert_eq!(run(generic, "main", vec![]).unwrap(), Value::Int(42));
    }

    #[test]
    fn rejects_invalid_record_field_mutations() {
        for source in [
            r"
type P { x: Int }
fn main() -> Int {
    let p = P(x: 1)
    p.x = 2
    p.x
}
",
            r#"
type P { x: Int }
fn main() -> Int {
    var p = P(x: 1)
    p.x = "bad"
    p.x
}
"#,
            r"
type P { x: Int }
fn main() -> Int {
    var p = P(x: 1)
    p.missing = 2
    p.x
}
",
            r"
type P { x: Int }
type B { p: P }
fn main() -> Int {
    var b = B(p: P(x: 1))
    b.p.x = 2
    b.p.x
}
",
        ] {
            let parsed = parse(source);
            assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
            let checked = astra_sema::check(&parsed.module);
            assert!(
                checked.has_errors(),
                "source unexpectedly accepted: {source}"
            );
        }
    }

    #[test]
    fn enforces_call_depth_limit() {
        let parsed = parse("fn loop(n: Int) -> Int { loop(n) }");
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        let ir = astra_ir::lower(&parsed.module);
        assert!(ir.diagnostics.is_empty(), "{:?}", ir.diagnostics);
        let vm = Vm::new(compile(&ir.program)).with_call_limit(12);
        assert!(
            vm.run("loop", vec![Value::Int(1)])
                .unwrap_err()
                .0
                .contains("depth")
        );
    }
    fn external_program(
        symbol: &str,
        library: String,
        parameter_types: Vec<astra_ir::IrType>,
        result_type: astra_ir::IrType,
        arguments: Vec<Value>,
    ) -> BytecodeProgram {
        let argument_count = arguments.len();
        let mut code = arguments
            .into_iter()
            .map(Instruction::Push)
            .collect::<Vec<_>>();
        code.push(Instruction::Call {
            function: symbol.to_owned(),
            arguments: argument_count,
        });
        code.push(Instruction::Return);
        let function = BytecodeFunction {
            name: "main".to_owned(),
            parameter_types: Vec::new(),
            result_type: result_type.clone(),
            local_count: 0,
            instruction_spans: vec![Span::default(); code.len()],
            code,
        };
        BytecodeProgram {
            functions: BTreeMap::from([("main".to_owned(), function)]),
            external_functions: BTreeMap::from([(
                symbol.to_owned(),
                astra_ir::ExternalFunction {
                    abi: "C".to_owned(),
                    library: Some(library),
                    symbol: symbol.to_owned(),
                    parameters: parameter_types,
                    result: result_type,
                },
            )]),
            ..BytecodeProgram::default()
        }
    }

    #[cfg(not(feature = "native-ffi"))]
    #[test]
    fn external_call_requires_optional_native_ffi_feature() {
        let program = external_program(
            "add",
            "relative.dll".to_owned(),
            vec![astra_ir::IrType::Int, astra_ir::IrType::Int],
            astra_ir::IrType::Int,
            vec![Value::Int(20), Value::Int(22)],
        );
        let error = Vm::new(program)
            .run("main", Vec::new())
            .expect_err("default VM must not silently execute FFI");
        assert!(error.0.contains("optional `native-ffi` feature"));
    }

    #[cfg(feature = "native-ffi")]
    #[test]
    fn executes_scalar_external_calls_through_optional_native_ffi() {
        let library = astra_ffi::test_fixture_path()
            .to_string_lossy()
            .into_owned();
        let add = external_program(
            "astra_ffi_add",
            library.clone(),
            vec![astra_ir::IrType::Int, astra_ir::IrType::Int],
            astra_ir::IrType::Int,
            vec![Value::Int(20), Value::Int(22)],
        );
        assert_eq!(Vm::new(add).run("main", Vec::new()), Ok(Value::Int(42)));

        let bool_call = external_program(
            "astra_ffi_bool",
            library,
            vec![astra_ir::IrType::Bool],
            astra_ir::IrType::Bool,
            vec![Value::Bool(true)],
        );
        assert_eq!(
            Vm::new(bool_call).run("main", Vec::new()),
            Ok(Value::Bool(true))
        );
    }

    #[test]
    fn csv_parser_handles_crlf_escaped_quotes_and_embedded_newlines() {
        let parsed = parse_csv("name,notes\r\nAda,\"hello, world\"\r\nGrace,\"line1\nline2\"\r\nSam,\"say \"\"hi\"\"\"").unwrap();
        assert_eq!(
            parsed,
            vec![
                vec!["name".to_owned(), "notes".to_owned()],
                vec!["Ada".to_owned(), "hello, world".to_owned()],
                vec!["Grace".to_owned(), "line1\nline2".to_owned()],
                vec!["Sam".to_owned(), "say \"hi\"".to_owned()],
            ]
        );
    }

    #[test]
    fn csv_parser_rejects_malformed_quoting() {
        assert!(
            parse_csv("name,\"unterminated")
                .unwrap_err()
                .contains("unterminated")
        );
        assert!(parse_csv("name,unquoted\"quote").is_err());
        assert!(parse_csv("name,\"closed\"suffix").is_err());
    }

    #[test]
    fn json_builtin_canonicalizes_objects_and_validates_input() {
        let canonical = execute_builtin(
            "AstraBuiltin.json",
            "parse",
            &[Value::Str("{\"z\":1,\"a\":2}".to_owned())],
        )
        .unwrap();
        assert_eq!(canonical, Value::Str("{\"a\":2,\"z\":1}".to_owned()));
        assert_eq!(
            execute_builtin(
                "AstraBuiltin.json",
                "is_valid",
                &[Value::Str("not-json".to_owned())],
            )
            .unwrap(),
            Value::Bool(false)
        );
    }

    #[test]
    fn text_length_counts_unicode_scalar_values_and_math_checks_overflow() {
        assert_eq!(
            execute_builtin("AstraBuiltin.text", "len", &[Value::Str("hé".to_owned())]),
            Ok(Value::Int(2))
        );
        assert!(
            execute_builtin("AstraBuiltin.math", "abs", &[Value::Int(i64::MIN)])
                .unwrap_err()
                .0
                .contains("overflowed Int")
        );
    }
    #[test]
    fn canonical_function_dispatch_uses_identity_after_alias_translation() {
        let parsed = astra_syntax::parse(
            "fn calc_answer() -> Int { 42 }\nfn main() -> Int { calc_answer() }",
        );
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        let lowered = astra_ir::lower_with_canonical_functions(
            &parsed.module,
            &[(
                "calc_answer".to_owned(),
                "pkg:calc@1::lib::answer".to_owned(),
            )],
        );
        assert!(lowered.diagnostics.is_empty(), "{:?}", lowered.diagnostics);
        let bytecode = compile(&lowered.program);
        assert!(bytecode.functions.contains_key("pkg:calc@1::lib::answer"));
        assert!(!bytecode.functions.contains_key("calc_answer"));
        assert_eq!(
            bytecode
                .function_aliases
                .get("calc_answer")
                .map(String::as_str),
            Some("pkg:calc@1::lib::answer")
        );
        assert_eq!(
            Vm::new(bytecode).run("main", vec![]).unwrap(),
            Value::Int(42)
        );
    }
    #[test]
    fn canonical_nominal_type_ids_survive_vm_compilation() {
        let parsed = astra_syntax::parse("type Point { x: Int }\nfn main() -> Int { 0 }");
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        let lowered = astra_ir::lower_with_canonical_nominal_types(
            &parsed.module,
            &[("Point".to_owned(), "pkg:geo@1::lib::Point".to_owned())],
        );
        assert!(lowered.diagnostics.is_empty(), "{:?}", lowered.diagnostics);
        let bytecode = compile(&lowered.program);
        assert_eq!(
            bytecode
                .canonical_nominal_types
                .get("Point")
                .map(String::as_str),
            Some("pkg:geo@1::lib::Point")
        );
    }
    #[test]
    fn canonical_nominal_runtime_identity_separates_records_and_enums() {
        let source = r"
type PointV1 { x: Int }
type PointV2 { x: Int }
type EnvelopeV1 { point: PointV1 }
enum ShapeV1 { Dot(PointV1), Empty }
enum StatusV1 { Ready, Failed }
enum StatusV2 { Ready, Failed }
fn make_point() -> PointV1 { PointV1(x: 42) }
fn read_point(value: PointV1) -> Int { value.x }
fn read_other_point(value: PointV2) -> Int { value.x }
fn make_envelope() -> EnvelopeV1 { EnvelopeV1(point: PointV1(x: 24)) }
fn read_envelope(value: EnvelopeV1) -> Int { value.point.x }
fn make_shape() -> ShapeV1 { ShapeV1.Dot(PointV1(x: 17)) }
fn read_shape(value: ShapeV1) -> Int { match value { Dot(point) => point.x, Empty => 0 } }
fn make_status() -> StatusV1 { StatusV1.Ready() }
fn read_status(value: StatusV1) -> Int { match value { Ready => 42, Failed => 0 } }
fn read_other_status(value: StatusV2) -> Int { match value { Ready => 99, Failed => 0 } }
";
        let parsed = astra_syntax::parse(source);
        assert!(parsed.diagnostics.is_empty(), "{:?}", parsed.diagnostics);
        let lowered = astra_ir::lower_with_canonical_nominal_types(
            &parsed.module,
            &[
                ("PointV1".to_owned(), "pkg:geo@1::lib::Point".to_owned()),
                ("PointV2".to_owned(), "pkg:geo@2::lib::Point".to_owned()),
                (
                    "EnvelopeV1".to_owned(),
                    "pkg:geo@1::lib::Envelope".to_owned(),
                ),
                ("ShapeV1".to_owned(), "pkg:geo@1::lib::Shape".to_owned()),
                ("StatusV1".to_owned(), "pkg:geo@1::lib::Status".to_owned()),
                ("StatusV2".to_owned(), "pkg:geo@2::lib::Status".to_owned()),
            ],
        );
        assert!(lowered.diagnostics.is_empty(), "{:?}", lowered.diagnostics);
        let bytecode = compile(&lowered.program);
        assert!(bytecode.records.contains_key("pkg:geo@1::lib::Point"));
        assert!(bytecode.records.contains_key("pkg:geo@2::lib::Point"));
        assert!(bytecode.enums.contains_key("pkg:geo@1::lib::Status"));
        assert!(bytecode.records.contains_key("pkg:geo@1::lib::Envelope"));
        assert!(bytecode.enums.contains_key("pkg:geo@1::lib::Shape"));
        assert!(bytecode.enums.contains_key("pkg:geo@2::lib::Status"));
        assert!(!bytecode.records.contains_key("PointV1"));
        assert!(!bytecode.enums.contains_key("StatusV1"));

        let vm = Vm::new(bytecode);
        let point = vm.run("make_point", vec![]).unwrap();
        assert!(matches!(
            &point,
            Value::Record { record_name, .. } if record_name == "pkg:geo@1::lib::Point"
        ));
        assert_eq!(
            vm.run("read_point", vec![point.clone()]).unwrap(),
            Value::Int(42)
        );
        let point_error = vm.run("read_other_point", vec![point]).unwrap_err();
        assert!(
            point_error.0.contains("argument type mismatch"),
            "{point_error}"
        );

        let envelope = vm.run("make_envelope", vec![]).unwrap();
        assert_eq!(
            vm.run("read_envelope", vec![envelope]).unwrap(),
            Value::Int(24)
        );
        let shape = vm.run("make_shape", vec![]).unwrap();
        assert_eq!(vm.run("read_shape", vec![shape]).unwrap(), Value::Int(17));
        let status = vm.run("make_status", vec![]).unwrap();
        assert!(matches!(
            &status,
            Value::Enum { enum_name, .. } if enum_name == "pkg:geo@1::lib::Status"
        ));
        assert_eq!(
            vm.run("read_status", vec![status.clone()]).unwrap(),
            Value::Int(42)
        );
        let status_error = vm.run("read_other_status", vec![status]).unwrap_err();
        assert!(
            status_error.0.contains("argument type mismatch"),
            "{status_error}"
        );
    }
}
