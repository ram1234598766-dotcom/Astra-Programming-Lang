# Phase 6 Plan — Standard Library and FFI

**Status:** Owner-approved implementation plan (D037, 2026-12-28).
**Base:** `main` at `f2c4c3e` (Phase 6 plan and ABI contract merged).
**Architecture gate:** `ARCHITECTURE.md` section 13, Phase 6 - Stdlib/FFI.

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
- `Ptr` is not present in the current language type system and is therefore excluded. Do not introduce pointer values in this phase; opaque pointer support requires a separate language and ownership decision.
- Reject `Str`, collections, records, enums, closures, generic types, variadics, callbacks, and aggregate-by-value signatures until each has an explicit ABI and lifetime contract.
- Validate arity, parameter/result types, calling convention, symbol name, link name, and target availability. No unwinding or Astra panic may cross the C ABI boundary.
- Native FFI is unavailable to WebAssembly unless a separate explicit wasm import contract is designed.

### Interpreter bridge choice

`SPEC.md` §20.3 recommends a libffi-style bridge behind an optional native FFI feature, while explicitly requiring owner approval before adding a substantial dependency. The architecture also permits generated typed wrapper thunks as a fallback.

**Approved decision D037 (owner approval 2026-12-28):** implement a narrowly scoped libffi-style ABI bridge as an optional feature, isolated behind a small internal adapter and disabled in default builds. Keep the base `astra run` path independent of the bridge; when a program calls a foreign symbol without the optional feature, return an actionable runtime/build diagnostic. Perform Windows/Linux/macOS packaging and licensing review before selecting a concrete crate or system package. If reliable Windows distribution cannot be demonstrated without imposing a system dependency, use generated typed wrapper thunks for the supported fixed signatures. The initial ABI set is `Int` (signed 64-bit), `Float` (IEEE-754 64-bit), and `Bool` (canonical 8-bit C integer, 0 or 1); `Unit` is permitted only as a return type. `Ptr` is excluded because the language does not currently define that type. Strings, collections, records, enums, closures, generics, variadics, callbacks, and aggregate-by-value signatures are rejected. No exception or panic may unwind across the C ABI boundary.

The owner approved D037 on 2026-12-28. Implementation is authorized within the scope and constraints above; concrete dependency selection remains gated on packaging and licensing evidence.

## Implementation progress

- [x] D037 owner decision recorded in `DECISIONS.md` and this plan.
- [x] Semantic C ABI signature validation added: `Int`, `Float`, and `Bool` parameters; `Int`, `Float`, `Bool`, and implicit `Unit` results only.
- [x] IR preserves external ABI/library/symbol/signature metadata and independently rejects unsupported types.
- [x] LLVM backend declares external symbols and marshals Astra `Bool` (`i1`) to/from the approved C ABI `uint8_t` representation (`i8`).
- [x] VM runtime dispatch and optional interpreter bridge, gated by `native-ffi`; default builds return an actionable error.
- [x] Interpreter FFI dynamic-library tests and a Windows/Linux/macOS CI matrix are in place; awaiting CI results.
- [ ] Native object linking and end-to-end native backend FFI execution.
- [ ] Standard-library foundation and game/data proof programs.

## 4. Staged implementation sequence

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
- Interpreter FFI requires an explicit absolute library path; do not search arbitrary writable directories or silently load a different library.
- Default interpreter builds must not acquire a mandatory native FFI dependency.
- `comptime` cannot invoke FFI, filesystem, clock, random, process, environment, or network host operations.
- Standard-library APIs must state their capabilities and target availability; capabilities are guardrails, not a sandbox.

## 6. Acceptance checklist

- [x] Owner approved D037 ABI type set and optional interpreter bridge strategy on 2026-12-28.
- [x] Semantic analysis rejects unsupported C ABI parameter/result types before lowering (E2060/E2061); IR/backend metadata and target checks remain in progress.
- [ ] Native LLVM external calls pass VM/native differential tests for all supported scalar types.
- [ ] Interpreter FFI tests pass with the optional bridge on the supported host matrix (CI matrix added; awaiting GitHub results).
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

**Owner decision:** D037 approved on 2026-12-28. Implementation is authorized within the scope and constraints above; concrete dependency selection remains gated on packaging and licensing evidence.
