# Changelog

All notable changes to Astra are recorded here.

The project is in pre-release development. Changes remain under **Unreleased** until the release gates are satisfied.

## [Unreleased]

### Phase 4 LLVM Optional construction and pattern extraction - 2026-12-20 (working branch)

- Added a tagged LLVM struct representation for `Optional<T>`. `Some` construction, `none`, presence checks, and payload extraction now lower natively; Optional values work in function parameters/results, homogeneous list elements, tuple fields, and match-generated control flow.
- Added expression-local slot discovery, `IrExprKind::Let` lowering, and explicit native trap emission for match fallthrough. Optional `?` propagation now branches to return `none` early or extract the present payload and continue, matching the VM.
- Added `examples/phase4-native-optionals-proof.astra` and a backend regression for Optional construction and extraction. The proof covers present/absent paths, Optional `?` propagation, and Optional values stored in lists and tuples; VM and native execution both return `42`.
- Extended the hosted LLVM workflow with the Optional VM/native differential proof. Local validation passes 602 LLVM-enabled workspace tests (seventeen backend tests), strict targeted Clippy, all 29 example CLI check/run commands, and all fourteen VM/native proof executables. The Optional proof covers both present and absent values; VM and native execution both return `42`. GitHub Actions run `50622747025` passed both `validate` and `llvm-native` jobs for Optional construction/matching; the follow-up propagation extension is awaiting its hosted run.

### Phase 4 LLVM bounds-checked homogeneous tuple dynamic indexing - 2026-12-20 (working branch)

- Added LLVM lowering for dynamic indexing of homogeneous tuples. The backend evaluates the tuple and index once, checks signed negative and upper-bound cases before extracting any field, and selects the field using LLVM values. Heterogeneous tuple dynamic indexing remains unsupported; compile-time-indexed access is unchanged.
- Added `examples/phase4-native-tuple-dynamic-proof.astra`, backend IR coverage, and negative/upper-bound VM/native trap checks. The positive VM/native proof returns `42` for both Int and Float tuples; invalid indexes fail safely in both backends.
- Extended the hosted LLVM workflow with the positive proof and invalid-index checks. Local validation passes 601 LLVM-enabled workspace tests (sixteen backend tests), strict targeted Clippy, all 28 example CLI check/run commands, and all thirteen VM/native proof executables. Negative and upper-bound tuple indexes both fail in the VM (status 1) and native executable (LLVM trap status 132). GitHub Actions run `50621542596` passed both `validate` and `llvm-native` jobs.

### Phase 4 LLVM native Str literal and comparison lowering - 2026-12-20 (working branch)

- Added native `Str` literal storage and LLVM pointer values. Equality and inequality use the host C `strcmp` routine; parameters, locals, empty strings, and UTF-8/Unicode literals are covered. Embedded NUL bytes are explicitly rejected because strings are NUL-terminated in the current native representation. Concatenation/interpolation and relational ordering remain unsupported in native code.
- Added `examples/phase4-native-string-proof.astra` and backend regressions for string literal lowering, both comparison operators, and rejection of embedded NUL bytes. The proof covers Str parameters and return values; VM and native execution both return `42`.
- Extended hosted LLVM validation with the string proof. Local LLVM-enabled workspace tests pass (600 total, fifteen backend tests), strict targeted Clippy passes, all 27 examples pass CLI check/run, and all twelve native proof programs match VM results. GitHub Actions run `50620335614` passed both `validate` and `llvm-native` jobs.

### Phase 4 LLVM heterogeneous tuple lowering - 2026-12-20 (working branch)

- Added LLVM struct representation and lowering for heterogeneous tuple literals, tuple function parameters/returns, and compile-time-indexed field access. Nested tuple field types are lowered recursively; dynamic heterogeneous tuple indexing remains explicitly unsupported.
- Added `examples/phase4-native-tuple-proof.astra` and a backend regression covering tuple construction, function return, parameter passing, and indexed extraction. The VM and native executable both return `42`.
- Added a safety check rejecting tuple return types that contain stack-backed list storage, preventing list-node pointers from escaping the creating function's frame. The LLVM-enabled workspace suite passes 598 tests (thirteen backend tests), strict targeted Clippy passes, all 26 examples and eleven VM/native proof programs pass; hosted tuple validation is pending.

### Phase 4 LLVM bounds-checked list element mutation - 2026-12-20 (working branch)

- Implemented native `ListSet` lowering for mutable local homogeneous lists. The generated code evaluates the index/value, checks negative and upper-bound indexes before traversing nodes, and stores the replacement in the selected node. Invalid indexes call `llvm.trap` before any invalid node access.
- Added a backend regression and extended `examples/phase4-native-float-list-proof.astra` to mutate a `List<Float>` element before iterating and reading it through a function parameter. The VM and native executable both return `42`.
- Extended the LLVM CI workflow with negative-index and upper-bound list-mutation trap checks. The LLVM-enabled workspace suite passes 596 tests (eleven backend tests), strict targeted Clippy passes, all 25 examples and ten VM/native proof programs pass, and local invalid-index checks confirm both backends fail safely. Hosted validation for this follow-up commit is pending.

### Phase 4 LLVM Float collection parity - 2026-12-20 (working branch)

- Added `examples/phase4-native-float-list-proof.astra` to exercise a homogeneous `List<Float>` literal, Float list parameter passing, bounds-checked dynamic indexing, `for-each` iteration, and Float compound assignment. The VM and native LLVM executable both return `42`.
- Extended the hosted LLVM job with this Float-list differential test. All 25 examples and ten VM/native proof programs passed locally; hosted run `50616244530` passed both jobs.

### Phase 4 LLVM floating-point native lowering - 2026-12-20 (working branch)

- Added LLVM `double` lowering for `Float` literals, locals, parameters, function results, list element types, unary negation, arithmetic (`+`, `-`, `*`, `/`), and all six comparisons. Numeric separators in literals are normalized before parsing.
- Floating-point division now checks for a zero divisor and calls `llvm.trap` before executing the division, matching the VM's runtime-error behavior. Float `!=` uses unordered-not-equal semantics so NaN comparisons match the VM. Float remainder remains explicitly unsupported in both the VM and native subset.
- Added `examples/phase4-native-float-proof.astra` and backend regressions for Float arithmetic, parameters/returns, and comparison predicates. Nine VM/native differential proofs pass; a separate zero-divisor process check confirms both backends fail rather than silently producing a value.
- LLVM-enabled workspace validation passes 595 tests (ten backend tests), strict Clippy passes for the LLVM backend, CLI, VM, and semantic-analysis crates, and all 24 examples pass CLI check/run. Hosted validation for this working-tree extension is pending; Phase 4 remains open and no release tag has been created.

### Phase 4 LLVM bounds-checked list indexing - 2026-12-20 (working branch)

- Added native lowering for dynamic indexing of homogeneous `List<T>` values. The generated code checks that the signed index is non-negative and below the stored list length before traversing nodes; invalid indexes call LLVM's `trap` intrinsic and cannot reach a node dereference.
- Valid indexing walks the stack-backed linked nodes and loads the typed element. List values are passed by value to native functions, so a function can index a `List<Int>` parameter. List-returning functions remain explicitly rejected because this initial list representation uses storage in the creating function's frame.
- Added `examples/phase4-native-list-index-proof.astra` and backend regressions for signed bounds checks, trap-path generation, node traversal, and list parameters. The VM and native executable both return `42`; all eight native differential proofs pass. Separate negative-index and upper-bound process checks confirm the VM reports a bounds error and native execution reaches `llvm.trap` (signal status 132).
- LLVM-enabled workspace validation passes 594 tests, including nine backend tests; strict Clippy passes for the backend, CLI, VM, and semantic crates. All 23 examples pass CLI check/run, and all eight native proof comparisons pass with LLVM/Clang 23.1.8. GitHub Actions run `50614048931` passed both `validate` and `llvm-native` jobs for this extension; no Phase 4 release tag has been created.

### Phase 4 LLVM list literal, indexing, and iteration lowering - 2026-12-20 (working branch)

- Added stack-backed LLVM representation for homogeneous list literals and native `for-each` iteration. The list value stores a head pointer and length; nodes and loop cursors are allocated in the function entry block. Each literal expression rewrites its own nodes on repeated execution, enabling nested list construction and immediate iteration inside loops. Empty lists use a null head and zero length; list-returning functions remain unsupported because storage is function-frame-backed.
- The iterator checks its index against the list length before loading a node and routes `break` and `continue` through the correct exit/increment blocks. Bounds-checked list indexing is now implemented in the following checkpoint; list mutation, maps, and tuples remain unsupported in native code generation.
- Added `examples/phase4-native-for-each-proof.astra`, which constructs a second list inside an outer list loop, exercises `continue` and `break` in the inner loop, and verifies that an empty typed list skips its body. The VM and native executable both return `42`. All eight native differential proofs now pass.
- LLVM-enabled workspace validation passes 594 tests, including nine backend tests; strict Clippy passes for the backend, CLI, VM, and semantic crates. All 23 examples pass CLI check/run, and the exact LLVM/Clang 23.1.8 environment passes all eight native proof comparisons. GitHub Actions run `50614048931` passed both `validate` and `llvm-native` jobs for the list-indexing extension; no Phase 4 release tag has been created.

### Phase 4 structured control-flow lowering - 2026-12-20 (working branch)

- Added recursive LLVM local-slot discovery and statement lowering for nested `if`/`else`, `while`, inclusive/exclusive integer `for` ranges, `break`, `continue`, and lexical scopes. Value-producing `if` expressions lower branch statement lists before merging values through phi nodes; nested branch-local slots are allocated recursively. Range loops evaluate bounds once, route `continue` through increment, and exit inclusive ranges before incrementing the final bound. Branches that terminate before yielding an expression value are rejected.
- Added `examples/phase4-native-control-flow-proof.astra`, `examples/phase4-native-if-expression-statements-proof.astra`, and `examples/phase4-native-for-range-proof.astra`, plus backend regressions for nested control flow, branch statements, nested local allocation, and both range forms. All three VM proofs return `42`; the LLVM-enabled CI job builds native objects and compares their exit codes with the VM results.
- Windows formatting, default workspace check, 585 default-feature tests, whitespace checks, and all 21 example CLI check/run commands passed. In isolated Ubuntu 24.04 with LLVM/Clang 23.1.8, the LLVM-enabled workspace suite passed 591 tests, strict Clippy passed for the backend/CLI/VM/semantic crates, and all six native proof executables matched their VM results (`42`). Hosted CI for this latest extension remains pending; no changes have been merged to `main` or released.

### Phase 4 LLVM backend foundation - 2026-12-19

- Recorded owner approval of D005: LLVM 23.1.8 with Inkwell 0.11.0 (`llvm23-1`). Added the optional `astra-llvm` workspace crate and the `astra-cli/native` feature; the interpreter-only build remains independent of LLVM.
- The CLI preparation pipeline now retains typed IR for a second backend. The initial Inkwell lowering emits and verifies LLVM IR for scalar `Int`/`Bool` functions, local slots, direct calls, integer arithmetic/comparisons, boolean operations, straight-line let/assignment/assert/return statements, value-producing `if` expressions using phi nodes, and short-circuit `and`/`or` using conditional branches and phi values.
- Added `astra build <file.astra> [output.ll|output.o]` behind the opt-in native feature. It writes verified LLVM IR text or a host-native object file; Clang 23.1.8 successfully linked the scalar proof object into an executable that returned 42. The CI workflow checks VM/native results for both true and false conditional branches and verifies lazy `and`/`or` evaluation.
- Added LLVM-enabled regression tests for arithmetic/conditional IR generation, phi-node generation, native object emission, and explicit unsupported-type errors. LLVM 23.1.8 compilation, both backend tests, strict backend Clippy, and native-feature CLI compilation passed. The CLI does not yet link final executables itself; broader language coverage and comprehensive differential tests remain future Phase 4 work.
- Default-feature Windows validation passed 585 workspace tests. The isolated LLVM 23.1.8 environment passed 587 workspace tests, LLVM backend tests, strict Clippy for the backend/CLI/semantic/VM crates, and the scalar VM/native comparison. The Windows development machine still has LLVM 22.1.8 rather than the approved LLVM 23.1.8 toolchain.

### Phase 3 acceptance audit - 2026-12-19

- Re-ran the Windows workspace gate: formatting, workspace check, 585 workspace tests, strict semantic-analysis Clippy, strict VM/CLI Clippy, and `git diff --check` all passed.
- All fifteen `.astra` examples passed both CLI checking and execution. The end-to-end proof program returns `42`, and the interpolation example prints its expected scalar interpolation and escaped braces.
- A targeted secret-pattern scan across 74 tracked files found no matches. The project owner accepted Phase 3 on 2026-12-19 and authorized Phase 4. Known executable-subset limitations and later-phase work are recorded in `STATUS.md`.

### Phase 3 source-mapped runtime diagnostics - 2026-12-16

- Implemented approved D030: bytecode functions retain a source span aligned with each instruction. Runtime errors preserve the innermost failing span and accumulate ordered function frames with caller call-site spans as calls unwind.
- The CLI now reports the source file, one-based line and column, and ordered call stack for VM runtime failures. Expected `T!` errors remain fallible values and retain the separate unhandled-fallible behavior.
- Added VM and process-level CLI regressions for a nested call failure, exact failing expression location, and caller-frame ordering. Source maps currently identify the enclosing lowered statement/expression region rather than token-level positions for every synthetic instruction.


### Phase 3 mutable record-field assignment - 2026-12-16

- Implemented approved D026: direct assignment such as point.x = 42 is supported only when the root record is stored in a mutable local (var). Field existence and replacement types are checked during semantic analysis and IR lowering.
- The VM updates the ordered field slot in the value-owned local record, verifies nominal record identity and existing record integrity, and validates the replacement against the concrete field type, including generic record instantiations. Immutable bindings, unknown fields, incompatible values, and nested field paths are rejected.
- Added VM regressions for direct and generic record-field updates and negative cases for immutable bindings, wrong types, unknown fields, and nested paths. Fresh Windows validation passed all 533 workspace tests (4 diagnostics, 8 CLI integration, 3 D025 CLI integration, 4 CLI unit, 32 IR, 311 semantic, 58 syntax, and 113 VM). Formatting, workspace check, strict semantic and Phase 3 Clippy gates, git diff --check, all thirteen example CLI checks/runs, and targeted secret scanning across 50 tracked files passed. Phase 3 remains local and unaccepted.

### Phase 3 nested generic record composition - 2026-12-16

- Implemented approved D021: generic record fields can contain other concrete generic record instantiations, including nested collection arguments such as `Envelope<T> { payload: Box<List<T>> }`. Generic arguments are retained in `RecordInfo`, recursively substituted through nested record/list/map/tuple types, and used to preserve concrete nominal identities.
- Nested generic record declarations are instantiated before their containing record metadata is finalized. Placeholder metadata prevents unbounded expansion for recursive declarations such as `Node<T> { next: Node<T> }`. Nested-value inference uses the nested record's concrete generic arguments rather than inferring from its substituted field shape.
- Added IR regressions for nested composition and recursive generic metadata, plus `examples/phase3-nested-generic-records.astra` to exercise a nested generic record across a typed function boundary. Fresh Windows workspace validation passed 522 tests (4 diagnostics, 8 CLI integration, 4 CLI unit, 32 IR, 311 semantic, 58 syntax, and 105 VM). Formatting, workspace compilation, strict semantic and Phase 3 Clippy gates, `git diff --check`, all ten example CLI checks and runs, and targeted credential scanning passed. The nested generic example returns `42`; changes remain local and uncommitted.

### Phase 3 generic record runtime - 2026-12-16

- Implemented approved D020: generic records are monomorphized into distinct nominal identities such as `Box<Int>` and `Box<Str>`. Named field values provide type-inference evidence; generic parameters are substituted through supported nested list, map, and tuple field types. Field metadata is concrete and ordered, and generic record values retain their concrete identity through projections and function boundaries.
- Added eager instantiation for generic record types in function signatures and annotated locals, plus iterative host-boundary tests rejecting wrong concrete identities and substituted field types. Regression tests cover primitive fields, nested collection fields, chained record-field expression inference, distinct instantiations, function parameter boundaries, contextual field-free construction, and conflicting inference.
- Field defaults and record-field mutation remain unsupported. Constructors without field evidence require a concrete contextual type, including field-free generic records. Fresh Windows validation passed all 519 workspace tests (4 diagnostics, 8 CLI integration, 4 CLI unit, 30 IR, 311 semantic, 58 syntax, and 104 VM). Formatting, workspace compilation, strict semantic and Phase 3 Clippy gates, all nine example CLI checks, generic enum/record example execution, `git diff --check`, and targeted secret scanning across 65 repository files passed. Phase 3 remains local and uncommitted.

### Phase 3 generic enum constructor inference - 2026-12-16

- Implemented approved D019: generic enum constructors infer type arguments from primitive, named or positional payloads, nested `List<T>`, `Map<K, V>`, and tuple payload shapes, and statically typed expressions such as local values and function-call results. Repeated generic parameters must agree; conflicting or incomplete evidence is rejected by semantic checking. Payload-free generic variants still require contextual typing.
- Added runtime tests for primitive, named, and function-result payload inference, combined list/map/tuple inference, conflicting payload types, and context-free unit-variant rejection. The generic enum example now demonstrates payload inference without an annotation. Fresh Windows validation passed all 510 workspace tests (4 diagnostics, 8 CLI integration, 4 CLI unit, 29 IR, 311 semantic, 58 syntax, and 96 VM). Formatting, workspace compilation, strict semantic and Phase 3 Clippy gates, all nine example CLI checks, `git diff --check`, and targeted secret scanning passed. Changes remain local and uncommitted.

### Phase 3 generic enum runtime - 2026-12-16

- Implemented approved D018 for concrete contextual instantiations: generic enum declarations are retained as templates, concrete argument types produce distinct nominal identities (for example, `Option<Int>`), and generic payload types are substituted through supported collection and tuple shapes before constructor and pattern lowering.
- Runtime host-boundary validation checks the concrete enum identity, variant, payload arity, and recursively substituted payload types. At the D018 checkpoint, generic enum constructors required contextual types; approved D019 subsequently added payload-driven inference.
- Added VM regression tests for generic `Option<T>` and collection-bearing `Packet<T>` construction/matching, annotated locals, contextual unit variants, and rejection of a mismatched concrete generic identity. Added `examples/phase3-generic-enums.astra`; CLI check succeeds and execution returns `42`. Fresh Windows validation passed all 504 workspace tests (4 diagnostics, 8 CLI integration, 4 CLI unit, 29 IR, 311 semantic, 58 syntax, and 90 VM). Formatting, workspace compilation, strict semantic and Phase 3 Clippy gates, all nine example CLI checks, `git diff --check`, and targeted secret scanning across 65 repository files passed. Changes remain local and uncommitted.

### Phase 3 map iteration - 2026-12-16

- Implemented approved D017: `Map<K, V>` is now iterable in deterministic ascending key order. Each loop binding receives a two-element tuple containing the key at index `0` and value at index `1`.
- Added typed IR lowering to ordered key-value tuples and VM map-entry snapshot materialization charged against the shared collection-element budget. Empty maps, source-map mutation during iteration, and `break` / `continue` behavior are covered by regression tests.
- Added `examples/phase3-map-iteration.astra`; CLI check succeeds and execution returns `42`. Fresh Windows validation passed all 501 workspace tests (4 diagnostics, 8 CLI integration, 4 CLI unit, 29 IR, 311 semantic, 58 syntax, and 87 VM). Formatting, workspace compilation, strict semantic and Phase 3 Clippy gates, and `git diff --check` passed. Changes remain local and uncommitted.

### Phase 3 record runtime - 2026-12-16

- Implemented approved D016: non-generic records lower to nominal record types with ordered field values and IR metadata retaining declared field names and concrete field types. Forward-declared record field types are supported.
- Added named-only record construction; field names are checked for missing, unknown, duplicate, and mixed/positional arguments, then normalized to declaration order. Added chained read-only field access with a VM nominal-identity check. Record values work inside lists, nested records, and enum payloads, and structural equality is available for values of the same nominal record type.
- Added iterative host-boundary validation for record identity, field count, and recursively nested field types. Added regression coverage for malformed host records, nested records, forward references, invalid constructor fields/types, unknown field access, generic record rejection, and field-default rejection.
- Added `examples/phase3-records.astra`; all seven Phase 3 examples pass CLI check/run, the record example returns `42`, and `make_point` prints `Point(42, "answer")`. The proof source test passes.
- Fresh Windows validation passed all 498 workspace tests (4 diagnostics, 8 CLI integration, 4 CLI unit, 29 IR, 311 semantic, 58 syntax, and 84 VM). Formatting, workspace compilation, strict semantic and Phase 3 Clippy gates, `git diff --check`, and targeted secret scan across 63 repository files passed. Changes remain local and uncommitted; Phase 3 remains in progress.

### Phase 3 CLI argument validation - 2026-12-16

- CLI commands now reject unexpected trailing arguments with the usage message and exit code 2. This applies to `check`, `run`, `test`, and `repl`, preventing misspelled or misplaced arguments from being silently ignored.
- Added regression coverage for empty and non-empty trailing-argument iterators. Windows CLI smoke checks verified exit code 2 for extra arguments to all four commands.
- Full Windows workspace validation passed 479 tests; formatting, workspace check, strict semantic and Phase 3 Clippy gates, and `git diff --check` passed. Changes remain local and uncommitted.

### Phase 3 payload enum runtime - 2026-12-16

- Implemented approved D015: enum values carry nominal enum identity, a variant tag, and ordered payload values. IR metadata retains declared named-field labels and concrete payload types; named constructor arguments are normalized to declaration order.
- Added positional and named payload construction, payload-pattern extraction with variant guards, nested enum patterns, guard fallback, and host-boundary validation of enum identity, variant, payload arity, and payload types. Unit variants remain supported; payload variants cannot be referenced as constructors without arguments.
- Enum declarations are pre-indexed before payload type lowering, so non-generic payload types may refer to enums declared later in the module. The semantic pattern-matrix checker now short-circuits irrefutable recursive payload columns, preventing stack overflow on recursive enum patterns while preserving finite coverage checks. Generic enum runtime lowering remains unsupported until concrete type substitution is available.
- Added `examples/phase3-enum-payloads.astra` and regression coverage for positional/named construction, nested patterns, forward-declared payload types, invalid arity/types, malformed host values, invalid named-field sets, and payload variants used without constructor arguments. Fresh Windows validation passed all 488 workspace tests (4 diagnostics, 8 CLI integration, 4 CLI unit, 25 IR, 311 semantic, 58 syntax, and 78 VM). Formatting, workspace check, strict semantic and Phase 3 Clippy gates, `git diff --check`, and targeted secret scan across 62 repository files passed. All six Phase 3 examples passed CLI check/run; the payload example returned `42`, its `sample` function rendered `Message.Text("answer", 42)`, and the proof source test passed. Changes remain local and uncommitted; Phase 3 remains in progress.

### Phase 3 unit enum runtime - 2026-12-16

- Added runtime representations and nominal type checking for non-generic enums with unit variants. `Enum.Variant()` constructs a tagged enum value; CLI output prints the canonical `Enum.Variant` form.
- Added executable enum variant patterns, including runtime tag checks, and reused the semantic checker's exhaustiveness diagnostics. Enum values from a different nominal type are rejected at function boundaries.
- Generic enums and payload-bearing variants remain explicitly unsupported in the executable IR and produce diagnostics instead of silently lowering incorrectly.
- Added `examples/phase3-enums.astra` and regressions for constructors, variant matching, nominal type mismatch, and explicit payload-enum rejection. The latest full workspace test run passes 476 tests (4 diagnostics, 7 CLI integration, 4 CLI unit, 25 IR, 310 semantic, 58 syntax, and 68 VM).

### Phase 3 match-expression lowering - 2026-12-16

- Added executable match-expression lowering for Bool, Int, Float, and Str literal patterns, wildcard patterns, binding patterns, and guards. Arms preserve source order and produce expression values.
- Match subjects are evaluated exactly once into a dedicated local. Binding patterns create arm-local immutable bindings visible to guards and arm values. Guard failure continues to the next arm; impossible fallthrough raises a controlled VM runtime error.
- Added `examples/phase3-match.astra` and IR/VM regression coverage for literal selection, binding visibility, guard fallback, boolean/string/float matching, single subject evaluation, nested tuple patterns, and explicit rejection of unsupported enum-variant runtime patterns.
- Latest focused and full-workspace validation includes 473 tests (4 diagnostics, 7 CLI integration, 4 CLI unit, 25 IR, 310 semantic, 58 syntax, and 65 VM). Strict semantic and Phase 3 Clippy gates passed.

### Added
- Implemented typed closure creation and invocation across IR, bytecode, and VM. Closures capture only referenced free lexical bindings by value; later reassignment of an original mutable binding does not change the captured snapshot. Added nested and returned closures, lambda-local `return` with inferred result types, local function-value calls, typed function parameter/return support, and runtime validation of closure capture layouts and signatures. Semantic analysis rejects reassignment of captured bindings with E2064. Lambda parameter types are inferred from expected function types at annotations, function arguments/returns, and conditional results; context-free lambdas still need explicit parameter types. `inout` lambda parameters and effect-bearing function types are not yet executable.
- Added `examples/phase3-closures.astra`, which returns 42 through a closure returned from a named function and passed through a typed function parameter. Added IR and VM regressions for scalar and collection by-value snapshots, nested/returned closures, function-value parameter passing, contextual lambda-parameter inference, precise free-variable capture selection, lambda return-flow/type inference, captured-container lifetime release, unsupported `inout` lambda parameters, and diagnostic propagation for invalid lambda bodies.
- Latest Phase 3 Windows validation after closure runtime support: 467 workspace tests passed (4 diagnostics, 7 CLI integration, 4 CLI unit, 24 IR, 310 semantic, 58 syntax, and 60 VM). Formatting, workspace compilation, semantic and Phase 3 strict Clippy gates, and `git diff --check` passed.
- Added Float compound assignment for mutable local `Float` bindings: `+=`, `-=`, `*=`, and `/=`. Integer-only `//=` and `%=` are rejected for Float locals; `/=` remains rejected for Int locals because `/` returns Float. Added IR lowering and VM execution regression tests.
- Corrected executable division semantics: `/` now returns `Float` for both integer and floating-point operands, while `//` remains integer division truncating toward zero. Added regression coverage for positive/negative integer division and division by zero.
- Added executable integer compound assignment for mutable local `Int` bindings: `+=`, `-=`, `*=`, `//=`, and `%=`. `/=` is explicitly rejected for `Int`, because `/` returns `Float`. The IR lowers supported operations to checked binary operations followed by a local store; unsupported targets/types receive explicit diagnostics. Added IR and VM regression coverage.
- Added `:reset` / `:r` to the interactive REPL. It clears retained function declarations and resets the generated expression counter; `:help` documents the command. Added a regression test for reset state.
- Added substring filtering to `astra test <file.astra> [filter]`. Only tests whose labels contain the supplied filter are executed; an unmatched filter reports `0 tests` and exits successfully. Added regression coverage for matching, non-matching, and absent filters.
- Added per-execution RAII tracking for VM-created list/map/tuple containers, including clone/drop accounting. `VmRunStats` now reports live VM-owned collection containers at return, and `Vm::run_and_drop_with_stats` discards a result and verifies zero tracked containers remain on both success and runtime-error paths. This is container-count tracking, not byte-level heap accounting, and does not count host-created values or string buffers.
- Latest Phase 3 Windows validation after Float compound-assignment support: 450 workspace tests passed (4 diagnostics, 7 CLI integration, 4 CLI unit, 19 IR, 307 semantic, 58 syntax, and 51 VM). Formatting, workspace compilation, both strict Clippy gates, proof/map CLI run/check/test, targeted secret scan, and `git diff --check` passed.
- Extended the interactive `astra repl` type probing to cover supported scalar, homogeneous/nested list, typed map, and selected tuple result types. Added REPL regressions that verify list/map/tuple values and their displayed types. The REPL now accepts multiline expressions and function declarations using delimiter-aware continuation prompts; expression-local variables do not persist between prompts, and `:type` is limited to the executable VM type subset.
- Added the first executable `astra test <file.astra>` workflow: source `test` blocks are independently lowered into VM functions, executed with shared module functions available, and reported as PASS/FAIL with a non-zero exit on failures. Added passing/failing assertion regressions and a test block to the Phase 3 proof example.
- Replaced recursive runtime argument-shape validation with iterative validation, including explicit 1,024-level depth and 1,000,000-node limits. This prevents deeply nested host-supplied list/map/tuple values from consuming unbounded Rust call stack during VM entry or nested calls. Added depth-boundary, nested-map, and malformed-key regressions.
- Added a configurable, per-execution collection-element budget shared across nested calls. List, map, and tuple construction consume the budget, as do new map-key insertions; replacing an existing map value does not consume another element. Added tests for each collection type, nested collection accounting, exact/zero budget boundaries, nested-call accumulation, and map replacement versus insertion.
- Added mutable `Map<K, V>` assignment with checked key/value types, insertion of new keys, replacement of existing values, and rejection through immutable bindings. Added IR and VM regression tests for insertion, replacement, and type/mutability errors.
- Added executable homogeneous `List<T>` values, nested list literals, explicitly typed empty lists, checked indexing, mutation through mutable list bindings, recursive runtime list-argument validation, and list iteration with scoped immutable bindings plus nested-loop-aware `break` / `continue`. Added heterogeneous tuple runtime values, tuple parameter/result typing, compile-time checked literal tuple indexing, bounds-checked dynamic indexing for homogeneous tuples, and recursive tuple argument validation. Added typed map literals and empty-map annotations, deterministic map storage, `Int`/`Bool`/`Str` keys, checked lookup, recursive parameter validation, and CLI map rendering. String literal lowering now strips delimiters and decodes common quoted escapes while preserving raw-string content.
- Added executable runtime `assert` statements to the Phase 3 typed IR and VM. Assertions require a `Bool`; a false condition produces a clear VM assertion error. Added passing and failing assertion regression coverage.
- Started Phase 3 with `astra-ir`, `astra-vm`, and `astra-cli` workspace crates. The first typed IR slice lowers primitive function signatures, local bindings, literals, arithmetic/comparison/logical expressions, and direct named calls; unsupported syntax is diagnosed rather than dropped.
- Added stack bytecode compilation and a bounded interpreter with value-producing `if` branches (including branch-local bindings and expression statements), statement-form `if` with explicit returns, short-circuit `and` / `or`, mutable local variables and type-checked reassignment, bounded `while` loops and integer-range `for` loops with nested-loop-aware `break` and `continue`, a shared VM instruction budget to stop runaway loops and recursion, checked integer arithmetic, runtime argument count/type checks, call-depth limits, local-slot allocation limits, and operand-stack limits.
- Added restricted pure-expression `comptime` evaluation during IR lowering with a 10,000-step fuel budget; names, calls, and statements are rejected.
- Added `astra check` and `astra run` CLI commands plus `examples/phase3-proof.astra`; the proof program passes compile/check and executes to output `42`.
- Phase 3 list, tuple, and map runtime plus dynamic tuple indexing and mutation validation on Windows: 432 workspace tests passed (4 diagnostics, 307 semantic, 58 syntax, 16 IR, 45 VM, 2 CLI). Formatting, workspace check, strict Clippy for semantic and Phase 3 crates, whitespace checks, targeted secret scan, and CLI proof run/check passed. The CLI proof program exercises list construction/iteration, map lookup, and tuple indexing and prints `42`; `examples/phase3-map.astra` demonstrates map insertion, replacement, and deterministic rendering.
- Earlier Phase 3 Windows checkpoint: 404 workspace tests passed (4 diagnostics, 307 semantic, 58 syntax, 9 IR, 24 VM, 2 CLI), including branch-local slot isolation, short-circuit runtime tests, explicit returns from both `if` branches, mutable local reassignment, immutable assignment rejection, bounded `while` execution, nested-loop `break`, `continue`, and runaway-loop instruction-budget enforcement.
- Expanded Phase 2 project imports to resolve public records, generic records, enums, traits, trait objects, generic trait bounds, inherent and trait methods, and transitive public module re-exports.
- Added recursive function-effect subtyping for nested function values, contravariant callback-parameter checks, imported public effect propagation, and terminating-expression return-flow checks.
- Added regression coverage for cross-module effects, imported symbols and constructors, generic trait dispatch, transitive re-exports, callback effect variance, and branch-terminating initializers/assignments.
- Final Phase 2 completion validation on Windows: 369 workspace tests passed (4 diagnostics, 307 semantic, 58 syntax); formatting, workspace check, semantic Clippy with warnings denied, diff check, and targeted secret scan passed.
- Phase 0 language specification, architecture, decision log, and project status; Phase 0 approval recorded on 2026-12-14.
- Root Cargo workspace with astra-diagnostics and astra-syntax crates.
- UTF-8-safe lexer, source spans, trivia retention, structured diagnostics, and Unicode-aware diagnostic rendering.
- Typed AST and recursive-descent / Pratt parser for expressions, statements, functions, constants, tests, records, enums, traits, implementations, imports, and external declarations.
- Parenthesized typed/inout lambdas, match patterns and guards, parallel expressions, parallel-for, named scopes, and syntax-only unsafe/comptime blocks.
- Token-aware canonical formatter with idempotence and literal/comment-preservation tests.
- A 50-program malformed-source diagnostics corpus spanning 10 invalid forms, plus a deterministic UTF-8 fuzz-corpus test.
- Windows-local validation: formatting check, workspace check, and all 55 workspace tests pass.

### Notes
- The 55 passing tests cover the diagnostics and syntax crates only; they do not prove that later compiler phases or runtime semantics exist.
- Parallel, scope, unsafe, and comptime are syntax-only at this stage.
- No installable compiler release or platform release archives have been published.
- The read-only GitHub Actions workspace validation workflow passed on the Phase 2 completion commit in hosted run 49607296579 (all nine steps successful).

### Phase 2 started
- Added the `astra-sema` crate with initial semantic type representations, declaration indexing, lexical binding checks, basic expression/function type checking, and direct capability validation.
- Added 78 semantic-analysis unit tests, including record field/member checks, named record-constructor checks, match-arm binding visibility, trait contract validation, implementation body checking, enum constructor/pattern payload checks, guarded-arm handling, and enum/boolean exhaustiveness; the complete workspace passed all 133 tests in the final local Windows validation.
- Added diagnostics for unknown traits, missing required methods, incompatible method signatures, duplicate methods in trait implementations, duplicate trait implementations, duplicate trait method declarations, and methods not declared by a trait.
- Added semantic diagnostics for duplicate record fields, unknown/missing/duplicate constructor fields, wrong constructor field types, and invalid member access.
- Basic trait method conformance, implementation body checking, and positional/named enum payload validation are implemented; trait bounds, object safety, nested/optional exhaustiveness, complete generic inference, and complete effect inference remain outstanding; basic function generic inference is now available.

- Tightened trait conformance diagnostics: duplicate trait method declarations (E2106), duplicate trait implementations (E2105), and undeclared implementation methods (E2104) are now rejected.
- Added basic structural generic function type inference for scalar and nested list parameters, conflict detection for inconsistent generic arguments, and per-function generic-name scoping. Generic record field access and generic enum match-pattern payloads now substitute type parameters; generic record constructor inference without field type evidence, generic methods, and general constraint solving remain incomplete; generic enum constructor inference is supported when payload values provide type evidence.
- Made enum-variant exhaustiveness conservative: a refutable payload pattern such as Success(1) no longer counts as covering every Success value.
- Added generic trait-bound validation at direct generic function call sites. A bound is accepted only when the inferred concrete type has a matching trait implementation; unknown traits and unsatisfied bounds produce E2073/E2074. Generic trait-bound propagation through higher-order generic calls and generic trait argument substitution remain incomplete; generic implementation targets and Self receiver substitution are covered for current supported forms. Higher-order capability/effect propagation for function values and closures is implemented.
- Tightened generic-bound validation to distinguish actual trait declarations from ordinary nominal types; added a regression test for a record name incorrectly used as a trait bound.
- Generic trait-bound proofs now flow through nested generic function calls: a caller's declared bound satisfies a callee's matching bound, while an unbounded caller parameter is rejected. Added positive and negative regression tests.

- Added recursive generic type substitution for record field access and enum payload pattern bindings, including nested list payloads; added positive and negative regression tests.
- Generic enum constructor calls now infer type arguments from positional or named payload values, including nested generic payload shapes; added positive, nested, and incompatible-type regression tests.
- Generic enum constructor inference now handles nested payload shapes; the semantic crate passes targeted Clippy with warnings denied. Workspace-wide Clippy still reports pre-existing Phase 1 syntax-crate lints.
- Generic record constructor calls now infer type arguments from named field values, including nested collection fields; incompatible inferred types are rejected.
- Trait implementation checking now substitutes `Self` with the concrete implementation target in method signatures and bodies, enabling receiver field access and rejecting mismatched receiver types.
- Function-value calls now enforce their carried capability requirements; lambda bodies infer requirements from direct calls and function values, and closure creation defers capability checks until invocation. Higher-order callback parameters and returned closures preserve explicitly annotated function-type effects. Added positive and negative regression tests.
- Added basic fallible propagation validation: `?` now requires an enclosing fallible return type, and the propagated inner value is checked against the function return type. Lambda bodies do not inherit an enclosing function return context. Added positive and negative regression tests.
- Generic trait declaration parameters are now scoped while indexing trait method signatures. Duplicate generic parameters on records, enums, traits, and functions are diagnosed, as are duplicate named enum payload fields. Added positive and negative regression tests.
- Generic implementation parameter scopes are now available while resolving implementation targets, method signatures, and bodies. Added regression tests for generic record targets and incorrect `Self` receiver substitution.
- Record constructor validation now distinguishes required fields from fields with declared default values. Constructors may omit defaulted fields but still must supply every field without a default; positive and negative regression tests cover both cases.
- Generic nominal type references now validate generic argument arity for records and enums. Missing and excess arguments, including arguments on non-generic types, produce E2076 diagnostics; five positive/negative regression cases cover record and enum declarations.
- Trait implementation signature checking now also compares inout parameter modes; generic record and enum constructor/pattern inference has additional positive and negative coverage.
- Generic trait bounds on functions, records, enums, traits, and implementations are now validated after trait indexing, making results independent of declaration order. Unknown traits are diagnosed even when declarations are unused; duplicate bounds produce E2077. Implementation-level bounds are also available inside implementation method bodies and nested closures, and can satisfy nested generic calls without granting undeclared bounds. Generic function values now retain their generic parameter and trait-bound metadata through local aliases, infer argument and result types at indirect call sites, and validate trait requirements against concrete implementations or enclosing generic bounds. Their capability requirements are also preserved and enforced at indirect calls. Generic function values can now satisfy annotated higher-order callback parameters: generic arguments are specialized from surrounding call-site evidence and trait bounds are checked against concrete implementations or enclosing proofs. Added a deterministic 500-program semantic-analysis stress corpus spanning generic records/enums, traits, callbacks, and capability-bearing functions. Added trait-object safety checks: generic traits, Self-returning methods, and non-receiver Self parameters are rejected when used as `dyn Trait`; a direct `self: Self` receiver remains allowed, and non-trait types are rejected. Object-safety failures use their own diagnostic code (`E2120`), preserving existing enum-constructor duplicate-field diagnostics (`E2113`); added a regression test. Function return-flow analysis now checks that every control-flow path either returns explicitly or yields a tail value. Conditional returns from only one branch no longer incorrectly satisfy a non-optional function return requirement; both-branch returns and a later unconditional return are accepted. Nested conditionals are checked recursively, while returns only inside a potentially unexecuted loop do not satisfy the function's return requirement. Lambda bodies now start with an independent loop-control context, so `break` and `continue` inside a closure cannot target an enclosing loop; direct loop control remains valid, and loops created inside a lambda retain their own local break/continue scope. `fail` statements now require a fallible enclosing return type (E2063), terminate the current control-flow path, and cannot inherit a surrounding function's fallible context inside a lambda. Higher-order calls now contextually type lambda parameters from concrete callback signatures, including calls through function-valued parameters; they check lambda results against the expected return type and infer the lambda body's capability requirements before validating the callback effect contract. Generic direct and function-value calls first infer type arguments from non-lambda arguments, then use the resolved types to contextually type lambda arguments regardless of argument order. Function return-flow analysis now recognizes a match expression with an unguarded wildcard/binding arm when every arm terminates, including guarded arms with a terminating fallback, allowing exhaustive return-only match bodies. Expected-type propagation now flows from annotated local bindings and explicit return statements into list and tuple literals, allowing empty and nested collections to acquire their element types from context and still rejecting mismatched elements.
- Generic record and enum constructor inference now rejects conflicting type evidence across fields or payload values (E2072/E2119).
- Optional propagation now requires an optional-returning function (E2062), alongside the existing fallible propagation checks; positive and negative regression tests were added.

- Added generic trait arguments in implementation headers (for example, impl Convert<Int> for Point), substituted trait type parameters into required method signatures, and added positive, negative-signature, and arity diagnostics tests (E2112).

- Reworked match exhaustiveness into a recursive pattern-matrix check for booleans, optionals (
one / Some(value)), tuples, nested enum payloads, and concrete generic enum payload types. Tuple coverage now checks constructor combinations rather than independent columns; guarded arms remain excluded. Added eight regression tests across optional, nested enum, tuple-correlation, and generic-enum cases.

- Tightened wildcard-row specialization in the recursive pattern matrix so wildcard tuple rows combine correctly with specific constructor rows; added a regression test for mixed wildcard/specific tuple coverage.

- Strengthened ? propagation checking: the propagated success value must now match the enclosing fallible/optional function's inner return type. Added negative tests for incompatible fallible and optional payload types.


- Contextual generic result inference now uses annotated binding and return types to infer type parameters for generic function calls, including zero-argument generic factories. Function tail expressions are checked against declared return types, allowing generic empty collection literals to be checked without losing their type parameter. Added positive and negative regression coverage.
- Expected-type inference now also specializes generic record constructors from annotated binding/return types, including empty generic records with no field evidence; added a regression test.
- Expected-type inference now specializes empty generic enum variants from annotated binding/return types, including variants with no payload values; added a regression test.
- Contextual type checking now propagates expected map key/value types through map literals, including empty maps, and rejects incompatible keys or values. Added positive and negative regression tests.
- Contextual type propagation now reaches both branches of conditional expressions, including nested blocks, and validates each branch against the expected result type. Added positive and negative regression tests.
- Expected result types now propagate into `match` expression arms, allowing empty list and map literals in each arm to infer from the enclosing type. Incompatible arm values are rejected, and return-only terminating arms preserve existing control-flow semantics. Added three regression tests.
- Contextual callback types now flow into lambda result expressions, allowing an empty collection returned by a lambda to infer its element type; incompatible collection elements are rejected. Added positive and negative regression tests.
- Generic trait implementation registry keys now include concrete trait arguments. Separate parameterizations for the same target are allowed, bare generic bounds do not match parameterized implementations, and wrong-arity implementations cannot satisfy generic bounds, and duplicate parameterized implementations are diagnosed; added regression coverage.


### Parameterized generic trait bounds
- Generic bounds now parse and preserve type arguments (for example, T: Convert<Int>), validate trait argument arity (E2078), substitute bound arguments at call sites, and match exact parameterized trait implementations. Parameterized proofs propagate through nested generic calls, generic function-value aliases, callback parameters, and implementation-level bounds into method bodies. Bound type names are checked for unknown types. Cross-parameter references inside trait-bound arguments remain unsupported. Added positive, negative, arity, forwarding, and parser regression tests.

### Forward-referenced generic bound arguments
- Generic trait-bound arguments can refer to any parameter in the full generic parameter list, including later parameters. Function generic scopes are now restored after each function, preventing type-parameter names from leaking into later declarations. Added forward-reference, unknown-type, independent-scope, and implementation-method regression tests. Updated the language grammar and recorded the proposed clarification in DECISIONS.md.

- Added renamed-parameter substitution and mismatched-bound forwarding regression tests; validated forward-referenced bounds on records and enums and the parser grammar for forward references.

### Contextual generic enum payload inference
- Expected enum result types now flow into constructor payload expressions before inference. Nested empty lists, named payloads, and nested generic calls infer from the enclosing enum type; incompatible nested payload element types are rejected. Added positive and negative regression tests.

### Generic trait method signatures
- Trait method signatures now accept generic method parameters. Trait implementation conformance alpha-normalizes method parameter names and checks generic arity, parameter/result types, effects, and inout modes. Generic methods are excluded from trait objects; generic method bounds support concrete and method-generic arguments, including forward references; enclosing trait/implementation generic references receive E2122 until substitution is supported. Direct instance method calls on named concrete types are resolved; trait-object, static, and imported/external dispatch remain unimplemented.

### Function effect subset compatibility
- Function values may now be used where a callback type permits a superset of their required capabilities. Functions requiring capabilities outside the expected callback set are rejected. Generic callback inference follows the same rule. Added positive and negative tests; transitive/private inference and full nested effect subtyping remain incomplete.

### Same-module private function effect inference
- Private functions now infer their required capabilities across direct calls, function-value calls, and invoked callbacks. A fixed-point pass handles call graph order and recursion, unions explicit private effects with inferred effects, and keeps closure creation effect-free until invocation. Public functions must declare effects required by private callees. Cross-module effect inference remains outstanding. Added regression coverage.

### Generic trait method bound validation
- Generic trait method bounds now participate in normalized signature conformance, validate trait existence and argument arity, detect duplicate parameterized bounds, and propagate declared proofs into implementation method bodies. Method-level generic arguments may reference later method parameters. Enclosing trait/implementation generic references are diagnosed with E2122 pending substitution.

### Concrete instance method resolution
- Inherent and trait implementation methods are now indexed and callable on named concrete types. Inherent methods take precedence over trait methods; ambiguous trait matches and duplicate inherent definitions are diagnosed. Generic implementation arguments and bounds are resolved from the receiver, generic method arguments are inferred, and private method effects are propagated into method signatures. Trait-object/static/imported method dispatch remains outstanding. Direct function calls, direct instance method calls, and function-value aliases now preserve inout parameter modes, require matching inout argument markers (E2132), and reject immutable/non-local inout arguments (E2133). Function-type compatibility also compares inout modes so an inout function cannot be passed as an ordinary callback.


### Direct function/method-call inout enforcement
- Call arguments now preserve an optional inout marker in the AST and parser. Direct function, instance-method, and function-value calls validate the marker against the resolved parameter mode (E2132) and require an inout argument to be a mutable local binding (E2133). Function-type compatibility rejects mismatched inout modes. Regression tests cover matching/missing markers, function and method aliases (including chained aliases), and callback incompatibility.

### Inout-aware function types
- Function-type syntax now accepts per-parameter inout markers, such as fn(inout Int) -> Int. The semantic function type retains these modes through declarations, method resolution, aliases, and generic substitutions. Function-type compatibility checks both directions, preventing an ordinary callback from being confused with an inout callback. Regression coverage includes accepted matching callbacks and rejected mismatches.

\n### Enclosing generic substitution in trait method bounds\n- Generic trait-method bounds can now refer to enclosing trait parameters and implementation parameters. Enclosing type arguments are substituted inside bound type syntax before conformance checks and method-call proof checks. Positive and negative tests cover matching and mismatched trait arguments, plus inherent generic implementation methods.\n
\n### Object-safe trait method dispatch\n- Dynamic trait-object values now resolve object-safe instance methods through the declared trait signature. The receiver parameter is removed from the callable type, method effects and inout modes are preserved, and method values can be aliased without losing their call contract. Unknown trait-object members report E2093.\n
\n### Static associated functions\n- Inherent implementations can expose associated functions without an implicit receiver. Calls use TypeName.function(...); generic function parameters are inferred from arguments, and unknown static members report E2135. Generic implementation blocks whose type parameters cannot be inferred from a static receiver remain unsupported.\n

### Phase 2 semantic checkpoint

- External function declarations are now indexed as callable signatures, with parameter and return-type validation at call sites and duplicate-name diagnostics. This is semantic signature support only; it does not link or execute foreign code or establish the unsafe/native ABI boundary.
- Expanded optional/fallible propagation regression coverage for conditional branches, incompatible payload types, and contextually typed lambda boundaries.


### External native capability boundary
- External function signatures now require the `native` capability at call sites. Public callers must declare it; private functions infer it through the existing effect analysis. Added positive and negative regression coverage. This is not an unsafe-block or ABI implementation and does not link or execute foreign code.
- Private callers infer `native` through external calls, and external function-value aliases retain the same effect requirement.


### Project imports and explicit native unsafe boundary
- Added `check_project` for named multi-module analysis, including aliased public function calls/function values, generic imported functions, import visibility, missing-module and duplicate-alias diagnostics, and imported capability checking.
- External function calls now require both `native` and an explicit lexical `unsafe` block; function aliases retain the requirement, while unsafe scope does not leak into deferred closures.
- Added project-import and unsafe-boundary regression coverage. Full Windows workspace suite: 329 tests (4 diagnostics, 271 semantic, 54 syntax).


### Fallible catch and typed error validation
- Added parser and semantic support for `value catch err { ... }`, including scoped `Error` bindings, expected result inference, branch type checks, and terminating handler paths.
- `fail` now accepts only `Str` or `Error` inside fallible functions; optional types accept `none`. Added positive and negative parser/semantic tests.
- Full Windows workspace test suite: 344 tests (4 diagnostics, 283 semantic, 57 syntax).
- Project module graph checking now reports circular imports with E2143 and the detected cycle path.


### Typed unsafe-call metadata
- Replaced the internal pseudo-capability marker with a dedicated function-type unsafe-call property. It propagates through aliases/imports/substitution, remains distinct from `native`, and participates in callback compatibility.
- The new regression rejects treating an external unsafe function pointer as an ordinary safe callback.


### Phase 2 acceptance gate complete
- Completed the Phase 2 semantic analysis gate for types, traits, generics, pattern exhaustiveness, capabilities/effects, project-level public function imports, external unsafe boundaries, and fallible error handling.
- Final local Windows verification: 346 workspace tests (4 diagnostics, 285 semantic, 57 syntax); formatting, workspace check, semantic Clippy with warnings denied, diff check, targeted secret scan, and stub scan passed.
- Phase 3 (IR/interpreter/runtime) has not started.


### CI workflow repair
- Replaced the obsolete Phase 1 snapshot reconstruction/promotion workflow with read-only validation of the current workspace. It runs formatting, workspace check/tests, semantic Clippy, whitespace checks, and targeted secret scanning.
- Removed write permission and automatic source promotion; CI now validates the committed repository rather than reconstructing and copying an old source snapshot.

### Phase 3 - D022 executable optional values

- Added a distinct optional runtime type/value with Some(value) and none construction, Some(binding) and none match execution, guard fallback, semantic exhaustiveness enforcement, and recursive host-boundary validation.
- Added guarded optional matching and malformed/nested host-value regression coverage plus examples/phase3-optionals.astra.
- D022 is implemented and locally validated; Phase 3 remains in progress and unpublished pending full acceptance.
### Phase 3 - D023 executable fallible runtime

- Added a distinct fallible result type/value with successful return wrapping, message-bearing errors, fail construction/forwarding, postfix ? propagation, and catch handlers with scoped Error bindings.
- Added recursive host-boundary validation for fallible success payloads and regression coverage for nested values, panic separation, propagation, and error forwarding.
- Added examples/phase3-fallible.astra; the CLI example returns 85 and demonstrates propagated Err(unavailable) results.
- D023 is implemented and locally validated. Phase 3 remains in progress and unpublished pending full acceptance.

### Phase 3 - D024 executable optional propagation

- Added a dedicated optional-propagation IR node and VM instruction. `Some(value)?` continues with the payload; `none?` returns absence from the current optional-returning function.
- Verified implicit tail and explicit-return propagation, with invalid propagation from a non-optional function rejected by semantic checking. The optional operand is compiled once; absence remains separate from fallible errors.
- Extended `examples/phase3-optionals.astra` to exercise both present-value continuation and early absence return.
- D024 is implemented and locally validated. Fresh Windows validation passed 528 workspace tests; formatting, workspace check, strict Clippy gates, all twelve example CLI checks/runs, whitespace validation, and targeted secret scanning passed. Phase 3 remains in progress and unpublished pending full acceptance.

### Phase 3 - D025 CLI fallible exit behavior

- `astra run` now writes an unhandled top-level `Err(message)` to stderr and exits with status 1; successful `Ok(value)` results retain status 0.
- The REPL `:call` command continues to display `Err(message)` interactively and exits normally. `astra test` behavior is unchanged.
- Added process-level regression tests for failed and successful `astra run` invocations and REPL fallible display. All three D025 CLI integration tests passed.
- Fresh Windows workspace validation passed 531 tests (4 diagnostics, 8 CLI integration, 3 D025 CLI integration, 4 CLI unit, 32 IR, 311 semantic, 58 syntax, and 111 VM). Formatting, workspace compilation, strict semantic and Phase 3 Clippy gates, all twelve example CLI checks/runs, `git diff --check`, and targeted secret scanning across 45 text files passed. Phase 3 remains in progress and unpublished pending full acceptance.

### Phase 3 - D027 record field defaults

- Record fields may declare pure compile-time defaults. The restricted evaluator supports literals, grouping, unary numeric negation/boolean not, and the implemented constant arithmetic, comparison, and boolean operators; it is fuel-bounded and rejects names, calls, statements, and unsupported operations.
- Named constructors may omit defaulted fields, explicit values override defaults, and constructed values retain declaration-order layout. Missing required fields, mixed/positional arguments, duplicate/unknown fields, and type mismatches remain errors.
- Generic defaults are checked after concrete type substitution and can provide inference evidence for otherwise omitted generic fields. Defaults are stored as typed IR constants; the VM does not evaluate arbitrary initialization code.
- Added examples/phase3-record-defaults.astra. The Windows CLI check passed and execution returned 84. Added IR, semantic, and VM regression coverage.
- Fresh Windows validation passed 537 workspace tests (4 diagnostics, 8 CLI integration, 3 D025 CLI integration, 4 CLI unit, 34 IR, 312 semantic, 58 syntax, and 114 VM). Formatting, workspace compilation, strict semantic and Phase 3 Clippy gates, `git diff --check`, all fourteen example CLI checks/runs, and targeted secret scanning across 48 source/config/docs files passed.
- D027 is implemented locally. Full Phase 3 acceptance and publication remain pending.

### Phase 3 - D028 string interpolation

- Ordinary quoted strings now support `{expression}` interpolation with single evaluation in left-to-right order. `Str`, `Int`, `Float`, and `Bool` have deterministic scalar display; unsupported types are rejected during semantic checking. Escaped `{{` and `}}` produce literal braces. Raw and triple-quoted strings remain non-interpolating.
- Added parser coverage and VM regressions for interpolation, scalar formatting, escaped braces, and unsupported types. Added `examples/phase3-string-interpolation.astra`; CLI check and run passed.
- D028 is implemented and owner-approved. Full Windows workspace validation passed 548 tests (4 diagnostics, 11 CLI integration, 4 CLI unit, 34 IR, 312 semantic, 63 syntax, and 120 VM). Formatting, workspace check, strict semantic and Phase 3 Clippy gates, `git diff --check`, and all fifteen example CLI checks/runs passed. Phase 3 remains in progress; full Phase 3 acceptance and publication are not claimed.


### Phase 3 - D029 runtime allocation-byte budget

- Added a configurable cumulative per-run allocation-byte budget (64 MiB default) and exposed admitted estimated bytes through `VmRunStats::allocation_bytes`. The VM reports a clear error when the budget is exceeded.
- Accounts estimated string literal/interpolation buffers, list and tuple backing storage, map entries and growth, and map-iteration snapshots. The estimates are deterministic guards, not allocator-exact or live-heap measurements; host-created values and all clone/mutation allocation paths are not fully instrumented. Existing RAII collection tracking continues to verify container release after result drop and tested failures.
- Added exact-budget, over-budget, statistics, and cleanup regressions. Fresh isolated Windows validation passed all 549 workspace tests, workspace check, formatting, and strict VM Clippy.
- D029 is owner-approved, implemented, and locally validated. Phase 3 remains in progress and unpublished pending full acceptance.


### Phase 3 - D031 structured fallible error values

- Replaced message-only runtime error payloads with `ErrorValue`, carrying a message and optional nested cause. Added host-facing constructors and read-only cause/message accessors.
- `fail Str` creates a root error; `fail Error`, postfix `?`, and `catch` preserve the complete structured value. Default CLI/value display remains concise and prints the outer message. VM panics remain separate and are not caught by `catch`.
- Added VM regression coverage for host-created nested causes, fail forwarding, propagation, and catch preservation. Fresh isolated-target Windows validation passed all 552 workspace tests; workspace check, strict VM/CLI Clippy, formatting, and `git diff --check` passed.


### Phase 3 - D032 lexical defer execution

- Added lexical-scope defer registration and LIFO cleanup on normal scope exit, return, fallible/optional propagation, and loop `break`/`continue`. Deferred expressions execute at scope exit against the live local frame.
- Runtime errors trigger remaining cleanup without replacing the original error. Host panics remain Rust panics; VM unwinding drains active scopes, continues after secondary cleanup panics, and resumes the original panic payload.
- Deferred bytecode retains an instruction-aligned source map: nested expression instructions keep their own spans, while compiler-generated instructions fall back to the enclosing expression span. A deterministic nested-scope panic-injection regression verifies outer cleanup continues after an inner cleanup panic and the original execution panic is preserved.
- Added coverage for cleanup panics triggered after recoverable runtime errors; remaining nested scopes still drain and the host panic remains distinct from `VmError`. Deferred bytecode source maps cover generated control-flow instructions and stay aligned with the synthetic function bytecode. Fresh isolated-target Windows workspace validation passed 563 tests; workspace check, strict VM Clippy (`--no-deps`), formatting, and `git diff --check` passed. D032 implementation is complete and remains unpublished.

- D033 approved: documented the initial deterministic `Set<T>` contract. Added ordered VM set storage, deduplicating construction, idempotent insertion, membership/removal operations, sorted iteration snapshots, primitive VM tests, semantic `Set<T>` typing with primitive-only element restrictions, and source-level `for`-iteration lowering. Added source-level `Set.from(list)`, `insert`, `contains`, and `remove` lowering with VM integration tests; end-to-end sorted iteration and order-independent equality are covered. Added collection-element and allocation-byte budget tests for set construction, idempotent insertion, iteration snapshots, and cleanup after budget exhaustion. Added source-level coverage for absent-member removal and duplicate insertion. Generic Set<T> typing is accepted, while generic-function execution remains outside the Phase 3 IR subset. Method receivers remain limited to named local set bindings. Follow-up regressions verify empty-set construction through an explicitly typed empty `List<T>` and membership checks on immutable set bindings. The specification now records the current compiler boundary: set instance methods require named local bindings, mutation requires `var`, and an empty list needs an explicit `List<T>` annotation. Generic `Set<T>` signatures type-check, but generic-function execution remains outside the Phase 3 IR subset. Added an allocation-byte budget regression for insertion, covering exact-limit success, limit exhaustion, and cleanup. D033 is implemented within the documented initial executable subset. Final workspace validation passes with 585 tests; workspace check, strict VM Clippy, formatting, and diff checks pass.
