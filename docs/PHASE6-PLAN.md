# Phase 6 Plan — Standard Library and FFI

**Status:** Proposal for owner review; implementation is not yet authorized.
**Base:** `main` at `60c33c1` (Phase 5 release documentation, v0.0.3).
**Architecture gate:** `ARCHITECTURE.md` §13, Phase 6 — Stdlib/FFI.

## 1. Current baseline

- The workspace contains syntax, diagnostics, semantic analysis, typed IR, VM, CLI, and an opt-in scalar LLVM backend. There is no `std/` tree or standard-library crate yet.
- The parser and AST already represent `extern` blocks and external function declarations. Semantic analysis records the `native` capability and an unsafe-call requirement for declared foreign functions.
- The current FFI boundary is not executable: ABI validation, VM foreign-call dispatch, dynamic library loading, and external symbol lowering/linking are not implemented as a complete feature.
- The LLVM backend currently accepts a limited scalar IR subset. Its ordinary direct-call table contains Astra functions and runtime diagnostics; this is not yet a general foreign-linking implementation.
- Python imports are parsed, but Python symbol signatures and a Python runtime bridge are explicitly deferred. Python remains optional and is not required for Phase 6 acceptance.

## 2. Proposed Phase 6 outcome

Deliver a small, documented, testable standard-library foundation and a deliberately narrow C FFI slice. Do not attempt to implement every v1 module in `SPEC.md` during this phase.

### Standard-library modules proposed for this phase

1. `prelude` — stable core names and basic result/option helpers, with no implicit host privileges.
2. `text` — UTF-8 string operations and parsing/formatting helpers.
3. `collections` — documented wrappers/helpers for the existing List/Map/Set/Tuple subset.
4. `json` — deterministic JSON parse/serialize for supported primitive, list, map, record, and enum values; reject unsupported values explicitly.
5. `csv` — CSV parsing/serialization with quoted-field, newline, and malformed-input tests.
6. `math` and `time` — deterministic numeric helpers and a small host-time API with explicit effects.
7. `testing` and `log` — assertion/test helpers and structured, capability-aware logging.
8. `files` — only after the host interface and `files.read` / `files.write` effect checks are wired end to end.

The first standard library may use narrow, documented VM host intrinsics where pure Astra implementations are not practical. Intrinsics must be registered centrally, have explicit signatures/effects, and be unavailable in `comptime` unless they are pure and fuel-bounded. Do not add arbitrary process, environment, network, database, DOM, or AI access as part of this phase.

### Required proof programs

- **Game proof:** a deterministic terminal/grid game (for example, tic-tac-toe) using collections, text input/output, and game-state logic. Keep the first proof independent of an unselected graphics/windowing dependency; graphics packaging is an unresolved separate decision in `SPEC.md` §20.
- **Data proof:** read or consume a fixture, parse CSV/JSON, validate and transform records, then serialize deterministic output. The proof must include malformed-input and error-path tests.
- Both proofs must run in the VM. The scalar native backend must run the supported FFI proof and any standard-library subset that it can lower; unsupported native constructs must be rejected with explicit diagnostics rather than silently falling back.

## 3. FFI contract proposal (owner decision required)

### Source-level declaration

Retain the existing `extern "C" link "library" { ... }` syntax and existing requirement that every foreign call is both inside `unsafe { ... }` and covered by the `native` capability. Add ABI validation before either backend accepts a declaration.

### Initial ABI-safe type set

- Parameters/results: `Int` as signed 64-bit integer, `Float` as IEEE-754 64-bit, `Bool` as a documented fixed-width C-compatible integer representation, and `Unit` only as a result.
- `Ptr` may be supported only as an opaque pointer value; no dereference, pointer arithmetic, ownership transfer, or implicit conversion is included in the first slice.
- Reject `Str`, collections, records, enums, closures, generic types, variadics, callbacks, and aggregate-by-value signatures until each has an explicit ABI and lifetime contract.
- Validate arity, parameter/result types, calling convention, symbol name, link name, and target availability. No unwinding or Astra panic may cross the C ABI boundary.
- Native FFI is unavailable to WebAssembly unless a separate explicit wasm import contract is designed.

### Interpreter bridge choice

`SPEC.md` §20.3 recommends a libffi-style bridge behind an optional native FFI feature, while explicitly requiring owner approval before adding a substantial dependency. The architecture also permits generated typed wrapper thunks as a fallback.

**Proposal D037:** approve a narrowly scoped libffi-style ABI bridge as an optional feature, isolated behind a small internal adapter and disabled in default builds. Keep the base `astra run` path independent of the bridge; when a program actually calls a foreign symbol without the optional feature, return an actionable runtime/build diagnostic. Before selecting a concrete crate/system package, perform a Windows/Linux/macOS packaging and licensing review. If reliable Windows distribution cannot be demonstrated without imposing a system dependency, use typed wrapper thunks for the supported fixed signatures instead.

This proposal is not an approval to add a dependency. Owner approval is required for the ABI type set and bridge strategy before implementation.

## 4. Staged implementation sequence (after approval)

1. **Contracts and diagnostics:** finalize ABI mapping, symbol/link metadata, capability checks, and explicit unsupported-type diagnostics; add semantic and IR negative tests.
2. **Native backend:** lower foreign declarations to external LLVM symbols for the approved scalar subset; link proof binaries on the supported hosted CI target and verify VM/native observable parity.
3. **Interpreter bridge:** implement the approved optional bridge behind a Cargo feature; test missing-library, missing-symbol, bad-signature, return-value, and runtime-failure cases. Keep unsafe code isolated and documented.
4. **Stdlib foundation:** add module loading/built-in registration, public signatures/effects/docs, and unit/source tests for the approved modules.
5. **Proof programs:** add the game and data proofs, fixture-driven regression tests, and run them through `astra check`, `astra test`, and `astra run`.
6. **Acceptance audit:** run full workspace validation, strict Clippy, formatting, proof programs, native FFI CI, credential scan, and cross-platform checks available in CI. Record actual platform coverage; do not claim untested platforms.

## 5. Security and reliability constraints

- `unsafe` and `native` remain mandatory at every call site; aliases/function values must not erase either requirement.
- Never pass Astra-owned strings/collections/records across the C boundary in this phase.
- Never allow a Rust panic, Astra panic, or foreign exception to unwind across the ABI boundary.
- Do not execute package build scripts or dependency code to discover native libraries.
- Library names and search paths must be explicit; do not search arbitrary writable directories or silently load a different library.
- Default interpreter builds must not acquire a mandatory native FFI dependency.
- `comptime` cannot invoke FFI, filesystem, clock, random, process, environment, or network host operations.
- Standard-library APIs must state their capabilities and target availability; capabilities are guardrails, not a sandbox.

## 6. Acceptance checklist

- [ ] Owner approves D037 ABI type set and interpreter bridge choice.
- [ ] ABI declarations are type-checked and unsupported signatures are rejected before execution/codegen.
- [ ] Native LLVM external calls pass VM/native differential tests for all supported scalar types.
- [ ] Interpreter FFI tests pass with the optional bridge on the supported host matrix.
- [ ] Default builds and VM-only programs run without the FFI bridge installed.
- [ ] Standard-library modules have public API docs and tests for each exported function.
- [ ] Game proof passes in VM and test runner.
- [ ] Data proof passes in VM and test runner, including malformed data.
- [ ] Formatting, workspace check/tests, strict Clippy, whitespace, and credential scans pass.
- [ ] Phase 6 acceptance report documents actual OS/target coverage and all remaining limitations.

## 7. Explicit non-goals

- Full v1 standard-library surface in one phase.
- Python embedding or Python package imports.
- Graphics/windowing library selection and graphical game distribution.
- WebAssembly FFI, arbitrary C structs/unions, variadic functions, callbacks, pointer dereference, or general memory ownership transfer.
- Full native backend support for the entire language.
- Package manager, concurrency scheduler, browser I/O, or AI APIs.

---

**Owner review requested:** approve, amend, or reject the proposed D037 ABI boundary and interpreter bridge strategy. No FFI dependency or runtime implementation should be added until this gate is resolved.
