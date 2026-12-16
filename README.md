# Astra

Astra is a general-purpose, statically typed programming language project implemented in Rust.

## Current status

**Phase 2 is accepted. Phase 3 is in progress:** the typed IR, bytecode VM, compile-time constant evaluation, and CLI slice are implemented locally. The workspace contains diagnostics, syntax, semantic analysis, IR, VM, and CLI crates. Approved D015-D032 runtime features have been implemented and locally validated; Phase 3 has not yet been accepted. The IR/VM execute typed closures with by-value captures, nested/returned closures, local function-value calls, and typed function parameters/results. Captured bindings cannot be reassigned from inside a closure (E2064).

Implemented foundations:
- UTF-8-safe lexer, source spans, trivia retention, structured diagnostics, and Unicode-aware rendering.
- Typed syntax AST, recursive-descent / Pratt parser, and canonical formatter.
- Semantic type checking for primitive, collection, tuple, function, optional, fallible, record, enum, trait, and trait-object types.
- Generic function/value inference, expected-type propagation, parameterized trait-bound proof checking, and generic record/enum constructor inference for the covered language subset.
- Record field and constructor validation, trait conformance, object-safety checks, concrete/static/inherent/trait/trait-object method resolution, and `inout` argument-mode enforcement.
- Recursive finite-pattern exhaustiveness for booleans, optionals, tuples, and nested enum payloads, with guarded/refutable arms excluded from coverage.
- Capability/effect checking for direct and indirect calls, closures, returned function values, nested callback types, and imported public APIs.
- Optional and fallible `?` propagation, scoped `Error` bindings, `catch` result checks, `fail` validation, and terminating-path return-flow checks for the supported subset.
- Project-level import checking for public functions, records, generic records, enums, traits, methods, trait objects, and transitive public re-exports, including visibility, duplicate alias, missing module, and cycle diagnostics.
- External declarations require the `native` capability and an explicit lexical `unsafe` block at invocation; aliases preserve this requirement.

Private functions infer capabilities to a fixed point across direct calls, function-value calls, and invoked callbacks. Declared effects on imported public functions propagate into private callers. Function-effect compatibility is recursive through nested function values and applies contravariant callback-parameter checks; closure creation alone remains effect-free.

The semantic slice has 312 focused tests. The latest isolated-target Phase 3 Windows workspace validation after D032 has 563 tests (4 diagnostics, 12 CLI unit, 3 CLI integration, 1 runtime-diagnostics integration, 34 IR, 312 semantic, 63 syntax, and 134 VM). Formatting, workspace compilation, strict VM/CLI Clippy, whitespace checks, and all fifteen example CLI checks/runs passed. The CLI proof program at `examples/phase3-proof.astra` runs through the semantic checker, typed IR, bytecode compiler, and VM and returns 42. `examples/phase3-map.astra` demonstrates map insertion, replacement, and deterministic CLI output. `examples/phase3-match.astra` demonstrates scalar and nested-tuple literal, binding, guard, and wildcard match execution. `examples/phase3-enums.astra` demonstrates unit enum construction and exhaustive variant matching. `examples/phase3-enum-payloads.astra` demonstrates positional and named payload construction, nested payload matching, and guarded fallback. `examples/phase3-generic-enums.astra` demonstrates concrete `Option<Int>` / `Packet<Str>` monomorphization, payload-driven generic argument inference without annotations (including typed function results), collection payload substitution, and nested matching. `examples/phase3-records.astra` demonstrates named record construction, nested records, chained field access, and generic `ValueBox<T>` inference from a nested record-field expression. `examples/phase3-nested-generic-records.astra` demonstrates recursive substitution through `Envelope<T> { payload: Box<List<T>> }`, nested generic nominal identities, and validation at a typed function boundary. `examples/phase3-optionals.astra` demonstrates `Some`/`none` construction and matching inside lists, maps, and tuples, typed function-boundary validation, and optional `?` propagation for both present and absent values. `examples/phase3-fallible.astra` demonstrates `T!` success/error results, `fail`, `?`, `catch`, and typed error bindings. `astra run` now reports source-mapped runtime failures with file/line/column and an ordered call stack. Expected `T!` errors remain distinct. It exits with status 1 and writes an unhandled top-level fallible error to stderr; successful `Ok(value)` results remain exit status 0. The REPL's `:call` command continues to display `Err(message)` without terminating. Run `cargo run -p astra-cli -- run examples/phase3-records.astra make_point` to print `Point(42, "answer")`. Match subjects are evaluated once, and impossible runtime fallthrough traps safely. Pure literal/operator expressions in `comptime { ... }` are evaluated during lowering with a 10,000-step fuel limit. The VM enforces call-depth, local-slot, operand-stack, total instruction-execution, and cumulative collection-element and estimated allocation-byte limits (64 MiB default). VM-created list/map/tuple containers are tracked across clones and drops; `Vm::run_with_stats` reports live containers at return, and `Vm::run_and_drop_with_stats` verifies that tracked containers are released after the result is discarded. Allocation-byte statistics estimate VM-created string and collection backing buffers; they are not allocator-exact or live-heap measurements and do not comprehensively cover host-created values or every clone/mutation path. Host-supplied nested arguments are validated iteratively with depth and node-count limits.

## Important limitations

Astra is not yet a complete compiler. The semantic crate exposes `check_project` for dot-separated module maps. It resolves aliased public functions, records, generic records, enums, traits, trait objects, generic bounds, inherent and trait methods, and transitive public module re-exports. It preserves declared effects on imported public APIs and propagates them into private callers. Python-library imports are parsed but are not yet resolved to callable signatures or a runtime bridge. Some mixed generic expected-type inference cases and the complete optional/fallible control-flow and error model still need additional work. External calls require both the `native` capability and an explicit lexical `unsafe` block, including through function-value aliases; this is semantic enforcement only, not ABI or runtime implementation. The Phase 3 IR/VM currently supports a deliberately small executable subset: primitive function parameters and results, local bindings, integer/float/boolean/string literals, homogeneous `List<T>` values (including nested and explicitly typed empty lists), typed `Map<K, V>` values, heterogeneous tuple values with statically checked literal indexing and dynamic indexing for homogeneous tuples, list and map indexing, list and map mutation through mutable local bindings, direct named function calls, and typed function values/closures with by-value captures of referenced free lexical variables, nested/returned closures, and invocation through local variables. Closure lambda parameter types are inferred from an expected function type supplied by local annotations, function arguments/returns, or conditional results; context-free lambdas still need explicit parameter types. `inout` closure parameters and effect-bearing function types are not in the executable subset. It supports value-producing `if` expressions with branch-local `let` bindings and expression statements, statement-form `if` with explicit branch returns, short-circuit evaluation for `and` / `or`, runtime `assert` statements, mutable local variables with type-checked reassignment, `Int` compound assignments (`+=`, `-=`, `*=`, `//=`, `%=`), and `Float` compound assignments (`+=`, `-=`, `*=`, `/=`); integer `/=` and Float `//=`, `%=` are rejected to preserve operator result types, and bounded `while` loops plus integer-range and list-iterating `for` loops with nested-loop-aware `break` and `continue`; list and map lookups are checked at runtime; list elements and map keys/values are recursively validated at function boundaries. Maps currently support `Int`, `Bool`, and `Str` keys, explicit annotations for empty maps, checked lookup, deterministic key-ordered iteration as key-value tuples, and recursive function-argument validation. Ordinary quoted strings support left-to-right, single-evaluation `{expression}` interpolation for `Str`, `Int`, `Float`, and `Bool`; `{{` and `}}` encode literal braces. Raw and triple-quoted strings remain non-interpolating, and unsupported interpolation types are rejected during semantic checking. Match lowering currently supports Bool, Int, Float, and Str literal patterns, wildcard and binding patterns, guards, and expression-valued arms; semantic analysis enforces exhaustiveness, the subject is evaluated once, and an impossible fallthrough traps. Payload-bearing enums are executable for positional/named construction and supported nested variant patterns; named fields are stored in declaration order, and host values are validated against nominal identity and payload types. Concrete generic enum instantiations are monomorphized with distinct nominal identities and substituted payload types. Constructors infer generic arguments from primitive, list, map, and tuple payload values when all parameters can be determined consistently; payload-free variants still require contextual enum types. Optional values use a distinct runtime representation: `Some(value)` constructs a present value and `none` constructs absence; `Some(binding)` and `none` patterns execute with guard fallback and semantic exhaustiveness checks. Host-supplied optional payloads are recursively validated, including inside collections; nested tuple patterns and unit enum variants are executable when their component patterns are supported. Records are executable through named construction, nested record values, read-only field access, and nominally checked host-boundary validation. Record fields are stored in declaration order; named constructors may omit fields only when pure compile-time defaults are declared, and explicit values override defaults. Generic record constructors infer concrete type arguments from named field values, including nested collection and generic-record compositions; concrete identities such as `Box<Int>` and `Box<List<Int>>` remain distinct. Generic arguments are retained in IR metadata, nested generic field types are recursively instantiated (including recursive record declarations), and substituted nested field types are checked at function boundaries. Record defaults are evaluated as typed constants during lowering; generic defaults are checked after substitution and may provide type-inference evidence. Direct assignment to a declared record field is supported only through a mutable local record binding; nested field paths and mutation through shared aliases are rejected. Trait dispatch and foreign calls are not yet executable. The fallible runtime subset executes `T!` success/error results, `fail`, `?`, `catch`, scoped `Error` bindings, and recursive host-boundary validation; source-mapped stack traces and structured error cause chains are implemented under D030 and D031. Lexical `defer` cleanup and panic-safe unwinding are implemented under D032. `astra run` exits 1 for an unhandled top-level fallible error. `comptime` currently accepts only pure literal/operator expressions and rejects names/calls/statements. The VM is a prototype, not a production runtime; `Vm::run_with_stats` exposes per-run instruction, collection-element, and VM-owned live-container accounting; `Vm::run_and_drop_with_stats` checks for unreleased tracked collection containers. Full allocator-exact heap/byte accounting and comprehensive host-created-value/clone tracking are not implemented. LLVM/native/WebAssembly, scheduler/concurrency, package manager, and standard library remain unimplemented. The first REPL supports multiline expressions and function declarations, `:type`, `:help`, `:reset` / `:r`, `:quit`, and function declarations retained between prompts until reset. `:type` currently recognizes the supported scalar types, selected homogeneous/nested list and map types, and selected tuple shapes by checking candidate types against the VM subset; it is not a general-purpose type-inference API. Local variables do not persist between prompts. Multiline continuation currently uses balanced delimiter tracking and is intended for block/declaration input.

The read-only GitHub Actions workspace validation workflow completed successfully in run [49594666724](https://github.com/ram1234598766-dotcom/Astra-Programming-Lang/actions/runs/49594666724).

## Build and test from source

Requirements: Rust 1.85 or newer and Cargo.

~~~powershell
cargo fmt --all -- --check
cargo check --workspace
cargo test --workspace

# Run the Phase 3 proof program
cargo run -p astra-cli -- run examples/phase3-proof.astra

# Run the closure capture / function-value example (prints 42)
cargo run -p astra-cli -- run examples/phase3-closures.astra

# Check a source file without executing it
cargo run -p astra-cli -- check examples/phase3-proof.astra

# Execute all source-level test blocks
cargo run -p astra-cli -- test examples/phase3-proof.astra

# Run only tests whose labels contain a substring
cargo run -p astra-cli -- test examples/phase3-proof.astra proof

# Start the interactive interpreter (`:reset` clears retained functions)
cargo run -p astra-cli -- repl
~~~

## Install

**macOS / Linux**
~~~sh
curl -fsSL https://raw.githubusercontent.com/ram1234598766-dotcom/Astra-Programming-Lang/main/install.sh | sh
~~~

**Windows PowerShell**
~~~powershell
irm https://raw.githubusercontent.com/ram1234598766-dotcom/Astra-Programming-Lang/main/install.ps1 | iex
~~~

**No installable release is published yet.** The installers deliberately report that no tested release is available until platform archives and a SHA256SUMS manifest are published. Do not treat source code as an installable binary.

## Design and progress

- [SPEC.md](SPEC.md) — language specification
- [ARCHITECTURE.md](ARCHITECTURE.md) — compiler architecture
- [DECISIONS.md](DECISIONS.md) — recorded decisions
- [STATUS.md](STATUS.md) — verified implementation status
- [CHANGELOG.md](CHANGELOG.md) — project changes
- [LICENSE](LICENSE) — MIT License

## Phase 1 source backups

The checksummed source snapshots and sequential parser patches remain available under [backups](backups/).

The new record mutation proof is examples/phase3-record-mutation.astra; it checks and executes direct field assignment through a mutable record local. The record-default proof is examples/phase3-record-defaults.astra; it checks and executes constant defaults, generic inference from a default, and explicit field values.


### Runtime diagnostics

The Phase 3 VM preserves source spans on bytecode instructions and adds source location plus call-stack frames to runtime failures. `astra run` renders file/line/column context and the ordered call stack. Expected `T!` errors remain separate from VM runtime failures. Source mapping is statement/expression-region precise, not token-level for every synthetic instruction.


### Structured fallible errors

Phase 3 D031 adds structured expected `T!` errors with a message and optional nested cause. The VM host API exposes `ErrorValue::new`, `ErrorValue::with_cause`, `message()`, and `cause()`. Error forwarding, postfix `?`, and `catch` preserve causes; default display remains concise. VM panics remain distinct from recoverable fallible errors.
