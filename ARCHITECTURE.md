# Astra Compiler Architecture

**Status:** Phase 0 architecture — approved by the project owner on 2026-12-14; Phase 1 syntax foundation locally verified
**Architecture version:** 0.1-draft  
**Implementation language:** Rust  
**Workspace:** Cargo workspace

## 1. Design principles

1. **One semantic pipeline:** parsing, name resolution, type checking, capabilities, and typed IR are shared by the interpreter and LLVM backend.
2. **Correctness before optimisation:** every lowering has tests and source mappings; optimisations preserve observable behaviour.
3. **Lossless source handling:** syntax data preserves comments, trivia, and source positions for formatting and editor tooling.
4. **Explicit effects and ownership:** capability effects and retain/release operations are represented in IR, not inferred ad hoc by each backend.
5. **Interpreter first:** the VM enables `run`, `repl`, tests, and `comptime` without LLVM being installed.
6. **No dependency execution during install:** package resolution and extraction are data-only operations.
7. **Cross-platform by construction:** host services are behind narrow runtime interfaces, with CI on Linux, macOS, and Windows.

## 2. Workspace layout

```text
astra/
├── Cargo.toml                 # workspace manifest and dependency policy
├── rust-toolchain.toml        # approved, tested Rust toolchain pin
├── CLAUDE.md                  # agent commands and conventions
├── STATUS.md                  # verified feature status
├── DECISIONS.md               # decisions and rationale
├── SPEC.md                    # language specification
├── ARCHITECTURE.md            # this document
├── crates/
│   ├── astra-syntax/           # lexer, lossless syntax tree, parser, spans
│   ├── astra-diagnostics/      # diagnostic model, codes, renderers
│   ├── astra-sema/             # scopes, name resolution, types, effects
│   ├── astra-ir/               # typed IR, lowering, optimisation, ownership
│   ├── astra-vm/               # bytecode compiler and interpreter
│   ├── astra-llvm/             # LLVM IR generation and target emission
│   ├── astra-runtime/          # values, memory, strings, collections, tasks
│   ├── astra-pkg/              # manifests, resolver, cache, lockfile, archive safety
│   ├── astra-lsp/              # language-server protocol implementation
│   └── astra-cli/              # `astra` command and orchestration
├── std/                        # Astra standard-library modules
├── templates/                  # CLI, library, web project templates
├── examples/                   # proof programs
├── tests/
│   ├── run/                    # program / expected-output tests
│   ├── fail/                   # invalid programs / expected diagnostics
│   ├── differential/           # VM/native/wasm behaviour comparisons
│   ├── fmt/                    # formatter idempotence and source fixtures
│   └── packages/               # resolver and archive-security fixtures
└── benches/                    # Astra and reference C benchmark programs
```

The crate names and responsibility boundaries follow the master build prompt. Internal modules may be added without changing these public boundaries. A crate should not reach into another crate's private implementation details.

## 3. Compilation pipeline

```text
UTF-8 source
   │
   ▼
source manager ──► lossless tokens / trivia
   │
   ▼
lexer + recursive-descent parser + Pratt expressions
   │
   ▼
lossless syntax tree + recoverable syntax diagnostics
   │
   ▼
module graph + name resolution
   │
   ▼
type inference + trait checking + exhaustiveness + capability effects
   │
   ▼
typed, source-mapped mid-level IR
   │
   ├──► bytecode lowering ──► VM ──► `run`, `repl`, `test`, `comptime`
   │
   └──► ownership / optimisation passes ──► LLVM IR ──► native or wasm
```

The parser is hand-written recursive descent. Expression parsing uses a Pratt parser with the precedence table in `SPEC.md`. Error recovery synchronises at statement boundaries, closing delimiters, and declaration starts so one malformed construct does not suppress all following diagnostics.

The syntax tree must be lossless enough for canonical formatting and LSP edits. A traditional abstract syntax tree alone is insufficient because it drops comments and formatting trivia. The syntax layer should therefore retain tokens/trivia and expose typed AST views to later compiler stages.

## 4. Crate responsibilities and contracts

### 4.1 `astra-syntax`

- UTF-8 source files, stable file IDs, byte offsets, line/column conversion.
- Lexer with complete token spans and comment/trivia retention.
- Recursive-descent declarations/statements and Pratt expression parser.
- Error recovery with syntax diagnostics; malformed input must not panic.
- Lossless syntax representation suitable for `fmt` and LSP incremental updates.
- Grammar tests, golden parse trees, malformed-input corpus, and fuzz targets.

It must not perform type checking, resolve imports, or execute expressions.

### 4.2 `astra-diagnostics`

- Stable diagnostic code registry (`E####`, warning codes, and notes).
- Structured labels, primary/secondary spans, help text, and related locations.
- Human-readable terminal rendering and `--json` serialization.
- A diagnostic is data; rendering does not change compiler state.
- Tests verify codes, source excerpts, Unicode columns, and JSON stability.

### 4.3 `astra-types`

- Module loading and import graph construction.
- Lexical scopes and declaration indexing, including declarations that appear later in a module.
- Type representation, unification/inference, generic constraints, trait implementation checks, and trait-object validation.
- Exhaustiveness checking for `match`.
- Capability/effect inference for private functions and explicit checks for public functions and function values.
- Cross-target capability validation (for example, browser code cannot use unrestricted filesystem APIs).

The type checker must produce a typed representation consumed by `astra-ir`; it must not rely on LLVM or VM execution to validate a program.

### 4.4 `astra-ir`

The typed mid-level IR is the semantic meeting point for both backends. It should make the following explicit:

- Static types and resolved symbol identities.
- Control-flow blocks and terminators.
- Error propagation, optional branches, and panic paths.
- Capability requirements on calls and function values.
- Ownership operations (retain, release, clone/freeze, make-unique) shared by both backends.
- Source spans for diagnostics, panic traces, and debug information.
- Suspension points for the proposed browser-I/O lowering, if the prototype is approved.

Use an SSA-like control-flow form where practical. Preserve high-level constructs long enough to produce good diagnostics, then lower them into simpler control flow. Monomorphise generic functions before code generation. Keep dynamic trait-object calls explicit.

Optimisations must be deterministic and individually testable. The first implementation should prefer a small set of safe, observable optimisations over an ambitious optimiser.

### 4.5 `astra-vm`

- Bytecode format internal to the compiler release (not promised as a stable user-facing ABI in 0.1).
- Bytecode compiler from typed IR.
- Interpreter for values, calls, control flow, error propagation, closures, and tests.
- The Phase 3 VM prototype now supports typed closure values, generated closure functions, by-value snapshots of referenced free lexical locals, nested/returned closures, local function-value invocation, and function-typed parameters/results. Closure capture layouts and signatures are checked at runtime; captured collection containers participate in VM lifetime tracking.
- The Phase 3 IR/VM lowers expression-valued match arms for Bool/Int/Float/Str literals, wildcard and binding patterns, guards, nested tuple patterns, and enum variants with supported nested payload patterns, including concrete generic enum instantiations. It evaluates the subject once, scopes binding slots to the matching arm, preserves arm order, checks variant tags before extracting payloads, and traps defensively if no arm matches. Under approved decision D022, optional values use a distinct runtime representation with `Some(value)` and `none` construction, `Some(binding)`/`none` match patterns, guard fallback, semantic exhaustiveness checks, contextual construction inside lists, maps, and tuples, and recursive host-boundary validation of nested optional values. Under approved decision D024, postfix `?` unwraps `Some(value)` and immediately returns `none` from an optional-returning function when absence is encountered, including explicit-return paths; the operand is evaluated once and absence remains distinct from fallible errors. Under approved decision D023, fallible values use a distinct success/error runtime wrapper; successful returns are wrapped, `fail` constructs or forwards message-bearing errors, `?` propagates failures through fallible callers, and `catch` branches to a handler with a scoped `Error` binding. Runtime panics remain separate from fallible errors. Approved D030 adds source-mapped stack traces; approved D031 represents expected fallible errors as structured message-and-cause values. Under approved D025, `astra run` converts an unhandled top-level fallible error into a concise stderr message and exit status 1, while successful results retain exit status 0 and REPL `:call` continues displaying errors interactively.
- The Phase 3 IR/VM supports unit and payload-bearing enums under approved decision D015. Runtime values carry nominal enum identity, variant tag, and ordered payload values. Concrete generic instantiations are monomorphized into distinct identities such as `Option<Int>` and `Option<Str>`; generic parameters are substituted through supported collection and tuple payload shapes before constructor, pattern, and host-boundary validation. Generic enum constructors infer arguments from primitive, list, map, and tuple payload values, and other expressions with statically known types such as local values and function results, when the evidence is complete and consistent; payload-free variants require contextual typing. Named constructor arguments are normalized to declaration order, and payload extraction occurs only after the variant tag matches.
- Under approved decision D017, map iteration materializes a deterministic ascending-key snapshot at loop entry; each loop binding receives a two-element `(key, value)` tuple, and source-map mutation cannot alter the active traversal. The snapshot is charged to the shared collection-element budget.
- The Phase 3 IR/VM supports records under approved decision D016 and generic record instantiation under D020–D021. Runtime values carry nominal record identity and ordered field values; metadata is specialized per concrete generic identity and retains both concrete generic arguments and substituted field types. Constructors require all fields by name, infer generic arguments from field-value types (including nested generic record values), and normalize values to declaration order. Nested generic fields such as `Envelope<T> { payload: Box<List<T>> }` are recursively instantiated with distinct concrete identities. Placeholder metadata safely resolves recursive generic record declarations without unbounded expansion. Field access lowers to a checked indexed projection that verifies nominal identity. Host-boundary validation checks identity, field count, and recursively substituted nested field types. Field defaults are evaluated as typed compile-time constants during lowering under D027; direct field mutation is supported only through mutable local record bindings under D026.
- Lambda-local `return` statements infer and validate closure result types, including conditionals whose branches both return. The current executable closure subset infers lambda parameter types from expected function types supplied by local annotations, function arguments/returns, and conditional results; context-free lambdas still require explicit parameter types. It excludes `inout` lambda parameters and effect-bearing function types. This prototype does not yet implement the full runtime ownership model described below.
- Task-local copy-on-write is implemented for VM collection values. The Phase 5 host/runtime Shared/Weak core is implemented with a Send+Sync payload mirror, explicit graph-edge accounting, weak upgrades, version-checked updates, and a bounded quiescent cycle collector; source-language lowering and broader graph stress acceptance remain in progress.
- `comptime` runs in a restricted VM instance with no host capabilities and strict step/memory fuel.
- Runtime panics include original `.astra` source locations.

`astra run`, `repl`, and `test` must not require LLVM. This is a central installation and iteration advantage.

### 4.6 `astra-llvm`

- LLVM module and target-machine creation through Inkwell.
- Lower typed IR and the shared ownership operations to LLVM IR.
- Emit native objects/executables and WebAssembly object/module output.
- Keep target triples, data layouts, calling conventions, and runtime ABI in one target configuration layer.
- Verify LLVM modules before emission and report codegen failures as compiler diagnostics.
- Do not duplicate type checking, capability checking, or language semantics.

**Approved toolchain (D005):** Inkwell 0.11.0, LLVM 23.1.8, feature flag `llvm23-1`. The exact Inkwell crate version is pinned in `crates/astra-llvm/Cargo.toml`, Cargo.lock pins its Rust dependency graph, and LLVM 23.1.8 is asserted in hosted CI. Inkwell and LLVM must be upgraded together under a deliberate decision, not opportunistically.

LLVM is a build-time dependency for the compiler backend. The first release should keep it out of the interpreter-only installation path. A user-facing installer may download the approved matching backend/toolchain after explicit selection.

### 4.7 `astra-runtime`

- Runtime representations for primitive values, strings, byte buffers, collections, records, enums, closures, and trait objects.
- Copy-on-write containers and retain/release primitives.
- `Shared<T>`, `Weak<T>`, atomic shared ownership, and cycle-collection support.
- Task scheduler, structured scopes, cancellation, and channels.
- Host interfaces for files, networking, process execution, environment, database, DOM, and other capabilities.
- Stable internal ABI between generated code and runtime, versioned with the compiler release.

The runtime must not implement cryptographic algorithms. The crypto module wraps a reviewed library. Runtime unsafe code is isolated, documented, and sanitizer-tested.

### 4.8 `astra-pkg`

- Parse and validate `astra.toml` and `astra.lock`.
- Resolve direct and transitive Git dependencies, semver constraints, major-version aliases, cycles, and conflicts.
- Download to a content-addressed/shared cache and install to project-local package storage.
- Validate SHA/content hashes on every install and detect moved tags.
- Defend against archive path traversal, unsafe symlinks, excessive uncompressed size, and malformed metadata.
- Display required capabilities and obtain approval when a package first requests them or an update adds new ones.
- Never invoke package code, build scripts, dependency tasks, or bundled executables.
- Read `GITHUB_TOKEN` only from the process environment and never include secrets in logs or diagnostics.

The resolver and extraction logic should be testable against local fixture repositories without network access.

### 4.9 `astra-lsp`

- Implement document open/change/close, diagnostics, hover, completion, go-to-definition, references, formatting, and symbol navigation as features become available.
- Reuse compiler services instead of creating a second parser/type checker.
- Support incremental parsing where practical, but correctness takes precedence over incremental speed.
- Never block the editor on network package resolution; unresolved imports should be represented explicitly.

### 4.10 `astra-cli`

- Parse commands and flags, locate project roots, load manifests, and orchestrate the crates.
- Keep command behaviour and exit codes stable and documented.
- Provide actionable missing-toolchain messages; `run`, `check`, and `repl` should work without LLVM.
- Avoid embedding compiler semantics in the CLI.

## 5. Runtime memory model

The runtime uses two ownership domains:

1. **Task-local values:** local non-atomic reference counts for immutable/COW values. Phase 5 implements this domain for VM collection handles with `Rc<T>` backing and a single `Rc::make_mut` detach boundary. Mutation reuses storage only when uniquely owned; a value with multiple local owners detaches before writing.
2. **Cross-task handles:** atomic ownership for `Shared<T>`, channels, task handles, servers, and other explicitly thread-safe references. The Shared/Weak host/runtime representation and quiescent cycle collector are implemented under approved D036; source-language lowering and Phase 5 stress acceptance remain open.
An immutable value crossing a task boundary is copied/frozen into a representation that is safe to transfer. A local `Rc`-style pointer must never be sent to another worker. The type checker checks the transfer rule; runtime assertions protect internal invariants.

`Shared` cycle collection is a high-risk item. D035 approves a separate tracked graph for `Shared` allocations, with weak edges and a safe-point/trial-deletion collector. Approved D036 specifies the concrete `SharedValue`, node identity, edge-accounting, and quiescent collection protocol; the initial implementation is in progress and concurrent collection remains deferred to Phase 8. Ordinary values must not need global tracing. Tests must cover cycles, weak references, drop ordering, collection budgets, and zero outstanding allocations where expected.

## 6. Error and panic flow

The IR distinguishes:

- **Expected errors:** explicit result values; `?` branches to the caller's error return path.
- **Optionals:** explicit presence/absence branches.
- **Panics:** exceptional runtime failure for programmer errors and invariant violations; include stack/source metadata.

The VM and native backend must share the same language-level failure meaning for the supported subset. Under approved decision D034, the Phase 4 scalar LLVM backend reports assertion and checked-arithmetic failures through the versioned `RuntimeFailureAbiV1` contract, with stable error categories, VM-compatible messages, exit status 1, and the primary source file/line/column when source metadata is available. The native runtime does not unwind through the C ABI. Native stack-trace formatting may differ: this Phase 4 scalar milestone reports the primary failure location only and does not maintain ordered Astra-to-Astra call frames. This is an explicit scope boundary, not a claim of full-language native execution; broader native runtime values, call-frame tracking, and cross-platform backend validation remain future work. No arbitrary exception mechanism is exposed in Astra 0.1.

## 7. Concurrency runtime

Structured task scopes own all spawned tasks. Scope exit joins children. A first failure records the originating error and requests cooperative cancellation of siblings. Cancellation checks occur at supported I/O, channel, and sleep suspension points. The scope returns the first error only after children have reached a safe completion/cancellation point.

Channels are typed runtime handles with explicit open/closed state. Blocking-looking `send` and `receive` operations suspend worker tasks rather than spin. Closure is observable to receivers and senders through fallible outcomes. Backpressure and capacity are explicit.

## 8. Browser I/O and WebAssembly lowering

A browser cannot be made to wait synchronously for Promise-based I/O on the main thread. If Astra retains ordinary blocking-style source syntax, the compiler must lower the call chain that can suspend into resumable state. The JS loader starts the host operation and resumes the wasm continuation after completion.

Required prototype acceptance criteria:

- A small Astra browser program can make one HTTP request and continue execution in source order without `async`/`await` syntax.
- The browser event loop remains responsive.
- Errors propagate through `?` and `catch` identically to the VM's language semantics.
- Stack/source diagnostics identify the original Astra call chain.
- The lowering does not accidentally make pure code suspendable.

If these criteria cannot be met with an acceptable implementation cost, use an explicit event/callback browser API for v1 and record the difference in `SPEC.md`. Do not ship an API that blocks or freezes the browser main thread.

## 9. Native and WebAssembly toolchain strategy

### 9.1 Native

The LLVM backend emits target-specific objects. Linking uses the host's supported system linker and C runtime. The compiler must report missing linkers or SDK components with installation guidance. Cross-compilation is not guaranteed in 0.1 unless the target sysroot and linker are installed.

### 9.2 WebAssembly

The wasm target uses LLVM's WebAssembly code generation plus `wasm-ld` or the corresponding linker for the selected target. The compiler packages the wasm module, JavaScript loader, and HTML shell. Host APIs are imported through a narrow runtime ABI. Browser permissions and unsupported capabilities are checked before emission.

### 9.3 Toolchain distribution

- Interpreter-only operations (`run`, `check`, `repl`, `test` for VM-compatible tests) do not require LLVM.
- Native/wasm code generation requires the approved LLVM version and linker/target support.
- Developers use the pinned Rust toolchain and LLVM development package.
- End users should not need to manually configure LLVM: the official installer should offer a matching optional backend package and set its path.
- Do not bundle arbitrary system linkers or SDKs. Validate the host toolchain and give clear instructions.

## 10. C and Python FFI

The LLVM backend emits direct external calls for declared C symbols where ABI-safe. The interpreter uses a native ABI bridge (proposed `libffi`-style bridge) to invoke C functions whose signatures were checked by the compiler. The type checker restricts arguments and results to a documented ABI-safe subset. Pointer dereference requires `unsafe` and `native`.

This FFI bridge is a dependency decision requiring explicit approval before adoption. If it is not approved, the fallback is generated typed wrapper thunks and a narrower interpreter FFI subset.

The Python bridge is a separate optional feature. The base compiler/runtime must not link Python. A program importing Python requires the matching Python runtime at execution time and the `python` capability. Python cannot be used in wasm builds.

## 11. Package graph and module identity

Package identity is `(package name, major version)`, with source and resolved commit pinned in the lockfile. The resolver chooses one compatible version per identity. Different major versions may coexist under explicit aliases. A module's canonical identity includes its package identity so that types from different major versions cannot be confused.

Native-library duplication is a special risk: if two package majors try to link the same incompatible global native library, report a link conflict rather than silently choosing one. Package install remains data-only.

## 12. Testing architecture

Every feature is introduced with tests in the same phase.

- **Unit tests:** per crate, including internal invariants.
- **Run tests:** source file plus expected stdout, stderr, and exit status.
- **Fail tests:** invalid source plus expected diagnostic codes/spans/help.
- **Differential tests:** VM versus native; wasm when the host/browser harness is available.
- **Fuzzing:** lexer, parser, name resolver, type checker, package archive parser.
- **Memory checks:** live-allocation counters and sanitizer builds for runtime code.
- **Formatter tests:** format twice yields byte-identical output and does not alter program meaning.
- **Package security tests:** malicious paths, symlinks, huge archives, changed tags, hash mismatch, dependency cycles, and capability escalation.
- **Cross-platform CI:** Linux, macOS, and Windows.

For generated code, compare observable program behaviour: stdout/stderr, exit status, error category, and persistent side effects on test fixtures. Stack trace formatting may differ by backend, but source locations and error meaning must match.

## 13. Build-phase gates

| Phase | Architecture gate | Required evidence before proceeding |
|---|---|---|
| 0 | Approve `SPEC.md` and `ARCHITECTURE.md` | Open questions decided; owner approval. |
| 1 | Syntax/diagnostics/formatter | Parse examples; 50+ bad-input diagnostics; fuzz tests; fmt idempotence. |
| 2 | Type/effects | Green positive/negative suites for types, traits, exhaustiveness, capabilities. |
| 3 | IR/VM/CLI | Core proof programs run in VM; `comptime`; allocation checks. |
| 4 | LLVM native | VM/native differential tests match. |
| 5 | Optimisation/cycle collector | Benchmarks measured and cycle/memory stress tests pass. |
| 6 | Stdlib/FFI | Required proof programs for games/data; interpreter/native FFI tests. |
| 7 | Package manager | Real package installs reproducibly; security suite passes. |
| 8 | Concurrency/comptime completion | Stress tests show no races/deadlocks; parallel grep example works. |
| 9 | Web/wasm | Todo server and browser app work; browser I/O model validated. |
| 10 | AI/Python/LSP | Mock AI proof program and editor diagnostics work; Python remains optional. |
| 11 | Release | Installers, tutorial, docs, CI and release checklist complete. |
| 12 (stretch) | Self-hosting | Astra compiler can compile itself. |

A phase ends with a report containing verified features, tests and real command output, known limitations, and commands the owner can run. The implementation must stop at each phase boundary for owner review.

## 14. Decisions and unresolved risks

The recommendations for all seven Phase 0 questions are in `SPEC.md` §20. The architecture adopts them provisionally. The highest-risk technical items are:

1. Implicit browser suspension/state-machine lowering without user-visible `async`/`await`.
2. A cycle collector for `Shared` graphs with predictable latency.
3. Cross-task value freezing/copying while retaining fast local COW semantics.
4. Native C calls from the VM without an unapproved or difficult-to-package dependency.
5. Shipping a predictable LLVM backend on three desktop operating systems without imposing developer toolchain setup on every user.
6. Heterogeneous trait objects and object safety, which add syntax not explicitly present in the original brief.
7. Performance targets that may be unrealistic for an early implementation; results must be measured rather than asserted.

No code is implemented by this document. Phase 1 starts only after explicit approval.
## Phase 3 record mutation boundary

Direct record-field assignment lowers to a dedicated IR statement and VM instruction. The source-level root must be a mutable local; the field is resolved against concrete record metadata and the replacement is type-checked. The VM verifies nominal identity and field layout before replacing the declaration-order slot. Nested paths and shared mutable aliases are intentionally excluded; record values remain value-owned.

## Phase 3 record default boundary

Record field defaults are evaluated during lowering by the same fuel-bounded, side-effect-free constant evaluator used for `comptime`. The supported subset is literal and pure scalar expressions; names, calls, statements, and effects are rejected. Defaults are stored as typed IR constants in declaration order. Constructor arguments are resolved by field name; explicit values override defaults, and omitted fields without defaults are errors. Generic defaults are validated after type substitution and may provide generic inference evidence. The VM receives fully materialized record fields and does not execute initializer expressions.


## Phase 3 string interpolation boundary

Ordinary quoted strings lower to a sequence of literal text and typed expressions. The VM evaluates each expression once in source order, accepts only `Str`, `Int`, `Float`, and `Bool`, and concatenates their deterministic scalar display. `{{` and `}}` are decoded as literal braces. Raw and triple-quoted strings remain literal. The semantic checker rejects unsupported values before bytecode execution; the VM retains a defensive type guard.


## Phase 3 source-mapped runtime diagnostics (D030)

Each compiled bytecode instruction retains a source span aligned with its instruction index. The VM records the active instruction span and decorates runtime failures with structured source location and ordered function frames as recursive calls unwind. The innermost failing span is preserved; caller frames retain their call-site spans. The CLI resolves byte offsets through the source file's Unicode-aware line/column mapper and prints the runtime error plus an ordered call stack. This is diagnostic context for VM panics and invalid runtime states; expected `T!` values remain ordinary fallible results and are not converted into panics. Source maps currently identify the enclosing lowered statement/expression region rather than guaranteeing token-level precision for every synthetic instruction.


### Structured fallible errors

The VM represents expected failures with a public `ErrorValue`: a message and an optional boxed cause. `ErrorValue::new` creates a root error and `ErrorValue::with_cause` constructs a causal chain; `message()` and `cause()` expose read-only inspection. `Value::Error` and the error arm of `Value::Fallible` retain this structure. `fail Error`, postfix `?`, and `catch` forward or bind the intact value without flattening causes. Display remains intentionally concise and shows only the outer message. This model applies only to recoverable `T!` failures; VM panics remain separate and are not caught by `catch`.


### D032 lexical defer execution (approved; implemented and validated 2026-12-16)

The IR preserves lexical scope boundaries and lowers deferred expressions without evaluating them at registration. The VM compiles each deferred expression into out-of-line bytecode, retains an instruction-aligned source map, and executes registered expressions in LIFO order against the live lexical frame when the scope exits. Cleanup runs on normal scope exit, function return, fallible and optional propagation, loop `break`/`continue`, runtime-error unwinding, and host-panic unwinding. Cleanup continues after secondary cleanup failures; the original runtime error or panic remains primary. Regression tests cover live local reads, all supported exit paths, nested scopes, cleanup failures, panic preservation, and source-map alignment.
