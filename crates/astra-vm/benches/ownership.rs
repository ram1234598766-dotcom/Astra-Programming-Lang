use astra_vm::{Tracked, Value};
use std::{hint::black_box, time::Instant};

fn measure<T>(mut operation: impl FnMut() -> T, iterations: u32) -> f64 {
    for _ in 0..iterations.min(100) {
        drop(black_box(operation()));
    }
    let mut retained = Vec::with_capacity(
        usize::try_from(iterations).expect("benchmark iteration count fits usize"),
    );
    let started = Instant::now();
    for _ in 0..iterations {
        retained.push(operation());
    }
    let elapsed = started.elapsed();
    black_box(&retained);
    drop(retained);
    elapsed.as_secs_f64() * 1_000_000_000.0 / f64::from(iterations)
}

fn main() {
    println!("Astra VM collection ownership microbenchmark");
    println!("mode: optimized cargo bench; values are ns/op; warmup <= 100 iterations");
    println!("clones are retained until timing ends to prevent clone/drop cancellation");
    println!("size,iterations,clone_ns,clone_then_mutate_ns");

    for (size, iterations) in [
        (16_usize, 100_000_u32),
        (1_024, 10_000_u32),
        (65_536, 200_u32),
    ] {
        let source: Tracked<Vec<Value>> = Tracked::untracked(
            (0..size)
                .map(|value| Value::Int(i64::try_from(value).expect("benchmark value fits i64")))
                .collect(),
        );
        let clone_ns = measure(|| source.clone(), iterations);
        let mutate_ns = measure(
            || {
                let mut cloned = source.clone();
                cloned[0] = Value::Int(99);
                cloned
            },
            iterations,
        );
        println!("{size},{iterations},{clone_ns:.1},{mutate_ns:.1}");
    }
}
