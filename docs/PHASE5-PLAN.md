# Phase 5 Implementation Plan: Runtime Ownership, Cycle Collection, and Measured Optimisation

**Status:** Approved for implementation by the project owner on 2026-12-28.
**Baseline:** Phase 4 accepted on 2026-12-20 under D034.
**Architecture gate:** Phase 5 is the optimisation/cycle-collector milestone in `ARCHITECTURE.md` §13.

## 1. Purpose and boundaries

Phase 5 should turn the current VM's basic collection lifetime accounting into a principled ownership implementation, establish a safe `Shared<T>` / `Weak<T>` runtime contract, and improve performance only where repeatable measurements identify a bottleneck.

This plan records the implementation status of task-local COW and the initial Shared/Weak host runtime. It does not claim that source-level Shared/Weak lowering or concurrent cycle collection exists. It does not implement task scheduling, add FFI, or broaden the Phase 4 LLVM backend. Concurrency semantics beyond the host-handle ownership boundary remain in Phase 8.

## 2. Current baseline discovered in `main`

The original Phase 4 `main` baseline had the following relevant properties:

- `astra-vm::Value` stores lists, maps, sets, and tuples in `Tracked<T>` wrappers around owned `Vec` / `BTreeMap` / `BTreeSet` values.
- Cloning `Tracked<T>` clones the underlying collection value. The wrapper's `Arc<AtomicIsize>` is an allocation-lifetime counter; it is not shared collection storage and does not provide copy-on-write semantics.
- `VmRunStats` reports instructions, admitted collection elements, live collection-container counts, and estimated allocation bytes. The byte estimate is intentionally not allocator-exact.
- `Shared` and `Weak` were recognised in a small semantic built-in-name set but initially had no executable VM representation. The current Phase 5 branch now adds a host-facing runtime representation; source-language lowering is still pending.
- The architecture already recommends two ownership domains: task-local non-atomic COW values, and atomic cross-task handles. It also says ordinary values must not require global tracing and that the concrete `Shared` collector algorithm must be reviewed before implementation.

These observations are the starting point, not a performance result. The initial pre/post-COW measurements are recorded in [PHASE5-BASELINE.md](PHASE5-BASELINE.md); broader workload coverage remains a Phase 5 task.

## 3. Approved ownership contracts and implementation constraints

### D002 approval: ownership domains

The project owner approved D002 as documented in `DECISIONS.md` on 2026-12-28. The implementation must preserve this contract:

1. Ordinary task-local value containers use non-atomic reference counts and copy-on-write mutation.
2. Mutation may reuse storage only when uniquely owned; otherwise it detaches before writing.
3. `Shared<T>` and other explicitly cross-task handles use atomic ownership.
4. A non-thread-safe local COW pointer never crosses a task boundary; immutable transfer uses a safe copied/frozen representation.

### D035 approved direction: Shared graph and cycle-collection contract

**Approved direction:** keep cycle tracking isolated to `Shared` allocations. Ordinary lists/maps/sets/tuples and records must not enter a global tracing heap merely because they are copied.

The approved D036 implementation must preserve these invariants:

- Every shared allocation has a stable identity and generation so stale weak handles cannot upgrade after reclamation or slot reuse.
- Strong and weak ownership are distinct. Weak references do not keep payloads alive; upgrade succeeds only while a live strong owner exists.
- Strong edges from one shared allocation to another are visible to the collector. Edge insertion, replacement, and removal update the graph accounting.
- A cycle is reclaimed only when the candidate component has no external strong roots. Acyclic values retain prompt ordinary drop behavior.
- Collection runs only at documented safe points. The implementation must state how mutation/clone/drop races are excluded during a collection pass. Do not claim concurrent collection until the synchronization protocol is implemented and stress-tested.
- Collection work is bounded or incrementally budgeted. The runtime exposes enough statistics to test pause/work bounds and reclaimed-node counts.
- Destruction is deterministic with respect to the documented contract; the collector must not invoke arbitrary user code while holding its graph lock.

Candidate algorithms to compare in the D035 review:

| Candidate | Advantages | Risks |
|---|---|---|
| Separate Shared arena with explicit strong/weak counts and trial deletion at safe points | Isolates tracing to Shared graphs; permits stable IDs, weak handles, and measurable work budgets | Requires precise graph-edge accounting and a safe-point synchronization protocol |
| Arc-style atomic strong/weak counts plus a registry and trial deletion | Reuses familiar atomic ownership mechanics | Internal Arc edges can keep cycles alive; collection races with concurrent clone/drop unless all relevant operations participate in a synchronization protocol |
| Whole-heap tracing | Conceptually simple reachability model | Violates the architecture preference that ordinary values avoid global tracing and broadens the collector's root set substantially |

The project owner approved the separate Shared graph/arena direction and the detailed D036 node, payload, synchronization, root, and collection protocol on 2026-12-28. Approval does not waive the remaining stress-test and acceptance evidence.

## 4. Implementation sequence and stage status

### 5.1 Reproducible performance baseline

- Add benchmark cases for scalar arithmetic/calls, closure calls, list clone/read/mutate, map lookup/insert/iteration, set membership/iteration, tuple access, and nested collection workloads.
- Separate compile time from VM execution time; include warm-up, repeated samples, median and spread, and workload sizes.
- Record CPU, OS, Rust version, profile, features, commit SHA, and exact commands with each report.
- Prefer a small dependency-free harness initially. If a benchmark framework dependency is proposed, record and approve it before adding it.
- Keep baseline results as artifacts or a checked-in report; do not use a single noisy run as evidence.

### 5.2 Task-local copy-on-write containers

**Status:** Merged to `main` in PR #52 (commit `ee2a763bc5a2650d1be298611ac5e9435a2265ad`). `Tracked<T>` uses task-local `Rc<T>` storage, clones share the backing value, and mutable access detaches through `Rc::make_mut`. Direct, nested, map, set, and tuple COW isolation tests pass; hosted workspace and LLVM-native checks passed.

This stage replaces deep-copy-on-clone collection storage with a non-atomic shared backing representation appropriate to the single-task VM. Mutation must pass through one audited uniqueness/detach boundary. Preserve value semantics for every existing operation, including nested values, iteration snapshots, equality, and allocation-budget failures.

Do not expose a local COW pointer through host APIs or allow it to cross task boundaries. Keep the existing allocation-byte budget clearly labelled as an estimate unless allocator-level accounting is separately implemented.

### 5.3 Shared and Weak values

**Status:** Initial host/runtime core implemented in `crates/astra-vm/src/shared.rs`; D036 is approved and its implementation contract is recorded in [the D036 design](PHASE5-SHARED-DESIGN.md). `Value::Shared` and `Value::Weak`, a Send+Sync `SharedValue` mirror, `SharedArena`, strong/weak handles, snapshot reads, graph-accounted replacement, version-checked updates, downgrade/upgrade, and explicit closure rejection are present. Source-level `Shared(value)` / `Weak<T>` constructor and member-call lowering are not yet connected to the executable AST/IR/VM path.

### 5.4 Cycle collector

**Status:** Initial quiescent host/runtime collector implemented. It uses explicit incoming/outgoing graph metadata, checked external-root accounting, an all-or-defer node+edge budget, dead-node marking, payload detachment outside the graph lock, and arena-drop cycle cleanup. Fifteen focused tests currently pass. Longer/branching randomized graphs, panic/unwind paths, repeated stress runs, and collection-latency measurements remain before acceptance.

### 5.5 Measured optimisation

Use the baseline to select a small number of hot paths. Each optimisation must have a correctness regression, before/after measurements, and an explanation of its memory/latency trade-off. Avoid broad rewrites or speculative micro-optimisations. Keep debug/diagnostic builds available for invariant checking.

## 5. Acceptance criteria

Phase 5 is not complete until all of the following are demonstrated:

### Ownership and value semantics

- Cloning a COW container is cheap relative to deep-copy baseline for representative large values, while reads preserve values.
- Mutating one clone never changes another clone; nested collection mutation obeys the same rule.
- Unique-owner mutation avoids an unnecessary detach; multi-owner mutation detaches exactly once at the required boundary.
- Host-created/untracked values, VM-created values, and budget-exhaustion paths have documented and tested ownership behavior.
- No local non-atomic pointer crosses a task boundary.

### Shared / Weak correctness

- Strong clone/drop counts, weak downgrade/upgrade, last-strong-owner behavior, and stale-generation rejection are tested.
- Self-cycles, two-node cycles, longer cycles, branching graphs, and mixed cyclic/acyclic components are tested.
- Externally rooted cycles survive; unreachable cycles are reclaimed; acyclic nodes are released without waiting for a global collection.
- Edge replacement/removal, nested payloads, error paths, and host panic/unwind paths do not leak or double-free nodes.
- Repeated collection is idempotent. Collection work and pause bounds are measured against configured graph sizes.
- Concurrency tests are required for any operation advertised as cross-task safe. If Phase 8 scheduling is not yet available, Phase 5 must state this limitation and must not claim concurrent collector safety.

### Performance and memory evidence

- Baseline and post-change results use the same workloads, machine, toolchain, flags, and sampling method.
- Reports include raw measurements and spread, not only percentage claims.
- No material regression is hidden by aggregating unrelated workloads.
- Allocation/live-node accounting reconciles expected ownership release in deterministic stress tests; estimated byte counters are not described as exact heap size.

### Quality gates

- Full workspace formatting, check, tests, and strict Clippy pass.
- Dedicated ownership/cycle stress tests pass repeatedly and under the available sanitizers or equivalent memory diagnostics.
- Existing Phase 3 and Phase 4 proof suites remain green; Phase 4 VM/native parity is unchanged.
- Credential-pattern scan and `git diff --check` pass.
- README, STATUS, CHANGELOG, decision log, and this report agree on the exact implemented subset and limitations.

## 6. Explicit non-goals for Phase 5

- Task scheduler, channels, parallel loops, or full concurrency runtime (Phase 8).
- Cross-platform native/LLVM expansion or broader language coverage.
- Whole-program tracing of ordinary value containers.
- Claims of allocator-exact memory accounting unless a real allocator/accounting layer is added and validated.
- Performance claims without reproducible before/after evidence.

## 7. Approval record and remaining engineering gates

D002, D035, and D036 were approved by the project owner on 2026-12-28. PR #52 merged task-local COW. PR #53 merged the approved Shared/Weak design. The current branch implements the initial host/runtime Shared/Weak and quiescent collector core. Source-level lowering and broader stress/latency acceptance remain open; concurrent collector safety is not claimed.

## Execution status update — 2026-12-28

This section supersedes the proposal-only and approval-prerequisite wording above. The project owner approved D002, D035, and D036 on 2026-12-28.

- **Baseline and workload matrix:** complete. The original deep-copy baseline and post-COW measurements are recorded in docs/PHASE5-BASELINE.md. The identical VM workload harness now covers scalar loops, closure calls, List clone/read/mutate, Map lookup/insert/iteration, Set membership/iteration, Tuple access, and nested collection mutation at pre-COW and post-COW revisions. Raw samples and medians are retained.
- **Task-local COW:** complete and merged in PR #52. Ordinary collection values use task-local Rc-backed COW storage; nested and clone-isolation tests pass.
- **Shared/Weak runtime:** complete and merged in PRs #53 and #54. D036's Send + Sync host representation, strong/weak ownership, graph edge accounting, versioned updates, and bounded quiescent collector are implemented.
- **Source integration:** complete and merged in PRs #55 through #58. Source syntax supports Shared(value), get, set, update(callback), downgrade, and Weak.upgrade. CLI tests cover callback captures and update conflicts.
- **Cycle-collector measurement:** complete and merged in PR #59. The release benchmark records five raw ring-cycle samples at 16, 256, 1,024, and 4,096 nodes, including examined/reclaimed counters.
- **Memory diagnostics:** focused Miri run passed all 20 Shared/Weak host-runtime tests using nightly 1.103.0 on x86_64-pc-windows-msvc. Three repeated debug and three repeated release stress passes also passed all 20 tests.
- **Workspace quality:** 615 workspace tests pass; formatting, workspace check, strict Clippy for astra-sema/astra-vm/astra-cli, whitespace checks, credential scanning, and hosted workspace plus LLVM-native CI pass.
- **Boundaries:** collection remains quiescent-only. Cross-task collector safety is not claimed and remains deferred until Phase 8 supplies a scheduler-wide barrier. Source-level explicit strong-handle release is not exposed; stale weak-upgrade behavior is covered by host-runtime tests. Allocation-byte counters remain estimates.

The acceptance matrix is docs/PHASE5-ACCEPTANCE.md. The project owner accepted Phase 5 on 2026-12-28. The v0.0.3 Windows x64 preview was published from merged main commit 4bb57cd21ffea0923559a94ee789fb4394c1410e; its workflow, archive, and SHA256 manifest were verified. Phase 5 is complete for the approved scope.
