# Astra

<p align="center">
  <strong>A statically typed programming language, compiler, and interpreter built in Rust.</strong>
  <br />
  <em>Designed around explicit semantics, useful diagnostics, deterministic execution, and a compiler pipeline that can grow safely.</em>
</p>

<p align="center">
  <a href="https://github.com/ram1234598766-dotcom/Astra-Programming-Lang/actions/workflows/phase1-validation.yml"><img src="https://github.com/ram1234598766-dotcom/Astra-Programming-Lang/actions/workflows/phase1-validation.yml/badge.svg?branch=main" alt="Astra workspace validation" /></a>
  <img src="https://img.shields.io/badge/language-Astra-7257d5" alt="Astra language" />
  <img src="https://img.shields.io/badge/implementation-Rust-orange" alt="Implemented in Rust" />
  <img src="https://img.shields.io/badge/edition-2024-blue" alt="Rust edition 2024" />
  <img src="https://img.shields.io/badge/license-MIT-green" alt="MIT license" />
  <img src="https://img.shields.io/badge/status-Phase%207%20in%20progress-blue" alt="Phase 7 in progress" />
</p>

Astra is an evolving general-purpose language project. Its Rust workspace currently contains a UTF-8-aware lexer and parser, static semantic analysis, typed intermediate representation (IR), bytecode compiler, bounded virtual machine (VM), and a command-line interface (CLI).

> [!IMPORTANT]
> **Astra is a development-stage language, not a finished production compiler.** Phases 1-6 are accepted for their documented scopes. Phase 4 accepts an opt-in LLVM backend for a limited Int/Bool/Float scalar subset with native control flow, checked arithmetic, and VM/native runtime-diagnostic parity. The VM and native backend remain prototypes; do not assume every construct accepted by semantic analysis can already execute.

---

## Explore Astra

<details open>
<summary><strong>Contents — click to expand or collapse</strong></summary>

- [At a glance](#at-a-glance)
- [Project status](#project-status)
- [What Astra can do today](#what-astra-can-do-today)
- [Try Astra](#try-astra)
- [Astra language tour](#astra-language-tour)
- [Architecture](#architecture)
- [Workspace map](#workspace-map)
- [Examples gallery](#examples-gallery)
- [CLI reference](#cli-reference)
- [Standard-library foundation](#standard-library-foundation)
- [Phase 6 acceptance](docs/PHASE6-ACCEPTANCE.md)
- [Build, test, and contribute](#build-test-and-contribute)
- [Known limitations](#known-limitations)
- [Roadmap and design decisions](#roadmap-and-design-decisions)
- [Documentation](#documentation)
- [FAQ](#faq)
- [License](#license)

</details>

## At a glance

| | |
|---|---|
| **Project** | Astra |
| **Repository** | [ram1234598766-dotcom/Astra-Programming-Lang](https://github.com/ram1234598766-dotcom/Astra-Programming-Lang) |
| **Implementation** | Rust |
| **Rust edition** | 2024 |
| **Minimum Rust version** | 1.85 |
| **Workspace version** | 0.1.0 (development) |
| **License** | MIT |
| **Current milestone** | Phase 6 accepted; v0.0.4 Windows x64 preview |
| **Current executable path** | Source → parser → semantic checker → typed IR → bytecode → VM |
| **Optional native path** | Typed IR → `astra-llvm` → verified LLVM IR or host-native object file (Int/Bool/Float scalar subset, `if`, `while`, integer-range `for`, nested `break`/`continue`, checked signed arithmetic, guarded division/remainder) |

## Project status
## Phase 6 accepted status

Phase 6 was accepted on 2026-12-28 under D037. It adds an optional scalar C FFI bridge validated on Windows x64 and Linux x64, LLVM-native object/fixture linking and VM parity on the LLVM 23.1.8 Linux runner, and five embedded VM standard-library modules (`std.prelude`, `std.text`, `std.csv`, `std.json`, `std.math`). See the [Phase 6 acceptance report](docs/PHASE6-ACCEPTANCE.md), [standard-library reference](docs/PHASE6-STDLIB.md), and [v0.0.4 preview release](https://github.com/ram1234598766-dotcom/Astra-Programming-Lang/releases/tag/v0.0.4). The release CLI does not bundle LLVM or the optional FFI bridge. macOS FFI, custom module aliases, user-defined module-file loading, structured JSON values, and broader native/stdlib coverage remain deferred.

## Phase 5 runtime status

The approved Phase 5 ownership contract is recorded in [the implementation plan](docs/PHASE5-PLAN.md), [the pre/post-COW baseline](docs/PHASE5-BASELINE.md), and [the D036 Shared/Weak runtime design](docs/PHASE5-SHARED-DESIGN.md). Task-local COW is merged. Shared/Weak host runtime and the bounded quiescent collector are implemented. Source-level Shared(value), Shared.get(), Shared.set(), Shared.downgrade(), and Weak.upgrade() are now implemented through typed IR and VM bytecode. Shared.update(callback) now invokes typed source closures through the VM with version-checked commit semantics; all approved-scope acceptance gates passed, including Miri; Phase 5 was accepted by the project owner and the v0.0.3 Windows x64 preview is published. See the [acceptance audit](docs/PHASE5-ACCEPTANCE.md) and [v0.0.3 release](https://github.com/ram1234598766-dotcom/Astra-Programming-Lang/releases/tag/v0.0.3).

## Phase 4 readiness

See [the Phase 4 LLVM readiness report](docs/PHASE4-READINESS-REPORT.md) for accepted scope, verified features, CI evidence, reproduction commands, and remaining limitations. Under owner-approved [decision D034](DECISIONS.md), native assertion and arithmetic failures match the VM's error category/message, primary source location, and exit status for the covered cases. Native call-frame reporting remains outside the accepted scalar backend scope.


<details open>
<summary><strong>Current milestone and verified snapshot</strong></summary>

**Phase 6 was accepted on 2026-12-28 under D037; see [the Phase 6 acceptance report](docs/PHASE6-ACCEPTANCE.md) and [v0.0.4 preview release](https://github.com/ram1234598766-dotcom/Astra-Programming-Lang/releases/tag/v0.0.4). Phase 4 was accepted on 2026-12-20 for the documented scalar LLVM backend under D034. Phase 3 was accepted on 2026-12-19. Phase 5 was accepted on 2026-12-28 under approved D002/D035/D036; preview release [v0.0.3](https://github.com/ram1234598766-dotcom/Astra-Programming-Lang/releases/tag/v0.0.3) is published with a verified Windows x64 archive and SHA256 manifest.** **Phase 7 package management is under development.** The owner-approved D038-D041 architecture is merged. The implementation now includes strict manifest/lock validation, a deterministic transitive Git/SemVer resolver with package-major identity and path-rich conflict/cycle diagnostics, verified content-addressed cache archives, and locked/offline installation. `astra package resolve [astra.toml]` writes a deterministic `astra.lock` and prompts for explicit per-capability approval; declined capabilities remain unapproved and block installation. `astra package validate`, `tree`, `audit`, and `install --locked [--offline]` are also available. `astra package add <alias> <git-url> <version>` and `remove <alias>` now edit the manifest atomically and refresh the lock; a failed resolution rolls the manifest edit back. `astra package update [astra.toml]` re-resolves the complete graph. The compiler package-import bridge now supports a direct locked dependency whose verified `src/lib.astra` contains one or more public functions, private helper functions, and record/enum declarations. Private helpers are linked under canonical package IDs and direct calls are rewritten without changing shadowed local variables; function values and higher-order helper references remain unsupported. Compilation verifies the installed tree hash, package manifest identity, source, version range, and capability approvals; it never fetches or installs. Imported functions carry canonical IR identities independent of source aliases, and the VM dispatches them by canonical ID. Public package records and enums are imported under alias-qualified internal names, with canonical identities based on package name, major version, module path, and declaration name. Qualified type annotations and record/enum constructors are rewritten during linking; runtime values preserve canonical IDs, including nested enum payload types. Tests cover multiple public functions, private helper calls, aliasing, constructor calls, package function signatures, and nested payloads. Traits/impls, constants, nested modules, transitive imports, and re-exports remain outstanding.

The LLVM backend now lowers statement-level `if`, `while`, and integer-range `for` loops, including nested `break` and `continue`; signed integer addition, subtraction, multiplication, and negation are checked using widened arithmetic. Integer `//` and `%` guard zero divisors and signed overflow; `/` returns Float for Int operands and guards Int/Float zero divisors, including negative zero. Native Float lowering has VM/native proofs for arithmetic, comparisons, unary negation, Float function arguments/returns, and Float remainder. Source-level parity proofs now cover conditional branches, short-circuiting, range loops, while-loop control flow, and valid negative integer arithmetic. Native assertion and checked-arithmetic failures now use the versioned `RuntimeFailureAbiV1` reporting path when source metadata is available. Differential CI compares VM/native exit status, error category/message, and primary source location across the covered assertion, overflow, and division-by-zero cases. Native call-frame reporting remains a documented limitation. The current implementation includes:

- Nine workspace crates: diagnostics, syntax, semantic analysis, IR, VM, CLI, optional LLVM backend, optional FFI bridge, and the Phase 7 package-management crate.
- A typed IR and stack-bytecode interpreter for a growing language subset.
- `astra check`, `astra run`, `astra test`, and `astra repl` CLI workflows; optional `astra build` emits verified LLVM IR (`.ll`) or a host-native object file (`.o`) for the supported Int, Bool, and Float scalar subset.
- Compile-time evaluation for pure literal/operator expressions.
- Runtime support for collections, tuples, closures, records, enums, optionals, fallible values, string interpolation, lexical `defer`, and deterministic sets within the documented subset.
- Host-facing Shared/Weak runtime values support snapshot reads, graph-accounted mutation, version-checked updates, weak upgrades, and bounded quiescent cycle collection. Source-level Shared(value), Shared.get(), Shared.set(), Shared.downgrade(), and Weak.upgrade() are supported by the VM; Shared.update(callback) is supported from source with version-checked commit semantics.
- Source-mapped runtime diagnostics and structured expected-error causes.
- A bounded VM with instruction, stack, depth, collection-element, and estimated allocation-byte budgets.

**Latest hosted code verification:** Merged main commit `13e0632f93443cfccd5897cf1a5cd4254e40df87` passed both workspace and LLVM-native jobs in run [50656201187](https://github.com/ram1234598766-dotcom/Astra-Programming-Lang/actions/runs/50656201187). The Windows x64 release workflow also passed tagged workspace tests, CLI build, ZIP packaging, SHA-256 generation, and publishing in run [50656353022](https://github.com/ram1234598766-dotcom/Astra-Programming-Lang/actions/runs/50656353022).

Phase 3 has been accepted. The LLVM 23.1.8 feature now compiles and passes backend tests and strict Clippy. A scalar proof program has been emitted as a host-native object, linked with Clang 23.1.8, and executed with the expected result `42`; CI checks the VM/native result match. See [STATUS.md](STATUS.md) for evidence and remaining scope.

</details>

## What Astra can do today

The table distinguishes implemented foundations from the narrower executable VM subset.

| Area | Current implementation |
|---|---|
| Source processing | UTF-8-safe lexing, byte spans, trivia retention, structured diagnostics |
| Parsing | Typed syntax AST, recursive-descent declarations/statements, Pratt expression parser |
| Formatting | Canonical token-aware formatter with idempotence and preservation tests |
| Static semantics | Name/scope resolution, type checking, inference, generics, traits, effects, exhaustiveness |
| Project imports | Public declarations, aliases, and transitive public re-exports for the supported module-map API |
| Intermediate representation | Typed lowering and source-aware IR for the executable subset |
| Runtime | Stack bytecode and bounded interpreter with Phase 6 stdlib intrinsics |
| Standard library | Embedded prelude, text, CSV, JSON-text, and integer math modules; see the Phase 6 API reference |
| CLI | Check, run, test, REPL, opt-in LLVM IR build, and Phase 7 package validate/resolve/add/remove/update/tree/audit/locked-install commands |
| Package management | Phase 7: transitive Git/SemVer graph resolution, deterministic lock generation, atomic add/remove, graph update, capability approvals/audit, verified cache, locked/offline install; selective updates and full canonical compiler module linking remain in progress |
| Compile-time evaluation | Restricted pure literal/operator expressions with a fuel limit |
| Diagnostics | Structured compile-time errors and source-mapped runtime locations/call stacks |

<details>
<summary><strong>Implemented language/runtime feature groups</strong></summary>

- **Types:** `Int`, `Float`, `Bool`, `Str`, `Byte`, `Bytes`, selected fixed-width numeric types, lists, maps, tuples, optionals, fallible values, records, enums, functions, traits, and trait objects in the semantic model.
- **Functions and closures:** typed functions, function values, by-value closure captures, nested and returned closures, local function-value calls, and contextual lambda parameter inference in supported contexts.
- **Collections:** homogeneous and nested lists, typed maps, tuples, and deterministic `Set<Int>`, `Set<Bool>`, and `Set<Str>` support.
- **Control flow:** conditional expressions, short-circuit boolean operators, assertions, bounded loops, integer-range/list iteration, and nested-loop-aware `break` / `continue`.
- **Pattern matching:** supported scalar literal, wildcard, binding, guard, tuple, enum, and optional patterns with semantic exhaustiveness checking.
- **Records and enums:** nominal identities, named construction, supported payloads, generic instantiation, checked field access, record defaults, and restricted mutable record-field assignment.
- **Errors:** optional absence, `T!` fallible values, `fail`, postfix `?`, `catch`, structured error causes, source-mapped runtime failures, and lexical LIFO `defer`.
- **Strings:** ordinary quoted-string interpolation for `Str`, `Int`, `Float`, and `Bool`; doubled braces encode literal braces.
- **Resource limits:** bounded execution and collection/allocation budgets; allocation-byte figures are deterministic estimates, not allocator-exact heap measurements.

</details>

## Try Astra

### Download preview binaries

- **Windows x64 — Phase 4:** [Download v0.0.2 preview](https://github.com/ram1234598766-dotcom/Astra-Programming-Lang/releases/download/v0.0.2/astra-windows-x86_64.zip) · [SHA256SUMS.txt](https://github.com/ram1234598766-dotcom/Astra-Programming-Lang/releases/download/v0.0.2/SHA256SUMS.txt)
- **Windows x64 — Phase 3:** [Download v0.0.1 preview](https://github.com/ram1234598766-dotcom/Astra-Programming-Lang/releases/download/v0.0.1/astra-windows-x86_64.zip) · [SHA256SUMS.txt](https://github.com/ram1234598766-dotcom/Astra-Programming-Lang/releases/download/v0.0.1/SHA256SUMS.txt)

Each ZIP contains `astra.exe` plus the README, MIT license, and changelog. Verify the archive against its SHA-256 entry before using it. These are preview CLI builds using the default features; they do not bundle the optional LLVM native backend. There are not yet macOS/Linux binaries or a signed installer.

### 1. Install Rust

Install Rust 1.85 or newer with Cargo from [rustup.rs](https://rustup.rs/).

Verify the toolchain:

```sh
rustc --version
cargo --version
```

### 2. Clone the repository

```sh
git clone https://github.com/ram1234598766-dotcom/Astra-Programming-Lang.git
cd Astra-Programming-Lang
```

### 3. Build and validate the workspace

```sh
cargo fmt --all -- --check
cargo check --workspace
cargo test --workspace
```

### 4. Run your first program

```sh
cargo run -p astra-cli -- run examples/phase3-proof.astra
```

The proof program exercises compile-time evaluation, a function call, mutable list updates, iteration, map lookup, and tuple indexing. Its expected result is `42`.

### 5. Try the interactive REPL

```sh
cargo run -p astra-cli -- repl
```

The current REPL supports multiline input, function declarations retained between prompts, `:type`, `:help`, `:reset` / `:r`, and `:quit`. Local variables do not persist between prompts.

> [!NOTE]
> **Preview binaries are available for Windows x64.** See the [Phase 4 preview release](https://github.com/ram1234598766-dotcom/Astra-Programming-Lang/releases/tag/v0.0.2) and verify its `SHA256SUMS.txt` file. The installer scripts are not yet published; macOS/Linux archives and a signed installer are not available.

## Astra language tour

The following snippets are drawn from the repository's executable examples. They demonstrate the current syntax; they do not imply support for every feature of the full language specification in the VM.

<details open>
<summary><strong>Functions, types, and compile-time expressions</strong></summary>

```astra
fn double(value: Int) -> Int {
    value * 2
}

fn main() -> Int {
    let base = comptime { 20 + 1 }
    double(base)
}
```

</details>

<details>
<summary><strong>String interpolation</strong></summary>

```astra
fn main() -> Str {
    let name = "Astra"
    let version = 3
    let ready = true
    "Hello {name}! Version {version}; ready={ready}; braces={{ok}}"
}
```

Interpolation expressions are evaluated once from left to right. Raw and triple-quoted strings do not interpolate in the current runtime subset.

</details>

<details>
<summary><strong>Maps and mutation</strong></summary>

```astra
fn main() -> Map<Str, Int> {
    var values = ["answer": 41]
    values["answer"] = 42
    values["meaning"] = 42
    values
}
```

Map keys currently support `Int`, `Bool`, and `Str`. Iteration is deterministic and yields key-value pairs as tuples.

</details>

<details>
<summary><strong>Closures and function values</strong></summary>

```astra
fn apply(operation: fn(Int) -> Int) -> Int {
    operation(2)
}

fn make_adder(base: Int) -> fn(Int) -> Int {
    (value: Int) => base + value
}

fn main() -> Int {
    let add = make_adder(40)
    apply(add)
}
```

Closures capture referenced free lexical variables by value. Reassignment of a captured enclosing binding from inside a closure is rejected.

</details>

<details>
<summary><strong>Fallible values and error handling</strong></summary>

```astra
fn failer() -> Int! {
    fail "unavailable"
}

fn handled() -> Int {
    failer() catch err {
        42
    }
}
```

Expected `T!` errors are distinct from VM panics. `?` propagates fallible errors, while `catch` handles them.

</details>

<details>
<summary><strong>Sets</strong></summary>

```astra
fn main() -> Int {
    let source: List<Int> = [3, 1, 3, 2]
    var values = Set.from(source)
    values.insert(4)
    values.contains(2)
    values.remove(1)
    var total = 0
    for value in values {
        total += value
    }
    total
}
```

Set elements are unique and iteration is sorted. The current runtime supports `Int`, `Bool`, and `Str`; instance methods operate on named local set bindings. `insert` and `remove` require a mutable binding.

</details>

## Architecture

Astra uses one semantic pipeline before executable lowering. The VM path is implemented. Phase 4 has added an opt-in LLVM IR backend for an Int, Bool, and Float scalar subset. The CLI emits verified `.ll` text or host-native `.o` object files; Clang can link the object into an executable. Automated parity coverage currently targets a small scalar proof program.

```mermaid
flowchart TD
    A["UTF-8 Astra source"] --> B["Lexer and lossless syntax"]
    B --> C["Parser and diagnostics"]
    C --> D["Module and name resolution"]
    D --> E["Type checking, inference, traits, effects"]
    E --> F["Typed intermediate representation"]
    F --> G["Bytecode compiler"]
    G --> H["Bounded Astra VM"]
    H --> I["astra run / test / repl"]
    F -. "optional LLVM 23 scalar backend" .-> J["Verified LLVM IR / host-native object"]
    J -. "external link step" .-> K["Clang 23 executable"]
    E -. "future backend" .-> L["WebAssembly code generation"]
```

### Design principles

1. **One semantic pipeline:** parsing, type checking, effects, and typed IR should be shared by future backends.
2. **Correctness before optimisation:** lowering and optimisation must be testable and preserve observable behaviour.
3. **Lossless source handling:** retain comments, trivia, and spans for formatting and editor tooling.
4. **Explicit effects and ownership:** make capability and ownership rules visible in compiler representations.
5. **Interpreter first:** check/run/repl/test should not require LLVM.
6. **Safe package handling:** package installation does not execute package code as part of resolution, caching, or extraction.
7. **Cross-platform design:** keep host services behind narrow interfaces.

## Workspace map

| Path | Responsibility | State |
|---|---|---|
| `crates/astra-diagnostics` | Diagnostic codes, labels, rendering | Implemented |
| `crates/astra-syntax` | Lexer, syntax representation, parser, formatter | Implemented |
| `crates/astra-sema` | Names, types, inference, traits, effects, project checking | Implemented for documented subset |
| `crates/astra-ir` | Typed IR and lowering | Phase 3 subset |
| `crates/astra-vm` | Bytecode and interpreter | Phase 3 subset |
| `crates/astra-cli` | CLI orchestration and REPL | Initial commands implemented |
| `crates/astra-llvm` | Optional Inkwell-based LLVM IR/native-object backend | Limited Int/Bool/Float scalar subset with loops and checked arithmetic; feature-gated |

The architecture document also describes future boundaries for the production runtime, package manager, LSP, standard library, and templates. The opt-in LLVM backend supports scalar `Int`, `Bool`, and `Float` values, direct scalar function calls, conditional control flow, `while` and integer-range loops, nested loop control, and guarded integer arithmetic; unsupported IR is rejected explicitly.

## Examples gallery

Open an example directly in GitHub to explore the source. Run it with `cargo run -p astra-cli -- run <path>` where applicable.

| Example | What it demonstrates |
|---|---|
| [phase3-proof.astra](examples/phase3-proof.astra) | End-to-end VM proof: compile-time expression, functions, collections, iteration, and tuple operations |
| [phase4-native-proof.astra](examples/phase4-native-proof.astra) | True-branch scalar LLVM object emission and VM/native comparison |
| [phase4-native-false-proof.astra](examples/phase4-native-false-proof.astra) | False-branch scalar LLVM object emission and VM/native comparison |
| [phase4-native-short-circuit-proof.astra](examples/phase4-native-short-circuit-proof.astra) | Short-circuit boolean parity between VM and native execution |
| [phase4-native-integer-range-proof.astra](examples/phase4-native-integer-range-proof.astra) | Exclusive integer-range loop and native/VM result parity |
| [phase4-native-while-break-continue-proof.astra](examples/phase4-native-while-break-continue-proof.astra) | While loop with nested break and continue parity |
| [phase4-native-negative-integer-proof.astra](examples/phase4-native-negative-integer-proof.astra) | Valid negative signed arithmetic and native/VM result parity |
| [phase4-native-inclusive-range-proof.astra](examples/phase4-native-inclusive-range-proof.astra) | Inclusive integer-range parity, including termination at i64::MAX |
| [phase4-native-empty-range-proof.astra](examples/phase4-native-empty-range-proof.astra) | Descending and equal-bound exclusive/inclusive range semantics |
| [phase4-native-integer-boundary-proof.astra](examples/phase4-native-integer-boundary-proof.astra) | Valid signed arithmetic at and around i64::MIN and i64::MAX |
| [phase4-native-true-division-proof.astra](examples/phase4-native-true-division-proof.astra) | Int `/` converts operands to Float and preserves fractional and signed-boundary results |
| [phase4-native-true-division-call-proof.astra](examples/phase4-native-true-division-call-proof.astra) | Float-returning helper performs Int `/` across a native function boundary |
| [phase4-native-int-true-div-zero-trap.astra](examples/phase4-native-int-true-div-zero-trap.astra) | Runtime rejection of Int true division by zero |
| [phase4-native-float-div-zero-trap.astra](examples/phase4-native-float-div-zero-trap.astra) | Runtime rejection of Float division by positive zero |
| [phase4-native-float-negative-zero-div-trap.astra](examples/phase4-native-float-negative-zero-div-trap.astra) | Runtime rejection of Float division by negative zero |
| [phase4-native-nested-loop-control-proof.astra](examples/phase4-native-nested-loop-control-proof.astra) | Nested range/while loops, inner break/continue, assert, and early return parity |
| [phase4-native-add-overflow-trap.astra](examples/phase4-native-add-overflow-trap.astra) | Runtime rejection of signed addition overflow in VM and native code |
| [phase4-native-negate-overflow-trap.astra](examples/phase4-native-negate-overflow-trap.astra) | Runtime rejection of signed negation overflow in VM and native code |
| [phase4-native-div-overflow-trap.astra](examples/phase4-native-div-overflow-trap.astra) | Runtime rejection of i64::MIN divided by -1 |
| [phase4-native-rem-overflow-trap.astra](examples/phase4-native-rem-overflow-trap.astra) | Runtime rejection of i64::MIN remainder -1 |
| [phase4-native-sub-overflow-trap.astra](examples/phase4-native-sub-overflow-trap.astra) | Runtime rejection of signed subtraction overflow |
| [phase4-native-mul-overflow-trap.astra](examples/phase4-native-mul-overflow-trap.astra) | Runtime rejection of signed multiplication overflow |
| [phase4-native-div-zero-trap.astra](examples/phase4-native-div-zero-trap.astra) | Runtime rejection of integer division by zero |
| [phase4-native-rem-zero-trap.astra](examples/phase4-native-rem-zero-trap.astra) | Runtime rejection of integer remainder by zero |
| [phase4-native-assert-fail-trap.astra](examples/phase4-native-assert-fail-trap.astra) | Runtime rejection of a failed assertion in VM and native code |
| [phase3-closures.astra](examples/phase3-closures.astra) | Closure capture, function values, and returned closures |
| [phase3-string-interpolation.astra](examples/phase3-string-interpolation.astra) | Scalar interpolation and escaped braces |
| [phase3-map.astra](examples/phase3-map.astra) | Map insertion and replacement |
| [phase3-map-iteration.astra](examples/phase3-map-iteration.astra) | Deterministic map iteration |
| [phase3-match.astra](examples/phase3-match.astra) | Literal patterns, bindings, guards, and tuples |
| [phase3-enums.astra](examples/phase3-enums.astra) | Unit enums and exhaustive matching |
| [phase3-enum-payloads.astra](examples/phase3-enum-payloads.astra) | Positional/named enum payloads and nested patterns |
| [phase3-generic-enums.astra](examples/phase3-generic-enums.astra) | Concrete generic enum instantiation and inference |
| [phase3-records.astra](examples/phase3-records.astra) | Records, nested values, and generic inference |
| [phase3-nested-generic-records.astra](examples/phase3-nested-generic-records.astra) | Recursive nested generic record substitution |
| [phase3-record-defaults.astra](examples/phase3-record-defaults.astra) | Compile-time field defaults |
| [phase3-record-mutation.astra](examples/phase3-record-mutation.astra) | Mutable local record field assignment |
| [phase3-optionals.astra](examples/phase3-optionals.astra) | Optional values, patterns, and propagation |
| [phase3-fallible.astra](examples/phase3-fallible.astra) | Fallible results, fail, propagation, catch, and typed errors |
| [phase6-grid-game.astra](examples/phase6-grid-game.astra) | Deterministic terminal grid-game proof using the standard library |
| [phase6-data-processing.astra](examples/phase6-data-processing.astra) | CSV/JSON parsing, validation, transformation, and deterministic output |

## Standard-library foundation

Phase 6 introduces an initial VM standard-library slice with `std.prelude`, `std.text`, `std.csv`, `std.json`, and `std.math`. The APIs and their exact limitations are documented in [the Phase 6 standard-library reference](docs/PHASE6-STDLIB.md). Output functions require the explicit `io.write` capability. The two VM proof programs are [`phase6-grid-game.astra`](examples/phase6-grid-game.astra) and [`phase6-data-processing.astra`](examples/phase6-data-processing.astra). The scalar LLVM backend rejects VM-only standard-library intrinsics rather than linking them as arbitrary C functions.
## CLI reference

Run commands from the repository root:

| Command | Purpose |
|---|---|
| `cargo run -p astra-cli -- check <file.astra>` | Parse and check a source file |
| `cargo run -p astra-cli -- run <file.astra> [function]` | Execute a source file; an optional function entry point can be supplied |
| `cargo run -p astra-cli -- test <file.astra>` | Execute source-level test blocks |
| `cargo run -p astra-cli -- test <file.astra> <filter>` | Run tests whose labels contain a substring |
| `cargo run -p astra-cli -- repl` | Start the interactive interpreter |
| `cargo run -p astra-cli --features astra-cli/native -- build <file.astra> [output.ll|output.o]` | Emit verified LLVM IR or a host-native object file for the supported scalar and control-flow subset |

For command-specific options, use the CLI help:

```sh
cargo run -p astra-cli -- --help
```

The CLI is an early development interface. Command flags and output may evolve before a stable release.

## Build, test, and contribute

### Requirements

- Rust 1.85 or newer
- Cargo
- Git

No LLVM installation is needed for `check`, `run`, `test`, or `repl`. The opt-in `build` command requires the approved LLVM 23.1.8 development toolchain.

### Optional LLVM native backend

Install LLVM **23.1.8** development libraries and a matching Clang toolchain. Point `llvm-sys` at that installation and enable strict version matching:

```sh
export LLVM_SYS_231_PREFIX=/path/to/llvm-23
export LLVM_SYS_231_STRICT_VERSIONING=YES
llvm-config-23 --version  # must report 23.1.8

cargo run -p astra-cli --features astra-cli/native -- \
  build examples/phase4-native-proof.astra target/phase4-proof.o
clang-23 target/phase4-proof.o -o target/phase4-proof
./target/phase4-proof
```

The CLI emits `.ll` when the output path ends in `.ll` (or uses the default) and a host-native object file for `.o` or `.obj`. Final executable linking remains the responsibility of the system linker/Clang. The LLVM backend currently supports scalar `Int`, `Bool`, and `Float`, direct scalar calls, statement-level `if`, `while`, integer-range `for`, nested `break`/`continue`, checked signed add/subtract/multiply/negation, and guarded integer `//`/`%` plus Float-returning `/` with zero-divisor checks. Integer-range start and end expressions are each evaluated exactly once, in source order, before iteration.

### Recommended validation

```sh
cargo fmt --all -- --check
cargo check --workspace
cargo test --workspace
cargo clippy -p astra-vm --all-targets --no-deps -- -D warnings
git diff --check
```

The CI workflow runs formatting, workspace checks, workspace tests, strict semantic-analysis Clippy, whitespace validation, and a source credential-pattern scan. Check the live [Actions page](https://github.com/ram1234598766-dotcom/Astra-Programming-Lang/actions) for the latest result.

### Contribution workflow

1. Read [SPEC.md](SPEC.md), [ARCHITECTURE.md](ARCHITECTURE.md), and [STATUS.md](STATUS.md) before changing language behavior.
2. Check [DECISIONS.md](DECISIONS.md) for an existing approved contract. Do not silently change a language decision.
3. Keep compiler stages separated; do not move type-checking rules into the VM or CLI.
4. Add focused positive and negative tests for semantic changes.
5. Add or update an executable example when a feature reaches the IR/VM.
6. Update the specification, status, changelog, and decision log when behavior or scope changes.
7. Run the validation commands above before opening a pull request.

Please include the behavior you expect, a minimal Astra example, actual output, and any relevant diagnostics when reporting a bug.

## Known limitations

<details open>
<summary><strong>Important limitations — expand before relying on Astra</strong></summary>

- **Not every semantically valid construct executes.** The IR/VM supports a deliberate subset; semantic support is broader.
- **Native backend is early.** The optional LLVM crate lowers only a limited scalar IR subset (Int, Bool, and Float), including statement-level `if`, `while`, integer-range `for`, nested `break`/`continue`, and guarded signed arithmetic. The CLI does not yet link executables itself; Clang 23.1.8 links proof objects in CI. Native assertion and checked-arithmetic failures now report VM-compatible diagnostics through `RuntimeFailureAbiV1` when source metadata is available. Native call-frame reporting remains unimplemented in this scalar backend slice, and only the primary failure location is reported. Broad language coverage and comprehensive VM/native differential tests remain in progress.
- **No complete v1 standard library or package/module system.** The Phase 6 embedded prelude, text, CSV, JSON-text, and integer-math modules are the current documented foundation. Phase 7 currently links one or more public functions, direct-call private helpers, and public record/enum declarations from a direct, verified, locked package root module; function values, traits/impls, constants, nested modules, transitive imports, and re-exports remain incomplete. Python imports are parsed but do not yet resolve to callable library signatures or a runtime bridge.
- **No production concurrency runtime.** Scheduler, channels, task execution, and full ownership model remain future work.
- **No LSP yet.** Editor protocol integration is planned, not an implemented workspace crate.
- **Closures are limited.** `inout` closure parameters and effect-bearing function types are outside the executable subset; context-free lambda parameters need explicit types.
- **Sets are restricted.** Only `Int`, `Bool`, and `Str` elements are supported; generic-function execution is not part of the current IR subset.
- **Some collection constructors need annotations.** Empty lists/maps need contextual or explicit types.
- **Records are value-owned.** Direct field mutation is limited to mutable local record bindings; nested field paths and shared-alias mutation are rejected.
- **String interpolation is scalar-only.** Complex values are not implicitly stringified; raw and triple-quoted strings remain non-interpolating.
- **Compile-time execution is restricted.** `comptime` accepts pure literal/operator expressions, not arbitrary names, calls, or statements.
- **Resource accounting is bounded but estimated.** Allocation-byte accounting is not allocator-exact and does not fully account for host-created values or every clone/mutation path.
- **Distribution is preview-only.** Windows x64 CLI ZIPs are published for v0.0.1 and v0.0.2 with SHA-256 manifests. No signed installer, macOS/Linux archive, or LLVM-enabled binary is published yet.

</details>

## Roadmap and design decisions

Astra is developed in explicit phases and recorded decisions rather than silently broadening the language.

| Milestone | Focus | State |
|---|---|---|
| Phase 0 | Language goals, architecture, and project decisions | Approved |
| Phase 1 | Syntax, diagnostics, parser, formatter foundations | Accepted |
| Phase 2 | Static semantic analysis for the documented subset | Accepted |
| Phase 3 | Typed IR, bytecode VM, compile-time evaluation, CLI | Accepted by owner 2026-12-19 |
| Phase 4 | LLVM native scalar backend with VM/native differential tests | Accepted for documented scope |
| Phase 5 | Runtime ownership, cycle collection, measured optimisation | Accepted; v0.0.3 preview |
| Phase 6 | Standard library and scalar FFI | Accepted; v0.0.4 preview |
| Phase 7 | Secure, reproducible Git package manager | Implementation in progress; D038-D040 approved |
| Later phases | Extended standard library, concurrency, WebAssembly, AI/Python/LSP | Planned |

Approved compiler/backend decision D005 pins LLVM 23.1.8 with Inkwell 0.11.0 (`llvm23-1`). The approved runtime decisions include D002 and D015–D035 (D035 approves the collector architecture direction; implementation mechanics remain subject to validation). Highlights:

- D015–D021: enum and record representations, generic nominal identities, and deterministic map iteration.
- D022–D025: executable optionals, fallible values, propagation, and CLI error exit behavior.
- D026–D027: restricted mutable record fields and compile-time field defaults.
- D028–D029: string interpolation and estimated allocation-byte budgets.
- D030–D032: source-mapped runtime diagnostics, structured error causes, and lexical `defer`.
- D033: deterministic `Set<T>` behavior for `Int`, `Bool`, and `Str`.

See [DECISIONS.md](DECISIONS.md) for the exact contracts and approval history. The [STATUS.md](STATUS.md) document is the source of truth for implementation progress.

## Documentation

| Document | Contents |
|---|---|
| [Language specification](SPEC.md) | Syntax, grammar, types, expressions, control flow, runtime contracts |
| [Compiler architecture](ARCHITECTURE.md) | Design principles, pipeline, crate boundaries, future backends |
| [Project status](STATUS.md) | Implemented features, validation snapshots, limitations, active work |
| [Decision log](DECISIONS.md) | Approved and proposed language/runtime decisions with rationale |
| [Phase 5 plan](docs/PHASE5-PLAN.md) | Approved ownership architecture, staged implementation, and acceptance criteria |
| [Phase 7 package-manager plan](docs/PHASE7-PLAN.md) | Owner-approved D038-D040 architecture, implementation progress, security boundaries, and acceptance gates |
| [Phase 5 baseline](docs/PHASE5-BASELINE.md) | Pre/post-COW clone measurements and benchmark environment |
| [Shared/Weak design](docs/PHASE5-SHARED-DESIGN.md) | Approved D036 node, weak-handle, graph-edge, and safe-point collector contract plus implementation status |
| [Changelog](CHANGELOG.md) | Chronological implementation changes |
| [Examples](examples/) | Runnable source examples and feature proofs |
| [License](LICENSE) | MIT license text |

## FAQ

<details>
<summary><strong>Is Astra ready for production?</strong></summary>

No. Astra is an actively developed prototype. The semantic foundations are substantial, but the executable VM and initial LLVM backend support only documented subsets; Phase 4 is accepted for its documented scalar backend scope.

</details>

<details>
<summary><strong>Can Astra compile to native code or WebAssembly?</strong></summary>

A limited LLVM backend is available behind the opt-in `astra-cli/native` feature. `astra build` emits verified LLVM IR or a host-native object file; Clang 23.1.8 links the object into a native executable. The CLI does not yet perform executable linking itself, and the full language is not supported. WebAssembly remains future work.

</details>

<details>
<summary><strong>Does Astra require LLVM?</strong></summary>

No for `check`, `run`, `test`, and `repl`. The optional `build` command requires LLVM 23.1.8 and the matching development package.

</details>

<details>
<summary><strong>Can I install Astra with the provided scripts?</strong></summary>

The installer scripts are not ready yet. A tested Windows x64 preview ZIP is available from the [Phase 4 v0.0.2 release](https://github.com/ram1234598766-dotcom/Astra-Programming-Lang/releases/tag/v0.0.2), with a SHA-256 manifest. macOS/Linux binaries and signed installers are not available.

</details>

<details>
<summary><strong>Where can I see what is actually implemented?</strong></summary>

Start with [STATUS.md](STATUS.md), then consult [SPEC.md](SPEC.md) for language contracts and [DECISIONS.md](DECISIONS.md) for approved behavior. The README is an overview, not a substitute for those detailed records.

</details>

<details>
<summary><strong>How do I report a bug or propose a feature?</strong></summary>

Open an issue in the [GitHub repository](https://github.com/ram1234598766-dotcom/Astra-Programming-Lang/issues). Include a minimal source example, the command you ran, expected behavior, actual behavior, and diagnostics.

</details>

## Interactive Astra explorer

> GitHub README files cannot run custom JavaScript or embedded applications. This guide uses native GitHub interactions—collapsible panels, linked examples, Mermaid diagrams, task lists, and copy-ready terminal commands—so the experience stays usable on GitHub, mobile, and plain Markdown viewers.

### Choose your path

| I want to… | Start here |
|---|---|
| Understand the language quickly | [Astra language tour](#astra-language-tour) |
| Run a working program | [First program](#first-program-5-minutes) |
| Explore compiler internals | [Architecture](#architecture) and [workspace map](#workspace-map) |
| See what is truly executable | [Feature maturity guide](#feature-maturity-guide) |
| Contribute or validate a change | [Build, test, and contribute](#build-test-and-contribute) |
| Check a design decision | [DECISIONS.md](DECISIONS.md) |

### First program: 5 minutes

<details open>
<summary><strong>Step 1 — create a file named hello.astra</strong></summary>

```astra
fn main() -> Str {
    let name = "Astra"
    let version = 3
    let ready = true
    "Hello {name}! Version {version}; ready={ready}"
}
```

</details>

<details>
<summary><strong>Step 2 — check and run it</strong></summary>

```powershell
cargo run -p astra-cli -- check hello.astra
cargo run -p astra-cli -- run hello.astra
```

Run these from the repository root. They build the CLI from source; alternatively, use the Windows x64 preview ZIP linked above. The ZIP is a CLI preview, not an LLVM-enabled native compiler bundle.

</details>

<details>
<summary><strong>Step 3 — explore interactively</strong></summary>

```powershell
cargo run -p astra-cli -- repl
```

In the REPL, try `:help`, `:type`, `:reset`, and `:quit`. Function declarations remain available between prompts; ordinary local variables do not persist between prompts.

</details>

### Feature maturity guide

Astra deliberately separates language constructs understood by the front end from the smaller subset currently executable by the VM. Use this table as a guide before relying on a feature in a program.

| Layer | What it means | Where to verify |
|---|---|---|
| **Syntax** | The lexer/parser can recognize the construct and build its syntax representation. | `crates/astra-syntax` tests |
| **Semantic analysis** | Names, types, effects, and constraints are checked for the documented subset. | `crates/astra-sema` tests and `STATUS.md` |
| **Typed IR** | The executable subset can be lowered into typed intermediate representation. | `crates/astra-ir` tests |
| **VM execution** | The bytecode VM can execute the construct with runtime checks and budgets. | `crates/astra-vm` tests and runnable examples |
| **CLI workflow** | The behavior is reachable through `astra check`, `run`, `test`, or `repl`. | `crates/astra-cli` tests |

<details>
<summary><strong>How to read feature claims</strong></summary>

- A feature listed in the language specification is a language design or syntax commitment; it is not automatically executable today.
- A semantic-analysis test proves checking behavior, not VM execution.
- A runnable example plus an end-to-end CLI test is stronger evidence of an executable path.
- The [status report](STATUS.md) is the authoritative, detailed checklist. If this overview and the status report differ, prefer the status report.

</details>

### Follow a value through the compiler

```mermaid
flowchart TD
    A[.astra source] --> B[Lexer and parser]
    B --> C[Syntax tree]
    C --> D[Semantic analysis]
    D --> E[Typed IR]
    E --> F[Bytecode compiler]
    F --> G[Bounded virtual machine]
    G --> H[Result or source-mapped runtime diagnostic]
```

<details>
<summary><strong>What happens at each stage?</strong></summary>

1. **Lexing and parsing** turn UTF-8 source text into structured tokens and syntax nodes while retaining source spans.
2. **Semantic analysis** resolves declarations and checks types, generic constraints, traits, effects, and supported control-flow rules.
3. **Typed lowering** converts the executable subset into an IR with explicit type information.
4. **Bytecode compilation** translates IR operations into VM instructions.
5. **Execution** runs under instruction, call-depth, stack, collection, and estimated-allocation budgets.
6. **Diagnostics** connect failures to source locations and, for runtime errors, ordered call-stack information.

</details>

### Explore by example

Open a panel, inspect the matching source file, then run it with the CLI command shown below.

<details>
<summary><strong>Text and interpolation</strong></summary>

- Source: [phase3-string-interpolation.astra](examples/phase3-string-interpolation.astra)
- Try: `cargo run -p astra-cli -- run examples/phase3-string-interpolation.astra`
- Focus: embedded expressions and escaped braces.

</details>
<details>
<summary><strong>Collections: maps and sets</strong></summary>

- Source: [phase3-map.astra](examples/phase3-map.astra) · [phase3-map-iteration.astra](examples/phase3-map-iteration.astra)
- Source: [phase3-proof.astra](examples/phase3-proof.astra) for the current set proof path.
- Focus: typed keys and values, mutation, membership, and deterministic iteration in the supported subset.

</details>
<details>
<summary><strong>Functions and closures</strong></summary>

- Source: [phase3-closures.astra](examples/phase3-closures.astra)
- Try: `cargo run -p astra-cli -- run examples/phase3-closures.astra`
- Focus: function values, by-value captures, and returned closures.

</details>
<details>
<summary><strong>Records and enums</strong></summary>

- Source: [phase3-records.astra](examples/phase3-records.astra) · [phase3-enums.astra](examples/phase3-enums.astra)
- Source: [phase3-nested-generic-records.astra](examples/phase3-nested-generic-records.astra) for nested generic records.
- Focus: nominal values, payloads, field access, and concrete generic instantiations.

</details>
<details>
<summary><strong>Optionals and fallible results</strong></summary>

- Source: [phase3-optionals.astra](examples/phase3-optionals.astra) · [phase3-fallible.astra](examples/phase3-fallible.astra)
- Try: `cargo run -p astra-cli -- run examples/phase3-fallible.astra`
- Focus: absence, `Ok`/`Err`, propagation, and scoped error handling.

</details>

### Native backend preview

The optional LLVM 23 backend has VM/native proof programs for scalar integer and boolean control flow, statement-level `if`, `while` loops, exclusive/inclusive integer-range `for` loops (including safe termination at `i64::MAX`), nested `break`/`continue`, direct scalar function calls, and checked signed add/subtract/multiply/negation with valid boundary-value proofs. Integer `//` and `%` guard zero divisors and signed overflow; Int `/` returns Float, and Int/Float `/` rejects positive and negative zero. Float proofs cover arithmetic, comparisons, unary negation, function arguments/returns, remainder, and `%=` compound assignment. The Float remainder proof checks positive and negative dividends and verifies zero-divisor NaN behavior in both the VM and native executable. Run `cargo run -p astra-cli -- run examples/phase4-native-float-remainder-proof.astra` to exercise that VM proof. Native assertion and arithmetic failures use `RuntimeFailureAbiV1` to report VM-compatible error categories/messages, primary source locations, and exit status 1 when source metadata is available. Runtime proofs cover addition, subtraction, multiplication, negation, signed division/remainder overflow, integer division/remainder by zero, and Int/Float true-division by zero. Native call-frame reporting remains unimplemented in this scalar backend slice. The native backend is an opt-in preview; check the [Phase 4 status report](STATUS.md) for the exact supported subset and validation evidence.

### Validate the project locally

<details>
<summary><strong>Recommended validation commands</strong></summary>

```powershell
cargo fmt --all -- --check
cargo check --workspace
cargo test --workspace
cargo clippy -p astra-vm --all-targets --no-deps -- -D warnings
git diff --check
```

These are the core checks for the current workspace. Phase 4 also has an LLVM 23 native CI job that builds and tests the feature-gated backend and compares selected VM/native proof results. Some phase-specific CI gates may be narrower or additional; consult the workflow files and `STATUS.md` when changing a particular crate.

</details>

### Quick troubleshooting

| Symptom | What to check |
|---|---|
| `cargo` is not recognized | Install Rust with rustup, reopen the terminal, then run `rustc --version` and `cargo --version`. |
| A program parses but does not run | Syntax and semantic support are broader than the current VM subset; check `STATUS.md` and the IR/VM tests. |
| An empty collection cannot infer its type | Add an explicit collection type annotation before using the value. |
| A closure parameter needs a type | Lambda inference requires a supported expected function type; otherwise annotate the parameter. |
| A runtime program exceeds a budget | Review loops and collection growth; the VM intentionally enforces execution and resource limits. |
| A command works in the repository but not elsewhere | Run Cargo commands from the repository root and pass the correct relative source path. |

---
## License

Astra is distributed under the [MIT License](LICENSE).

---

<p align="center">
  <strong>Astra</strong> · Build clearly. Check rigorously. Execute deliberately.
  <br />
  <a href="#astra">Back to top ↑</a>
</p>
