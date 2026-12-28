# Phase 5 ownership benchmark report

**Environment:** Windows 11 Home Single Language build 26300; Intel Core Ultra 5 125H (18 logical processors); 15.4 GiB RAM; `rustc 1.99.1 (58cf8f9c3 2026-10-13)`; Cargo 1.99.1; `x86_64-pc-windows-msvc`.

**Profile and command:** optimized default release profile, `cargo bench -p astra-vm --bench ownership`.

**Sampling:** five independent process invocations per implementation. Each case warms up for up to 100 iterations, retains all measured clones until the timer stops (preventing clone/drop cancellation), then drops the retained values. Reported values are median and min–max spread across five samples.

## Before and after task-local COW

The benchmark uses `Tracked<Vec<Value>>` with integer values. It measures clone-only and clone-then-mutate (write to element zero). Pre-COW source is the `main` implementation at `b5b3b32d6e4bce5b8002b1f6b833b60c7903b43d`; post-COW source uses task-local `Rc<T>` backing and `Rc::make_mut`.

| Elements | Pre-COW clone median (range), ns/op | COW clone median (range), ns/op | Pre-COW clone + mutate median (range), ns/op | COW clone + mutate median (range), ns/op |
|---:|---:|---:|---:|---:|
| 16 | 813.0 (720.8–903.6) | 3.6 (3.2–3.9) | 814.1 (674.7–874.4) | 856.9 (661.2–913.0) |
| 1,024 | 50,751.3 (47,602.4–52,153.8) | 4.9 (4.1–8.8) | 46,698.2 (43,664.2–50,892.4) | 43,876.6 (33,484.1–48,362.8) |
| 65,536 | 2,332,085.0 (2,139,325.0–2,576,556.0) | 3.5 (2.0–5.0) | 2,341,236.0 (2,182,168.5–2,646,373.5) | 2,179,956.0 (1,910,022.0–2,288,959.0) |

## Interpretation

- Clone-only is now effectively constant-time with respect to collection length in this microbenchmark: it clones a local reference-counted handle rather than copying the collection buffer.
- The COW clone readings are only a few nanoseconds and approach the timer's practical resolution. Treat the shape of the result (size-independent handle clone) as stronger evidence than an exact speedup multiplier.
- Clone-then-mutate pays for detachment when the backing storage is shared. Its measured cost remains in the same range as the previous deep-copy clone-and-write path; it is not expected to be constant-time.
- The 16-element mutate result is slightly slower after COW, while larger cases are comparable or somewhat faster. The five-run ranges overlap; this microbenchmark does not establish a universal mutation speedup.
- This harness isolates ownership mechanics. It does not cover VM bytecode throughput, map/set operations, allocator-exact bytes, cross-task handles, or cycle collection. Additional representative VM workloads remain required before Phase 5 performance acceptance.

## Reproduction

1. Use the same Windows machine and MSVC Rust toolchain listed above.
2. Run `cargo bench -p astra-vm --bench ownership` five times for each implementation.
3. Keep clone results alive until after the timed loop; do not benchmark clone-then-immediate-drop because the optimizer can cancel the reference-count operation.
4. Preserve the same source values, sizes, iteration counts, build profile, and compiler settings for both sides.
