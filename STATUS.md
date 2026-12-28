# Astra Project Status

**Current phase:** Phase 7 package manager implementation in progress; D038-D041 were approved and merged on 2026-12-28. Phase 6 is accepted and released as the v0.0.4 Windows x64 preview. Phase 4 LLVM scalar backend accepted on 2026-12-20 under D034; Phase 3 accepted on 2026-12-19
**Phase 0 approval:** Approved by the project owner on 2026-12-14
**Implementation status:** Phases 1-6 are accepted for their documented scopes. Phase 7 is active within approved D038-D040 boundaries; the package-management foundation is in development. Phase 4 is limited to the opt-in LLVM Int/Bool/Float scalar backend with VM/native parity proofs; native call-frame tracking, full-language native execution, and cross-platform LLVM validation remain future work. The native scalar subset includes statement-level conditionals, while and integer-range loops, nested loop control, and checked signed integer arithmetic. The Phase 3 implementation added: new `astra-ir`, `astra-vm`, and `astra-cli` crates provide typed lowering for a small subset, stack bytecode, a bounded interpreter, pure-expression `comptime` evaluation, and `astra check` / `astra run` / `astra test` / `astra repl` commands. Fresh isolated-target Windows validation of approved D015-D032 runtime work passed 563 workspace tests (4 diagnostics, 12 CLI unit, 3 CLI integration, 1 runtime-diagnostics integration, 34 IR, 312 semantic, 63 syntax, and 134 VM). Formatting, workspace compilation, strict VM/CLI Clippy, `git diff --check`, and all fifteen example CLI checks and runs passed at the D030 checkpoint; D032 final validation additionally passed formatting, workspace check, strict VM Clippy, and diff checks. D025 adds CLI exit behavior for unhandled fallible results: `astra run` prints `Err(message)` to stderr and exits 1, successful `Ok(value)` exits 0, and REPL `:call` displays errors without terminating. D022 adds a distinct optional runtime value, `Some(value)`/`none` construction, guarded `Some(binding)`/`none` matching, contextual construction inside lists/maps/tuples, and recursive host-boundary validation for optional payloads. D023 adds a distinct fallible runtime value, success wrapping, `fail` error construction/forwarding, `?` propagation, `catch` handlers with scoped `Error` bindings, and recursive host-boundary validation. D024 adds executable optional `?` propagation: present payloads continue, absence immediately returns from the optional function, and explicit returns are supported. Runtime panics remain separate from fallible errors; D030 adds source-mapped runtime locations and ordered call-stack frames, D031 adds structured message-and-cause chains for expected fallible errors, and D032 adds lexical LIFO defer execution across scope exits and panic-safe unwinding. The nested generic record example executes across a typed function boundary and returns 42. The IR/VM execute typed closures with by-value captures, nested/returned closures, local function-value calls, and typed function parameter/return support. Semantic analysis rejects reassignment of captured enclosing bindings (E2064). Lambda parameter types are inferred from expected function types at annotations, function arguments/returns, and conditional results; context-free lambdas still require explicit types. `inout` lambda parameters and effect-bearing function types remain unsupported. The executable subset includes value-producing `if` expressions, statement-form `if`, short-circuit `and` / `or`, runtime `assert`, mutable locals with integer compound assignments (`+=`, `-=`, `*=`, `//=`, `%=`) and Float compound assignments (`+=`, `-=`, `*=`, `/=`, `%=`); integer `/=` and Float `//=` are rejected to preserve operator result types; bounded `while` loops, integer-range and list-iterating `for` loops with nested-loop-aware `break` / `continue`, homogeneous and nested `List<T>` values, explicitly typed empty lists, typed `Map<K, V>` values with `Int`/`Bool`/`Str` keys and checked lookup, heterogeneous tuple values, literal indexing, and bounds-checked dynamic indexing for homogeneous tuples, bounds-checked collection indexing, and mutation through mutable list and map bindings. The CLI proof program using `comptime` executes and returns 42. Match expressions execute Bool/Int/Float/Str literal patterns, wildcard and binding patterns, guards, nested tuple patterns, and enum variants with payloads, including concrete generic enum instantiations. D015 and D016 are owner-approved: enum values retain nominal identity, variant tags, and ordered payload values; record values retain nominal identity and ordered field values. IR metadata preserves declared enum/record field names and concrete types; named constructors normalize values to declaration order. Record field access checks nominal identity, and host-boundary validation recursively checks record and enum payload types. Pattern lowering checks the variant tag before extracting payloads, and host-boundary validation checks variant, arity, and payload types. Forward-declared enum payload types are supported. Generic record runtime lowering is implemented with distinct concrete nominal identities, named-field inference (including nested collection and record-field expressions), recursive nested generic record instantiation, concrete generic argument metadata, and contextual typing when field evidence is absent. Generic enum runtime lowering is implemented for concrete instantiations with substituted payload types; constructors infer generic arguments from primitive, list, map, and tuple payload values, local values, and typed function results when evidence is complete and consistent; payload-free variants still require contextual types. D022 optional runtime values and match patterns, D023 fallible runtime execution, D024 optional propagation, and D025 CLI error exit behavior are implemented and locally validated; nested tuple patterns remain executable. Formatting, workspace checks, semantic and Phase 3 Clippy gates, whitespace checks, targeted secret scanning, and CLI proof commands pass. The VM enforces call-depth, local-slot, operand-stack, shared instruction, and cumulative collection-element budgets; `Vm::run_with_stats` reports per-run instruction, collection-element, and VM-owned live collection-handle counts (COW handles may share one backing allocation); `Vm::run_and_drop_with_stats` verifies tracked containers are released after dropping results, including on runtime-error paths. This is estimated allocation budgeting, not allocator-exact live-heap accounting; host-created untracked values remain outside VM run accounting; COW handles are counted logically, not as distinct backing allocations. Host-supplied nested values are validated iteratively with depth and node-count limits. Full heap/byte accounting, lambda inference beyond supported expected-type contexts, `inout` closure calls, effect-bearing function types, and complete language execution remain in progress; deterministic map iteration is now implemented under approved D017; Phase 3 was accepted by the owner on 2026-12-19; remaining executable-subset limits are retained below.
**Canonical repository:** ram1234598766-dotcom/Astra-Programming-Lang (public, existing repository retained)
**License:** MIT

## Phase 6 accepted - standard library and native FFI (2026-12-28)

- D037 and the narrow scalar C ABI bridge are owner-approved. PR #64 merged the interpreter FFI integration and LLVM scalar lowering; PR #65 merged the five embedded standard-library modules and both VM proof programs.
- Interpreter FFI passed Windows x64 and Linux x64 jobs. LLVM 23.1.8 Linux CI emitted a native object, linked it with the C fixture, and compared the native result with the VM. macOS is not validated and is not claimed as supported.
- The embedded VM standard-library slice is `std.prelude`, `std.text`, `std.csv`, `std.json`, and `std.math`. `prelude.print` / `println` require `io.write`; JSON APIs return deterministic canonical JSON text, not structured runtime values. Full API contracts are in [docs/PHASE6-STDLIB.md](docs/PHASE6-STDLIB.md).
- The deterministic grid-game and CSV/JSON data-processing programs both pass `astra run` and `astra test` locally and in GitHub Actions. VM-only `AstraBuiltin.*` calls are rejected explicitly by the scalar LLVM backend.
- Final PR validation [52292157640](https://github.com/ram1234598766-dotcom/Astra-Programming-Lang/actions/runs/52292157640) and post-merge `main` validation [52292495815](https://github.com/ram1234598766-dotcom/Astra-Programming-Lang/actions/runs/52292495815) passed all four jobs: `validate`, `llvm-native`, and Native FFI on Ubuntu/Windows.
- Local validation passed formatting, workspace check, all **638** workspace tests, strict Clippy for `astra-cli`, `astra-ir`, `astra-vm`, and `astra-sema`, whitespace validation, and targeted credential scan. The hosted LLVM job passed strict Clippy with the LLVM/native features enabled.
- Acceptance evidence and scope boundaries are recorded in [docs/PHASE6-ACCEPTANCE.md](docs/PHASE6-ACCEPTANCE.md). The v0.0.4 preview is published; its default CLI package does not bundle LLVM or the optional interpreter FFI bridge. Release workflow [52293708873](https://github.com/ram1234598766-dotcom/Astra-Programming-Lang/actions/runs/52293708873) passed, and the downloaded ZIP SHA256 was independently verified as `a7d86fe9b2d58ab8504ef13f0245517be001e44ae85b0bdda914689ba5523d63`.
## Phase 7 approved - package manager implementation in progress

- Phase 6 is accepted and released as v0.0.4. The owner approved D038, D039, and D040 on 2026-12-28; PR #68 merged at `4bf7a7d49a8af1ab78a699f0cd2e0b515cd06903` after all four CI jobs passed.
- `docs/PHASE7-PLAN.md` records the approved architecture for package identity/SemVer resolution, Git sources/lockfile/content-addressed cache, and installation security/capability consent.
- The package foundation includes strict TOML manifest/lock parsing, package-major uniqueness, deterministic lock serialization, a Git-backed transitive SemVer resolver with intersected constraints, deterministic aliases, dependency-path conflict diagnostics, and cycle rejection. Git tag discovery/exact fetch, object-level tree reading, canonical SHA-256 hashing, safe path/size validation, verified content-addressed archives, and locked/offline install are implemented. CLI commands `astra package validate`, `resolve`, `add`, `remove`, `update`, `tree`, `audit`, and `install --locked [--offline]` are available. `add`/`remove` use TOML-preserving edits, atomically update the manifest, refresh the dependency lock, and roll back the manifest if resolution fails; `update` refreshes the complete graph. Existing capability approvals are preserved only for an identical locked artifact and only for capabilities still declared by that artifact; changed commits/versions and newly required capabilities need fresh consent. The package CLI integration suite has eight passing tests and the CLI unit suite has nine passing tests. The latest full Windows workspace gate passed 679 tests (0 failed), including locked package record/enum import coverage. Formatting and diff checks passed. Strict Clippy passed for `astra-cli`, `astra-ir`, `astra-pkg`, `astra-vm`, and `astra-llvm`; a workspace-wide strict-Clippy experiment still reports existing unrelated findings in `astra-syntax` and `astra-ffi`. D041 was approved on 2026-12-28. The compiler bridge now imports one or more public functions, private helper functions, and record/enum declarations from a direct, verified, locked package root module. Direct helper calls and alias-qualified public function calls are rewritten to canonical-linked local names; shadowed local variables are respected. Alias-qualified type annotations and constructors link through canonical nominal IDs; nested enum payloads and package function signatures preserve canonical types. Function values/higher-order helper references remain unsupported. Tests cover direct record construction, enum construction/matching, multiple public functions, private helper calls, canonical metadata, and tamper rejection. Imported functions carry a stable canonical IR identity `(package name, major, module path, declaration name)` invariant under source alias renaming; the VM now stores those functions under canonical IDs and resolves local source aliases through an explicit map. Canonical function dispatch and runtime nominal type identity are implemented. Canonical IDs cover bytecode record/enum metadata, constructors, nested payload types, function signatures, and runtime boundary validation. Direct package-root record/enum imports, multiple public functions, and direct-call private helpers are now implemented. Function values/higher-order helper references, traits/impls, constants, nested modules, transitive imports, re-exports, selective per-alias updates, CLI package-name overrides, broader security/cross-platform acceptance, and Phase 7 release acceptance remain outstanding.
## Active approved work

- [x] D033: implement the approved deterministic `Set<Int>`, `Set<Bool>`, and `Set<Str>` runtime contract. VM storage, construction/mutation/membership/snapshot opcodes, deterministic ordering, primitive backend regression tests, semantic `Set<T>` typing, primitive element restrictions, and source-level `for` iteration lowering are in place. Source-level `Set.from(list)`, `insert`, `contains`, and `remove` lower to VM operations; sorted `for` iteration and order-independent equality are covered end to end. Collection-element and allocation-byte budget tests cover deduplicating construction, idempotent insertion, iteration snapshots, and cleanup after budget exhaustion. Source regressions cover absent-member removal and duplicate insertion. Method receivers are deliberately limited to named local set bindings; `contains` is verified on immutable bindings, while `insert`/`remove` require mutable bindings. Empty-set construction is verified by first giving an empty list an explicit `List<T>` annotation, then passing it to `Set.from`. Generic `Set<T>` typing is supported, but generic-function execution remains outside the current Phase 3 IR subset. Final API and resource-accounting review is complete, including allocation-byte limits for insertion. Final workspace validation passed all 585 tests; workspace check, strict VM Clippy, formatting, and diff checks passed.

## Phase 5 accepted and released - 2026-12-28

- D002, D035, and D036 are approved. Task-local COW is merged; the Shared/Weak graph and quiescent collection contract is approved.
- The host runtime provides a separate SharedValue payload mirror, Shared/Weak runtime values, SharedArena, SharedHandle, and WeakHandle. Strong edges are Arc<SharedNode>; weak edges are non-owning Weak<SharedNode> references. Node IDs use monotonic slots and generation 1; slots are not reused in Phase 5.
- Graph edge accounting is explicit and preflighted with checked arithmetic. Snapshot reads, payload replacement, and version-checked updates are supported. Update callbacks execute outside graph locks and commit only when the observed version remains unchanged.
- collect_cycles requires a quiescent safe point. It prunes dead acyclic nodes, rebuilds incoming edge counts, checks external roots, applies a bounded all-or-defer work budget, detaches unreachable cycles, and drops payloads outside the graph lock. Concurrent collection is not claimed; Phase 8 must add a scheduler-wide barrier.
- Source-language support now includes Shared(value), Shared.get(), Shared.set(), Shared.update(callback), Shared.downgrade(), and Weak.upgrade(). The update callback uses typed closures, supports captured values, and rejects version conflicts. CLI integration tests cover construction, snapshot reads, replacement, successful weak upgrade, callback capture, and update-conflict rejection.
- The language does not yet expose explicit strong-handle release, so stale weak-upgrade behavior remains covered by host-runtime tests. Shared graph collection remains quiescent-only.
- Twenty focused Shared/Weak host-runtime tests cover ownership, weak-edge non-ownership, nested edge accounting, self/two-node/branching cycles, roots, collection budgets, update conflicts and panic unwinding, arena-drop cleanup, and Send + Sync guarantees. Three repeated debug and three repeated release Shared/Weak stress passes each passed all 20 tests. A five-sample release benchmark measures ring-cycle collection at 16, 256, 1,024, and 4,096 nodes. A pre/post-COW VM workload matrix also measures scalar/closure execution, List clone/read/mutate, Map lookup/insert/iteration, Set membership/iteration, Tuple access, and nested collection mutation; raw samples and medians are in docs/PHASE5-BASELINE.md.
- Full workspace validation passed 615 tests. Formatting, workspace check, strict VM/semantic/CLI Clippy, whitespace checks, and targeted credential scanning passed. The acceptance matrix is in docs/PHASE5-ACCEPTANCE.md. All 20 focused Shared/Weak tests also pass under Miri on nightly 1.103.0 for x86_64-pc-windows-msvc. All approved-scope Phase 5 gates are now green; the documented Phase 8 concurrency boundary remains.
## Phase 3 acceptance audit - 2026-12-19

The Phase 3 architecture gate in `ARCHITECTURE.md` requires executable core proof programs, `comptime`, and VM allocation checks. The following evidence was freshly reproduced on the Windows development device from the current `main` checkout:

| Check | Result |
|---|---|
| `cargo fmt --all -- --check` | Passed |
| `cargo check --workspace -j 1` | Passed |
| `cargo test --workspace -j 1` | Passed: **585 tests, 0 failed** |
| Semantic-analysis strict Clippy | Passed: `cargo clippy -p astra-sema --all-targets --no-deps -j 1 -- -D warnings` |
| VM/CLI strict Clippy | Passed: `cargo clippy -p astra-vm -p astra-cli --all-targets --no-deps -j 1 -- -D warnings` |
| Example smoke tests | All 15 `.astra` examples passed both `astra check` and `astra run` |
| Secret-pattern scan | Passed across 74 tracked files; no matches |
| `git diff --check` | Passed |

Workspace test breakdown: 4 diagnostics, 16 CLI (unit and integration), 35 IR, 319 semantic, 63 syntax, and 148 VM tests. The proof program executes `comptime` and returns `42`; runtime allocation-byte and collection budgets have dedicated VM regressions. The string interpolation example also prints `Hello Astra! Version 3; ready=true; braces={ok}`.

**Phase 3 acceptance:** the project owner accepted Phase 3 on 2026-12-19 and authorized Phase 4. The executable subset remains intentionally smaller than the full language. Outstanding Phase 3 limitations include executable `inout` closure calls, effect-bearing function values, trait-object dispatch in the VM, foreign-call execution, richer `comptime` statements/calls, full project/module loading in the executable path, and allocator-exact/full heap accounting. Phase 4 is active and requires VM/native differential tests before acceptance.

The latest hosted GitHub Actions workspace validation succeeded on code commit `43938bd` (run `49859932842`). Phase 4 LLVM-enabled validation has now passed locally in the isolated LLVM 23.1.8 environment; the expanded CI workflow is configured to repeat backend tests, linting, and VM/native result comparison.
## Phase 4 implementation checkpoint - 2026-12-19

D005 was approved by the project owner on 2026-12-19: LLVM 23.1.8 with Inkwell 0.11.0 and the `llvm23-1` feature. The exact Inkwell crate version is pinned in `crates/astra-llvm/Cargo.toml`; Cargo.lock pins its transitive Rust dependencies.

- Added `crates/astra-llvm` as an optional workspace crate. Its default feature set does not link LLVM; the `llvm` feature enables the pinned Inkwell dependency.
- The shared CLI preparation pipeline now retains the typed `astra_ir::Program`, so native lowering consumes the same checked IR as the VM.
- Added the `astra-cli/native` feature and an opt-in `astra build <file.astra> [output.ll|output.o]` command. The backend lowers `Int` and `Bool` functions, local slots, direct calls, integer arithmetic/comparisons, boolean operations with short-circuit `and`/`or`, straight-line `let`/assignment/assert/return statements, and value-producing `if` expressions with scalar branches (LLVM phi nodes). It can emit verified LLVM IR text or host-native object files.
- The LLVM-enabled feature was validated in an isolated Ubuntu 24.04 environment with the exact LLVM 23.1.8 toolchain: `cargo check -p astra-llvm --features llvm`, two backend unit tests, strict LLVM-crate Clippy, and `cargo check -p astra-cli --features astra-cli/native` all passed. The backend tests verify arithmetic/conditional IR, phi-node generation, native object emission, and explicit rejection of unsupported types. The full LLVM-enabled workspace suite passed 587 tests.
- Added `examples/phase4-native-proof.astra`, `examples/phase4-native-false-proof.astra`, and `examples/phase4-native-short-circuit-proof.astra` to exercise both conditional branches and lazy boolean evaluation. The opt-in CLI emits verified LLVM IR or a host-native object file (`.o`/`.obj`). Clang 23.1.8 links the object into a native executable, which returns exit code 42. CI runs both branch cases and a short-circuit side-effect case in the VM and compares each result with its native executable.
- The CLI does not yet link final executables itself. Runtime/ABI integration, broad language coverage, and comprehensive VM/native differential tests remain in progress. Unsupported IR is rejected explicitly.
- Default-feature Windows validation passed `cargo check --workspace -j 1` and `cargo test --workspace -j 1` (585 tests, 0 failed). A fresh full workspace run in the isolated LLVM 23.1.8 container passed 587 tests (including the two new backend tests). `cargo fmt --all -- --check`, strict Clippy for `astra-llvm`, `astra-cli`, `astra-sema`, and `astra-vm`, and `git diff --check` passed.
- The full isolated workspace gate also passed `cargo fmt --all -- --check`, `cargo check --workspace`, and strict Clippy for `astra-llvm`, `astra-cli`, `astra-sema`, and `astra-vm`; the scalar VM run printed `42`, matching the native executable exit code. The default interpreter remains LLVM-independent. The connected Windows machine has Clang/LLVM 22.1.8, not the approved 23.1.8 toolchain, and no `llvm-config`; therefore the LLVM-enabled feature could not yet be compiled or executed on this machine. Do not treat the default-feature tests as LLVM backend validation.

### Phase 4 Float remainder VM/native parity - 2026-12-20

- PR #7 added Float binary remainder to the VM using IEEE-754 remainder semantics, matching the LLVM backend's `frem` operation. VM regressions cover positive and negative dividends and a zero divisor producing NaN.
- Added `examples/phase4-native-float-remainder-proof.astra`. It checks positive and negative Float remainder and NaN inequality, returning 42 on success.
- Extended the LLVM 23 CI job to run the proof in the VM, emit a native object, link it with Clang 23.1.8, and compare the native process exit status with the VM result.
- PR #9 merged Float compound assignment lowering for `%=` while continuing to reject Float `//=`. The VM and LLVM 23 native proof execute `var compound = 17.5; compound %= 5.0` and verify the result is 2.5. PR #9 passed workspace validation and LLVM 23 native validation on its final head (CI run `50630980354`) and was merged to `main` as `bebc572228d4c0a381ae6ddb3277c3b68ad83239`. Phase 4 remains in progress; no Phase 4 acceptance or release is claimed.

## Phase 4 loop lowering and checked integer arithmetic — 2026-12-20

Phase 4 remains in progress. The following LLVM backend changes are merged to `main` and have passed the hosted workspace and LLVM 23 validation gates:

- **PR #16 — `while`, nested `break`, and `continue`:** LLVM lowering creates condition, body, and exit blocks; loop targets are stacked so nested loop control resolves to the innermost loop. Local slots are discovered recursively through loop and conditional bodies. Merge commit `c065492b5281658839a5214270e2880e5db4cfcd`; post-merge CI run `50635906458` passed.
- **PR #17 — integer range loops:** LLVM lowering supports exclusive and inclusive integer ranges, evaluates the start and end expressions once, and routes `continue` through the increment block. Inclusive ranges check the final bound before incrementing, avoiding overflow after the final `i64::MAX` iteration. Source proof: `examples/phase4-native-integer-range-proof.astra`. Merge commit `f89f170c4b3fd0683b3dd2049a242c51556c608f`; post-merge CI run `50636858590` passed.
- **PR #18 — range-loop IR regressions:** added nested `if`/loop-control coverage and assertions for exclusive/inclusive signed comparisons and generated loop blocks. Merge commit `5f5f92976b241b9fecc93085f72a9f9f66f1379f`; post-merge CI run `50637657439` passed.
- **PR #19 — checked signed arithmetic:** addition, subtraction, multiplication, and unary negation widen to `i128`, compare results against the signed `i64` bounds, and trap before truncation on overflow. Merge commit `3cd62a011ea4cf4cbce0320b567a65c8d6c289ad`; post-merge CI run `50639171314` passed. The follow-up below corrects the signed lower-bound constant.
- **PR #20 — source-level while-loop parity:** added a proof combining `while`, nested `continue`, and `break`; LLVM 23 CI executes it in both the VM and a Clang-linked native binary and compares results. Merge commit `c46d66d8796c399579e95edc163ef3078f4433ca`; post-merge CI run `50639419242` passed.
- **PR #22 — signed minimum bound correction:** corrected the widened lower bound to represent `i64::MIN` in `i128`, added an IR regression for the emitted comparison operand, and added `examples/phase4-native-negative-integer-proof.astra` to verify valid negative arithmetic in both VM and native execution. Merge commit `4f7e60d6b50ce048dd0b3180cb37e1a3f0f18bac`; post-merge CI run `50640054083` passed both workspace validation and LLVM-native validation.

Native checked-arithmetic failures still trap through `llvm.trap`; failed assertions now use a source-located native diagnostic matching the VM's message, source location, and exit status. Native call-frame reporting and arithmetic diagnostic parity remain open. The backend remains limited to its documented scalar IR subset. No Phase 4 acceptance or release is claimed.

## Phase 4 inclusive-range and signed-boundary parity — 2026-12-20

- **PR #24 — inclusive integer ranges:** added `examples/phase4-native-inclusive-range-proof.astra`, which compares an inclusive range with a known sum and iterates the final two signed 64-bit values through `i64::MAX`. The proof verifies the VM and LLVM-native backend both terminate without increment overflow and return the same result.
- **PR #24 — signed integer boundaries:** added `examples/phase4-native-integer-boundary-proof.astra`. It constructs `i64::MIN`, uses `i64::MAX`, and exercises valid add, subtract, multiply, and negation through scalar function calls in both execution modes.
- Extended the LLVM 23 workflow to execute both examples in the VM and Clang-linked native binaries and compare exit results. PR validation run `50640714290` passed workspace validation and LLVM-native validation; merge commit `b7ff664152ee405ff33466dd1d855e472bb90951`. Post-merge run `50640853117` passed both workspace validation and LLVM-native validation.

Phase 4 remains in progress. The native backend is still a limited scalar subset; checked-arithmetic failures trap instead of returning the VM's structured runtime diagnostic. Failed assertions have source-located VM/native diagnostic parity. Native call-frame reporting remains unsupported. No Phase 4 acceptance or release is claimed.

## Phase 4 nested-loop and overflow-trap runtime proofs — 2026-12-20

- **PR #27 — nested loop control flow:** added `examples/phase4-native-nested-loop-control-proof.astra`. It combines an inclusive outer range loop with an inner `while`, routes `continue` and `break` to the inner loop, then validates the outer loop result with `assert` and an early-returning scalar helper. Merge commit `515e4829c49ca5f2f3fff8a4dc5477af028f2c41`; pull-request run `50641436087` and post-merge run `50641543988` both passed.
- **PR #28 — runtime overflow rejection:** added four source proofs for signed addition overflow, unary negation overflow, `i64::MIN // -1`, and `i64::MIN % -1`. CI verifies the VM returns a non-zero error result and the Clang-linked native program terminates non-zero through `llvm.trap`. Merge commit `5f99a8284cb2dced3e17f492e68e12a9f6493778`; pull-request run `50641661875` passed both jobs. Post-merge run `50641801143` passed both workspace validation and LLVM-native validation.
- **Known semantic difference:** VM overflow returns a structured runtime diagnostic; native overflow terminates via `llvm.trap`. Runtime tests confirm both reject invalid arithmetic but do not claim identical diagnostics or exit codes.

Phase 4 remains in progress. No phase acceptance or release is claimed.

## Phase 4 complete checked-integer failure-path coverage — 2026-12-20

- **PR #30 — subtraction and multiplication overflow:** added `examples/phase4-native-sub-overflow-trap.astra` and `examples/phase4-native-mul-overflow-trap.astra`.
- **PR #30 — zero-divisor rejection:** added `examples/phase4-native-div-zero-trap.astra` and `examples/phase4-native-rem-zero-trap.astra`.
- Extended the LLVM 23 CI helper so each failure case runs through the VM (which must return a non-zero error result) and through a Clang-linked native binary (which must terminate non-zero through `llvm.trap`). Together with PR #28, runtime coverage now includes signed add/subtract/multiply/negation overflow, `i64::MIN // -1`, `i64::MIN % -1`, and division/remainder by zero.
- PR #30 merged as `52a3d033c8c845c5a5467328f28f20f20fe30d07`; pull-request run `50642098350` passed workspace and LLVM-native validation. Post-merge run `50642243805` passed both workspace validation and LLVM-native validation.

The remaining VM/native diagnostic difference is checked arithmetic: VM failures are structured, while native invalid arithmetic still terminates through `llvm.trap`. Failed assertions now match the VM's error message, source location, and exit status. Phase 4 remains in progress; no phase acceptance or release is claimed.

## Phase 4 native assertion failure safety — 2026-12-20

- **PR #31 — complete checked-integer trap examples:** README gallery now lists subtraction overflow, multiplication overflow, division by zero, and remainder by zero proofs in addition to the earlier cases. PR validation run `50642509371` and post-merge `main` run `50642627955` both passed workspace and LLVM-native validation.
- **PR #32 — assertion failure safety:** replaces a bare LLVM `unreachable` on failed `assert` with an explicit `llvm.trap` call, adds an IR regression, and compares VM/native rejection of `assert false`. Merge commit `be54d47ea5d6645b3d2c60d13b2fcadc4e83a137`; pull-request run `50642731726` passed both jobs. Post-merge run `50642901410` passed both workspace and LLVM-native validation jobs.
- **Architecture clarification:** D005 approved Inkwell 0.11.0 with LLVM 23.1.8. At this historical checkpoint, failed assertions and checked arithmetic terminated through `llvm.trap`; PR #47 subsequently replaced the assertion trap with a source-located C-runtime diagnostic. Checked arithmetic still uses `llvm.trap` pending the next diagnostic-parity slice.

Phase 4 remains in progress. No phase acceptance or release is claimed.

## Phase 4 source-located assertion diagnostics — 2026-12-20

- **PR #47 — source-aware assertion failure reporting:** added `emit_ir_with_source` and `emit_object_with_source`, and wired the native CLI build to pass the original source name and text. A failed native assertion writes the same runtime error message and primary file/line/column as the VM to stderr, then exits with status 1; it does not rely on a process trap or core dump.
- Added LLVM IR coverage and a CI differential proof that compares VM/native assertion stderr category/message, source location, and exact exit status. The LLVM 23.1.8 validation also runs backend tests, native linking, strict LLVM/CLI/VM Clippy, workspace tests, and existing VM/native proof programs.
- PR #47 merged to `main` as `23abeebd5c47d0462ef58717ea7d5d248c50a5bf`; both PR validation jobs passed in run `50650413131`, and post-merge `main` run `50650589649` passed both workspace and LLVM-native jobs.
- **Remaining scope:** native checked-arithmetic failures (overflow and division/remainder by zero) still use `llvm.trap`; native call-frame tracking is not implemented. These remain open under [issue #43](https://github.com/ram1234598766-dotcom/Astra-Programming-Lang/issues/43).

Phase 4 remains in progress. No phase acceptance or release is claimed.
## Phase 4 empty and singleton range parity — 2026-12-20

- **PR #34 — range boundary semantics:** added `examples/phase4-native-empty-range-proof.astra` to cover descending exclusive and inclusive ranges, equal-bound exclusive ranges, and equal-bound inclusive ranges. CI compares VM and native execution. Merge commit `d63567a2e66d72bfca254dbd892b92aa902b7d5d`; PR run `50643025269` passed both jobs. Post-merge run `50643167633` passed both workspace and LLVM-native validation jobs.

## Phase 4 true-division semantic parity — 2026-12-20

- **PR #35 — Int true division:** corrected LLVM lowering for `Int / Int` to sign-convert both operands to Float and emit `fdiv`, matching the VM's Float result. `//` and `%` remain checked signed integer operations.
- **Zero-divisor checks:** native Int and Float true division now reject positive and negative zero through the native trap path, matching VM rejection. `i64::MIN / -1` remains valid true division and is covered by the source proof.
- Added source-level VM/native proofs for fractional positive/negative quotients, signed minimum divided by -1, and Int/Float division by zero including negative zero.
- PR #35 merged as `d9d4f21cab689e8cbefd264e292c5126b8a089bb`; PR run `50643918414` passed both workspace and LLVM-native validation. Post-merge `main` run `50644132789` passed both workspace and LLVM-native validation jobs.

Phase 4 remains in progress. No phase acceptance or release is claimed.

## Phase 4 true-division function-call parity — 2026-12-20

- **PR #37 — Float-returning calls:** added `examples/phase4-native-true-division-call-proof.astra`. A helper accepts signed Int parameters, performs Int `/`, and returns Float; VM/native parity covers positive and negative fractional results and `i64::MIN / -1`.
- PR #37 merged as `dc748ab9cee3a061387bc51ae39fc2a14829d7e9`; pull-request run `50644518768` passed both workspace and LLVM-native validation. Post-merge `main` run `50644653884` passed both workspace and LLVM-native validation jobs.

## Phase 4 integer range bound evaluation regression — 2026-12-20

- **PR #39 — range expression evaluation:** added an LLVM IR test with direct calls as the range start and end expressions. The regression asserts each bound is evaluated exactly once and that start evaluation precedes end evaluation. PR run `50644950647` passed workspace and LLVM-native validation; merge commit `ed220995fd53da62a92771e8ee2fda576b54255f`; post-merge `main` run `50645094937` passed both workspace and LLVM-native validation jobs.

## Phase 4 readiness report — 2026-12-20

- Added `docs/PHASE4-READINESS-REPORT.md` with supported native features, verified CI run `50645892179`, reproduction commands, and the remaining error-diagnostic parity blocker. Phase 4 remains in progress and awaits owner review; no tag or release has been created.

- [x] Readiness report PR #42 merged as `14b8cbcc9466c6379d78312d5b56f38b2877b91b`; post-merge `main` run `50646315327` passed workspace validation and LLVM 23.1.8 native validation.
- [ ] Phase 4 diagnostic parity remains open under [issue #43](https://github.com/ram1234598766-dotcom/Astra-Programming-Lang/issues/43); no Phase 4 acceptance or release tag is authorized by current evidence.

- [x] Latest merged `main` commit `1874d9189b44e0423bfa93eac5fec4df1a46c21d` passed both workspace and LLVM 23.1.8 native validation in run `50646696760`.
- [ ] Phase 4 diagnostic parity remains open under [issue #43](https://github.com/ram1234598766-dotcom/Astra-Programming-Lang/issues/43); no Phase 4 acceptance or release tag has been created.

- [x] Fresh Windows clone validation: formatting, workspace check, all 586 workspace tests, strict semantic and VM/CLI Clippy, targeted credential scan, whitespace check, and four Phase 4 VM proof programs all passed. Rust/Cargo 1.99.1; local LLVM 23.1.8 is unavailable, so native proof remains covered by hosted CI.
- [x] Latest merged `main` commit `16c94ee3888b8265a7138df96f6412b0426be18a` passed both workspace and LLVM 23.1.8 native validation in run `50647050902`.

## Current verified result
- [x] Latest hosted main validation run `50645508182` passed workspace formatting/check/tests/strict Clippy/whitespace/credential scan and LLVM 23 native backend tests plus the full VM/native proof suite.

- [x] Root Cargo workspace with astra-diagnostics, astra-syntax, astra-sema, astra-ir, astra-vm, astra-cli, and optional astra-llvm.
- [x] UTF-8-safe lexer with byte spans and trivia retention.
- [x] Structured diagnostics with Unicode-aware source-column rendering.
- [x] Typed AST and recursive-descent / Pratt parser.
- [x] Function, constant, test, record, enum, trait, implementation, import, and extern declarations.
- [x] Expressions and statements including typed/inout parenthesized lambdas, match patterns/guards, loops, parallel task tuples, parallel-for, named scopes, unsafe blocks, and comptime blocks.
- [x] Token-aware canonical formatter.
- [x] Formatter idempotence and literal/comment-preservation tests.
- [x] 50-program malformed-input diagnostic corpus spanning 10 invalid forms, with valid UTF-8 span checks.
- [x] Deterministic 500-case UTF-8 parser fuzz corpus completes without a crash.
- [x] Focused parser tests for module declarations and parenthesized lambdas.
- [x] README, CHANGELOG, and STATUS updated to reflect verified implementation.

## Local Windows validation — 2026-12-15

Validation was run on the connected Windows development device in the repository clone.

| Command | Result |
|---|---|
| `cargo fmt --all -- --check` | Passed |
| `cargo check --workspace` | Passed |
| `cargo test --workspace` | Passed: 369 tests, 0 failed |
| Diagnostics tests | 4 passed |
| Semantic-analysis tests | 307 passed |
| Syntax tests | 58 passed |
| `cargo clippy --no-deps -p astra-sema --all-targets -- -D warnings` | Passed |
| `git diff --check` | Passed |
| Targeted secret scan | Passed; no matching secret patterns found |

Workspace-wide Clippy is not a Phase 2 gate because pre-existing Phase 1 syntax-crate style/test lints remain. The semantic crate's Clippy gate is clean.

## Scope and limitations

Phase 2 provides semantic analysis, not executable compilation. The following remain unimplemented:
- Python module signature resolution and the optional native Python bridge.
- A fully specified branch-sensitive optional/fallible control-flow and runtime error model.
- Typed IR and lowering; bytecode compiler, interpreter, and compile-time evaluator.
- LLVM/native/WebAssembly backend and ABI validation/execution for foreign calls.
- Runtime, task scheduler, memory model, channels, and real concurrency.
- CLI, package manager, standard library, LSP, and release packaging.

`parallel`, `parallel for`, `scope`, and `comptime` are syntax representations only. `unsafe` currently enforces the external-call boundary semantically but does not implement unsafe runtime operations. The deterministic 500-case parser corpus and 500-case semantic corpus are lightweight in-test stress corpora, not long-running coverage-guided fuzzing campaigns.

## Phase 0

- [x] Draft and approve SPEC.md and ARCHITECTURE.md.
- [x] Record design decisions.
- [x] Back up SPEC.md, ARCHITECTURE.md, DECISIONS.md, and STATUS.md to GitHub.
- [x] Keep the existing public repository and MIT license.

## Phase 1 gate

- [x] Lexer, diagnostics, typed syntax AST, parser, and initial module declarations.
- [x] Parenthesized lambda grammar.
- [x] Canonical formatter with idempotence test.
- [x] At least 50 malformed inputs produce diagnostics with valid source spans.
- [x] Deterministic UTF-8 fuzz corpus completes without parser crashes.
- [x] Local format, workspace check, and full workspace test commands pass.
- [x] Complete owner review of this Phase 1 report (approved 2026-12-14).
- [x] Begin Phase 2 type/effect analysis after owner approval.

**Phase 1 was accepted by the project owner on 2026-12-14. Phase 2 implementation is complete locally for the supported static-semantic subset; final owner review and hosted validation remain.**

## GitHub publishing and CI

- [x] Existing public repository retained: ram1234598766-dotcom/Astra-Programming-Lang.
- [x] MIT license retained.
- [x] Phase 1 source workspace committed and pushed from the local clone.
- [x] Commit and push the locally verified source and documentation updates to main (commits 73a9361 and 92d9f48).
- [x] Replace the unsafe legacy source-promotion workflow with read-only workspace validation; hosted run 49594666724 passed all nine steps on commit 968f58b.
- [ ] Publish release archives and test installers on Linux, Windows, macOS Apple Silicon, and macOS Intel.

The local Windows results above are real command output from the connected device. Hosted workflow run 49594666724 verified the previous Phase 2 baseline; the current completion changes require a fresh hosted run after publication.

## Release contract

Planned assets: astra-linux-x86_64.tar.gz, astra-windows-x86_64.zip, astra-macos-aarch64.tar.gz, and astra-macos-x86_64.tar.gz, plus SHA256SUMS. Installers must fail clearly until a compatible release exists. No release or downloadable compiler binary is published yet.

## Phase 2 — type and effect analysis (implementation complete locally; review pending)

**Owner approval:** Phase 1 report accepted and Phase 2 authorized on 2026-12-14.

### Initial implementation slice

- [x] Parse parameterized trait bounds, resolve arguments across the full generic-parameter list, substitute renamed generic parameters, and require exact trait-instantiation proofs through nested calls and implementation methods.

- [x] Add the `astra-sema` workspace crate and wire it to the syntax and diagnostics crates.
- [x] Add semantic type representations for primitive types, collections, tuples, function types, optional/fallible wrappers, and dynamic trait references.
- [x] Index module-level function and type declarations before checking function bodies.
- [x] Check basic expression and binding types, function arguments, return expressions, boolean conditions, indexing, loop iterables, and basic structural generic function type inference.
- [x] Check lexical duplicate bindings, unknown names, duplicate function/type declarations, and basic type-name resolution.
- [x] Enforce capabilities for direct calls and function values; infer lambda effects from direct calls and invoked function values and preserve declared effects in higher-order callback parameter types.
- [x] Add 78 focused semantic-analysis tests.
- [x] Index enum payload declarations and validate positional/named enum constructor and pattern payload arity, field names, and value types.
- [x] Index trait method signatures and validate trait implementations for unknown traits, missing/duplicate methods, and incompatible signatures.
- [x] Type-check trait implementation method bodies.
- [x] Create lexical scopes for match arms and make binding-pattern names available inside the matching arm; add initial tuple/literal pattern type checks.
- [x] Resolve record field types and validate member access, including diagnostics for unknown fields and member access on non-record types.
- [x] Validate named record construction for required fields, unknown fields, duplicate fields, and field value types.
- [x] Final local Windows validation after contextual callback typing: `cargo fmt --all -- --check`, `cargo check --workspace`, `cargo test --workspace`, `git diff --check`, targeted secret scan, and semantic-crate Clippy with warnings denied all passed. 200 tests passed (4 diagnostics, 145 semantic, 51 syntax). Workspace-wide Clippy still has existing Phase 1 syntax-crate lint debt.

### Phase 2 acceptance checklist

- [x] Implement generic function and function-value inference, including expected-type propagation into collection/tuple literals, conditional and match expressions, callback lambdas, generic record/enum constructors, and nested generic calls; validate parameterized trait-bound proofs through direct, nested, callback, and implementation-method calls. Additional inference combinations outside the supported Phase 2 subset remain documented.
- [x] Validate enum constructor/pattern payload arity and types, including named/positional payloads and generic constructor inference when payload values provide type evidence.
- [x] Validate record field declarations, member access, and named record construction.
- [x] Propagate expected types through nested generic constructions and contextual expressions, including empty list/map/tuple values, generic record/enum constructors without payload evidence, nested payload collections, branch/match results, returns, and callback lambdas; retain negative tests for conflicting and incompatible inferred types.
- [x] Validate trait-object safety for `dyn Trait`: reject generic traits, `Self` return types, and non-receiver `Self` parameters (E2120), while allowing a direct `self: Self` receiver; reject non-trait types as trait objects.
- [x] Validate basic trait implementation method presence, uniqueness, signatures, method body types, duplicate trait declarations, duplicate trait implementations, and undeclared implementation methods.
- [x] Resolve inherent and trait implementation methods on named concrete types, infer generic implementation/method arguments, check implementation bounds at call sites, and propagate private method effects.
- [x] Implement basic enum-variant and boolean exhaustiveness; guarded arms and refutable payload patterns do not count as full variant coverage.
- [x] Extend exhaustiveness to nested enum patterns, optional values, tuples, and recursive pattern-matrix analysis for the supported finite constructors; advanced type-directed pattern validation remains incomplete.
- [x] Implement basic capability propagation through function values, lambdas, explicitly annotated higher-order callback parameters, and returned closures; contextual callback signatures now type unannotated lambda parameters and validate lambda results/effects.
- [x] Complete cross-module effect inference for public imported APIs and external symbols. Declared imported effects flow through private callers; recursive nested function-effect compatibility and contravariant callback-parameter checks are covered by positive and negative tests.
- [x] Validate basic fallible and optional propagation contexts and inner return types; prevent lambdas from inheriting an enclosing function return context. `fail` statements require a fallible function and terminate their path; non-optional return-flow checks cover nested conditionals, loop fallthrough, and terminating match expressions with an unguarded fallback.
- [x] Implement the supported optional/fallible semantic subset: `?` wrapper and payload compatibility, `catch` only on fallible values, scoped `Error` binding, handler result compatibility, `fail` restrictions, and terminating `return`/`fail` paths. A fully branch-sensitive flow lattice, runtime error representation, and lambda-specific error model remain deferred and are explicitly outside the Phase 2 acceptance boundary.
- [x] Add positive and negative regression tests for the Phase 2 semantic contract, including malformed programs, generic inference, trait conformance, effect variance, module visibility/imports, propagation, and control-flow termination. Unsupported runtime/backend and Python-bridge behavior is not claimed as implemented.
- [x] Add a deterministic 500-program semantic-analysis stress corpus covering generic records/enums, traits, generic callbacks, and capability-bearing functions; all cases complete without panicking.
- [x] Verify formatter/parser behaviour and the complete current workspace; final Windows run passed formatting, workspace check, all 369 tests, semantic-crate Clippy with warnings denied, targeted secret scan, and diff checks.
- [x] Update README, CHANGELOG, STATUS, and specification implementation boundaries to match verified Phase 2 behavior. Publish only after owner review and final hosted CI validation.

### Phase 2 implementation boundary

The implemented semantic contract covers the syntax and static checks currently represented by `astra-syntax`: primitive/collection/tuple/function/optional/fallible/nominal types; local and module-level name/type checking; generic inference and trait-bound proof propagation for covered forms; record/enum constructors and payloads; trait conformance, object safety, static/inherent/trait/trait-object method resolution; recursive finite-pattern exhaustiveness; function capability/effect propagation and nested function-type compatibility; `inout` argument modes; `native` external-call capability plus lexical `unsafe`; and project-level visibility/import resolution for public functions, nominal types, methods, and transitive public re-exports.

Known boundaries are intentionally explicit: Python imports are parsed but not semantically bound to Python signatures or a runtime bridge; optional/fallible checking covers the specified propagation/catch/fail subset but not a complete flow lattice or runtime error implementation; type-inference combinations not covered by regression tests remain unsupported; and no typed IR, executable compiler, VM, native/wasm backend, runtime, CLI, package manager, or standard library exists. The Phase 2 completion claim is limited to static semantic analysis of the supported language subset.

- [x] Apply generic type substitution to record member fields and enum match-pattern payload bindings, including nested collection types; additional positive and negative semantic regression coverage added across generics, traits, effects, and constructors.
- [x] Infer generic enum constructor arguments from payload values, including nested collection payloads; reject incompatible inferred payload types.
- [x] Infer generic record constructor arguments from named field values, including nested collection fields; reject incompatible inferred field types.
- [x] Substitute `Self` with the implementation target in trait-implementation method signatures and bodies; verify receiver field access and reject wrong receiver types.
- [x] Propagate capability requirements through function values and lambda bodies; defer closure capability checks until invocation and validate explicitly annotated callback parameter effects.
- [x] Preserve inferred lambda effects through function return types so callers must grant the returned closure capability when invoking it.
- [x] Diagnose duplicate named enum payload fields and duplicate generic parameters on records, enums, traits, and functions.
- [x] Validate generic implementation targets and `Self` receiver substitution with positive and negative tests.
- [x] Record constructor validation respects declared field defaults while requiring fields without defaults; covered by positive and negative tests.
- [x] Validate generic type argument arity for generic and non-generic records/enums (E2076), with missing, excess, and spurious argument regression tests.
- [x] Compare trait method inout parameter modes as part of implementation signature conformance (E2102), with positive and negative regression tests.
- [x] Reject conflicting generic type evidence across record constructor fields (E2072) and enum payload values (E2119), with dedicated regression tests.
- [x] Infer generic record constructor arguments from named field values and substitute generic enum payload types in match patterns.
- [x] Validate explicit return-only fallible functions without misclassifying their missing tail expression.
- [x] Validate optional propagation only inside optional-returning functions (E2062), with positive and negative tests.


## Phase 2 checkpoint — generic trait arguments

- The implementation AST retains trait type arguments in impl Trait<Args> for Target headers; parser validation accepts named trait types with generic arguments.
- Semantic analysis records trait generic parameters and substitutes concrete implementation arguments into required method signatures. Wrong arity emits E2112; conformance still checks method parameters, return type, effects, and inout modes.
- Three focused tests cover a valid generic trait implementation, a mismatched substituted signature, and wrong generic argument arity. The semantic test count is now 82; full workspace validation passed all 137 tests (4 diagnostics, 82 semantic, 51 syntax).
- Remaining limitations include generic trait bounds with argument identity, generic methods, higher-order generic bound propagation, and broader nested/optional pattern and effect analysis.

- Checkpoint validation on Windows: cargo fmt --all -- --check, cargo check --workspace, cargo test --workspace (136 passed), and cargo clippy --no-deps -p astra-sema --all-targets -- -D warnings passed. git diff --check and targeted secret scan passed. The initial test attempt hit a transient linker file lock; the complete rerun passed in a fresh target directory.

- Added a fourth generic-trait regression test confirming impl<T> Convert<T> for Box<T> forwards an implementation type parameter into the trait contract. Semantic tests: 82; workspace tests: 137.

- Final generic-trait checkpoint rerun: formatting check, workspace check, all 137 workspace tests, and semantic-crate Clippy with warnings denied passed. A fresh target directory was used to avoid Windows linker contention and has been removed after validation.


## Phase 2 checkpoint — recursive pattern exhaustiveness

- Replaced top-level-only Boolean/enum exhaustiveness checks with recursive pattern-matrix specialization for Boolean constructors, optional constructors (
one and Some(value)), tuples, and nested enum payloads.
- Tuple patterns are checked by combinations, avoiding the unsound shortcut of treating independent column coverage as full tuple coverage. Generic enum payload types are substituted using concrete type arguments before nested coverage checks.
- Optional Some(value) patterns now bind the inner value against the wrapped type. Guarded arms remain excluded from coverage.
- Added eight regression tests in this checkpoint: semantic tests now total 93; expected workspace total is 148 (4 diagnostics, 93 semantic, 51 syntax), pending full validation.
- Remaining limits: full generic trait argument identity in trait-bound proofs, generic method support, more advanced type-directed pattern validation, complete effect subtyping, and optional/fallible control-flow analysis.

- Historical Windows validation for this earlier checkpoint: cargo fmt --all -- --check, cargo check --workspace, cargo test --workspace (145 passed: 4 diagnostics, 90 semantic, 51 syntax), cargo clippy --no-deps -p astra-sema --all-targets -- -D warnings, git diff --check, and the targeted secret scan all passed. Temporary build output was removed after verification.

- Pattern-matrix default-row handling was refined: wildcard rows now participate alongside specific constructors in finite-type specialization, while infinite-type columns use the default matrix. Added a mixed wildcard/specific tuple regression. Semantic tests: 91; workspace total: 146.


## Phase 2 checkpoint — propagation payload compatibility

- Fallible (?) propagation now validates the success payload against the enclosing fallible return type's inner type. Optional propagation does the same for the wrapped optional return type.
- Added negative tests proving incompatible inner types are diagnosed for both fallible and optional propagation. Semantic tests: 93; workspace total: 148.
- Full control-flow/dataflow analysis for propagation, including complex branch/loop interactions and inferred lambda propagation results, remains incomplete.

- Final rerun after propagation payload checks: cargo fmt --all -- --check, cargo check --workspace, cargo test --workspace (148 passed: 4 diagnostics, 93 semantic, 51 syntax), semantic-crate Clippy with warnings denied, git diff --check, and targeted secret scan all passed on Windows.

## Phase 2 checkpoint — generic bounds, callback specialization, and trait-object safety

- Generic function trait bounds are validated when the function is analyzed, not only when a call site attempts to use the bound. This catches unknown trait names even for uncalled functions (E2073).
- Generic bounds are validated on functions, records, enums, traits, and implementations after all traits are indexed, so declarations can reference traits declared later in the module.
- Unknown trait names produce E2073 even on unused declarations; repeated trait names in one generic parameter's bound list produce E2077.
- Implementation-level generic bounds are now inherited by implementation method bodies, while method-level bounds extend or shadow them. Positive and negative tests prove that only declared bounds are forwarded into nested generic calls.
- Generic function values retain generic parameter and trait-bound metadata through local aliases. Indirect calls infer argument and return types, enforce required trait implementations, and accept bounds proven by an enclosing generic parameter. Positive and negative tests cover aliases, concrete implementations, missing implementations, and forwarded bounds.
- Added 24 targeted regression tests across generic-bound declaration validation, implementation-method propagation, nested closures, generic function values, callback specialization, indirect-call capability enforcement, and trait-object safety, plus a deterministic 500-program semantic-analysis stress corpus. Semantic test count is now 118; expected workspace count is 173 (4 diagnostics, 118 semantic, 51 syntax).
- Full Windows verification after this change: cargo fmt --all -- --check, cargo check --workspace, cargo test --workspace (173 passed: 4 diagnostics, 118 semantic, 51 syntax), cargo clippy --no-deps -p astra-sema --all-targets -- -D warnings, git diff --check, and targeted secret scan all passed. Workspace-wide Clippy still has previously documented Phase 1 syntax-crate lints.


## Phase 2 checkpoint — contextual generic return inference

- Generic function calls now use an enclosing expected result type as inference evidence, including calls with no argument evidence. This supports generic factory functions such as `empty<T>() -> List<T>` assigned to an annotated `List<Int>` binding.
- Function tail expressions are now checked under the declared return type, so generic function bodies such as an empty `List<T>` literal are validated in the correct generic context instead of being prematurely typed as `List<Error>`. Nested blocks do not accidentally inherit the outer function's expected tail type.
- Added positive and negative regression tests for expected-result generic inference and incompatible return types. Semantic tests: 154; workspace total: 209 (4 diagnostics, 154 semantic, 51 syntax).
- Full workspace verification is being rerun for this checkpoint; changes remain local and uncommitted until Phase 2 acceptance criteria are complete.


- Generic trait implementation identities now include concrete trait arguments. Distinct implementations such as `Convert<Int>` and `Convert<Str>` for the same target no longer collide. An argument-less generic trait bound cannot be proven by a parameterized implementation, and an implementation with invalid trait-argument arity is not registered as a valid proof.


- Expected-type checking now also handles map literals, including empty maps (`[:]`) and validating both key and value expressions against annotated map types. Added positive and negative regression tests. Latest semantic suite: 152 tests; workspace suite: 207 tests (4 diagnostics, 152 semantic, 51 syntax).


- Expected types now flow into both branches of `if` expressions (including nested blocks) and into `match` expression arms. Empty list/map literals in match arms infer from the enclosing result type, while incompatible arm values are rejected. Return-only terminating arms retain their control-flow behavior and are not incorrectly checked as ordinary values. Added positive and negative regression tests. Latest semantic suite: 162 tests; workspace suite: 217 tests (4 diagnostics, 162 semantic, 51 syntax).


## Phase 2 checkpoint - parameterized generic trait bounds

- Generic parameters now parse trait bounds with type arguments, including combinations such as T: Convert<Int> + Display; bare trait bounds remain supported.
- Semantic bound proofs resolve and substitute trait arguments, then match the exact parameterized implementation identity. A Convert<Str> implementation does not satisfy T: Convert<Int>.
- Parameterized bounds propagate through nested generic function calls, generic function-value aliases, callback parameters, and implementation-level generic bounds into method bodies. Cross-parameter references inside trait-bound arguments are supported, including forward references to later generic parameters; substitutions are checked across differently named caller/callee parameters.
- Trait-bound argument arity is validated with E2078; duplicate and unknown trait diagnostics remain active.
- Added fifty-nine semantic regression tests and three parser tests. Latest local Windows workspace validation: 280 tests passed (4 diagnostics, 222 semantic, 54 syntax). Formatting, workspace check, semantic Clippy with warnings denied, diff check, and targeted secret scan passed. Changes remain local and uncommitted pending remaining Phase 2 work.

## Generic-bound specification alignment

- Updated the grammar to allow type arguments on trait bounds and documented exact-instantiation matching, complete generic-parameter scope, and substitution at call sites.
- Recorded D012 in DECISIONS.md as an implemented Phase 2 clarification awaiting owner review.


## Phase 2 checkpoint — contextual generic enum payload typing

- Expected enum result types are now propagated into constructor payload expressions before payload inference. This supports nested empty collection payloads, named payload fields, and payloads containing nested generic function calls.
- Added positive and negative regressions for nested empty collections, named payloads, nested generic calls, and incompatible nested element types.
- Latest semantic suite: 183 tests; full clean-target workspace validation passed 240 tests (4 diagnostics, 183 semantic, 53 syntax).


## Phase 2 checkpoint — generic trait method signatures

- Trait method signatures now parse generic method parameters. Semantic conformance checks compare generic method arity and parameter/result types after alpha-normalizing method parameter names, including methods on parameterized traits.
- Generic methods are rejected for trait objects as required by object-safety rules. Generic method bounds now support concrete types and other method generic parameters, including forward references and proof propagation into implementation bodies. References to enclosing trait/implementation parameters are rejected with E2122 pending trait-argument substitution; method-call resolution was not yet implemented at this checkpoint.
- Added six semantic regression tests and one parser test. Latest semantic suite: 189 tests; full clean-target workspace validation passed 247 tests (4 diagnostics, 189 semantic, 54 syntax).


## Phase 2 checkpoint — function effect subset compatibility

- Function-value compatibility now accepts an implementation whose required capability set is a subset of the callback type's permitted capability set. Implementations requiring additional capabilities are rejected (E2011).
- Generic function inference uses the same subset rule when specializing callback types. Added positive and negative higher-order callback tests.
- Full transitive/private capability inference, cross-module effect inference, and complete nested effect subtyping remain outstanding.
- Added seven semantic regression tests. Latest semantic suite: 198 tests; full clean-target workspace validation pending for this checkpoint.


## Phase 2 checkpoint — private function effect inference

- Private functions now infer required capabilities to a fixed point across same-module direct calls, function-value calls, and invoked higher-order callbacks. Recursive call cycles converge; explicitly declared effects are unioned with inferred effects.
- Creating a closure does not add its body effects to the enclosing function; invoking the closure does. Public functions still must declare the effects required by private callees (E2051).
- Added seven semantic regression tests covering direct/transitive effects, recursion, declared/inferred unions, callback invocation, uninvoked closures, and public declaration enforcement.
- Cross-module/imported/external effect inference and complete nested effect subtyping remain outstanding.


## Phase 2 checkpoint — generic trait method bounds

- Generic trait method bounds now retain normalized trait identities and type arguments in method signatures. Method generic names are alpha-normalized, so renamed parameters compare correctly between trait and implementation.
- Bounds can reference concrete types and other method generic parameters, including later parameters; proofs propagate into implementation method bodies. Unknown traits, wrong trait arity, and duplicate parameterized bounds are diagnosed.
- References from method bounds to enclosing trait/implementation generic parameters are explicitly rejected with E2122 until trait-argument substitution is implemented. Method-call resolution remains unimplemented.
- Added nine semantic regression tests. Latest semantic suite: 207 tests; full clean-target workspace validation passed 265 tests (4 diagnostics, 207 semantic, 54 syntax).


## Phase 2 checkpoint — concrete instance method resolution

- Method lookup now indexes inherent and trait implementation methods on named types. Inherent methods take precedence; a unique trait method resolves, while multiple matching trait methods produce E2131. Duplicate inherent definitions produce E2130.
- Generic implementation arguments are inferred from the receiver type, implementation-level generic bounds are checked at the call site, and generic method parameters/bounds are inferred and validated. Private implementation methods infer same-module effects; trait implementation signatures include inferred effects for conformance.
- Added fifteen semantic regression tests for inherent/trait methods, generic receivers and methods, bound proof checking, ambiguity/duplicates, precedence, and method effects. Latest semantic suite before direct-call inout work: 222 tests; full clean-target workspace validation passed 280 tests (4 diagnostics, 222 semantic, 54 syntax).
- Trait-object dispatch, static methods, and imported/external method resolution remain outstanding.


## Phase 2 checkpoint - direct and aliased function/method-call inout enforcement

- Added an inout marker to call-argument AST nodes and parsed the marker before positional or named call arguments.
- Function and method signatures now retain inout modes in function types, including direct calls, function-value aliases, chained aliases, and method aliases. Mismatches report E2132; inout arguments that are not mutable local bindings report E2133. Function-type compatibility rejects incompatible inout modes.
- Added seven positive/negative semantic regression tests covering matching markers, missing markers, unexpected markers, and immutable bindings.
- Focused semantic suite: 247 tests passed. Fresh-target Windows workspace validation passed 305 tests (4 diagnostics, 247 semantic, 54 syntax); formatting, workspace check, semantic-crate Clippy with warnings denied, diff check, and targeted secret scan passed. Changes remain local and uncommitted.

## Phase 2 checkpoint - inout-aware function types

- Function types now carry per-parameter inout modes. Function-type syntax accepts fn(inout Int) -> Int; aliases, chained aliases, method aliases, and generic substitutions preserve the mode metadata.
- Direct calls and function-value calls validate E2132 marker mismatches and E2133 mutable-local requirements. Callback compatibility requires identical inout parameter modes.
- Positive and negative regressions cover direct calls, aliases, method aliases, chained aliases, and callback compatibility. Focused semantic suite: 247 tests passed. Fresh-target full workspace validation passed 305 tests (4 diagnostics, 247 semantic, 54 syntax); formatting, workspace check, semantic-crate Clippy with warnings denied, diff check, and targeted secret scan passed.

\n## Phase 2 checkpoint - enclosing generic method bounds\n\n- Removed the former E2122 restriction on generic method bounds referencing enclosing trait or implementation generic parameters. Trait-method bound arguments are now substituted recursively alongside the function signature when trait arguments are applied; substitutions also flow through generic implementation method resolution.\n- Regression coverage verifies matching parameterized trait bounds at call sites, rejects mismatched concrete trait arguments, and accepts inherent generic method bounds referencing implementation parameters. Historical checkpoint: focused semantic suite had 247 tests; later additions and the final 311-test validation are recorded below.\n
\n## Phase 2 checkpoint - object-safe trait method dispatch\n\n- Dynamic trait-object values resolve object-safe instance methods from the indexed trait contract. Receiver parameters are removed from the callable signature; declared effects and inout modes are retained. Method values and aliases preserve those modes. Unknown trait members report E2093.\n- Regression tests cover ordinary dispatch, inout dispatch, method-value aliases, inout alias preservation, and unknown members. Focused semantic suite: 247 tests passed. Full fresh-target workspace validation is being rerun.\n
\n## Phase 2 checkpoint - static associated functions\n\n- Added static associated-function lookup for inherent implementation blocks. A method whose first parameter is the implementation target remains an instance method; functions without that receiver are resolved through TypeName.function(...). Generic function parameters are inferred normally. Unknown static names report E2135. Static functions declared in generic implementation blocks remain unsupported because no receiver exists from which to infer implementation type arguments.\n- Regression coverage includes ordinary static calls, unknown names, and generic static functions. Focused semantic suite: 247 tests passed. Full fresh-target workspace validation is being rerun.\n

## Phase 2 checkpoint - propagation boundaries and external signatures

- Added semantic registration for functions declared inside `extern` blocks. Their parameter and return types now participate in ordinary call checking; duplicate names conflict with local or other external functions using E2002.
- Added regression coverage for valid external calls, invalid external argument types, optional/fallible propagation through conditional value branches, incompatible propagation payloads inside a branch, and propagation attempted inside a contextually typed lambda.
- Focused Windows tests passed: 2 external-function tests and 11 propagation tests. Full fresh-target Windows validation passed all 311 workspace tests (4 diagnostics, 253 semantic, 54 syntax); formatting, workspace check, semantic-crate Clippy with warnings denied, `git diff --check`, and targeted secret scan also passed.
- Imported module symbol loading and cross-module/external capability inference remain incomplete. External declarations are signatures only; this does not link or execute foreign code, and does not implement the unsafe/native ABI boundary.

- Follow-up regression: an external declaration colliding with a local function is rejected with E2002. Final fresh-target verification after this test passed 312 workspace tests (4 diagnostics, 254 semantic, 54 syntax), plus formatting, workspace check, semantic-crate Clippy with warnings denied, and diff check.


## Phase 2 checkpoint - native capability on external declarations

- External function signatures now carry the `native` capability. Public callers must declare that capability; missing declarations produce E2051. Private callers infer the effect through the existing same-module private-effect analysis.
- Regression tests cover accepted declared-native calls, rejected public calls without the capability, private caller effect inference, function-value alias effect preservation, external argument type mismatches, and duplicate external/local names.
- Focused external regression tests passed: 6/6. Fresh-target full Windows verification passed 315 workspace tests (4 diagnostics, 257 semantic, 54 syntax); `cargo fmt --all -- --check`, `cargo check --workspace`, semantic-crate Clippy with `-D warnings`, `git diff --check`, and targeted secret scan all passed.
- This does not implement explicit `unsafe`-block enforcement, a native ABI, foreign linking, or execution. Imported module symbol loading and cross-module effect propagation remain incomplete.

- Follow-up regression coverage confirms private callers infer `native` and external function-value aliases retain the capability requirement.


## Phase 2 checkpoint - project module function resolution and native unsafe boundary

- Added public `check_project` API accepting a map of canonical dot-separated module names to parsed modules. It indexes public function exports before checking importers, resolves `use path [as alias]` for direct function calls and function values, supports generic imported functions, and checks imported argument/result types and capability effects. Imported external declarations retain their `native` requirement and lexical `unsafe` marker.
- Project diagnostics: E2140 for missing modules, E2141 for duplicate aliases, and E2142 for private or missing public function access. Tests cover explicit/default/dotted aliases, public/private visibility, missing modules, duplicate aliases, generic calls and aliases, argument mismatch, imported effects, and imported external calls.
- External calls now require both the `native` capability and a lexical `unsafe { ... }` block. The unsafe marker is retained through function values but is not inferred as a capability. Unsafe scopes do not leak after the block and do not transfer into deferred lambda bodies. E2052 reports missing unsafe boundaries.
- This does not yet resolve imported types, enums, traits, trait implementations, methods, re-exports, or Python imports. Public imported functions must declare effects; private effect inference remains same-module. Native ABI validation and foreign linking/execution are not implemented.
- Fresh-target Windows verification passed 329 workspace tests (4 diagnostics, 271 semantic, 54 syntax); `cargo fmt --all -- --check`, `cargo check --workspace`, semantic-crate Clippy with warnings denied, and `git diff --check` passed. Targeted secret scan is rerun before the Phase 2 commit.


## Phase 2 checkpoint - catch expressions and typed failure values

- Added `catch` expression syntax with a scoped error binding and block handler. Semantic analysis requires a fallible input, types the handler binding as built-in `Error`, checks success and handler result compatibility, propagates expected result types into generic fallible calls, and permits handler paths that terminate through `return` or `fail`.
- `fail` now requires a fallible enclosing function and accepts only `Str` or `Error`; invalid payloads report E2065. `catch` on a non-fallible expression reports E2064. `none` is now accepted as a value of an optional type, including generic optional inference.
- Regression coverage includes parser precedence/recovery, error-binding scope, optional success payloads inside fallible wrappers, generic call result inference, handler type mismatches, terminating handlers, and invalid fail payloads.
- Fresh-target Windows validation passed 345 workspace tests (4 diagnostics, 284 semantic, 57 syntax); `cargo fmt --all -- --check`, `cargo check --workspace`, and full workspace tests passed. This was the pre-final checkpoint; final post-refactor checks and the 346-test result are recorded in the latest checkpoint below.

- Circular import detection reports E2143 with the discovered module cycle path; regression coverage verifies a two-module cycle.
- Semantic-crate Clippy with warnings denied, `git diff --check`, and targeted secret scan passed. A broader `cargo clippy --workspace --all-targets -D warnings` was also attempted; it currently reports existing style/test lints in `astra-syntax` (for example, long functions and pattern style), so it is not claimed as passing.


## Phase 2 checkpoint - explicit unsafe-call type metadata

- Replaced the temporary internal unsafe marker with a dedicated `unsafe_call` property on semantic function types and indexed function metadata. It remains separate from the declared capability set (`native`).
- The requirement survives function values, generic substitutions, imported external functions, and method/function-type transformations. Function-type compatibility rejects an unsafe external function where a safe callback type is required. Diagnostics display `unsafe fn(...)` rather than exposing an internal marker.
- Private callers infer `native` as an effect, but the lexical unsafe requirement is discharged at the source call inside `unsafe { ... }`; callers of that private helper do not need to be unsafe.
- Fresh-target final Windows validation after this refactor: 346 workspace tests (4 diagnostics, 285 semantic, 57 syntax).


## Phase 2 acceptance gate - complete

The Phase 2 deliverable in the master build plan is semantic type/effect analysis for types, traits, generics, matching, and capabilities, with positive and negative test suites green. That gate is complete.

- [x] Type representations, expression checking, lexical scopes, function calls/values, return checking, contextual inference, generic function/record/enum inference, and inout validation.
- [x] Trait declarations/implementations, generic and parameterized trait bounds, signature conformance, object-safety checks, and concrete method resolution.
- [x] Recursive pattern-matrix exhaustiveness for Boolean, optional, tuple, and nested enum patterns; guarded patterns do not provide exhaustiveness.
- [x] Capability/effect checks for direct calls, aliases, callbacks, returned closures, and same-module private call graphs; public functions declare required effects.
- [x] External function signatures require `native` and lexical `unsafe` invocation; unsafe-call requirements remain separate from capability effects and survive aliases/imports.
- [x] Project-level aliased public function imports, missing/private import diagnostics, duplicate aliases, and circular-import diagnostics.
- [x] Optional/fallible propagation, `catch`, scoped `Error` bindings, and typed `fail` validation.
- [x] Positive and negative semantic/parser suites green: 346 workspace tests (4 diagnostics, 285 semantic, 57 syntax).
- [x] Final local Windows checks: `cargo fmt --all -- --check`, `cargo check --workspace`, `cargo test --workspace`, `cargo clippy --no-deps -p astra-sema --all-targets -- -D warnings`, `git diff --check`, targeted secret scan, and no `todo!()`/`unimplemented!()` macros in crates.

Known scope limits are documented in README/SPEC: imported type/enum/trait/method resolution, re-exports and Python imports are not implemented; private effect inference is same-module; full nested effect subtyping and complete optional/fallible runtime/error semantics remain future work. No typed IR, interpreter, native backend, runtime, CLI, package manager, or standard library exists yet. The broader workspace Clippy command still reports style/test lints in `astra-syntax`; the Phase 2 semantic crate Clippy gate is clean.

Phase 2 implementation was committed as `345bd60` (`feat: complete Phase 2 semantic analysis`) and pushed to `main` on 2026-12-15. The remote branch matched the commit and the local worktree was clean. Phase 3 was approved by the project owner on 2026-12-16 and implementation has started locally; final review is pending.


## Phase 2 GitHub publication

- Implementation commit: `345bd60 feat: complete Phase 2 semantic analysis`.
- Pushed to `origin/main`; remote verification showed `origin/main` at `345bd60` and the local worktree clean before the CI workflow repair.
- The previous Phase 1-only workflow was unsafe for the current repository layout: it reconstructed an old crate snapshot, used stale patch hashes, and had write permission plus a promotion step. It has been replaced by a read-only workspace validation workflow that tests the actual root workspace. The replacement is limited to workflow/Cargo/crate changes and does not publish or rewrite source.
- Hosted validation of Phase 2 is pending the replacement workflow run. Do not treat the older failed Phase 1 checksum run as a code-test failure.


- Hosted CI confirmation: [Astra workspace validation run 49594666724](https://github.com/ram1234598766-dotcom/Astra-Programming-Lang/actions/runs/49594666724) completed successfully on 2026-12-15; all nine validation steps passed.


## Phase 2 completion extension — 2026-12-15

The earlier Phase 2 acceptance-gate section above records the initial 346-test checkpoint and is superseded by this completion extension. The implementation was expanded locally before publication:

- Project imports now carry public nominal type metadata across module aliases: records and generic records, enums and payloads, traits, trait objects, generic trait proofs, and inherent/trait methods.
- Public module re-exports resolve transitively through nested aliases. Import resolution detects cycles, missing modules, duplicate aliases, and private/missing symbols; imported public function effects are preserved and checked through private callers.
- Generic expected-type propagation covers empty and nested collections, record/enum constructors without value evidence, nested payload calls, branch/match expressions, and contextual callbacks for the tested forms.
- Function-effect compatibility recursively checks nested function values and callback parameter variance. Return-flow analysis recognizes terminating conditional initializers and assignments.
- Parser and semantic regression suites were expanded. Final workspace counts: 4 diagnostics + 307 semantic + 58 syntax = 369 passing tests.

Final connected-Windows verification after the last source change:

| Check | Result |
|---|---|
| `cargo fmt --all -- --check` | Passed |
| `cargo check --workspace` | Passed |
| `cargo test --workspace` | 369 passed, 0 failed |
| `cargo clippy --no-deps -p astra-sema --all-targets -- -D warnings` | Passed |
| `git diff --check` | Passed |
| Targeted source/workflow secret scan | Passed; no matches |

The final completion changes were committed as `798619a` and pushed to `origin/main`. Hosted Actions run [49607296579](https://github.com/ram1234598766-dotcom/Astra-Programming-Lang/actions/runs/49607296579) passed all nine validation steps on that exact commit. Python symbol/signature resolution and the Python bridge remain deferred; full branch-sensitive fallible-flow semantics, typed IR, executable compiler/runtime, CLI, package manager, and standard library are not part of this static-semantic Phase 2 deliverable. Phase 3 was approved by the project owner on 2026-12-16 and implementation has started locally; final review is pending.


## Phase 3 initial implementation checkpoint — 2026-12-16

Phase 3 was explicitly authorized by the project owner on 2026-12-16. Work is in progress and this is not the Phase 3 acceptance report.

### Implemented locally

- Added `astra-ir`: a typed, source-mapped intermediate representation for the first executable subset. It lowers primitive function signatures, parameters, local bindings, literals, numeric/logical/comparison operators, direct named calls, and value-producing `if` expressions with branch-local bindings and expression statements. Branch-local slots are isolated. Unsupported AST forms emit diagnostics rather than being silently discarded.
- Added a restricted `comptime` evaluator for pure literal/operator expressions. It has a 10,000-node fuel budget and rejects names, calls, and statements in this checkpoint.
- Added `astra-vm`: stack-bytecode generation and an interpreter for the lowered subset, including function calls, local slots, value-producing `if` branches, mutable local reassignment, bounded `while` and integer-range `for` loops with nested-loop-aware `break` / `continue`, short-circuit `and` / `or`, arithmetic, comparisons, booleans, strings, and return values.
- Added runtime checks for integer overflow/division by zero, function argument count/types, call depth, active local-slot allocation, operand-stack size, and total instruction execution.
- Added `astra-cli` commands: `astra check <file.astra>` and `astra run <file.astra> [function]`. The pipeline runs parser diagnostics, semantic checking, IR lowering, bytecode compilation, and VM execution.
- Added `examples/phase3-proof.astra`, which uses `comptime`, a local binding, and a direct function call.

### Verified Windows evidence

- `cargo fmt --all -- --check` passed.
- Full Windows workspace verification passed 404 tests: 4 diagnostics, 307 semantic, 58 syntax, 9 IR, 24 VM, and 2 CLI; no failures. The `lower` implementation was split into focused helpers to keep the strict Clippy gate clean.
- `cargo fmt --all -- --check`, `cargo check --workspace`, semantic Clippy, IR/VM/CLI Clippy, `git diff --check`, and targeted secret scan all passed.
- CLI proof rerun succeeded: `astra run examples/phase3-proof.astra` printed `42`; `astra check examples/phase3-proof.astra` printed `checked examples/phase3-proof.astra`.
- `cargo run -p astra-cli -- run examples/phase3-proof.astra` printed `42` and exited successfully.
- `cargo run -p astra-cli -- check examples/phase3-proof.astra` printed `checked examples/phase3-proof.astra` and exited successfully.

### Explicit limitations / remaining Phase 3 work

The IR/VM remains an early executable vertical slice, not a complete compiler. The supported subset includes typed functions and closures, scalar and collection values, control flow and loops, match expressions, nominal enums and records (including supported generic instantiations), optionals, fallible results, string interpolation, source-mapped runtime diagnostics, structured fallible error causes, and lexical `defer` cleanup. D032 cleanup runs in LIFO order on normal scope exit, return, `fail`/`?` propagation, `break`/`continue`, runtime errors, and host panics; the original error or panic is preserved if cleanup also fails. Known executable-subset limits include `inout` closure parameters, effect-bearing function values, trait dispatch, foreign-call execution, richer `comptime` statements/calls, and full project/module loading. Allocation-byte accounting uses deterministic estimates and is not allocator-exact or comprehensive for host-created values and arbitrary clone/mutation paths. LLVM/native/WebAssembly backends, a production runtime, scheduler/concurrency, package manager, and standard library remain unimplemented.

No Phase 3 commit or push has been made. Continue local implementation and testing; publish only after the full Phase 3 acceptance gate is complete and all required checks pass.

### Phase 3 control-flow extension ? 2026-12-16

- Added IR and bytecode support for `break` and `continue` in `while` loops. Loop patch contexts are nested so a break exits only the innermost loop; continue targets the correct loop condition.
- Statement-form `if` at the end of a loop/block is lowered as control flow, allowing `if condition { break }` and `if condition { continue }` without treating the branch as a value expression.
- Added VM regression tests for early loop exit, continue behavior, nested-loop break isolation, and retained the instruction-budget guard.
- Fresh Windows validation: 395 workspace tests passed; formatting, workspace check, semantic Clippy, IR/VM/CLI Clippy, `git diff --check`, and both CLI proof commands passed.
- Changes remain local and uncommitted pending the Phase 3 acceptance review.

### Phase 3 range-loop extension ? 2026-12-16

- Added typed IR lowering for integer-range `for` loops using `start..end` and `start..=end`; range bounds are evaluated once and must be `Int`. The loop binding is immutable and scoped to the loop body. Other iterable forms are diagnosed instead of silently accepted.
- Added bytecode generation for exclusive and inclusive ranges, nested loop bindings, and `break` / `continue`. `continue` in a `for` loop targets its increment step. Inclusive ranges stop before incrementing the final value, including at `i64::MAX`, preventing a spurious overflow.
- Added VM regression tests for exclusive/inclusive ranges, empty ranges, inclusive maximum integer, nested loops, loop-local scope, and `break` / `continue`. Added an IR test for unsupported iterable diagnostics.
- Fresh Windows verification passed: `cargo fmt --all -- --check`, `cargo check --workspace`, and `cargo test --workspace --quiet` (404 tests: 4 diagnostics, 307 semantic, 58 syntax, 9 IR, 24 VM, 2 CLI).
- Strict Clippy passed for `astra-sema` and for the Phase 3 crates (`astra-ir`, `astra-vm`, `astra-cli`) using `--no-deps --all-targets -- -D warnings`. Two centralized dispatch functions carry narrow `too_many_lines` allowances with comments explaining why their dispatch remains centralized.
- `git diff --check` passed; targeted secret scan found no matching hard-coded credentials; CLI proof run printed `42`; CLI check printed `checked examples/phase3-proof.astra`.
- Changes remain local; no commit or push has been made pending Phase 3 review.

### Phase 3 runtime assertion extension — 2026-12-16

- Added `IrStatement::Assert` and a bytecode `Assert` instruction. IR lowering rejects non-`Bool` conditions; the VM reports `assertion failed` when a valid boolean condition is false.
- Added VM coverage for successful assertions and failed assertions.
- Focused IR/VM tests passed (9 IR, 25 VM). Fresh workspace verification passed: 405 tests total (4 diagnostics, 307 semantic, 58 syntax, 9 IR, 25 VM, 2 CLI), with formatting, workspace compilation, semantic and Phase 3 Clippy, `git diff --check`, targeted secret scan, and CLI proof run/check all passing.
- README and CHANGELOG now describe runtime assertion support. Changes remain local and uncommitted pending Phase 3 review.

### Phase 3 collection runtime extension - 2026-12-16

- Added recursive `IrType::List<T>` support for homogeneous list literals, nested lists, and explicitly typed empty list bindings. Heterogeneous lists and untyped empty lists are rejected with semantic-lowering diagnostics.
- Added typed list indexing and bytecode list construction, indexing, and length operations. Indexes must be `Int`; negative and out-of-range accesses return a runtime bounds error.
- Added list iteration lowering with immutable loop-local element bindings and hidden list/index slots. `continue` advances correctly and `break` exits the innermost list loop. List arguments are recursively validated against element types at function boundaries.
- Updated CLI value rendering for lists and expanded `examples/phase3-proof.astra` to construct and iterate a list; it still prints `42`.
- Added list element mutation through mutable local bindings. The lowerer rejects mutation through immutable bindings and rejects values that do not match the list's element type. The VM performs bounds checks before replacing an element.
- Added regression tests for successful mutation, out-of-bounds mutation, immutable-binding rejection, and element-type mismatch.
- Added heterogeneous tuple literals and tuple parameter/result types to the executable IR. Literal indexes are statically checked for range and type. Dynamic indexing is supported only when every tuple element has the same type; negative and out-of-range indexes are rejected at runtime. The VM validates tuple arity and each element recursively at function boundaries, and the CLI renders tuple values.
- Fresh Windows verification passed: 424 workspace tests (4 diagnostics, 307 semantic, 58 syntax, 13 IR, 40 VM, 2 CLI). Formatting, workspace check, strict semantic and Phase 3 Clippy, `git diff --check`, targeted secret scan, and CLI proof run/check all passed.
- README and CHANGELOG updated. Phase 3 remains local and uncommitted pending owner review.

### Phase 3 map runtime and string lowering extension - 2026-12-16

- Added typed `Map<K, V>` IR and VM values backed by deterministic ordered storage. The supported key types are `Int`, `Bool`, and `Str`; unsupported key types are rejected during lowering.
- Added non-empty map literals, explicitly annotated empty maps, key-checked indexing, missing-key runtime errors, and recursive key/value validation for map parameters. Map iteration is implemented; mutation during iteration does not alter the captured traversal snapshot.
- Updated the CLI to render map values and expanded the Phase 3 proof example to execute map lookup and tuple indexing after list iteration; the expected result remains `42`. Added `examples/phase3-map.astra` to verify CLI map rendering.
- Fixed executable string lowering to remove literal delimiters and decode common escapes in quoted strings while preserving raw-string contents. String interpolation remains unsupported.
- Added regression coverage for string decoding, map literal lookup, empty maps, `Int`/`Bool`/`Str` keys, map parameter validation, and missing-key errors.
- Fresh Windows verification passed: 424 workspace tests (4 diagnostics, 307 semantic, 58 syntax, 13 IR, 40 VM, 2 CLI). Formatting, workspace compilation, strict semantic and Phase 3 Clippy, `git diff --check`, targeted secret scan, and CLI proof run/check all passed.
- Changes remain local and uncommitted pending Phase 3 review.

### Phase 3 mutable map assignment extension — 2026-12-16

- Added `MapSet` IR and `SetMapIndex` bytecode support for `map[key] = value` on mutable local map bindings. New keys are inserted and existing keys are replaced; key and value types are checked during lowering.
- Immutable map bindings reject indexed mutation with E3006. Unsupported map key types remain rejected by the existing map type rules.
- Added IR regressions for lowering, immutable-binding rejection, and mismatched key/value types; added VM regressions for insertion and replacement.
- Fresh Windows verification passed: 428 workspace tests (4 diagnostics, 307 semantic, 58 syntax, 16 IR, 41 VM, 2 CLI). Formatting, workspace check, strict semantic and Phase 3 Clippy, `git diff --check`, targeted secret scan across 36 source files, and both proof/map CLI run/check commands passed.
- Map iteration is implemented under D017: the semantic checker accepts maps as iterables, IR lowers each map to ordered key-value tuples, and the VM materializes the ordered pairs under the shared collection-element budget. Empty maps and loop `break` / `continue` are covered. Changes remain local and uncommitted pending Phase 3 review.

### Phase 3 collection construction budget — 2026-12-16

- Added a configurable per-execution collection-element budget, defaulting to 1,000,000 elements and shared across nested VM calls. List, map, and tuple construction consume the budget; inserting a new map key consumes one element, while replacing an existing key does not.
- Added overflow-safe map stack-size calculation and tests covering list/map/tuple construction limits, nested collection accounting, exact/zero budget boundaries, cumulative nested-call use, and map replacement versus insertion.
- Fresh Windows verification passed: 430 workspace tests (4 diagnostics, 307 semantic, 58 syntax, 16 IR, 43 VM, 2 CLI). Formatting, workspace check, strict semantic and Phase 3 Clippy, `git diff --check`, targeted secret scan across 36 source files, and both proof/map CLI run/check commands passed.
- This is a collection-construction budget, not full heap/byte accounting; full runtime allocation accounting remains deferred. Changes remain local and uncommitted pending Phase 3 review.

### Phase 3 iterative host-value validation — 2026-12-16

- Replaced recursive runtime argument-shape validation with an explicit work stack. Nested list, tuple, and map values are checked without recursive Rust calls; malformed map key types are rejected without allocating cloned key values.
- Added hard validation limits of 1,024 nested levels and 1,000,000 visited value nodes, with explicit VM errors when exceeded. Added exact depth-boundary, too-deep, nested-map, and malformed-key tests.
- Fresh Windows verification passed: 432 workspace tests (4 diagnostics, 307 semantic, 58 syntax, 16 IR, 45 VM, 2 CLI). Formatting, workspace check, strict semantic and Phase 3 Clippy, `git diff --check`, targeted secret scan across 36 source files, and proof/map CLI run/check commands passed. The proof program printed `42`; the map program printed `["answer": 42, "meaning": 42]`.
- The VM remains a prototype; iterative host-value validation and construction budgets are not full heap/byte accounting. Changes remain local and uncommitted pending Phase 3 review.

### Phase 3 source test runner - 2026-12-16

- Added `prepare_tests` to the CLI pipeline. It parses and semantically checks the original module, converts each source `test` block into an isolated zero-argument VM function, preserves ordinary module functions for test calls, and compiles the resulting module.
- Added `astra test <file.astra>` with per-test PASS/FAIL reporting and a non-zero process exit when any test fails. The Phase 3 proof example now contains a source-level test asserting that `main()` returns 42.
- Added CLI unit tests for multiple test blocks, calls to module functions, and preservation of assertion failures. Focused CLI suite passed: 4 tests.
- Manual Windows command `cargo run -q -p astra-cli -- test examples/phase3-proof.astra` printed `PASS "proof program returns the expected value"` and `1 tests, 1 passed, 0 failed`.
- Phase 3 remains in progress. REPL support and runtime allocation/leak accounting are still outstanding; this first test runner is not the full Phase 3 acceptance gate. Changes remain local and uncommitted pending owner review.

- Final test-runner verification addendum: the full Windows workspace suite passed 434 tests (4 diagnostics, 307 semantic, 58 syntax, 16 IR, 45 VM, 4 CLI). Formatting, workspace compilation, strict semantic and Phase 3 Clippy, whitespace checks, targeted secret scan across 17 source/config files, and proof/map CLI run/check/test commands all passed. The failing-assertion CLI smoke test returned exit code 1 as required.

### Phase 3 REPL type coverage extension — 2026-12-16

- Improved `:type` and expression evaluation to recognize the VM's currently supported scalar types, selected homogeneous/nested list types, selected map key/value combinations, and selected tuple shapes. The REPL uses candidate signatures validated through the full parse/semantic/IR pipeline; this is deliberately bounded to the current executable subset and is not general type inference.
- Added REPL regression coverage for list, map, and tuple type display and runtime values. Five focused REPL tests passed, including delimiter tracking for nested blocks, strings, comments, and multiline string literals.
- Windows interactive smoke test verified `:type 40 + 2` → `Int`, `:type true` → `Bool`, `:type [1, 2]` → `List<Int>`, `:type ["answer": 42]` → `Map<Str, Int>`, `:type (42, "answer")` → `(Int, Str)`, retained function declaration, and `add(20, 22)` → `42`.
- Added delimiter-aware continuation prompts for multiline blocks, expressions, and function declarations. Focused REPL tests cover nested delimiters, strings, and comments; an interactive Windows smoke test confirmed a multiline function declaration and multiline `if` expression both execute and return `42`.
- Latest workspace suite: 441 tests passed (4 diagnostics, 307 semantic, 58 syntax, 16 IR, 47 VM, 9 CLI). Phase 3 remains in progress; full heap/byte accounting, string-buffer and host-value tracking, broader type inference, persistent REPL bindings, and the rest of the language runtime remain incomplete. Changes remain local and uncommitted pending owner review.

### Phase 3 numeric compound assignment — 2026-12-16

- Implemented `+=`, `-=`, `*=`, `//=`, and `%=` for mutable local `Int` bindings, plus `+=`, `-=`, `*=`, and `/=` for mutable local `Float` bindings. `/=` is rejected for `Int` because `/` returns `Float`; `//=` and `%=` are rejected for `Float`. Lowering reads the previous local value, evaluates the right-hand side, performs checked or floating-point VM arithmetic, and stores the result back.
- Compound assignment to immutable bindings, indexed collections, unsupported operators, and incompatible local types is rejected explicitly. Collection compound assignment is not implemented.
- Added IR coverage for all five supported integer compound-assignment operators and four Float compound-assignment operators; VM tests cover execution of both numeric families. Focused Windows tests passed: 19 IR and 51 VM tests. Added division regressions confirming `/` returns `Float`, `//` truncates toward zero, and division by zero fails.
- Full Windows workspace validation passed: 450 tests (4 diagnostics, 7 CLI integration, 4 CLI unit, 19 IR, 307 semantic, 58 syntax, and 51 VM). Formatting, workspace check, strict semantic and Phase 3 Clippy, CLI proof/map run/check/test, targeted secret scan, and `git diff --check` passed.
- Changes remain local and uncommitted pending Phase 3 acceptance.

### Phase 3 CLI test filtering and REPL reset — 2026-12-16

- Implemented the optional substring filter specified by `astra test [filter]`. Filtering is applied to source test labels after parsing and semantic validation; an unmatched filter reports zero selected tests and exits successfully.
- Added `:reset` / `:r` to the REPL to clear retained function declarations and reset the generated expression counter. The help output documents the command.
- Added CLI regression coverage for absent, matching, non-matching, and empty-string test filters, plus REPL state reset. Manual Windows commands verified a positive test match (`proof`), an empty selection (`no-such-test`), a retained function call returning 42, and that the same function becomes unknown after `:reset`.
- Latest full Windows workspace suite: 443 tests passed (4 diagnostics, 307 semantic, 58 syntax, 16 IR, 47 VM, 11 CLI). Formatting, workspace check, strict semantic and Phase 3 Clippy, proof/map commands, REPL/test-filter smoke checks, targeted secret scan, and `git diff --check` passed.
- Changes remain local and uncommitted pending Phase 3 acceptance and owner review.

### Phase 3 VM collection lifetime tracking — 2026-12-16

- Added safe RAII tracking to VM-created list, map, and tuple containers. The counter follows container creation, deep clone, and drop; host-created values use explicitly untracked constructors.
- Extended `VmRunStats` with `live_collection_allocations`, a count of VM-owned collection containers still live when a result is returned. Added `Vm::run_and_drop_with_stats`, which discards the result and verifies the live-container count returns to zero.
- Added regressions for temporary nested list/map/tuple values, collection-valued returns, and runtime-error cleanup. The tests confirm zero tracked containers after result drop and on the tested failure path.
- This is a safe container-count leak check, not byte-level heap accounting: host-created containers, string buffers, and all other heap allocations are outside the tracker.
- Final Windows verification passed 441 workspace tests (4 diagnostics, 307 semantic, 58 syntax, 16 IR, 47 VM, 9 CLI). Formatting, workspace compilation, strict semantic and Phase 3 Clippy, whitespace checks, and the targeted secret scan across 20 source/config files passed. Proof run/check/test, map run/check, and multiline REPL smoke commands all exited successfully.
- Phase 3 remains in progress. Full byte-level heap accounting, string-buffer/host-value tracking, map iteration, broader type inference, persistent REPL bindings, and the remaining language runtime are still incomplete. Changes remain local and uncommitted pending owner review.


### Phase 3 closure runtime checkpoint - 2026-12-16

- Added function types to the executable IR subset and lowered typed lambdas into generated IR functions with hidden capture parameters.
- Closures snapshot only referenced free lexical locals by value at creation time. Scalar and collection snapshots are covered; changing the original local or mutating its collection does not change the closure's captured copy.
- Added bytecode and VM closure construction and invocation, including nested and returned closures, lambda-local `return` statements with inferred result types, local function-value calls, typed function parameters/results, capture-layout/signature checks, and validation of captured values against generated-function parameter types.
- Captured collection containers use the VM's existing tracked-container lifecycle; a result-discarding regression verifies that dropping a returned closure releases its captured collection.
- Semantic E2064 rejects reassignment of an enclosing captured binding. Lambda parameter types are inferred from expected function types at annotations, function arguments/returns, and conditional results; context-free lambdas still require explicit types. `inout` lambda parameters and effect-bearing function types remain unsupported.
- Added `examples/phase3-closures.astra`; it prints `42` after returning a closure from a named function and passing it through a typed function parameter.
- Fresh Windows workspace validation: 467 tests passed (4 diagnostics, 7 CLI integration, 4 CLI unit, 24 IR, 310 semantic, 58 syntax, 60 VM). Formatting, workspace compilation, semantic Clippy, IR/VM/CLI Clippy, and `git diff --check` passed. Focused scalar/collection capture and closure-lifetime tests passed.
- Changes remain local and uncommitted. Phase 3 remains in progress; no Phase 3 acceptance or Phase 4 start is claimed.


### Phase 3 match-expression checkpoint - 2026-12-16

- Implemented ordered expression-valued match lowering for Bool, Int, Float, and Str literal patterns, wildcard patterns, binding patterns, and guards. Binding variables are immutable and visible inside their arm guard and value.
- The subject expression is stored once before branch selection; all pattern comparisons load the stored value. Guard failure falls through to later arms. A defensive VM trap handles impossible non-exhaustive fallthrough.
- At this historical match-lowering checkpoint, enum runtime values had not yet been added. The subsequent unit-enum checkpoint below adds non-generic unit enum construction and variant-pattern execution; payload-bearing/generic enum patterns and optional patterns remain deferred. Map iteration remains deferred pending a language-level decision on keys versus key/value entries.
- Added `examples/phase3-match.astra`; local CLI execution returns `42`. Focused IR/VM tests passed (25 IR, 65 VM). The latest full workspace test run passed 476 tests; strict semantic and Phase 3 Clippy gates passed. Formatting, full workspace checks, CLI smoke tests, targeted secret scan, and final whitespace validation subsequently passed; Phase 3 remains in progress and awaits owner review.


### Phase 3 unit enum runtime checkpoint - 2026-12-16

- Added `IrType::Enum`, enum metadata in the IR program, tagged `Value::Enum` values, `Enum.Variant()` constructors, CLI formatting, and VM variant-tag comparisons. The currently executable enum subset is deliberately limited to non-generic enums whose variants have no payloads.
- Unit variant patterns lower to runtime tag tests; the semantic checker continues to enforce exhaustiveness and reject invalid constructors/patterns. Runtime function argument validation checks enum nominal identity.
- Added `examples/phase3-enums.astra`, which checks and runs successfully and prints `42`. Regression coverage includes enum construction, variant matching, nominal type mismatch, and diagnostic rejection of payload enums.
- Latest full workspace validation: 476 tests (4 diagnostics, 7 CLI integration, 4 CLI unit, 25 IR, 310 semantic, 58 syntax, 68 VM). Formatting, compilation, strict semantic/Phase 3 Clippy, enum/match/proof/map/closure CLI smoke tests, targeted secret scan, and whitespace checks passed. Changes remain local and uncommitted; Phase 3 is not yet accepted.

### Phase 3 CLI argument validation � 2026-12-16

- Tightened command-line argument handling: `check`, `run`, `test`, and `repl` now reject unexpected trailing arguments, print usage, and exit with status 2 rather than silently ignoring extra input.
- Added regression coverage for no extra arguments and one or multiple unexpected arguments. Windows smoke checks confirmed exit code 2 for all four commands.
- Full Windows workspace validation passed 479 tests (4 diagnostics, 8 CLI binary tests, 4 CLI library tests, 25 IR, 310 semantic, 58 syntax, and 70 VM). Formatting, workspace check, strict semantic and Phase 3 Clippy gates, and `git diff --check` passed.
- Changes remain local and uncommitted. Phase 3 remains in progress and has not been accepted.


### Phase 3 approved D015 payload enum runtime checkpoint - 2026-12-16

- Recorded D015 as owner-approved (2026-12-16) and implemented the approved representation: nominal enum identity, variant tag, ordered payload values, and IR metadata retaining named fields and concrete payload types.
- Added positional and named payload construction. Named arguments are mapped to declaration order; mixed argument styles, missing/unknown/duplicate fields, invalid arity, and wrong payload types are rejected.
- Fixed recursive enum exhaustiveness analysis: irrefutable nested pattern columns are reduced before constructor specialization, preventing unbounded recursion. Added a semantic regression and verified the recursive enum sample checks and executes to `42`.
- Added nested payload-pattern lowering with variant checks before payload extraction, guard fallback, host-boundary enum payload validation, and forward-declared non-generic enum payload type support. Payload-bearing variants used without constructor arguments are rejected.
- Added `examples/phase3-enum-payloads.astra`; its `main` returns `42`, and its `sample` function prints as `Message.Text("answer", 42)`.
- Fresh Windows validation passed 488 workspace tests (4 diagnostics, 8 CLI integration, 4 CLI unit, 25 IR, 311 semantic, 58 syntax, and 78 VM). Formatting, workspace check, strict semantic and Phase 3 Clippy gates, `git diff --check`, and targeted secret scan across 62 repository files passed. All six Phase 3 examples passed CLI check/run; the proof source test passed.
- Generic enum runtime lowering, optional-pattern runtime support, map iteration, and the remaining language/runtime phases are still incomplete. Phase 3 remains in progress and awaits owner review; no Phase 3 commit or push has been made.


### Phase 3 approved D020 generic record runtime checkpoint - 2026-12-16

- Recorded D020 as owner-approved (2026-12-16). Generic record declarations are retained as templates and concrete instantiations receive distinct nominal identities such as `Box<Int>` and `Box<Str>`.
- Generic record constructors infer type arguments from named field values, including nested list/map/tuple field shapes. Field metadata is specialized with concrete substituted types and stored in declaration order; constructors remain named-only. Constructors without field evidence require a concrete contextual type, including explicitly typed field-free generic records.
- Added generic record instantiation for function parameter/return types and annotated locals. Runtime field projections and function argument boundaries preserve the concrete identity. Iterative host-boundary validation rejects mismatched generic identities, field counts, and substituted field types.
- Added regression coverage for primitive generic fields, collection-valued fields, two distinct concrete instantiations in one function, chained record-field inference, function parameter boundaries, contextual field-free construction, conflicting field inference, and malformed host-provided generic record values.
- Fresh Windows workspace validation passed 519 tests (4 diagnostics, 8 CLI integration, 4 CLI unit, 30 IR, 311 semantic, 58 syntax, and 104 VM). Formatting, workspace compilation, strict semantic and Phase 3 Clippy gates, all nine example CLI checks, generic enum/record example execution, `git diff --check`, and targeted secret scanning across 65 repository files passed. Changes remain local and uncommitted; Phase 3 has not been accepted.

### Phase 3 approved D021 nested generic record composition checkpoint - 2026-12-16

- Recorded D021 as owner-approved (2026-12-16). Generic record metadata now retains concrete generic arguments in addition to ordered, substituted field metadata.
- Added recursive instantiation for nested generic record field types, including collection-wrapped arguments such as `Envelope<T> { payload: Box<List<T>> }`. Nested generic record identity is preserved; nested-value inference follows concrete generic arguments rather than guessing from a nested record's field layout.
- Placeholder metadata is installed before recursively lowering fields, allowing recursive generic declarations such as `Node<T> { next: Node<T> }` to resolve without unbounded instantiation.
- Added IR regressions for nested generic composition and recursive metadata. Added `examples/phase3-nested-generic-records.astra`, which validates a nested `Envelope<Int>` value through a typed function boundary and returns `42`.
- Fresh Windows workspace validation passed 522 tests (4 diagnostics, 8 CLI integration, 4 CLI unit, 32 IR, 311 semantic, 58 syntax, and 105 VM). Formatting, workspace compilation, strict semantic and Phase 3 Clippy gates, `git diff --check`, all ten example CLI checks and runs, and targeted credential scanning passed. Added host-boundary coverage accepts the exact nested `Box<List<Int>>` identity and rejects a mismatched nested `Box<List<Str>>`. Changes remain local and uncommitted; Phase 3 has not been accepted.


### Phase 3 approved D016 runtime record checkpoint - 2026-12-16

- Recorded D016 as owner-approved (2026-12-16). Record IR metadata retains declared field names and concrete types; nominal record identity and ordered field values are carried through the bytecode VM.
- Added named-only record constructors. Named fields are validated for completeness, unknown/duplicate names and types, then stored in declaration order. Positional record construction is deliberately rejected to match the current semantic checker.
- Added read-only chained field access with a bytecode guard for nominal record identity, known metadata, field count, and index. Records work as nested fields, list elements, and enum payloads; same-nominal record equality compares ordered field values.
- Added iterative host-boundary validation for record identity, field count, and recursively nested field types. Added regression coverage for valid/invalid host records, nested records, forward-declared record fields, malformed constructors, unknown fields, generic record/default rejection, and wrong-nominal bytecode projections.
- Added `examples/phase3-records.astra`. All seven Phase 3 examples passed CLI check/run; the record example returns `42`, and `make_point` prints `Point(42, "answer")`. The proof source test passed.
- Fresh Windows validation passed 498 workspace tests (4 diagnostics, 8 CLI integration, 4 CLI unit, 29 IR, 311 semantic, 58 syntax, and 84 VM). Formatting, workspace check, strict semantic and Phase 3 Clippy gates, `git diff --check`, and targeted secret scan across 63 repository files passed.
- Generic records, field-default expression evaluation, record-field mutation, map iteration, generic enum runtime lowering, optional-pattern runtime support, and other Phase 3 work remain incomplete. Changes are local and uncommitted; Phase 3 awaits owner review and has not been accepted.

### Phase 3 approved D022 optional runtime checkpoint - 2026-12-16

- Recorded D022 as owner-approved. Added a distinct IrType::Optional<T> and runtime Value::Optional, separate from user-defined generic enums, preserving optional type identity.
- Implemented Some(value) and none construction, including optional type lowering for T | none, contextual construction inside lists/maps/tuples, and Some(binding) / none match patterns. Guarded Some arms short-circuit before payload extraction; semantic exhaustiveness checks continue to reject missing optional cases and guarded arms do not count as coverage.
- Added recursive iterative host-boundary validation for present/absent optionals, including optional values nested inside lists. The CLI prints optional values as Some(value) or none.
- Added examples/phase3-optionals.astra, which checks and executes guarded Some/none matching inside lists, maps, and tuples and returns 42. Added VM regressions for Some/none execution, malformed host payload rejection, and nested collection validation.
- Fresh Windows workspace validation passed 525 tests (4 diagnostics, 8 CLI integration, 4 CLI unit, 32 IR, 311 semantic, 58 syntax, and 108 VM). Formatting, workspace check, strict semantic and Phase 3 Clippy gates, git diff --check, all eleven example CLI checks/runs, and targeted secret scanning passed.
- D022 is implemented and locally validated. Phase 3 remains in progress and has not been accepted; all changes remain local and uncommitted.
### Phase 3 approved D023 fallible runtime checkpoint - 2026-12-16

- Recorded D023 as owner-approved and implemented a distinct IrType::Fallible<T> plus runtime Value::Fallible success/error results and a message-bearing Value::Error.
- Fallible function return annotations lower to the runtime wrapper. Successful tail and explicit returns are wrapped as success values; fail accepts a Str message or a scoped Error value and returns an error result.
- Implemented the postfix ? operator for fallible expressions inside fallible functions. Success payloads are unwrapped; errors immediately return from the current function as fallible errors, including explicit-return paths.
- Implemented catch as an expression with one-time subject evaluation, success/error branching, a handler-local immutable Error binding, and result-type checking. Handler blocks support local declarations and expression tails; terminal return/fail handlers are also supported.
- Recursive iterative host-boundary validation checks successful payload types, including nested fallible values and fallible-wrapped optionals. Runtime panics (for example failed assertions) remain VM errors and are not caught by catch. The CLI prints Ok(value) and Err(message).
- Added examples/phase3-fallible.astra. CLI check passed; main returns 85; relay and error-forwarding examples display Err(unavailable). VM regression tests cover success, fail, propagation, explicit return, catch, typed Error bindings, fail forwarding, host argument validation, nested payload validation, and panic separation.
- Fresh Windows workspace validation passed 527 tests (4 diagnostics, 8 CLI integration, 4 CLI unit, 32 IR, 311 semantic, 58 syntax, and 110 VM). Formatting, workspace compilation, strict semantic and Phase 3 Clippy gates, git diff --check, all twelve example CLI checks/runs, and targeted secret scanning passed.
- Remaining D023 limits: Error currently stores a message only; cause/context chains and source-mapped stack traces are deferred. The CLI top-level unhandled-error non-zero exit policy is implemented under D025. Phase 3 remains in progress and unaccepted; changes remain local and uncommitted.

### Phase 3 approved D024 optional propagation checkpoint - 2026-12-16

- Recorded D024 as owner-approved. Added `IrExprKind::OptionalPropagate` and the `PropagateOptional` VM instruction. A present optional unwraps to its payload; absence immediately returns `Value::Optional(None)` from the current optional-returning function.
- The operand is compiled and evaluated once. Optional absence remains distinct from fallible error propagation; the existing recursive optional host-boundary validator continues to validate present payloads.
- Added VM regressions for `Some` success, `none` early return, explicit `return` propagation, and rejection of optional propagation in a non-optional function. The focused Windows regression passed.
- Fresh Windows workspace verification passed 528 tests (4 diagnostics, 8 CLI integration, 4 CLI unit, 32 IR, 311 semantic, 58 syntax, and 111 VM). Formatting, workspace compilation, strict semantic and Phase 3 Clippy gates, all twelve example CLI checks and runs, `git diff --check`, and targeted secret scanning across 44 text files passed.
- D024 is implemented and locally validated. Changes remain local and uncommitted; Phase 3 has not been accepted.

### Phase 3 approved D025 CLI fallible exit behavior checkpoint - 2026-12-16

- Recorded D025 as owner-approved. `astra run` now treats a top-level `Value::Fallible(Err(message))` as an unhandled program failure: it writes a concise message to stderr and exits 1. Successful fallible values retain the normal `Ok(value)` output and exit 0.
- The REPL `:call` command continues to display fallible errors without exiting. `astra test` remains unchanged; test blocks have unit-returning contracts and must handle fallible values explicitly.
- Added three process-level CLI regressions covering unhandled error exit status/stderr, successful result exit status/stdout, and REPL display/continued operation. All three focused tests passed on Windows.
- Fresh Windows workspace validation passed 531 tests (4 diagnostics, 8 CLI integration, 3 D025 CLI integration, 4 CLI unit, 32 IR, 311 semantic, 58 syntax, and 111 VM). Formatting, workspace compilation, strict semantic and Phase 3 Clippy gates, all twelve example CLI checks/runs, `git diff --check`, and targeted secret scanning across 45 text files passed.
- D025 is implemented and locally validated. Changes remain local and uncommitted; Phase 3 has not been accepted.
### Phase 3 approved D026 mutable record-field assignment checkpoint - 2026-12-16

- Recorded D026 as owner-approved. Direct assignment to a declared field (point.x = value) is supported only when the root record is held in a mutable local (var). Semantic checking and IR lowering enforce mutability, field existence, and exact field type compatibility.
- Added a dedicated RecordSet IR statement and VM instruction. The VM preserves nominal record identity and declaration-order storage, validates the existing record and replacement value against concrete metadata, and updates only the selected field. Generic record instantiations are supported. Immutable bindings, unknown fields, incompatible types, and nested field paths are rejected; record values remain value-owned.
- Added VM regressions for direct and generic field updates and rejection of immutable, wrong-type, unknown-field, and nested-path assignments. Focused tests pass. Fresh Windows validation passed all 533 workspace tests (4 diagnostics, 8 CLI integration, 3 D025 CLI integration, 4 CLI unit, 32 IR, 311 semantic, 58 syntax, and 113 VM). Formatting, workspace check, strict semantic and Phase 3 Clippy gates, git diff --check, all thirteen example CLI checks/runs, and targeted secret scanning across 50 tracked files passed.
- Phase 3 remains in progress, unaccepted, and uncommitted.

### Phase 3 approved D027 record field defaults checkpoint - 2026-12-16

- Recorded D027 as owner-approved. Record fields may now declare pure compile-time defaults evaluated during IR lowering with a bounded evaluator. Supported constants include literals, grouped expressions, unary operations, checked integer arithmetic, comparisons, and boolean operations; names, calls, effects, and unsupported constructs are rejected.
- Named constructors may omit defaulted fields, explicit values override them, and the runtime record remains declaration-ordered. Missing required fields, duplicate/unknown fields, mixed or positional arguments, and mismatched values are rejected.
- Generic record defaults are validated against concrete substituted field types. Default expressions also contribute generic inference evidence when omitted fields provide the only type evidence. Defaults are typed constants, not runtime initializer code.
- Added examples/phase3-record-defaults.astra. CLI check succeeded and run returned 84. Added IR, semantic, and VM regression tests.
- D027 implementation passed the complete current Phase 3 local validation gate: 537 workspace tests, formatting, workspace check, strict semantic and Phase 3 Clippy gates, all fourteen example CLI checks/runs, whitespace validation, and targeted secret scanning across 48 source/config/docs files. Phase 3 remains unaccepted and uncommitted pending owner review.

### Phase 3 D028 string interpolation validation - 2026-12-16

- D028 is owner-approved and implemented. Ordinary quoted strings parse `{expression}` segments, evaluate each segment once in source order, and concatenate deterministic `Str`, `Int`, `Float`, and `Bool` display values. Escaped `{{` / `}}` produce literal braces; raw and triple-quoted strings remain non-interpolating. Unsupported interpolation value types are rejected during semantic checking.
- The parser scans nested expression braces while ignoring braces inside embedded strings and nested blocks. Quote normalization preserves byte offsets and does not inject whitespace into embedded string values. Regression coverage verifies nested conditional expressions, embedded brace strings, left-to-right single evaluation, scalar formatting, escaped braces, malformed delimiters, and unsupported types.
- Fresh Windows workspace validation passed 548 tests (4 diagnostics, 11 CLI integration, 4 CLI unit, 34 IR, 312 semantic, 63 syntax, and 120 VM). `cargo fmt --all -- --check`, `cargo check --workspace`, strict semantic and Phase 3 Clippy gates, and `git diff --check` passed. All fifteen `.astra` examples passed both `astra check` and `astra run`; the new interpolation example printed `Hello Astra! Version 3; ready=true; braces={ok}`.
- D028 is implemented and locally validated. Phase 3 remains in progress; full Phase 3 acceptance and publication are not claimed.


### Phase 3 approved D029 runtime allocation-byte budget - 2026-12-16

- Recorded D029 as owner-approved. The VM now has a configurable cumulative per-run allocation-byte budget, defaulting to 64 MiB, with `with_allocation_byte_limit` for tests and embedders. Exceeding the budget returns `VM allocation byte limit exceeded`.
- Added deterministic estimates for VM-created string literals and interpolation outputs, list/tuple backing storage, map entries, map growth through mutable bindings, and map-iteration snapshots. `VmRunStats::allocation_bytes` reports the cumulative estimated bytes admitted during the run. The estimate is a resource guard, not allocator-exact or live-heap accounting; host-created values and arbitrary clone/mutation allocations are not comprehensively measured.
- Added exact-boundary and over-budget tests for strings and collection storage, plus a result-discarding test confirming tracked collection containers are released after an allocation-budget failure.
- Fresh isolated Windows workspace validation passed 549 tests (4 diagnostics, 11 CLI integration, 4 CLI unit, 34 IR, 312 semantic, 63 syntax, and 121 VM). `cargo fmt --all -- --check`, `cargo check --workspace -j 1`, and strict VM Clippy passed. The isolated target directory avoided a transient linker file-lock issue in the default target directory.
- D029 is implemented and locally validated. Phase 3 remains in progress; complete heap accounting, allocator-exact measurement, host allocation tracking, cycle collection, and Phase 3 acceptance remain outstanding. Changes remain local and uncommitted.


### Phase 3 approved D030 source-mapped runtime diagnostics - 2026-12-16

- Recorded D030 as owner-approved and implemented. Bytecode functions retain source spans aligned with instructions. The VM attaches the innermost active source span to runtime failures and accumulates function frames, including caller call-site spans, as recursive calls unwind.
- The CLI prints the runtime error, source file, one-based line/column, and ordered call stack. REPL execution and `astra test` failures also use source-aware runtime formatting. Expected `T!` values remain separate from VM panics and retain the D025 unhandled-fallible behavior.
- Added VM coverage for exact failing-expression spans and nested call frames, plus a process-level CLI test for location and caller order.
- Fresh isolated-target Windows validation passed 551 workspace tests (4 diagnostics, 12 CLI integration, 4 CLI unit, 34 IR, 312 semantic, 63 syntax, and 122 VM). `cargo check --workspace -j 1`, strict VM/CLI Clippy, `cargo fmt --all -- --check`, and `git diff --check` passed. All fifteen `.astra` examples passed both CLI check and run.
- Source mapping currently identifies the enclosing lowered statement/expression region, not token-level positions for every synthetic instruction. Error cause/context chains, allocator-exact heap accounting, and full Phase 3 acceptance remain outside this decision. Changes remain local and uncommitted.


### Phase 3 approved D031 structured fallible errors - 2026-12-16

- D031 was approved by the project owner. Runtime errors now use public `ErrorValue` objects with a message and optional nested cause. Hosts can construct roots with `new`, nested errors with `with_cause`, and inspect via `message()` / `cause()`.
- `fail Str` creates a root error. `fail Error`, postfix `?`, and `catch` preserve the complete value and cause chain. Concise default display prints the outer message only. VM panics remain separate and are not caught by `catch`.
- Added regression coverage for nested host-created errors, `fail Error` forwarding, nested-cause propagation through postfix `?`, intact `catch` bindings, and concise display. The focused regression passed. Fresh isolated-target Windows workspace validation passed 552 tests (4 diagnostics, 8 CLI integration, 3 D025 integration, 1 D030 integration, 4 CLI unit, 34 IR, 312 semantic, 63 syntax, and 123 VM). Workspace check, strict VM/CLI Clippy, formatting, and `git diff --check` passed.


### Phase 3 approved D032 lexical defer execution - 2026-12-16

- D032 approved by the project owner. The IR now preserves explicit lexical `Scope` nodes for scoped statements, conditional branches, and loop bodies, and lowers `defer` expressions into a dedicated `Defer` node without evaluating them at registration. IR analyses traverse the new scope nodes.
- The VM compiler emits explicit `ScopeEnter` and `ScopeExit` instructions. Deferred expressions compile into out-of-line bytecode and register without evaluation. The interpreter executes deferred bytecode in LIFO order against the local frame as it exists at cleanup time. Cleanup runs on normal lexical-scope exit, function return, fallible/optional `?` propagation, and loop-body `break`/`continue` jumps; loop compilation tracks lexical depth and emits the necessary scope exits before those jumps.
- Added regression tests for deferred execution, LIFO ordering, updated local reads, early return, and `break`/`continue` cleanup. The focused VM suite passes 133 tests, including coverage that a deferred cleanup failure does not replace the original runtime error and a deterministic nested-scope host-panic regression.
- Runtime errors trigger cleanup for every still-active lexical scope. Cleanup continues after a deferred expression fails, while the original runtime error remains primary.
- Added panic-safe unwinding boundaries around VM execution and deferred cleanup. A host panic remains a Rust panic rather than becoming a recoverable `VmError`; pending lexical scopes are drained, cleanup continues after secondary cleanup panics, and the original panic payload is resumed. A deterministic end-to-end panic-injection regression verifies that deferred cleanup in nested scopes is attempted and the original execution panic is resumed.
- Deferred bytecode now retains an instruction-aligned source map for the deferred expression. Nested expression instructions keep their own spans, while compiler-generated instructions fall back to the enclosing expression span.
- Fresh isolated-target Windows workspace validation passed 563 tests (4 diagnostics, 12 CLI unit, 3 CLI integration, 1 runtime-diagnostics integration, 34 IR, 312 semantic, 63 syntax, and 134 VM). Workspace check, formatting, and `git diff --check` passed. Strict VM Clippy (`--no-deps`) also passed.
- Added regression coverage proving cleanup panics after a recoverable runtime error remain host panics and still drain all nested scopes. Deferred bytecode source maps now include generated branch/control-flow instructions, and the synthetic deferred function keeps its instruction/source-map lengths aligned.
- D032 implementation and validation are complete. Changes remain local and uncommitted; no commit or push was made.


### Phase 4 native Float lowering checkpoint - 2026-12-20

The opt-in LLVM backend now lowers Float literals to IEEE-754 `double`, supports Float local slots and function signatures, unary negation, arithmetic operators (`+`, `-`, `*`, `/`, `%`), and Float comparisons. Equality uses ordered-equal, inequality uses unordered-not-equal, and relational comparisons use ordered predicates. Invalid Float literals and invalid Float operator combinations return structured code-generation errors. Added `examples/phase4-native-float-proof.astra`; the LLVM CI job compares its VM result with a linked native executable. Hosted validation is pending; do not treat this checkpoint as merged or accepted until both CI jobs pass.


## Phase 4 Float operator parity extension - 2026-12-20

- Added a separate source proof for Float unary negation and `!=`, `<`, `<=`, and `>=` comparisons. Hosted LLVM CI now runs the example in the VM, emits and links a native object with Clang 23, and requires both execution results to equal 42. This extends coverage without replacing the original arithmetic and `>` proof.


### Phase 4 Float function-call parity extension - 2026-12-20

- Added an end-to-end VM/native proof that passes Float values through a typed function parameter and return value, then combines Float division. The LLVM 23 CI job checks both VM output and the linked native executable return code. This expands runtime ABI and operator coverage while keeping unsupported language constructs explicitly out of scope.
\n\n### Phase 4 LLVM Float lowering regression tests - 2026-12-20\n\n- Added LLVM backend unit coverage that constructs typed Float IR directly and verifies arithmetic, unary negation, ordered comparison, Float phi nodes, and Float remainder instruction emission. The `frem` regression is deliberately backend-only because the VM currently rejects Float remainder at runtime; it does not claim VM/native parity for that operation.\n

### Phase 4 VM Float remainder parity checkpoint - 2026-12-20

- Implemented Float % in the VM using Rust's IEEE-754 floating remainder operation, aligning execution with the LLVM backend's frem instruction. Regression coverage checks positive and negative dividend signs and confirms a zero divisor yields NaN.
- At this checkpoint, Float remainder compound assignment was not yet supported; the later Phase 4 compound-assignment extension adds `%=` with VM/native parity. This historical entry records the narrower binary-remainder milestone.


### Phase 4 checked integer division/remainder - 2026-12-20

- PR #12 merged as `7708aa83d9e4710a70483e72d3388672d3440e78` after hosted CI run `50633240755` passed both workspace validation and LLVM 23 native validation.
- Native signed `/`, `//`, and `%` lowering checks for a zero divisor and the signed overflow pair `i64::MIN` with `-1` before emitting `sdiv`/`srem`; invalid operands branch to `llvm.trap` and `unreachable`.
- The backend regression verifies all three integer operations contain the guard structure. This avoids LLVM undefined/poison arithmetic, but the native backend still traps instead of returning the VM's structured checked-arithmetic diagnostic because a shared runtime-error ABI is not implemented.
- Added `examples/phase4-native-integer-div-rem-proof.astra` and LLVM CI VM/native execution parity coverage for positive and negative integer quotients and remainders. Phase 4 remains in progress; no phase acceptance or release is claimed.


### Phase 4 LLVM statement-level conditional control flow checkpoint - 2026-12-20

- Added LLVM lowering for statement-level `if` nodes and nested conditional branches. Branch-local `let` slots are discovered recursively; `Scope` bodies are traversed; terminated branches do not incorrectly branch into merge blocks, and one-sided early returns preserve the live fallthrough path.
- Added backend regressions for nested two-sided early returns and one-sided early return with a continuing path. PR #15 passed hosted workspace validation and LLVM 23 native validation on run `50634383605`, then merged to `main` as `08a6e5a6f37d76cf5320f279c9e59ec663866c94`. Phase 4 remains in progress; no release is claimed.


## Phase 4 native runtime diagnostic parity — 2026-12-20

- PR #49 (`feat(llvm): align native arithmetic failure diagnostics`) merged to `main` as `f9ae14977f502cb75975e9a5c941fc5a8b600076`.
- Introduced versioned native failure-reporting contract `RuntimeFailureAbiV1` and stable categories: assertion failure (1), integer overflow (2), and division by zero (3).
- Native assertion failures, signed add/subtract/multiply/negation overflow, signed integer division/remainder overflow, integer `//` and `%` by zero, and Int/Float `/` by zero now report VM-compatible error text/category, primary source location, and exit status 1 when source metadata is available.
- VM integer division/remainder now distinguish division by zero from signed overflow. VM bytecode instruction spans retain expression-level source locations so differential diagnostics point to the failing expression rather than only the enclosing statement.
- Hosted main validation: run [50653479439](https://github.com/ram1234598766-dotcom/Astra-Programming-Lang/actions/runs/50653479439) passed both `validate` and `llvm-native`; the run includes formatting, workspace checks/tests, Clippy, whitespace and credential-pattern scans, LLVM 23.1.8 validation, and native VM-parity proofs.
- **Remaining limitation:** native diagnostics report the primary failing source location only. The scalar native backend does not maintain or report ordered Astra-to-Astra call frames. This limitation is documented in the Phase 4 readiness report and PR #49; it is not claimed as implemented.
- Phase 4 remains in progress pending architecture-gate and owner review. No Phase 4 tag or release is created by this change.

## Phase 4 acceptance audit — 2026-12-20

**Acceptance decision:** The project owner approved D034: Phase 4 is accepted for the documented opt-in LLVM scalar backend, with primary-source-location runtime diagnostics and no native ordered call-frame tracking. This does not claim full-language native execution, a production-ready native linker, or cross-platform LLVM validation.

**Final documentation validation:** Documentation commit `dbd30e2f52865cf462f6e9e49bebe30a391dd89f` passed both jobs in GitHub Actions run [50655059174](https://github.com/ram1234598766-dotcom/Astra-Programming-Lang/actions/runs/50655059174). The workspace job passed formatting, workspace check/tests, strict semantic Clippy, whitespace validation, and credential-pattern scanning. The LLVM-native job passed LLVM 23.1.8 feature checks, backend tests, native Clippy, object linking, and the VM/native proof suite.

| Acceptance evidence | Result |
|---|---|
| Workspace formatting, compilation, tests, strict Clippy | Passed in merged-main validation run [50653479439](https://github.com/ram1234598766-dotcom/Astra-Programming-Lang/actions/runs/50653479439) |
| Patch whitespace and credential-pattern scan | Passed in run 50653479439 |
| LLVM 23.1.8 feature checks, backend tests, native Clippy | Passed in run 50653479439 |
| Native object linking and VM/native source proof suite | Passed in run 50653479439 |
| Runtime failure parity (category/message, exit status, primary source location) | Passed for assertion, signed arithmetic overflow, signed division/remainder overflow, and Int/Float division by zero |
| Fresh Windows workspace validation | Passed: 586 tests, formatting, check, strict Clippy, secret-pattern scan, diff check, and four Phase 4 VM proof programs; Windows LLVM 23.1.8 unavailable and not claimed |

The exact native toolchain validation is Linux-hosted with LLVM 23.1.8 and Clang 23.1.8. Native diagnostics report the primary failing source location only. The VM continues to provide ordered call frames; the native scalar backend does not. See [D034](DECISIONS.md) and the [Phase 4 readiness report](docs/PHASE4-READINESS-REPORT.md).

**Release gate:** The accepted Phase 4 scope does not itself create a version tag or binary release. A final post-documentation main validation must pass both CI jobs, the repository must be checked for existing tags to choose the next version correctly, and the release must be published only after those checks. No release has been created by this status update.


## Phase 4 preview distribution — 2026-12-20

- Added tag-triggered Windows x64 preview release automation in `.github/workflows/release.yml`. It runs formatting and workspace tests, builds the default-feature `astra.exe`, packages the executable with README/LICENSE/CHANGELOG, generates `SHA256SUMS.txt`, and publishes a prerelease.
- Published [Phase 3 preview v0.0.1](https://github.com/ram1234598766-dotcom/Astra-Programming-Lang/releases/tag/v0.0.1) and [Phase 4 preview v0.0.2](https://github.com/ram1234598766-dotcom/Astra-Programming-Lang/releases/tag/v0.0.2). Each release includes `astra-windows-x86_64.zip` and `SHA256SUMS.txt`.
- The first v0.0.2 Windows run exposed a race in two tests sharing `PANIC_INSTRUCTION_COUNT`. PR #50 added a test-only mutex to serialize those tests; PR validation run [50656066775](https://github.com/ram1234598766-dotcom/Astra-Programming-Lang/actions/runs/50656066775) passed both jobs. PR #50 merged as `13e0632f93443cfccd5897cf1a5cd4254e40df87`; post-merge main validation run [50656201187](https://github.com/ram1234598766-dotcom/Astra-Programming-Lang/actions/runs/50656201187) passed both jobs.
- Repointed the unpublished v0.0.2 tag to the validated merge commit and reran the Windows release workflow. Run [50656353022](https://github.com/ram1234598766-dotcom/Astra-Programming-Lang/actions/runs/50656353022) passed tagged workspace tests, Windows x64 build, packaging, checksum generation, and release publishing.
- Release binaries use default CLI features and do not include the optional LLVM backend. No macOS/Linux archive or signed installer is published yet. Phase 4 remains accepted only for its D034 scalar backend scope.

## Phase 5 implementation - architecture approved

- Phase 5 is defined by `ARCHITECTURE.md` §13 as optimisation and cycle collection, with measured benchmarks and cycle/memory stress tests required before acceptance.
- The project owner approved D002 (task-local non-atomic COW plus atomic cross-task handles) and the D035 separate Shared graph/arena cycle-collection direction on 2026-12-28. The detailed collector mechanics are owner-approved in [D036](docs/PHASE5-SHARED-DESIGN.md) and are being implemented in staged runtime and source-language slices.
- [The Phase 5 implementation plan](docs/PHASE5-PLAN.md) records the approved ownership contract, staged sequence, acceptance criteria, and non-goals. [The baseline report](docs/PHASE5-BASELINE.md) records five-run Windows pre/post-COW clone measurements.
- Initial task-local COW is implemented: `Tracked<T>` stores `Rc<T>`, clone shares backing storage, and mutation detaches with `Rc::make_mut`. Direct, nested, map, set, and tuple value-isolation tests pass; `astra-vm` now passes 152 tests.
- Clone-only cost is effectively size-independent after COW; mutation detaches and remains comparable to the prior deep-copy path. Broader VM workloads are still needed. The host-facing Shared/Weak runtime and bounded quiescent collector are implemented; source-level Shared construction and snapshot reads via `Shared.get()` are now wired, while mutating Shared methods and Weak runtime values remain open. Cross-task synchronization and concurrent collection safety are not claimed.

## Phase 5 preview release

- Owner acceptance: 2026-12-28.
- Published [Astra v0.0.3 preview](https://github.com/ram1234598766-dotcom/Astra-Programming-Lang/releases/tag/v0.0.3) from merged main commit 4bb57cd21ffea0923559a94ee789fb4394c1410e.
- Release workflow run [52273448018](https://github.com/ram1234598766-dotcom/Astra-Programming-Lang/actions/runs/52273448018) passed tagged workspace validation, Windows x64 CLI build, packaging, checksum generation, and GitHub publishing.
- Published astra-windows-x86_64.zip and SHA256SUMS.txt. Downloaded archive SHA256 independently matched the manifest: 4d4f9a750302405356c11a54ecf7d816688d92af696b4919a62632433ea36b87.
- Phase 5 scope is complete. Quiescent-only collection and deferred Phase 8 scheduler-wide synchronization remain documented boundaries.
