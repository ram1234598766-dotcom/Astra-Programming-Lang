use crate::{ErrorValue, MapKey, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    error::Error,
    fmt,
    sync::{
        Arc, Mutex, Weak,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct NodeId {
    slot: u64,
    generation: u32,
}

#[derive(Clone, Debug)]
enum SharedValue {
    Unit,
    Int(i64),
    Float(f64),
    Bool(bool),
    Str(String),
    Optional(Option<Box<Self>>),
    Error(ErrorValue),
    Fallible(Result<Box<Self>, ErrorValue>),
    Enum {
        enum_name: String,
        variant: String,
        payload: Vec<Self>,
    },
    Record {
        record_name: String,
        fields: Vec<Self>,
    },
    List(Vec<Self>),
    Map(BTreeMap<MapKey, Self>),
    Set(BTreeSet<MapKey>),
    Tuple(Vec<Self>),
    Strong(SharedEdge),
    Weak(WeakEdge),
}

#[derive(Clone)]
struct SharedEdge(Arc<SharedNode>);

#[derive(Clone)]
struct WeakEdge {
    node: Weak<SharedNode>,
    id: NodeId,
}

impl fmt::Debug for SharedEdge {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_tuple("SharedEdge")
            .field(&self.0.id)
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for WeakEdge {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("WeakEdge")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

struct SharedNode {
    id: NodeId,
    alive: AtomicBool,
    version: AtomicU64,
    payload: Mutex<SharedValue>,
}

#[derive(Default)]
struct GraphState {
    registry: BTreeMap<NodeId, Weak<SharedNode>>,
    incoming_strong_edges: BTreeMap<NodeId, usize>,
    outgoing_strong_edges: BTreeMap<NodeId, BTreeMap<NodeId, usize>>,
    next_slot: u64,
}

/// An arena containing only explicitly shared, thread-safe runtime payloads.
/// Collection is only valid at a VM quiescent safe point: callers must ensure
/// that no thread is cloning, dropping, reading, or mutating handles concurrently.
pub struct SharedArena {
    state: Mutex<GraphState>,
    collection_budget: usize,
}

/// An external strong owner of a Shared node.
pub struct SharedHandle {
    arena: Arc<SharedArena>,
    node: Arc<SharedNode>,
}

/// A non-owning reference that can be upgraded while its node remains alive.
#[derive(Clone)]
pub struct WeakHandle {
    arena: Weak<SharedArena>,
    node: Weak<SharedNode>,
    id: NodeId,
}

impl Clone for SharedHandle {
    fn clone(&self) -> Self {
        let _state = self
            .arena
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        Self {
            arena: Arc::clone(&self.arena),
            node: Arc::clone(&self.node),
        }
    }
}

impl Drop for SharedHandle {
    fn drop(&mut self) {
        let _state = self
            .arena
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
    }
}
impl fmt::Debug for SharedHandle {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SharedHandle")
            .field("node", &self.node.id)
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for WeakHandle {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("WeakHandle")
            .field("node", &self.id)
            .finish_non_exhaustive()
    }
}

impl PartialEq for SharedHandle {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.arena, &other.arena) && Arc::ptr_eq(&self.node, &other.node)
    }
}

impl PartialEq for WeakHandle {
    fn eq(&self, other: &Self) -> bool {
        Weak::ptr_eq(&self.arena, &other.arena) && self.id == other.id
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShareError {
    UnsupportedClosure,
    ForeignArena,
    StaleHandle,
    UpdateConflict,
    UpdateFailed,
    VersionExhausted,
    AccountingInvariant,
    NodeIdExhausted,
}

fn replace_edges(
    state: &mut GraphState,
    owner: NodeId,
    new_outgoing: BTreeMap<NodeId, usize>,
) -> Result<(), ShareError> {
    let old_outgoing = state
        .outgoing_strong_edges
        .get(&owner)
        .cloned()
        .unwrap_or_default();
    let mut updated_counts = BTreeMap::new();
    for (target, count) in old_outgoing {
        let current = state
            .incoming_strong_edges
            .get(&target)
            .copied()
            .ok_or(ShareError::AccountingInvariant)?;
        updated_counts.insert(
            target,
            current
                .checked_sub(count)
                .ok_or(ShareError::AccountingInvariant)?,
        );
    }
    for (target, count) in &new_outgoing {
        let current = updated_counts
            .get(target)
            .copied()
            .or_else(|| state.incoming_strong_edges.get(target).copied())
            .ok_or(ShareError::AccountingInvariant)?;
        updated_counts.insert(
            *target,
            current
                .checked_add(*count)
                .ok_or(ShareError::AccountingInvariant)?,
        );
    }
    for (target, count) in updated_counts {
        *state
            .incoming_strong_edges
            .get_mut(&target)
            .ok_or(ShareError::AccountingInvariant)? = count;
    }
    state.outgoing_strong_edges.insert(owner, new_outgoing);
    Ok(())
}
impl fmt::Display for ShareError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::UnsupportedClosure => "closures cannot be stored in Shared values yet",
            Self::ForeignArena => "a Shared value cannot reference a different arena",
            Self::StaleHandle => "the Shared or Weak handle is no longer live",
            Self::UpdateConflict => "the Shared value changed while an update was being computed",
            Self::UpdateFailed => "the Shared update callback failed",
            Self::VersionExhausted => "Shared value version space exhausted",
            Self::AccountingInvariant => "Shared graph edge accounting invariant failed",
            Self::NodeIdExhausted => "Shared node identity space exhausted",
        })
    }
}

impl Error for ShareError {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CollectionResult {
    Complete {
        examined_nodes: usize,
        examined_edges: usize,
        reclaimed_nodes: usize,
    },
    Deferred {
        examined_nodes: usize,
        examined_edges: usize,
        budget: usize,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CollectionError {
    AccountingInvariant,
}

impl fmt::Display for CollectionError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .write_str("Shared graph reference accounting invariant failed; collection was aborted")
    }
}

impl Error for CollectionError {}

impl SharedValue {
    fn freeze(value: Value, arena: &Arc<SharedArena>) -> Result<Self, ShareError> {
        Ok(match value {
            Value::Unit => Self::Unit,
            Value::Int(value) => Self::Int(value),
            Value::Float(value) => Self::Float(value),
            Value::Bool(value) => Self::Bool(value),
            Value::Str(value) => Self::Str(value),
            Value::Optional(value) => Self::Optional(
                value
                    .map(|value| Self::freeze(*value, arena).map(Box::new))
                    .transpose()?,
            ),
            Value::Error(value) => Self::Error(value),
            Value::Fallible(value) => Self::Fallible(match value {
                Ok(value) => Ok(Box::new(Self::freeze(*value, arena)?)),
                Err(error) => Err(error),
            }),
            Value::Enum {
                enum_name,
                variant,
                payload,
            } => Self::Enum {
                enum_name,
                variant,
                payload: payload
                    .into_iter()
                    .map(|value| Self::freeze(value, arena))
                    .collect::<Result<_, _>>()?,
            },
            Value::Record {
                record_name,
                fields,
            } => Self::Record {
                record_name,
                fields: fields
                    .into_iter()
                    .map(|value| Self::freeze(value, arena))
                    .collect::<Result<_, _>>()?,
            },
            Value::List(values) => Self::List(
                values
                    .iter()
                    .cloned()
                    .map(|value| Self::freeze(value, arena))
                    .collect::<Result<_, _>>()?,
            ),
            Value::Map(values) => Self::Map(
                values
                    .iter()
                    .map(|(key, value)| Ok((key.clone(), Self::freeze(value.clone(), arena)?)))
                    .collect::<Result<_, ShareError>>()?,
            ),
            Value::Set(values) => Self::Set((*values).clone()),
            Value::Tuple(values) => Self::Tuple(
                values
                    .iter()
                    .cloned()
                    .map(|value| Self::freeze(value, arena))
                    .collect::<Result<_, _>>()?,
            ),
            Value::Shared(handle) => {
                if !Arc::ptr_eq(&handle.arena, arena) {
                    return Err(ShareError::ForeignArena);
                }
                Self::Strong(SharedEdge(Arc::clone(&handle.node)))
            }
            Value::Weak(handle) => {
                if !Weak::ptr_eq(&handle.arena, &Arc::downgrade(arena)) {
                    return Err(ShareError::ForeignArena);
                }
                Self::Weak(WeakEdge {
                    node: handle.node.clone(),
                    id: handle.id,
                })
            }
            Value::Closure(_) => return Err(ShareError::UnsupportedClosure),
        })
    }

    fn thaw(self, arena: &Arc<SharedArena>) -> Value {
        match self {
            Self::Unit => Value::Unit,
            Self::Int(value) => Value::Int(value),
            Self::Float(value) => Value::Float(value),
            Self::Bool(value) => Value::Bool(value),
            Self::Str(value) => Value::Str(value),
            Self::Optional(value) => {
                Value::Optional(value.map(|value| Box::new(value.thaw(arena))))
            }
            Self::Error(value) => Value::Error(value),
            Self::Fallible(value) => {
                Value::Fallible(value.map(|value| Box::new(value.thaw(arena))))
            }
            Self::Enum {
                enum_name,
                variant,
                payload,
            } => Value::Enum {
                enum_name,
                variant,
                payload: payload.into_iter().map(|value| value.thaw(arena)).collect(),
            },
            Self::Record {
                record_name,
                fields,
            } => Value::Record {
                record_name,
                fields: fields.into_iter().map(|value| value.thaw(arena)).collect(),
            },
            Self::List(values) => {
                Value::list(values.into_iter().map(|value| value.thaw(arena)).collect())
            }
            Self::Map(values) => Value::map(
                values
                    .into_iter()
                    .map(|(key, value)| (key, value.thaw(arena)))
                    .collect(),
            ),
            Self::Set(values) => Value::set(values),
            Self::Tuple(values) => {
                Value::tuple(values.into_iter().map(|value| value.thaw(arena)).collect())
            }
            Self::Strong(edge) => Value::Shared(SharedHandle {
                arena: Arc::clone(arena),
                node: edge.0,
            }),
            Self::Weak(edge) => Value::Weak(WeakHandle {
                arena: Arc::downgrade(arena),
                node: edge.node,
                id: edge.id,
            }),
        }
    }

    fn count_strong_edges(&self, counts: &mut BTreeMap<NodeId, usize>) -> Result<(), ShareError> {
        match self {
            Self::Strong(edge) => {
                let count = counts.entry(edge.0.id).or_default();
                *count = count
                    .checked_add(1)
                    .ok_or(ShareError::AccountingInvariant)?;
            }
            Self::Optional(Some(value)) | Self::Fallible(Ok(value)) => {
                value.count_strong_edges(counts)?;
            }
            Self::Enum { payload, .. }
            | Self::Record {
                fields: payload, ..
            }
            | Self::List(payload)
            | Self::Tuple(payload) => {
                for value in payload {
                    value.count_strong_edges(counts)?;
                }
            }
            Self::Map(values) => {
                for value in values.values() {
                    value.count_strong_edges(counts)?;
                }
            }
            Self::Unit
            | Self::Int(_)
            | Self::Float(_)
            | Self::Bool(_)
            | Self::Str(_)
            | Self::Error(_)
            | Self::Optional(None)
            | Self::Fallible(Err(_))
            | Self::Set(_)
            | Self::Weak(_) => {}
        }
        Ok(())
    }
}

impl SharedArena {
    /// Creates a new arena. The budget counts visited nodes plus traversed edges per collection pass.
    #[must_use]
    pub fn new(collection_budget: usize) -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(GraphState::default()),
            collection_budget,
        })
    }

    /// Freezes a local value into a new Shared node. Closures and foreign-arena handles are rejected.
    ///
    /// # Errors
    /// Returns an error for closures, foreign/stale handles, or graph-accounting overflow.
    pub fn share(self: &Arc<Self>, value: Value) -> Result<SharedHandle, ShareError> {
        let payload = SharedValue::freeze(value, self)?;
        let mut outgoing = BTreeMap::new();
        payload.count_strong_edges(&mut outgoing)?;
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        for target in outgoing.keys() {
            if !state
                .registry
                .get(target)
                .and_then(Weak::upgrade)
                .is_some_and(|node| node.alive.load(Ordering::Acquire))
            {
                return Err(ShareError::StaleHandle);
            }
        }
        let next_slot = state
            .next_slot
            .checked_add(1)
            .ok_or(ShareError::NodeIdExhausted)?;
        let id = NodeId {
            slot: state.next_slot,
            generation: 1,
        };
        state.next_slot = next_slot;
        let node = Arc::new(SharedNode {
            id,
            alive: AtomicBool::new(true),
            version: AtomicU64::new(0),
            payload: Mutex::new(payload),
        });
        for (target, count) in &outgoing {
            let current = state
                .incoming_strong_edges
                .get(target)
                .copied()
                .ok_or(ShareError::AccountingInvariant)?;
            current
                .checked_add(*count)
                .ok_or(ShareError::AccountingInvariant)?;
        }
        state.registry.insert(id, Arc::downgrade(&node));
        state.incoming_strong_edges.insert(id, 0);
        replace_edges(&mut state, id, outgoing)?;
        drop(state);
        Ok(SharedHandle {
            arena: Arc::clone(self),
            node,
        })
    }

    /// Runs bounded trial deletion. The caller must provide a quiescent safe point.
    ///
    /// # Errors
    /// Returns an error if graph-edge accounting is inconsistent.
    #[allow(clippy::too_many_lines)] // Keep the stop-the-world graph transaction auditable in one place.
    pub fn collect_cycles(&self) -> Result<CollectionResult, CollectionError> {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let dead_node_ids: Vec<_> = state
            .registry
            .iter()
            .filter_map(|(id, node)| (node.strong_count() == 0).then_some(*id))
            .collect();
        for id in dead_node_ids {
            state.registry.remove(&id);
            state.incoming_strong_edges.remove(&id);
            state.outgoing_strong_edges.remove(&id);
        }
        let mut rebuilt_incoming: BTreeMap<_, usize> =
            state.registry.keys().map(|id| (*id, 0)).collect();
        for edges in state.outgoing_strong_edges.values() {
            for (target, count) in edges {
                let incoming = rebuilt_incoming
                    .get_mut(target)
                    .ok_or(CollectionError::AccountingInvariant)?;
                *incoming = incoming
                    .checked_add(*count)
                    .ok_or(CollectionError::AccountingInvariant)?;
            }
        }
        state.incoming_strong_edges = rebuilt_incoming;
        let mut pinned = BTreeMap::new();
        for (id, weak) in &state.registry {
            if let Some(node) = weak.upgrade() {
                pinned.insert(*id, node);
            }
        }
        let examined_nodes = pinned.len();
        let mut examined_edges = 0usize;
        for edges in state.outgoing_strong_edges.values() {
            for count in edges.values() {
                examined_edges = examined_edges
                    .checked_add(*count)
                    .ok_or(CollectionError::AccountingInvariant)?;
            }
        }
        if examined_nodes
            .checked_add(examined_edges)
            .is_none_or(|work| work > self.collection_budget)
        {
            return Ok(CollectionResult::Deferred {
                examined_nodes,
                examined_edges,
                budget: self.collection_budget,
            });
        }
        let mut roots = Vec::new();
        for (id, node) in &pinned {
            let strong = Arc::strong_count(node);
            let internal = state.incoming_strong_edges.get(id).copied().unwrap_or(0);
            let accounted = internal
                .checked_add(1)
                .ok_or(CollectionError::AccountingInvariant)?;
            let external = strong
                .checked_sub(accounted)
                .ok_or(CollectionError::AccountingInvariant)?;
            if external > 0 {
                roots.push(*id);
            }
        }
        let mut reachable = BTreeSet::new();
        let mut work = roots;
        while let Some(id) = work.pop() {
            if !reachable.insert(id) {
                continue;
            }
            if let Some(edges) = state.outgoing_strong_edges.get(&id) {
                for target in edges.keys() {
                    work.push(*target);
                }
            }
        }
        let garbage: Vec<_> = pinned
            .keys()
            .filter(|id| !reachable.contains(id))
            .copied()
            .collect();
        let garbage_set: BTreeSet<_> = garbage.iter().copied().collect();
        let mut remaining_incoming: BTreeMap<_, usize> = state
            .registry
            .keys()
            .filter(|id| !garbage_set.contains(id))
            .map(|id| (*id, 0))
            .collect();
        for (owner, edges) in &state.outgoing_strong_edges {
            if garbage_set.contains(owner) {
                continue;
            }
            for (target, count) in edges {
                let incoming = remaining_incoming
                    .get_mut(target)
                    .ok_or(CollectionError::AccountingInvariant)?;
                *incoming = incoming
                    .checked_add(*count)
                    .ok_or(CollectionError::AccountingInvariant)?;
            }
        }
        let mut detached_payloads = Vec::with_capacity(garbage.len());
        for id in &garbage {
            if let Some(node) = pinned.get(id) {
                node.alive.store(false, Ordering::Release);
                let mut payload = node
                    .payload
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                detached_payloads.push(std::mem::replace(&mut *payload, SharedValue::Unit));
            }
            state.registry.remove(id);
            state.outgoing_strong_edges.remove(id);
        }
        state.incoming_strong_edges = remaining_incoming;
        drop(state);
        drop(detached_payloads);
        drop(pinned);
        Ok(CollectionResult::Complete {
            examined_nodes,
            examined_edges,
            reclaimed_nodes: garbage.len(),
        })
    }
}

impl Drop for SharedArena {
    fn drop(&mut self) {
        let state = self
            .state
            .get_mut()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        for node in state.registry.values().filter_map(Weak::upgrade) {
            node.alive.store(false, Ordering::Release);
            let mut payload = node
                .payload
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            *payload = SharedValue::Unit;
        }
        state.registry.clear();
        state.incoming_strong_edges.clear();
        state.outgoing_strong_edges.clear();
    }
}

impl SharedHandle {
    /// Returns a local snapshot. The snapshot does not share mutable payload storage with the arena.
    ///
    /// # Errors
    /// Returns an error if this handle has been invalidated by collection.
    pub fn get(&self) -> Result<Value, ShareError> {
        let _state = self
            .arena
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !self.node.alive.load(Ordering::Acquire) {
            return Err(ShareError::StaleHandle);
        }
        let payload = self
            .node
            .payload
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        Ok(payload.thaw(&self.arena))
    }

    /// Replaces the payload and updates graph-edge accounting as one arena operation.
    ///
    /// # Errors
    /// Returns an error for invalid handles, foreign arenas, or accounting/version overflow.
    pub fn set(&self, value: Value) -> Result<(), ShareError> {
        let payload = SharedValue::freeze(value, &self.arena)?;
        let mut outgoing = BTreeMap::new();
        payload.count_strong_edges(&mut outgoing)?;
        let mut state = self
            .arena
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !self.node.alive.load(Ordering::Acquire) {
            return Err(ShareError::StaleHandle);
        }
        for target in outgoing.keys() {
            if !state
                .registry
                .get(target)
                .and_then(Weak::upgrade)
                .is_some_and(|node| node.alive.load(Ordering::Acquire))
            {
                return Err(ShareError::StaleHandle);
            }
        }
        let mut current = self
            .node
            .payload
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let next_version = self
            .node
            .version
            .load(Ordering::Acquire)
            .checked_add(1)
            .ok_or(ShareError::VersionExhausted)?;
        replace_edges(&mut state, self.node.id, outgoing)?;
        let old = std::mem::replace(&mut *current, payload);
        self.node.version.store(next_version, Ordering::Release);
        drop(current);
        drop(state);
        drop(old);
        Ok(())
    }

    /// Computes an update outside arena locks and commits only if the observed version is unchanged.
    ///
    /// # Errors
    /// Returns an error if the handle is stale, the closure fails, or another update wins the version check.
    pub fn update<F>(&self, update: F) -> Result<(), ShareError>
    where
        F: FnOnce(Value) -> Result<Value, ShareError>,
    {
        let (version, snapshot) = {
            let _state = self
                .arena
                .state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if !self.node.alive.load(Ordering::Acquire) {
                return Err(ShareError::StaleHandle);
            }
            let payload = self
                .node
                .payload
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .clone();
            (
                self.node.version.load(Ordering::Acquire),
                payload.thaw(&self.arena),
            )
        };
        let replacement = SharedValue::freeze(update(snapshot)?, &self.arena)?;
        let mut outgoing = BTreeMap::new();
        replacement.count_strong_edges(&mut outgoing)?;
        let mut state = self
            .arena
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !self.node.alive.load(Ordering::Acquire) {
            return Err(ShareError::StaleHandle);
        }
        if self.node.version.load(Ordering::Acquire) != version {
            return Err(ShareError::UpdateConflict);
        }
        for target in outgoing.keys() {
            if !state
                .registry
                .get(target)
                .and_then(Weak::upgrade)
                .is_some_and(|node| node.alive.load(Ordering::Acquire))
            {
                return Err(ShareError::StaleHandle);
            }
        }
        let mut current = self
            .node
            .payload
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let next_version = self
            .node
            .version
            .load(Ordering::Acquire)
            .checked_add(1)
            .ok_or(ShareError::VersionExhausted)?;
        replace_edges(&mut state, self.node.id, outgoing)?;
        let old = std::mem::replace(&mut *current, replacement);
        self.node.version.store(next_version, Ordering::Release);
        drop(current);
        drop(state);
        drop(old);
        Ok(())
    }

    /// Creates a weak handle that does not keep the node alive.
    #[must_use]
    pub fn downgrade(&self) -> WeakHandle {
        WeakHandle {
            arena: Arc::downgrade(&self.arena),
            node: Arc::downgrade(&self.node),
            id: self.node.id,
        }
    }

    /// Returns the current payload version.
    #[must_use]
    pub fn version(&self) -> u64 {
        self.node.version.load(Ordering::Acquire)
    }
}

impl WeakHandle {
    /// Upgrades only while the arena and exact node generation remain live.
    #[must_use]
    pub fn upgrade(&self) -> Option<SharedHandle> {
        let arena = self.arena.upgrade()?;
        let state_guard = arena
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let node = self.node.upgrade()?;
        if node.id != self.id || !node.alive.load(Ordering::Acquire) {
            return None;
        }
        drop(state_guard);
        Some(SharedHandle { arena, node })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn int(value: Value) -> i64 {
        match value {
            Value::Int(value) => value,
            other => panic!("expected Int, got {other:?}"),
        }
    }

    #[test]
    fn shared_values_freeze_thaw_and_mutate_without_aliasing_local_snapshots() {
        let arena = SharedArena::new(1_000);
        let shared = arena
            .share(Value::list(vec![Value::Int(1), Value::Int(2)]))
            .unwrap();
        let mut snapshot = shared.get().unwrap();
        let Value::List(values) = &mut snapshot else {
            panic!("expected list")
        };
        values.push(Value::Int(3));
        assert_eq!(
            shared.get().unwrap(),
            Value::list(vec![Value::Int(1), Value::Int(2)])
        );
        shared.set(snapshot).unwrap();
        assert_eq!(
            shared.get().unwrap(),
            Value::list(vec![Value::Int(1), Value::Int(2), Value::Int(3)])
        );
    }

    #[test]
    fn shared_update_commits_a_versioned_replacement() {
        let arena = SharedArena::new(100);
        let shared = arena.share(Value::Int(10)).unwrap();
        shared
            .update(|value| Ok(Value::Int(int(value) + 5)))
            .unwrap();
        assert_eq!(int(shared.get().unwrap()), 15);
        assert_eq!(shared.version(), 1);
    }

    #[test]
    fn shared_update_detects_a_version_conflict_without_overwriting() {
        let arena = SharedArena::new(100);
        let shared = arena.share(Value::Int(10)).unwrap();
        let concurrent = shared.clone();
        let result = shared.update(move |value| {
            concurrent.set(Value::Int(20))?;
            Ok(Value::Int(int(value) + 1))
        });
        assert_eq!(result, Err(ShareError::UpdateConflict));
        assert_eq!(int(shared.get().unwrap()), 20);
    }

    #[test]
    fn weak_handle_upgrades_while_live_and_fails_after_last_strong_owner() {
        let arena = SharedArena::new(100);
        let shared = arena.share(Value::Int(7)).unwrap();
        let weak = shared.downgrade();
        assert_eq!(int(weak.upgrade().unwrap().get().unwrap()), 7);
        drop(shared);
        assert!(weak.upgrade().is_none());
    }

    #[test]
    fn collector_reclaims_unreachable_self_cycle_and_invalidates_weak_handle() {
        let arena = SharedArena::new(100);
        let shared = arena.share(Value::Unit).unwrap();
        let weak = shared.downgrade();
        shared
            .set(Value::list(vec![Value::Shared(shared.clone())]))
            .unwrap();
        drop(shared);
        let result = arena.collect_cycles().unwrap();
        assert!(matches!(
            result,
            CollectionResult::Complete {
                reclaimed_nodes: 1,
                ..
            }
        ));
        assert!(weak.upgrade().is_none());
    }

    #[test]
    fn collector_reclaims_two_node_cycle() {
        let arena = SharedArena::new(100);
        let first = arena.share(Value::Unit).unwrap();
        let second = arena.share(Value::Unit).unwrap();
        let first_weak = first.downgrade();
        let second_weak = second.downgrade();
        first
            .set(Value::list(vec![Value::Shared(second.clone())]))
            .unwrap();
        second
            .set(Value::list(vec![Value::Shared(first.clone())]))
            .unwrap();
        drop(first);
        drop(second);
        let result = arena.collect_cycles().unwrap();
        assert!(matches!(
            result,
            CollectionResult::Complete {
                reclaimed_nodes: 2,
                ..
            }
        ));
        assert!(first_weak.upgrade().is_none());
        assert!(second_weak.upgrade().is_none());
    }

    #[test]
    fn externally_rooted_cycle_survives_then_is_reclaimed_after_root_drop() {
        let arena = SharedArena::new(100);
        let first = arena.share(Value::Unit).unwrap();
        let second = arena.share(Value::Unit).unwrap();
        let weak = first.downgrade();
        first.set(Value::Shared(second.clone())).unwrap();
        second.set(Value::Shared(first.clone())).unwrap();
        drop(second);
        assert!(matches!(
            arena.collect_cycles().unwrap(),
            CollectionResult::Complete {
                reclaimed_nodes: 0,
                ..
            }
        ));
        assert!(weak.upgrade().is_some());
        drop(first);
        assert!(matches!(
            arena.collect_cycles().unwrap(),
            CollectionResult::Complete {
                reclaimed_nodes: 2,
                ..
            }
        ));
        assert!(weak.upgrade().is_none());
    }

    #[test]
    fn collector_defers_entire_pass_when_work_budget_is_exceeded() {
        let arena = SharedArena::new(0);
        let shared = arena.share(Value::Unit).unwrap();
        let weak = shared.downgrade();
        shared.set(Value::Shared(shared.clone())).unwrap();
        drop(shared);
        assert!(matches!(
            arena.collect_cycles().unwrap(),
            CollectionResult::Deferred { budget: 0, .. }
        ));
        assert!(weak.upgrade().is_some());
    }

    #[test]
    fn foreign_arena_edges_are_rejected() {
        let first_arena = SharedArena::new(100);
        let second_arena = SharedArena::new(100);
        let first = first_arena.share(Value::Int(1)).unwrap();
        assert_eq!(
            second_arena.share(Value::Shared(first)),
            Err(ShareError::ForeignArena)
        );
    }

    #[test]
    fn closures_are_rejected_at_the_shared_boundary() {
        let arena = SharedArena::new(100);
        let closure = Value::Closure(crate::ClosureValue {
            function: "closure".into(),
            captures: Vec::new(),
            parameters: Vec::new(),
            result: Box::new(astra_ir::IrType::Unit),
        });
        assert_eq!(arena.share(closure), Err(ShareError::UnsupportedClosure));
    }

    #[test]

    fn dropping_parent_removes_its_edge_before_root_accounting() {
        let arena = SharedArena::new(100);
        let child = arena.share(Value::Int(42)).unwrap();
        let child_weak = child.downgrade();
        let parent = arena.share(Value::Shared(child.clone())).unwrap();
        drop(parent);
        assert!(matches!(
            arena.collect_cycles().unwrap(),
            CollectionResult::Complete {
                reclaimed_nodes: 0,
                ..
            }
        ));
        assert_eq!(int(child_weak.upgrade().unwrap().get().unwrap()), 42);
        drop(child);
        assert!(child_weak.upgrade().is_none());
    }
    #[test]
    fn weak_edges_do_not_keep_target_nodes_alive() {
        let arena = SharedArena::new(100);
        let target = arena.share(Value::Int(9)).unwrap();
        let weak = target.downgrade();
        let holder = arena.share(Value::Weak(weak.clone())).unwrap();
        drop(target);
        assert!(weak.upgrade().is_none());
        assert!(matches!(holder.get().unwrap(), Value::Weak(_)));
    }

    #[test]
    fn nested_composite_strong_edges_are_counted_and_removed() {
        let arena = SharedArena::new(100);
        let target = arena.share(Value::Int(11)).unwrap();
        let weak = target.downgrade();
        let payload = Value::Record {
            record_name: "Holder".into(),
            fields: vec![
                Value::Optional(Some(Box::new(Value::Shared(target.clone())))),
                Value::tuple(vec![Value::Shared(target.clone())]),
                Value::Fallible(Ok(Box::new(Value::Shared(target.clone())))),
            ],
        };
        let holder = arena.share(payload).unwrap();
        drop(target);
        assert!(weak.upgrade().is_some());
        holder.set(Value::Unit).unwrap();
        assert!(weak.upgrade().is_none());
    }

    #[test]
    fn shared_handle_types_are_send_and_sync() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<SharedArena>();
        assert_send_sync::<SharedHandle>();
        assert_send_sync::<WeakHandle>();
    }
    #[test]
    fn collector_reclaims_long_branching_cycle() {
        let arena = SharedArena::new(10_000);
        let nodes: Vec<_> = (0..12)
            .map(|value| arena.share(Value::Int(value)).unwrap())
            .collect();
        let weak: Vec<_> = nodes.iter().map(SharedHandle::downgrade).collect();
        for index in 0..nodes.len() {
            let next = (index + 1) % nodes.len();
            let branch = (index * 7 + 3) % nodes.len();
            nodes[index]
                .set(Value::list(vec![
                    Value::Shared(nodes[next].clone()),
                    Value::Shared(nodes[branch].clone()),
                ]))
                .unwrap();
        }
        drop(nodes);
        assert!(matches!(
            arena.collect_cycles().unwrap(),
            CollectionResult::Complete {
                reclaimed_nodes: 12,
                ..
            }
        ));
        assert!(weak.iter().all(|handle| handle.upgrade().is_none()));
    }

    #[test]
    fn collector_reclaims_unrooted_component_and_preserves_rooted_component() {
        let arena = SharedArena::new(100);
        let cycle_a = arena.share(Value::Unit).unwrap();
        let cycle_b = arena.share(Value::Unit).unwrap();
        let rooted = arena.share(Value::Unit).unwrap();
        let rooted_child = arena.share(Value::Int(55)).unwrap();
        let cycle_weak = cycle_a.downgrade();
        let rooted_weak = rooted_child.downgrade();
        cycle_a.set(Value::Shared(cycle_b.clone())).unwrap();
        cycle_b.set(Value::Shared(cycle_a.clone())).unwrap();
        rooted.set(Value::Shared(rooted_child.clone())).unwrap();
        drop(cycle_a);
        drop(cycle_b);
        drop(rooted_child);
        assert!(matches!(
            arena.collect_cycles().unwrap(),
            CollectionResult::Complete {
                reclaimed_nodes: 2,
                ..
            }
        ));
        assert!(cycle_weak.upgrade().is_none());
        assert!(rooted_weak.upgrade().is_some());
        drop(rooted);
        assert!(matches!(
            arena.collect_cycles().unwrap(),
            CollectionResult::Complete {
                reclaimed_nodes: 0,
                ..
            }
        ));
        assert!(rooted_weak.upgrade().is_none());
    }

    #[test]
    fn repeated_collection_is_idempotent() {
        let arena = SharedArena::new(100);
        let first = arena.share(Value::Unit).unwrap();
        let second = arena.share(Value::Unit).unwrap();
        first.set(Value::Shared(second.clone())).unwrap();
        second.set(Value::Shared(first.clone())).unwrap();
        drop(first);
        drop(second);
        assert!(matches!(
            arena.collect_cycles().unwrap(),
            CollectionResult::Complete {
                reclaimed_nodes: 2,
                ..
            }
        ));
        assert!(matches!(
            arena.collect_cycles().unwrap(),
            CollectionResult::Complete {
                reclaimed_nodes: 0,
                ..
            }
        ));
    }

    #[test]
    fn arena_drop_breaks_multi_node_cycles() {
        let arena = SharedArena::new(100);
        let first = arena.share(Value::Unit).unwrap();
        let second = arena.share(Value::Unit).unwrap();
        let first_weak = first.downgrade();
        let second_weak = second.downgrade();
        first.set(Value::Shared(second.clone())).unwrap();
        second.set(Value::Shared(first.clone())).unwrap();
        drop(first);
        drop(second);
        drop(arena);
        assert!(first_weak.upgrade().is_none());
        assert!(second_weak.upgrade().is_none());
    }

    #[test]
    fn panicking_update_does_not_leave_arena_locks_held() {
        let arena = SharedArena::new(100);
        let shared = arena.share(Value::Int(8)).unwrap();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _ = shared.update(|_| -> Result<Value, ShareError> { panic!("update panic") });
        }));
        assert!(result.is_err());
        assert_eq!(int(shared.get().unwrap()), 8);
        shared.set(Value::Int(9)).unwrap();
        assert_eq!(int(shared.get().unwrap()), 9);
    }
    #[test]
    fn dropping_arena_breaks_cycles_even_without_explicit_collection() {
        let arena = SharedArena::new(100);
        let shared = arena.share(Value::Unit).unwrap();
        let weak = shared.downgrade();
        shared.set(Value::Shared(shared.clone())).unwrap();
        drop(shared);
        drop(arena);
        assert!(weak.upgrade().is_none());
    }
}
