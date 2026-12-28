use astra_vm::{CollectionResult, SharedArena, SharedHandle, Value};
use std::{convert::TryFrom, time::Instant};

fn build_cycle(size: usize) -> (std::sync::Arc<SharedArena>, Vec<SharedHandle>) {
    let arena = SharedArena::new(size.saturating_mul(4).saturating_add(128));
    let mut handles = Vec::with_capacity(size);
    for index in 0..size {
        let value = i64::try_from(index).expect("benchmark index fits i64");
        handles.push(arena.share(Value::Int(value)).expect("create Shared node"));
    }
    for index in 0..size {
        let next = handles[(index + 1) % size].clone();
        handles[index]
            .set(Value::tuple(vec![Value::Shared(next)]))
            .expect("link cycle node");
    }
    (arena, handles)
}

fn main() {
    println!("Astra Shared graph collection benchmark");
    println!(
        "mode: optimized cargo bench; cycle creation and strong-handle release are outside timed region"
    );
    println!("nodes,sample,elapsed_ns,examined_nodes,examined_edges,reclaimed_nodes");
    for size in [16_usize, 256, 1_024, 4_096] {
        for sample in 1..=5 {
            let (arena, handles) = build_cycle(size);
            drop(handles);
            let started = Instant::now();
            let result = arena.collect_cycles().expect("collect unreachable cycle");
            let elapsed_ns = started.elapsed().as_nanos();
            match result {
                CollectionResult::Complete {
                    examined_nodes,
                    examined_edges,
                    reclaimed_nodes,
                } => println!(
                    "{size},{sample},{elapsed_ns},{examined_nodes},{examined_edges},{reclaimed_nodes}"
                ),
                CollectionResult::Deferred { budget, .. } => {
                    panic!("benchmark unexpectedly deferred at budget {budget}");
                }
            }
            drop(arena);
        }
    }
}
