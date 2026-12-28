# Phase 5 Shared/Weak Runtime Design (D036 proposal)

**Status:** Approved by the project owner on 2026-12-28; initial host/runtime implementation is in progress.
**Parent decision:** D035 approved the separate Shared graph/arena direction on 2026-12-28. This document records the approved concrete node, payload, edge-accounting, weak-upgrade, and collection protocol.

## 1. Design constraints

- Ordinary VM collections remain task-local `Rc`-backed COW values under D002. They must never enter the Shared graph merely because they are cloned.
- `Shared<T>` and `Weak<T>` are explicit cross-task handles. Strong handles use atomic ownership; weak handles do not keep nodes alive.
- The current VM `Value` contains `Rc`-backed collections and is not a thread-safe payload type. A Shared node must therefore not store `Value` directly or smuggle a local `Rc` across a task boundary.
- Cycle collection is isolated to Shared nodes. Phase 5 may test collection at a single-threaded VM safe point; it must not claim that collection can run concurrently with tasks. Phase 8 must supply a scheduler-wide quiescence barrier before concurrent collection is enabled.
- The collector performs no user-code execution while holding graph metadata locks. Collection work is bounded; an exhausted budget defers the entire pass without partially reclaiming a candidate graph.

## 2. Implemented payload boundary

The runtime uses an internal `SharedValue` representation that is `Send + Sync` and contains no `Rc`:

- Primitive scalars and strings use owned or `Arc`-backed immutable storage.
- Optional, fallible, enum, record, list, map, set, and tuple values recursively contain `SharedValue` children. In the first implementation, collections use owned `Vec` / `BTreeMap` / `BTreeSet` storage so every strong SharedEdge has one unambiguous owning payload. Any later shared-buffer optimisation must participate explicitly in edge accounting.
- Node payloads use internal `SharedEdge` values (strong `Arc<SharedNode>` without an arena reference) and `WeakEdge` values (`Weak<SharedNode>`). Values outside a node payload use external `SharedHandle` / `WeakHandle` wrappers.
- Closures are rejected by the initial `freeze_for_shared` conversion. A closure can be admitted only after its code identity, captured values, capabilities, and cross-task execution semantics are specified.

`SharedValue::freeze(Value, arena) -> Result<SharedValue, ShareError>` recursively validates and converts a local value. Unsupported values fail explicitly; there is no fallback that stores a task-local `Value` inside a Shared node. Reading a Shared payload produces a local `Value` snapshot, converting `SharedEdge` / `WeakEdge` entries into external `SharedHandle` / `WeakHandle` values and SharedValue collections into task-local COW values. Freezing a local value performs the inverse conversion, strips the arena Arc from every internal strong edge, and rejects handles from another arena.

## 3. Implemented node and arena representation

The implementation uses the following internal representation (public host API types are documented in `astra-vm`):

```rust
struct NodeId {
    slot: u64,
    generation: u32,
}

struct SharedNode {
    id: NodeId,
    alive: AtomicBool,
    version: AtomicU64,
    payload: Mutex<SharedValue>,
    outgoing_strong_edges: Mutex<BTreeMap<NodeId, usize>>,
}

struct GraphState {
    registry: BTreeMap<NodeId, Weak<SharedNode>>,
    incoming_strong_edges: BTreeMap<NodeId, usize>,
    next_slot: u64,
}

struct SharedArena {
    state: Mutex<GraphState>,
    collection_budget: usize,
}

struct SharedHandle { arena: Arc<SharedArena>, node: Arc<SharedNode> }
struct WeakHandle { arena: Weak<SharedArena>, node: Weak<SharedNode>, id: NodeId }
struct SharedEdge(Arc<SharedNode>);
struct WeakEdge { node: Weak<SharedNode>, id: NodeId }
```

Node slots are monotonically allocated and are not reused in Phase 5. The generation remains part of every identity and weak handle so a future slot-reuse optimisation cannot accidentally upgrade a stale reference. The arena registry stores weak node references; it is not an external strong root. `SharedHandle` owns an `Arc<SharedArena>` plus an `Arc<SharedNode>`, while payload-internal `SharedEdge` stores only the node Arc. This avoids a node-payload-to-arena ownership cycle. `WeakHandle` stores weak references to both arena and node. `SharedArena::drop` upgrades its registry weak references and clears all remaining payloads so unreachable self-cycles cannot keep nodes allocated after the arena itself is released.

## 4. Explicit graph-edge accounting

Every SharedValue payload has a recursively derived multiset of outgoing strong Shared edges. Weak references are excluded. The traversal covers every SharedValue composite variant and returns target NodeIds with edge multiplicities. `GraphState::outgoing_strong_edges` stores each source node multiset; `GraphState::incoming_strong_edges` stores the corresponding reverse counts.

Creating or replacing a payload computes its new edge multiset before taking the graph metadata lock. `replace_edges` preflights checked subtraction/addition for every affected target, then commits the outgoing and incoming count delta under the arena lock. The payload swap and version increment occur in the same locked operation. The old payload is moved out and dropped after the lock is released. This keeps `incoming_strong_edges` exact without putting ordinary task-local values into the graph. SharedValue snapshots created during `get`/`update` are temporary external Arc owners; the collector only runs after those operations and snapshots are quiescent.

A node's `Arc` strong count includes external handles, strong handles stored in other Shared payloads, and one temporary collector pin while a collection pass is active. At the safe point, the external-root count is:

`Arc::strong_count(node) - incoming_strong_edges[node] - collector_pin_count`

The collector pin count is exactly one for each node in the pass. Payload-internal edges are `SharedEdge` Arcs and are counted in `incoming_strong_edges`; the registry and all WeakEdge/WeakHandle values are weak. `SharedHandle::clone` and handle drop entry are serialized through the arena state mutex so the collector cannot observe an uncounted concurrent strong clone. Use checked arithmetic for the subtraction; if the strong count is smaller than the recorded internal edges plus the collector pin, abort the pass with an accounting-invariant error and reclaim nothing. Any positive remainder is an external root (for example, a VM local, operand-stack value, returned value, or host-held Shared handle).

## 5. Weak-handle contract

- `downgrade` creates a WeakHandle containing weak references to the arena and node plus the exact NodeId/generation.
- `upgrade` first upgrades the weak pointer, then checks `alive` and the exact identity. It returns `none` if the node was reclaimed, is being reclaimed, or the generation does not match.
- Weak handles never contribute to the strong root count. They may keep the Arc control block allocated, but not the Shared payload.
- The collector marks nodes dead before releasing their payloads. A stale WeakHandle must never upgrade after that point.

## 6. Safe-point trial-deletion algorithm

The Phase 5 collector is callable only when the VM is quiescent and no task or host thread is mutating or cloning Shared graph values. The current Phase 5 VM has no task scheduler; its tests can invoke collection after execution has stopped. This is a deliberate single-threaded collector contract, not a claim of concurrent collector safety.

1. Lock the arena registry and upgrade each live registry Weak reference once, creating exactly one temporary strong pin per candidate node.
2. Read each node outgoing NodeIds from the graph metadata and count incoming edges. Do not clone payload handles while computing the graph snapshot.
3. Compute external roots using the formula in section 4. Mark those nodes and trace their outgoing strong edges.
4. If node/edge work exceeds the configured budget, return a deferred result without marking nodes dead or changing payloads.
5. The unmarked nodes are unreachable Shared cycles. Mark them dead, move their payloads out, and remove their edge-accounting entries while holding the graph metadata lock.
6. Release the graph lock, drop the detached payloads to break strong Arc cycles, release collector pins, and prune dead registry entries. Weak handles then fail upgrade.
7. Repeated collection is idempotent. Acyclic nodes with no strong owners continue to be reclaimed by ordinary reference counting without waiting for a collection pass. When the arena itself is dropped, its destructor marks remaining nodes dead and clears any self-cycles or mutually cyclic payloads before releasing the registry.

The collector never invokes Astra code. Payload destruction is restricted to runtime-owned SharedValue data and occurs outside the graph metadata lock.

## 7. Implemented host/runtime mutation and update behavior

The public host/runtime API is `SharedArena::new(budget)`, `share(Value)`, `SharedHandle::get`, `set`, `update`, `downgrade`, `WeakHandle::upgrade`, and `collect_cycles`. `SharedHandle` clones are serialized with collection through the arena state mutex. `get` returns a local snapshot. `set` freezes the replacement value into SharedValue/SharedEdge form, then commits the payload and edge-accounting delta as one graph operation. `update` clones a snapshot and version under the node lock, runs the caller transformation outside the graph metadata lock, then commits only if the version is unchanged. A concurrent version change returns `ShareError::UpdateConflict`; the transformation is never retried implicitly. Closures are rejected when freezing values into Shared nodes. The source-language constructor/method lowering is not yet part of the executable VM subset.

This proposal deliberately does not run arbitrary user code while holding the graph metadata lock. It also does not promise concurrent cycle collection. A future stop-the-world barrier or equivalent synchronization protocol must be implemented and stress-tested before the collector may run while task workers exist.

## 8. Required tests before acceptance

- Strong clone/drop accounting and last-strong-owner behavior.
- Dropping an arena breaks self-cycles and multi-node cycles even if no explicit collection pass ran.
- Weak downgrade, successful upgrade while live, failed upgrade after reclamation, and stale-generation rejection.
- Self-cycle, two-node, longer, branching, and mixed cyclic/acyclic graphs.
- Externally rooted cycles survive; unreachable cycles are reclaimed; acyclic values drop promptly.
- Edge replacement/removal, nested collections/records/enums, error paths, and panic/unwind paths reconcile edge counts.
- A too-small collection budget defers without partial mutation; repeated collection is idempotent.
- Collection never executes user code under the graph metadata lock.
- Cross-task clone/drop/update stress tests and a scheduler-wide safe-point barrier are required before any concurrent-collector safety claim.

## 9. Approval record and implementation status

The project owner approved D036 on 2026-12-28. The initial host/runtime implementation is present in `crates/astra-vm/src/shared.rs` and `Value` now has explicit `Shared` and `Weak` variants.

Approved D036 choices now implemented in the host/runtime core:

1. A separate `SharedValue` Send+Sync payload mirror with owned collection storage; closure payloads are rejected.
2. Arc strong handles, Weak handles, monotonic slot plus generation NodeIds, and explicit incoming/outgoing strong-edge accounting.
3. Safe-point trial deletion using external-root reachability and a bounded all-or-defer work budget.
4. Phase 5 collection is single-threaded/quiescent only; Phase 8 must add and test a scheduler-wide barrier before concurrent collection is enabled.
5. `get` returns a local snapshot, `set` replaces the payload, and `update` uses version-checked commit with `ShareError::UpdateConflict`; no automatic retry occurs.

The first implementation covers 20 focused runtime tests, including strong/weak ownership, nested edge accounting, stale-parent edge cleanup, self/two-node cycles, externally rooted cycles, update conflicts, work-budget deferral, arena-drop cleanup, and `Send + Sync` compile-time assertions. Randomized graph tests, panic/unwind edge-accounting tests, collection-latency measurements, and source-language lowering remain open before Phase 5 acceptance.