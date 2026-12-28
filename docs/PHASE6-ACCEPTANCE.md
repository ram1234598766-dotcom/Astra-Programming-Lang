# Phase 6 acceptance report

**Status:** Accepted by the project owner and published as the `v0.0.4` Windows x64 preview on 2026-12-28.

## Accepted scope

Phase 6 delivers the D037-approved scalar C FFI boundary, optional interpreter bridge, LLVM-native scalar FFI proof, and the first documented VM standard-library slice. It does not claim a complete v1 standard library or full-language native compilation.

The five embedded modules are `std.prelude`, `std.text`, `std.csv`, `std.json`, and `std.math`. `prelude.print` and `prelude.println` require the explicit `io.write` capability. JSON parsing and serialization return deterministic compact JSON text (`Str`), not a dynamic JSON value. VM-only `AstraBuiltin.*` functions are rejected by the scalar LLVM backend with an explicit diagnostic.

## Merged implementation

- **PR #64** - D037 C ABI semantic validation, optional interpreter FFI bridge, native LLVM scalar lowering, and end-to-end native object/fixture linking proof. Merge commit: `9f7fb71f70084fd88512f4e563437f8023a024bc`.
- **PR #65** - embedded standard-library modules, module import/IR/VM dispatch, explicit native rejection, game and data-processing proof programs, API documentation, and CI fixture lookup correction. Merge commit: `29a269e5e9c6071e8245997c53975a6321b00c82`.

## CI evidence

Final PR-head validation run [52292157640](https://github.com/ram1234598766-dotcom/Astra-Programming-Lang/actions/runs/52292157640) passed all four required jobs:

- `validate` - formatting, workspace check/tests, both Phase 6 proof programs and their test blocks, strict semantic Clippy, whitespace check, and credential-pattern scan.
- `llvm-native` - LLVM 23.1.8 backend build and tests, including the explicit VM-only intrinsic rejection regression and the native C ABI object-linking proof.
- `Native FFI (ubuntu-latest)` - optional interpreter FFI bridge tests on Linux x64.
- `Native FFI (windows-latest)` - optional interpreter FFI bridge tests on Windows x64.

Post-merge `main` run [52292495815](https://github.com/ram1234598766-dotcom/Astra-Programming-Lang/actions/runs/52292495815) passed the same four jobs on merge commit `29a269e5e9c6071e8245997c53975a6321b00c82`. The acceptance-documentation merge also passed all four jobs in PR run [52293054588](https://github.com/ram1234598766-dotcom/Astra-Programming-Lang/actions/runs/52293054588) and post-merge `main` run [52293434654](https://github.com/ram1234598766-dotcom/Astra-Programming-Lang/actions/runs/52293434654).

## Local validation

On the connected Windows x64 development device:

- `cargo fmt --all -- --check` passed.
- `cargo check --workspace -j 1` passed.
- `cargo test --workspace -j 1` passed: **638 tests, 0 failed**.
- Strict Clippy with warnings denied passed for `astra-cli`, `astra-ir`, `astra-vm`, and `astra-sema`. The LLVM-feature Clippy gate passed in the hosted LLVM 23.1.8 CI job.
- Both proof programs passed both `astra run` and `astra test`.
- `git diff --check` and the targeted credential scan passed.

## Supported targets and boundaries

- Interpreter FFI is validated on Windows x64 and Linux x64. macOS is not validated and is not claimed as supported by this phase.
- The LLVM-native FFI proof is validated on the hosted Linux x64 runner with LLVM/Clang 23.1.8. The CLI emits a native object; the CI proof links it with the C fixture and compares native execution with the VM. `astra build` is not yet a general-purpose executable linker.
- The C ABI accepts `Int` (signed 64-bit), `Float` (IEEE-754 64-bit), and `Bool` (8-bit C integer) parameters; `Unit` is allowed only as a result. Pointer, aggregate, string, collection, callback, variadic, and ownership-transfer APIs are out of scope.
- The default CLI release does not bundle LLVM or the optional interpreter FFI bridge.
- The embedded standard-library modules are VM-only. User-defined source-file module loading and custom aliases are deferred. `std.json` exposes canonical JSON text only. Filesystem, time, random, network, process, environment, database, browser, and AI APIs are not part of this release.

## Release verification

- Published preview: [Astra v0.0.4](https://github.com/ram1234598766-dotcom/Astra-Programming-Lang/releases/tag/v0.0.4). The annotated `v0.0.4` tag targets accepted main commit `c4e9283e0cf87252de2925636f2cacb1ca78737a`.
- Release workflow run [52293708873](https://github.com/ram1234598766-dotcom/Astra-Programming-Lang/actions/runs/52293708873) passed validation, Windows x64 CLI build, ZIP packaging, checksum generation, and GitHub release publishing.
- Assets: [astra-windows-x86_64.zip](https://github.com/ram1234598766-dotcom/Astra-Programming-Lang/releases/download/v0.0.4/astra-windows-x86_64.zip) and [SHA256SUMS.txt](https://github.com/ram1234598766-dotcom/Astra-Programming-Lang/releases/download/v0.0.4/SHA256SUMS.txt).
- The downloaded ZIP checksum was independently verified against the manifest: `a7d86fe9b2d58ab8504ef13f0245517be001e44ae85b0bdda914689ba5523d63`.

## Decision

All Phase 6 acceptance gates in `docs/PHASE6-PLAN.md` passed. Phase 6 is accepted and published for the scope above. The `v0.0.4` preview must not be interpreted as production-ready or as expanding the documented native/stdlib support boundaries.
