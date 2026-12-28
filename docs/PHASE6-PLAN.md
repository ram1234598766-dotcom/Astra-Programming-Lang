# Phase 6 Plan — Standard Library and FFI

**Status:** Accepted and published as the v0.0.4 Windows x64 preview on 2026-12-28.
**Architecture gate:** ARCHITECTURE.md, section 13 (Phase 6 — Stdlib/FFI).
**Owner decision:** D037 approved on 2026-12-28.
**Implementation base:** Phase 5 release `v0.0.3`, followed by the merged Phase 6 FFI implementation PR #64.

## 1. Phase 6 outcome

Deliver a small, documented standard-library foundation and a deliberately narrow C FFI slice. Prove the VM path with a game and a data-processing program, and prove interpreter/native C FFI parity for the approved scalar ABI.

Do not attempt to implement every v1 standard-library module or every C ABI feature in this phase.

## 2. Approved FFI contract (D037)

- The interpreter bridge uses optional `libffi` 5.3.0 with vendored `libffi-sys`, loaded through `libloading` 0.8.9.
- The bridge is isolated in `astra-ffi` and disabled in default builds. VM-only programs do not require the bridge.
- Supported C ABI parameters are `Int` (signed 64-bit), `Float` (IEEE-754 64-bit), and `Bool` (8-bit C integer representation). `Unit` is permitted only as a result.
- `Ptr` is not supported because Astra does not yet define a source-level pointer type.
- Strings, collections, records, enums, closures, generics, variadics, callbacks, and aggregate-by-value signatures are rejected.
- Foreign calls require `unsafe` and the `native` capability. Unsupported signatures are rejected before execution/code generation.
- No Astra panic or foreign exception may unwind across the C ABI boundary.
- Interpreter FFI validation covers Windows x64 and Linux x64. macOS validation is deferred; it is not claimed as supported in this phase.
- The LLVM backend lowers the approved scalar C external calls. The Phase 6 native FFI proof is run on the LLVM 23 Linux CI runner.

## 3. Standard-library foundation

The CLI embeds the following modules under `crates/astra-cli/stdlib/`:

- `std.prelude`: `print`, `println` (both require the `io.write` capability).
- `std.text`: `trim`, `split`, `join`, `len`, `includes`, `to_int`, `from_int`.
- `std.csv`: `parse`, `stringify`, including quoted fields, doubled quotes, embedded newlines, and CRLF handling.
- `std.json`: `parse`, `stringify`, `is_valid`. JSON is represented as canonical JSON text (`Str`) in this phase; dynamic JSON values and field mutation are deferred.
- `std.math`: checked integer `abs`, `min`, `max`, and `clamp`.

The compiler-reserved `AstraBuiltin.*` ABI is distinct from C FFI. These built-ins execute in the VM and do not require `unsafe` or `native`. The LLVM backend rejects them with an explicit VM-only diagnostic rather than emitting unresolved external symbols.

The CLI currently loads these embedded `std.*` modules. Custom aliases and user-defined source-file module loading are deferred. The modules do not expose arbitrary filesystem, process, environment, network, database, browser, or AI access.

See `docs/PHASE6-STDLIB.md` for API signatures, semantics, examples, and limitations.

## 4. Required proof programs

- **Game proof:** `examples/phase6-grid-game.astra` — deterministic tic-tac-toe sequence using lists, loops, text joining, and console output. It runs in the VM and has a test block.
- **Data proof:** `examples/phase6-data-processing.astra` — CSV parse/serialize, text normalization, integer conversion, JSON validation/canonicalization, and test blocks for valid and malformed data.
- **Native FFI proof:** the Phase 6 validation workflow builds a small C fixture, exercises the approved scalar ABI through the interpreter, emits a native object, links it with the fixture, and compares VM/native results.

The default workspace validation workflow runs both VM proof programs and their test blocks.

## 5. Implementation sequence and current progress

1. **Architecture and ABI decision:** complete. D037 is recorded and approved.
2. **C ABI semantic validation and interpreter bridge:** merged in PR #64. The bridge is optional and isolated.
3. **Native LLVM C FFI lowering and parity proof:** merged in PR #64; CI covers the scalar C ABI proof on LLVM 23 Linux.
4. **Standard-library built-in registration and VM dispatch:** merged in PR #65; module loading, semantic imports, IR lowering, VM dispatch, and explicit LLVM rejection are covered by tests.
5. **Game and data proof programs:** merged in PR #65; both run in the VM and their test blocks pass locally and in GitHub Actions.
6. **CI, full workspace audit, documentation, and acceptance report:** complete; all required jobs passed on PR #65 and post-merge `main`.

## 6. Acceptance checklist

- [x] Owner approves D037 ABI boundary and optional interpreter bridge.
- [x] ABI declarations are type-checked and unsupported C signatures are rejected.
- [x] Native LLVM external calls support the approved scalar types and pass the native FFI proof.
- [x] Interpreter FFI tests pass on Windows x64 and Linux x64.
- [x] Default VM-only builds run without installing the optional FFI bridge.
- [x] Standard-library modules have documented signatures and integration coverage for their exported functions.
- [x] Game proof runs in the VM and its test block passes locally.
- [x] Data proof runs in the VM and its test blocks pass locally; malformed CSV/JSON runtime paths are covered by tests.
- [x] Phase 6 proof programs pass in GitHub Actions.
- [x] Full workspace tests, strict Clippy (including the LLVM feature job), formatting, whitespace checks, and credential scan pass on the final PR head.
- [x] `docs/PHASE6-ACCEPTANCE.md` records final CI evidence, supported targets, and remaining limitations.
- [x] README, STATUS, and CHANGELOG record the accepted Phase 6 scope and v0.0.4 preview release.

## 7. Explicit limitations and non-goals

- Standard-library built-ins are VM-only in Phase 6; LLVM rejects them explicitly.
- JSON parsing/canonicalization returns JSON text, not a structured `Json` runtime value.
- No source-file module loader for user-defined modules; only the embedded `std.*` modules are loaded by the CLI.
- No custom aliases for the initial embedded modules.
- No filesystem/time/network/process/environment/database/browser/AI APIs.
- No Python embedding, package manager, concurrency scheduler, graphics/windowing dependency, or full v1 standard library.
- No WebAssembly FFI, arbitrary C structs/unions, variadics, callbacks, pointer dereference, or general memory ownership transfer.
- macOS FFI validation is deferred pending a tested runner and loader path.

Phase 6 acceptance gates passed on the final PR head and post-merge main. The v0.0.4 preview was published successfully; see `docs/PHASE6-ACCEPTANCE.md` for the release workflow and verified asset checksum.
