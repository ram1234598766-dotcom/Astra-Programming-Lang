# Phase 5 acceptance audit

**Audit date:** 2026-12-28  
**Status:** Accepted by the project owner; v0.0.3 Windows x64 preview published and archive checksum independently verified.

## Gate matrix

| Gate | Result | Evidence and boundary |
|---|---|---|
| Architecture approvals | Pass | D002, D035, and D036 approved; implementation follows the task-local COW and quiescent Shared/Weak graph design. |
| Task-local COW semantics | Pass | Clone isolation and nested mutation regression tests pass. Rc<T> is confined to task-local collection values. |
| COW performance evidence | Pass | docs/PHASE5-BASELINE.md records before/after five-sample measurements at 16, 1,024, and 65,536 elements plus the full scalar/closure/List/Map/Set/Tuple/nested VM workload matrix. Collection-heavy operations improve materially; focused scalar/closure follow-up confirms no repeatable regression. |
| Shared/Weak ownership | Pass | Strong/weak ownership, last-strong behavior, weak non-ownership, nested edges, stale weak handles, arena drop, and Send + Sync handle types are covered by host-runtime tests. |
| Cycle collector correctness | Pass for tested shapes | Self, two-node, long branching, rooted/unrooted, mixed components, nested edges, budget deferral, repeated collection, and panic-unwind paths are covered. Collection requires a quiescent safe point. |
| Source-language integration | Pass for current API | Shared(value), get, set, update, downgrade, and Weak.upgrade lower through semantic analysis, typed IR, and VM bytecode. CLI tests cover callback captures and update-version conflicts. |
| Collector performance evidence | Pass for measured ring graphs | docs/PHASE5-BASELINE.md records five raw samples at 16, 256, 1,024, and 4,096 nodes, including examined/reclaimed counters. No arbitrary-graph pause guarantee is claimed. |
| Repeated stress | Pass | All 20 focused Shared/Weak tests passed in three repeated debug runs and three repeated release runs. |
| Workspace quality gates | Pass | 615 workspace tests, formatting, workspace check, strict Clippy for semantic analysis/VM/CLI, whitespace checks, credential scan, and hosted workspace plus LLVM-native CI passed. |
| Sanitizer / interpreter memory diagnostics | Pass | Installed nightly 1.103.0 with Miri for x86_64-pc-windows-msvc; all 20 focused Shared/Weak tests passed under Miri on 2026-12-28. |
| Cross-task concurrency | Explicitly deferred | Phase 8 scheduler-wide quiescence/barrier is not implemented. No concurrent collector safety is claimed. |

## Known limitations

- The source language has no explicit strong-handle release operation. Stale weak-upgrade behavior is therefore verified by host-runtime tests rather than a source-level drop test.
- Cycle collection is caller-coordinated and quiescent-only. It must not run concurrently with graph mutation.
- The cycle benchmark measures unreachable ring graphs. Other graph shapes have correctness tests but no equivalent timing matrix.
- Allocation byte counters remain estimates, not allocator-exact heap measurements.
- No macOS/Linux native expansion or signed installer work is included in Phase 5.

## Acceptance decision

All implementation and quality gates for the approved Phase 5 scope pass, including the focused Miri run. The project owner accepted Phase 5 on 2026-12-28. The v0.0.3 Windows x64 preview was published from merged main commit 4bb57cd21ffea0923559a94ee789fb4394c1410e; the release workflow (run 52273448018) passed, and the downloaded archive SHA256 matched the published manifest. The documented limitations remain explicit boundaries: no concurrent cycle collection before Phase 8, no source-level explicit strong-handle release, and no allocator-exact memory claims.