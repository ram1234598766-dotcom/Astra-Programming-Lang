# Phase 5 Shared/Weak Runtime Design (D036 proposal)

**Status:** Proposed; requires project-owner approval before Shared/Weak runtime implementation.
**Parent decision:** D035 approved the separate Shared graph/arena direction on 2026-12-28. This document proposes the concrete node, payload, edge-accounting, weak-upgrade, and collection protocol required by that direction.

## 1. Design constraints

- Ordinary VM collections remain task-local `Rc`-backed COW values under D002. They must never enter the Shared graph merely because they are cloned.
- `Shared<T>` and `Weak<T>` are explicit cross-task handles. Strong handles use atomic ownership; weak handles do not keep nodes alive.
- The current VM `Value` contains `Rc`-backed collections and is not a thread-safe payload type. A Shared node must therefore not store `Value` directly or smuggle a local `Rc` across a task boundary.
- Cycle collection is isolated to Shared nodes. Phase 5 may test collection at a single-threaded VM safe point; it must not claim that collection can run concurrently with tasks. Phase 8 must supply a scheduler-wide quiescence barrier before concurrent collection is enabled.
- The collector performs no user-code execution while holding graph metadata locks. Collection work is bounded; an exhausted budget defers the entire pass without partially reclaiming a candidate graph.

## 2. Proposed payload boundary

Introduce an internal `SharedValue` representation that is `Send + Sync` and contains no `Rc`:

- Primitive scalars and strings use owned or `Arc`-backed immutable storage.
- Optional, fallible, enum, record, list, map, set, and tuple values recursively contain `SharedValue` children. In the first implementation, collections use owned `Vec` / `BTreeMap` / `BTreeSet` storage so every strong SharedEdge has one unambiguous owning payload. Any later shared-buffer optimisation must participate explicitly in edge accounting.
- Node payloads use internal `SharedEdge` values (strong `Arc<SharedNode>` without an arena reference) and `WeakEdge` values (`Weak<SharedNode>`). Values outside a node payload use external `SharedHandle` / `WeakHandle` wrappers.
- Closures are rejected by the initial `freeze_for_shared` conversion. A closure can be admitted only after its code identity, captured values, capabilities, and cross-task execution semantics are specified.

`freeze_for_shared(Value) -> Result<SharedValue, ShareError>` recursively validates and converts a local value. Unsupported values fail explicitly; there is no fallback that stores a task-local `Value` inside a Shared node. Reading a Shared payload produces a local `Value` snapshot, converting `SharedEdge` / `WeakEdge` entries into external `SharedHandle` / `WeakHandle` values and SharedValue collections into task-local COW values. Freezing a local value performs the inverse conversion, strips the arena Arc from every internal strong edge, and rejects handles from another arena.

## 3. Proposed node and arena representation

Conceptual representation (names are illustrative, not a committed public Rust API):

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

Every SharedValue payload has a recursively derived multiset of outgoing strong Shared edges. Weak references are excluded. The traversal covers every SharedValue composite variant and returns target NodeIds with edge multiplicities. `SharedNode::outgoing_strong_edges` stores that multiset; `GraphState::incoming_strong_edges` stores the corresponding reverse counts.

Creating or replacing a payload computes its new edge multiset before taking the graph metadata lock. The commit then updates the payload and applies the old/new edge-count delta atomically under the arena lock. The old payload is moved out and dropped after the lock is released. This keeps `incoming_strong_edges` exact without putting ordinary task-local values into the graph. SharedValue snapshots created during `get`/`update` are temporary external Arc owners; the collector only runs after those operations and snapshots are quiescent.

A node's `Arc` strong count includes external handles, strong handles stored in other Shared payloads, and one temporary collector pin while a collection pass is active. At the safe point, the external-root count is:

`Arc::strong_count(node) - incoming_strong_edges[node] - collector_pin_count`

The collector pin count is exactly one for each node in the pass. Payload-internal edges are `SharedEdge` Arcs and are counted in `incoming_strong_edges`; the registry and all WeakEdge/WeakHandle values are weak. Use checked arithmetic for the subtraction; if the strong count is smaller than the recorded internal edges plus the collector pin, abort the pass with an accounting-invariant error and reclaim nothing. Any positive remainder is an external root (for example, a VM local, operand-stack value, returned value, or host-held Shared handle).

## 5. Weak-handle contract

- `downgrade` creates a WeakHandle containing weak references to the arena and node plus the exact NodeId/generation.
- `upgrade` first upgrades the weak pointer, then checks `alive` and the exact identity. It returns `none` if the node was reclaimed, is being reclaimed, or the generation does not match.
- Weak handles never contribute to the strong root count. They may keep the Arc control block allocated, but not the Shared payload.
- The collector marks nodes dead before releasing their payloads. A stale WeakHandle must never upgrade after that point.

## 6. Safe-point trial-deletion algorithm

The Phase 5 collector is callable only when the VM is quiescent and no task or host thread is mutating or cloning Shared graph values. The current Phase 5 VM has no task scheduler; its tests can invoke collection after execution has stopped. This is a deliberate single-threaded collector contract, not a claim of concurrent collector safety.

1. Lock the arena registry and upgrade each live registry Weak reference once, creating exactly one temporary strong pin per candidate node.
2. Snapshot each node's outgoing NodeIds and count incoming edges. Do not clone payload handles while computing the snapshot.
3. Compute external roots using the formula in section 4. Mark those nodes and trace their outgoing strong edges.
4. If node/edge work exceeds the configured budget, return a deferred result without marking nodes dead or changing payloads.
5. The unmarked nodes are unreachable Shared cycles. Mark them dead, move their payloads out, and remove their edge-accounting entries while holding the graph metadata lock.
6. Release the graph lock, drop the detached payloads to break strong Arc cycles, release collector pins, and prune dead registry entries. Weak handles then fail upgrade.
7. Repeated collection is idempotent. Acyclic nodes with no strong owners continue to be reclaimed by ordinary reference counting without waiting for a collection pass. When the arena itself is dropped, its destructor marks remaining nodes dead and clears any self-cycles or mutually cyclic payloads before releasing the registry.

The collector never invokes Astra code. Payload destruction is restricted to runtime-owned SharedValue data and occurs outside the graph metadata lock.

## 7. Proposed mutation and update behavior

`get` returns a local snapshot. `set` freezes the replacement value into SharedValue/SharedEdge form, then commits the payload and edge-accounting delta as one graph operation. `update` is proposed as a versioned transformation: clone a snapshot and version under the node lock, run the transformation outside the graph metadata lock, then commit only if the version is unchanged. A concurrent version change returns a defined conflict result rather than silently overwriting another update. The exact source-level return type and retry policy must be settled in the language spec before exposing the method.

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

## 9. Owner approval requested

D036 asks the project owner to approve or revise these implementation choices before Shared/Weak code begins:

1. A separate `SharedValue` Send+Sync payload mirror; initial closure payloads are rejected until capture/transfer semantics are specified.
2. Arc strong handles, Weak handles, monotonic slot plus generation NodeIds, and explicit incoming/outgoing strong-edge accounting.
3. Safe-point trial deletion using external-root reachability and a bounded all-or-defer work budget.
4. Phase 5 collection is single-threaded/quiescent only; Phase 8 must add and test a scheduler-wide barrier before concurrent collection is enabled.
5. `get` returns a local snapshot, `set` replaces the payload, and `update` uses version-checked commit with an explicit conflict result; the source-level API remains subject to a SPEC update.

No Shared/Weak runtime implementation is authorized by this proposal alone.