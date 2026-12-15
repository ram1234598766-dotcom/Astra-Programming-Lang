# Astra

Astra is a general-purpose, statically typed programming language project implemented in Rust.

## Current status

**Phase 2 type/effect analysis is in progress.** Phase 1 syntax and diagnostics was accepted by the project owner. The workspace now contains diagnostics, syntax, and an initial semantic-analysis crate.

Implemented foundations:
- UTF-8-safe lexer, source spans, trivia retention, structured diagnostics, and Unicode-aware rendering.
- Typed syntax AST, recursive-descent / Pratt parser, and canonical formatter.
- Initial semantic type representations and declaration indexing, including basic generic function type inference.
- Initial checking for primitive expression types, local bindings, function calls/arguments, return expressions, conditions, indexing, and iterable loops.
- Record field type resolution with generic substitution, member access validation, and generic named record-constructor inference when fields provide type evidence (unknown, missing, duplicate, and mistyped fields).
- Match-arm lexical scopes, binding visibility, and initial tuple/literal pattern type checks.
- Trait contract checks for unknown traits, missing methods, duplicate methods, method signatures, and `inout` parameter-mode compatibility; `Self` resolves to the implementation target in method signatures and bodies.
- Enum constructor and pattern payload validation for positional and named payloads, including arity, field-name, and value-type checks; generic enum payload types are inferred from constructor arguments and substituted in match patterns.
- Basic optional and fallible propagation checks: `?` requires an enclosing return type with the matching optional or fallible wrapper, and its unwrapped value is checked against the inner return type.
- Capability checks for direct calls and function values; lambda bodies infer effects from invoked functions, higher-order parameters and returned closures preserve explicitly declared function-type capabilities, and unannotated lambda parameters and lambda result expressions can be contextually typed from concrete callback signatures, including empty collection results. Closure creation is effect-free until invocation.
- Contextual expected-type propagation into list, map, tuple, `if`, and `match` expressions, including empty collection literals and type validation across conditional/match branches.
- Generic trait implementation identity includes its concrete trait arguments, allowing separate implementations such as `Convert<Int>` and `Convert<Str>` for the same target. Implementations with incorrect trait-argument arity are not registered as valid proofs for generic bounds.

Private functions now infer same-module capabilities to a fixed point across direct calls, function-value calls, and invoked callbacks; closure creation alone remains effect-free. Function-value compatibility follows the capability-set subset rule. Cross-module effect inference and complete nested effect subtyping remain incomplete.

The semantic slice currently has 285 focused tests. The full workspace has 346 tests (4 diagnostics, 285 semantic, 57 syntax); local Windows validation is rerun at each implementation checkpoint.

## Important limitations

Astra is not yet a complete compiler. The semantic crate exposes `check_project` for dot-separated module maps: it resolves aliased public function calls and function values, checks generic arguments and declared capability effects, preserves external `native`/`unsafe` requirements, and diagnoses missing modules, duplicate aliases, circular imports, and private or missing imported functions. Imported type/enum/trait symbols, imported method dispatch, re-exports, and Python-library resolution are not implemented; public imported APIs must declare their effects, while private effect inference is currently same-module only. The syntax and semantic layers now support `catch` on fallible values, a scoped `Error` binding, compatible success/handler result checking, generic expected-result inference, and terminating `return`/`fail` handlers. `fail` is restricted to fallible functions and accepts only `Str` or `Error`; `none` is assignable to optional types. Remaining semantic gaps include contextual generic inference edge cases, complete nested effect subtyping, and a fully specified optional/fallible control-flow and error-type model. External calls now require both the `native` capability and an explicit lexical `unsafe` block (including through function-value aliases); this is semantic enforcement only, not an ABI or runtime implementation. Foreign linking/execution and ABI validation are not implemented. Typed IR, bytecode, interpreter, LLVM backend, runtime, CLI, package manager, and standard library are not implemented. Parallel, scope, and comptime remain syntax representations only; unsafe currently enforces the external-call boundary but has no runtime implementation.

The GitHub Actions bootstrap workflow has not yet been confirmed successful; its earlier run was waiting for a hosted runner. Local Windows test results are independent of that pending CI run.

## Build and test from source

Requirements: Rust 1.85 or newer and Cargo.

~~~powershell
cargo fmt --all -- --check
cargo check --workspace
cargo test --workspace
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
