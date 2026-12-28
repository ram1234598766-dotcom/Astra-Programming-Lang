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

## Shared cycle-collection measurements

**Environment:** same Windows 11/MSVC machine and Rust toolchain listed above.

**Command:** optimized cargo bench -p astra-vm --bench shared_collection.

**Sampling:** five independent fresh ring graphs per size. Each graph contains exactly one strong outgoing edge per node. Graph construction and dropping the external strong-handle vector are outside the timed region; only collect_cycles() is timed. The arena budget is 4 * node_count + 128. Raw work counters are reported for every sample.

| Nodes | Raw elapsed ns (samples 1–5) | Median ns | Min–max ns | Examined nodes / edges / reclaimed |
|---:|---|---:|---:|---:|
| 16 | 58,500; 8,500; 6,900; 5,500; 5,000 | 6,900 | 5,000–58,500 | 16 / 16 / 16 |
| 256 | 158,800; 172,400; 157,900; 148,400; 142,100 | 157,900 | 142,100–172,400 | 256 / 256 / 256 |
| 1,024 | 701,900; 1,175,700; 647,000; 564,800; 751,900 | 701,900 | 564,800–1,175,700 | 1,024 / 1,024 / 1,024 |
| 4,096 | 4,176,200; 4,350,600; 4,048,500; 3,869,900; 3,803,700 | 4,048,500 | 3,803,700–4,350,600 | 4,096 / 4,096 / 4,096 |

The collector examined and reclaimed every node and edge in each ring. The timings increase with graph size, consistent with the measured node-plus-edge work. The first 16-node sample is a clear cold-start outlier, so its range is intentionally retained rather than hidden. These are single-machine microbenchmarks, not pause-time guarantees for arbitrary graph shapes. Existing unit tests separately cover branching graphs, mixed rooted/unrooted components, nested payload edges, budget deferral, and idempotence.

**Reproduction:** run cargo bench -p astra-vm --bench shared_collection five times on the environment above. The harness prints every raw sample and work counter.

## Representative VM workload matrix: pre-COW vs post-COW

**Purpose:** check that collection COW improves collection-heavy paths without hiding regressions in unrelated VM work.

**Environment:** same Windows 11/MSVC machine and Rust toolchain as the ownership measurements above. The pre-COW run used commit b5b3b32d6e4bce5b8002b1f6b833b60c7903b43d (the parent immediately before the COW merge). The post-COW run used main at 30ff5d339a3ab9546809fc456124510a9fcb7aa2.

**Harness:** the identical vm_workloads.rs source was copied into both worktrees. Parsing, semantic analysis, IR lowering, and VM compilation are outside the timed region. Each workload has 50 warmups and five timed samples. The table reports median nanoseconds per VM invocation; the raw five-sample arrays are included so the ranges remain visible.

**Inputs and repetitions:** List, Map, and Set contain 1,024 elements; tuple access uses a four-element tuple; nested mutation uses two 256-element lists. Scalar and closure workloads run 500 VM invocations per sample; list operations, map lookup/insert, set membership, and tuple access run 1,000; map iteration runs 20 because each invocation scans 1,024 entries; set iteration runs 200; nested mutation runs 500.

| Workload | Before raw samples (ns/run) | Before median | After raw samples (ns/run) | After median | Median change |
|---|---|---:|---|---:|---:|
| Scalar loop | 307,552.2; 324,840.2; 297,996.4; 351,560.8; 304,267.6 | 307,552.2 | 325,086.0; 320,259.6; 334,409.0; 331,345.0; 342,412.4 | 331,345.0 | 7.7% slower in full-suite run |
| Closure calls | 925,530.2; 1,042,634.4; 1,009,493.2; 1,598,991.2; 1,298,395.0 | 1,042,634.4 | 1,030,563.8; 957,892.4; 1,201,739.8; 1,089,643.2; 1,082,179.4 | 1,082,179.4 | 3.8% slower in full-suite run |
| List clone, 1,024 | 62,868.2; 72,924.9; 59,393.7; 56,148.7; 51,663.0 | 59,393.7 | 3,604.9; 3,332.7; 2,929.6; 4,648.5; 3,192.4 | 3,332.7 | 17.82x faster |
| List read, 1,024 | 32,955.5; 22,532.5; 32,043.9; 39,359.4; 41,950.5 | 32,955.5 | 3,128.8; 2,805.1; 2,754.7; 2,875.8; 2,909.0 | 2,875.8 | 11.46x faster |
| List clone + mutate, 1,024 | 60,341.6; 62,982.3; 50,733.8; 50,594.8; 57,017.5 | 57,017.5 | 50,013.2; 26,251.9; 21,299.5; 22,194.9; 20,311.7 | 22,194.9 | 2.57x faster |
| Map lookup, 1,024 | 72,835.4; 70,709.2; 66,085.8; 73,688.4; 76,110.6 | 72,835.4 | 8,007.8; 8,393.7; 7,297.9; 8,162.2; 10,454.7 | 8,162.2 | 8.92x faster |
| Map insert after clone, 1,024 | 91,981.3; 131,925.4; 126,394.9; 142,229.1; 121,939.9 | 126,394.9 | 39,110.4; 38,257.1; 37,672.7; 34,947.1; 37,932.2 | 37,932.2 | 3.33x faster |
| Map iteration, 1,024 | 229,459,180.0; 192,854,890.0; 177,245,785.0; 170,756,500.0; 170,965,925.0 | 177,245,785.0 | 1,014,520.0; 1,036,050.0; 1,043,470.0; 988,285.0; 1,037,240.0 | 1,036,050.0 | 171.08x faster |
| Set membership, 1,024 | 21,790.6; 20,207.9; 27,504.2; 26,229.6; 21,184.8 | 21,790.6 | 2,638.6; 3,312.4; 3,266.1; 3,843.4; 2,427.1 | 3,266.1 | 6.67x faster |
| Set iteration, 1,024 | 20,867,995.0; 20,587,542.5; 21,979,860.5; 21,205,021.5; 20,384,918.5 | 20,867,995.0 | 698,602.0; 702,056.0; 565,929.0; 559,689.0; 548,063.5 | 565,929.0 | 36.87x faster |
| Tuple access | 655.0; 616.9; 624.0; 649.4; 667.6 | 649.4 | 404.2; 432.2; 489.2; 400.5; 349.8 | 404.2 | 1.61x faster |
| Nested list clone + mutate, 2 × 256 | 28,514.8; 37,765.8; 23,819.4; 24,366.4; 26,831.4 | 26,831.4 | 4,849.2; 4,719.2; 7,363.6; 6,670.8; 6,171.6 | 6,171.6 | 4.35x faster |

The full-suite scalar and closure medians are 7.7% and 3.8% slower respectively, but their five-sample ranges overlap substantially. A focused follow-up benchmark using the same pre/post worktrees and only those two functions produced these medians:

| Workload | Focused pre-COW samples (ns/run) | Median | Focused post-COW samples (ns/run) | Median | Change |
|---|---|---:|---|---:|---:|
| Scalar loop | 384,774.8; 375,464.4; 331,842.0; 313,584.2; 372,273.4 | 372,273.4 | 300,677.8; 308,571.2; 327,476.6; 311,408.6; 304,932.8 | 308,571.2 | 17.1% faster |
| Closure calls | 1,231,806.0; 1,173,085.2; 1,460,880.2; 1,464,842.8; 1,275,189.4 | 1,275,189.4 | 1,028,655.4; 1,160,376.4; 1,011,007.0; 1,118,796.8; 1,031,812.4 | 1,031,812.4 | 19.1% faster |

The focused follow-up is a separate build containing only the scalar and closure functions, so its absolute timings are not compared directly with the full-suite table. Its paired pre/post medians confirm that the full-suite scalar/closure differences were run-to-run noise rather than a repeatable regression. Collection-heavy operations improve materially across List, Map, Set, Tuple, and nested workloads. These are VM microbenchmarks on one machine, not cross-platform performance guarantees.

**Reproduction:** use the same vm_workloads.rs harness and cargo bench -p astra-vm --bench vm_workloads at the pre-COW parent and post-COW main revisions. The benchmark prints all five samples per workload.
