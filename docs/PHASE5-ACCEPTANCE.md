# Phase 5 acceptance audit

**Audit date:** 2026-12-28  
**Status:** In progress; not accepted or released.

## Gate matrix

| Gate | Result | Evidence and boundary |
|---|---|---|
| Architecture approvals | Pass | D002, D035, and D036 approved; implementation follows the task-local COW and quiescent Shared/Weak graph design. |
| Task-local COW semantics | Pass | Clone isolation and nested mutation regression tests pass. Rc<T> is confined to task-local collection values. |
| COW performance evidence | Pass | docs/PHASE5-BASELINE.md records before/after five-sample measurements at 16, 1,024, and 65,536 elements. Clone-only becomes size-independent; clone-then-mutate still pays for detach. |
| Shared/Weak ownership | Pass | Strong/weak ownership, last-strong behavior, weak non-ownership, nested edges, stale weak handles, arena drop, and Send + Sync handle types are covered by host-runtime tests. |
| Cycle collector correctness | Pass for tested shapes | Self, two-node, long branching, rooted/unrooted, mixed components, nested edges, budget deferral, repeated collection, and panic-unwind paths are covered. Collection requires a quiescent safe point. |
| Source-language integration | Pass for current API | Shared(value), get, set, update, downgrade, and Weak.upgrade lower through semantic analysis, typed IR, and VM bytecode. CLI tests cover callback captures and update-version conflicts. |
| Collector performance evidence | Pass for measured ring graphs | docs/PHASE5-BASELINE.md records five raw samples at 16, 256, 1,024, and 4,096 nodes, including examined/reclaimed counters. No arbitrary-graph pause guarantee is claimed. |
| Repeated stress | Pass | All 20 focused Shared/Weak tests passed in three repeated debug runs and three repeated release runs. |
| Workspace quality gates | Pass | 615 workspace tests, formatting, workspace check, strict Clippy for semantic analysis/VM/CLI, whitespace checks, credential scan, and hosted workspace plus LLVM-native CI passed. |
| Sanitizer / interpreter memory diagnostics | Pending | The available Windows toolchain is stable-only; Miri is not installed and no sanitizer run was available in this environment. Do not treat repeated tests as a substitute for sanitizer evidence. |
| Cross-task concurrency | Explicitly deferred | Phase 8 scheduler-wide quiescence/barrier is not implemented. No concurrent collector safety is claimed. |

## Known limitations

- The source language has no explicit strong-handle release operation. Stale weak-upgrade behavior is therefore verified by host-runtime tests rather than a source-level drop test.
- Cycle collection is caller-coordinated and quiescent-only. It must not run concurrently with graph mutation.
- The cycle benchmark measures unreachable ring graphs. Other graph shapes have correctness tests but no equivalent timing matrix.
- Allocation byte counters remain estimates, not allocator-exact heap measurements.
- No macOS/Linux native expansion or signed installer work is included in Phase 5.

## Remaining acceptance work

1. Run Miri, AddressSanitizer, or an equivalent memory diagnostic in an environment/toolchain that supports it.
2. Review the remaining limitations and the measured evidence against the approved Phase 5 architecture.
3. Only then decide whether Phase 5 is accepted and eligible for its next preview release.
