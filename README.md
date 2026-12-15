# Astra

Astra is a general-purpose, statically typed programming language project implemented in Rust.

## Current status

**Phase 2 static semantic analysis is implemented for the supported language subset; owner review remains.** Phase 1 syntax and diagnostics was accepted by the project owner. The workspace contains diagnostics, syntax, and semantic-analysis crates. Local Windows checks and hosted CI run [49607296579](https://github.com/ram1234598766-dotcom/Astra-Programming-Lang/actions/runs/49607296579) passed.

Implemented foundations:
- UTF-8-safe lexer, source spans, trivia retention, structured diagnostics, and Unicode-aware rendering.
- Typed syntax AST, recursive-descent / Pratt parser, and canonical formatter.
- Semantic type checking for primitive, collection, tuple, function, optional, fallible, record, enum, trait, and trait-object types.
- Generic function/value inference, expected-type propagation, parameterized trait-bound proof checking, and generic record/enum constructor inference for the covered language subset.
- Record field and constructor validation, trait conformance, object-safety checks, concrete/static/inherent/trait/trait-object method resolution, and `inout` argument-mode enforcement.
- Recursive finite-pattern exhaustiveness for booleans, optionals, tuples, and nested enum payloads, with guarded/refutable arms excluded from coverage.
- Capability/effect checking for direct and indirect calls, closures, returned function values, nested callback types, and imported public APIs.
- Optional/fallible propagation, scoped `Error` bindings, `catch` result checks, `fail` validation, and terminating-path return-flow checks for the supported subset.
- Project-level import checking for public functions, records, generic records, enums, traits, methods, trait objects, and transitive public re-exports, including visibility, duplicate alias, missing module, and cycle diagnostics.
- External declarations require the `native` capability and an explicit lexical `unsafe` block at invocation; aliases preserve this requirement.

Private functions infer capabilities to a fixed point across direct calls, function-value calls, and invoked callbacks. Declared effects on imported public functions propagate into private callers. Function-effect compatibility is recursive through nested function values and applies contravariant callback-parameter checks; closure creation alone remains effect-free.

The semantic slice currently has 307 focused tests. The full workspace has 369 tests (4 diagnostics, 307 semantic, 58 syntax). Local Windows validation passed formatting, workspace check, all tests, semantic-crate Clippy with warnings denied, whitespace checks, and targeted secret scanning. Python symbol resolution and the Python runtime bridge remain unimplemented.

## Important limitations

Astra is not yet a complete compiler. The semantic crate exposes `check_project` for dot-separated module maps. It resolves aliased public functions, records, generic records, enums, traits, trait objects, generic bounds, inherent and trait methods, and transitive public module re-exports. It preserves declared effects on imported public APIs and propagates them into private callers. Python-library imports are parsed but are not yet resolved to callable signatures or a runtime bridge. Some mixed generic expected-type inference cases and the complete optional/fallible control-flow and error model still need additional work. External calls require both the `native` capability and an explicit lexical `unsafe` block, including through function-value aliases; this is semantic enforcement only, not ABI or runtime implementation. Foreign linking/execution and ABI validation are not implemented. Typed IR, bytecode, interpreter, LLVM backend, runtime, CLI, package manager, and standard library are not implemented. Parallel, scope, and comptime remain syntax representations only.

The read-only GitHub Actions workspace validation workflow completed successfully in run [49594666724](https://github.com/ram1234598766-dotcom/Astra-Programming-Lang/actions/runs/49594666724).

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
