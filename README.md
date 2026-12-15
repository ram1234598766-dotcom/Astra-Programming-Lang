# Astra

Astra is a general-purpose, statically typed programming language project implemented in Rust.

## Current status

**Phase 1 syntax foundation: locally verified on Windows (2026-12-14).** The root Cargo workspace now contains the diagnostics and syntax crates.

Implemented:
- UTF-8-safe lexer with byte spans, source positions, comments, whitespace, and newline trivia.
- Structured diagnostics with Unicode-aware source-column rendering.
- Typed syntax AST and recursive-descent / Pratt parser.
- Function, constant, test, record, enum, trait, implementation, import, and external-block declarations.
- Expressions and statements including typed lambdas, match patterns and guards, loops, parallel expressions, parallel-for, named scopes, unsafe blocks, and comptime blocks.
- Token-aware canonical formatter with idempotence coverage.
- Malformed-input and deterministic UTF-8 fuzz-corpus tests.

**Local verification:** cargo fmt --all -- --check, cargo check --workspace, and cargo test --workspace passed on the connected Windows device. The workspace has 55 tests: 4 diagnostics tests and 51 syntax tests.

## Important limitations

This is a syntax/diagnostics foundation, not yet a complete compiler. Name resolution, type checking, typed IR, bytecode, interpreter, LLVM backend, runtime, CLI, package manager, and standard library are not implemented. Parallel, scope, unsafe, and comptime are syntax representations only; they do not provide runtime concurrency, unsafe execution, or compile-time evaluation yet.

The GitHub Actions bootstrap workflow has not yet been confirmed successful; its earlier run was waiting for a hosted runner. Local Windows test results above are independent of that pending CI run.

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
