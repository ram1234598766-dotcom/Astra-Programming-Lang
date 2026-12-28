# Phase 5 Implementation Plan: Runtime Ownership, Cycle Collection, and Measured Optimisation

**Status:** Approved for implementation by the project owner on 2026-12-28.
**Baseline:** Phase 4 accepted on 2026-12-20 under D034.
**Architecture gate:** Phase 5 is the optimisation/cycle-collector milestone in `ARCHITECTURE.md` §13.

## 1. Purpose and boundaries

Phase 5 should turn the current VM's basic collection lifetime accounting into a principled ownership implementation, establish a safe `Shared<T>` / `Weak<T>` runtime contract, and improve performance only where repeatable measurements identify a bottleneck.

This proposal does not claim that copy-on-write storage, shared handles, weak references, cycle collection, or an optimiser already exist. It does not expand the language syntax, implement task scheduling, add FFI, or broaden the Phase 4 LLVM backend. Concurrency semantics beyond the ownership boundary needed for safe handles remain in Phase 8.

## 2. Current baseline discovered in `main`

The Phase 4 `main` checkout has the following relevant properties:

- `astra-vm::Value` stores lists, maps, sets, and tuples in `Tracked<T>` wrappers around owned `Vec` / `BTreeMap` / `BTreeSet` values.
- Cloning `Tracked<T>` clones the underlying collection value. The wrapper's `Arc<AtomicIsize>` is an allocation-lifetime counter; it is not shared collection storage and does not provide copy-on-write semantics.
- `VmRunStats` reports instructions, admitted collection elements, live collection-container counts, and estimated allocation bytes. The byte estimate is intentionally not allocator-exact.
- `Shared` and `Weak` are recognised in a small semantic built-in-name set, but there is no corresponding `Shared` / `Weak` VM value representation or executable implementation in `astra-vm`.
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

The design review must settle these invariants before code is written:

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

The project owner approved the separate Shared graph/arena direction on 2026-12-28. The implementation still must specify and test the exact node representation, synchronization mechanism, root definition, and collection trigger; approval of the architecture does not waive those engineering proofs.

## 4. Implementation sequence and stage status

### 5.1 Reproducible performance baseline

- Add benchmark cases for scalar arithmetic/calls, closure calls, list clone/read/mutate, map lookup/insert/iteration, set membership/iteration, tuple access, and nested collection workloads.
- Separate compile time from VM execution time; include warm-up, repeated samples, median and spread, and workload sizes.
- Record CPU, OS, Rust version, profile, features, commit SHA, and exact commands with each report.
- Prefer a small dependency-free harness initially. If a benchmark framework dependency is proposed, record and approve it before adding it.
- Keep baseline results as artifacts or a checked-in report; do not use a single noisy run as evidence.

### 5.2 Task-local copy-on-write containers

**Status:** Initial implementation complete in the Phase 5 working branch. `Tracked<T>` uses task-local `Rc<T>` storage, clones share the backing value, and mutable access detaches through `Rc::make_mut`. Direct, nested, map, set, and tuple COW isolation tests pass; full workspace validation passed locally; hosted CI is pending.

This stage replaces deep-copy-on-clone collection storage with a non-atomic shared backing representation appropriate to the single-task VM. Mutation must pass through one audited uniqueness/detach boundary. Preserve value semantics for every existing operation, including nested values, iteration snapshots, equality, and allocation-budget failures.

Do not expose a local COW pointer through host APIs or allow it to cross task boundaries. Keep the existing allocation-byte budget clearly labelled as an estimate unless allocator-level accounting is separately implemented.

### 5.3 Shared and Weak values

With the D035 architecture direction approved, implement Shared/Weak only after the concrete D036 node, payload, edge-accounting, and safe-point protocol is approved. See [the D036 design proposal](PHASE5-SHARED-DESIGN.md). Keep language-visible APIs aligned with `SPEC.md`; reject unsupported payload or transfer cases explicitly rather than accepting placeholder values.

### 5.4 Cycle collector

Implement the approved algorithm with isolated graph metadata, safe-point rules, explicit collection statistics, and a configurable work budget. A failed or deferred collection must leave all still-reachable values valid. Collection must be idempotent and safe to invoke repeatedly.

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

D002 and the D035 architecture direction were approved by the project owner on 2026-12-28. Implementation proceeds in the sequence above. Exact graph/synchronization mechanics remain subject to code review, stress tests, and the Phase 5 acceptance boundary; no concurrent collector-safety claim is permitted without evidence.
