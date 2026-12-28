use astra_ir::lower;
use astra_sema::check;
use astra_syntax::parse;
use astra_vm::{MapKey, Value, Vm, compile};
use std::{
    collections::{BTreeMap, BTreeSet},
    hint::black_box,
    time::Instant,
};

const SOURCE: &str = r"
fn scalar() -> Int {
    var total = 0
    for index in 0..1000 {
        total += index
    }
    total
}

fn closure_calls() -> Int {
    let increment = (value: Int) => value + 1
    var total = 0
    for index in 0..1000 {
        total += increment(index)
    }
    total
}

fn list_clone_1024(values: List<Int>) -> Int {
    let copy = values
    copy[0]
}

fn list_read_1024(values: List<Int>) -> Int {
    values[0]
}

fn list_mutate_1024(values: List<Int>) -> Int {
    var copy = values
    copy[0] = 99
    copy[0]
}

fn map_lookup_1024(values: Map<Int, Int>) -> Int {
    values[42]
}

fn map_insert_1024(values: Map<Int, Int>) -> Int {
    var copy = values
    copy[10000] = 7
    copy[10000]
}

fn map_iterate_1024(values: Map<Int, Int>) -> Int {
    var total = 0
    for entry in values {
        total += entry[1]
    }
    total
}

fn set_contains_1024(values: Set<Int>) -> Bool {
    values.contains(42)
}

fn set_iterate_1024(values: Set<Int>) -> Int {
    var total = 0
    for value in values {
        total += value
    }
    total
}

fn tuple_access(values: (Int, Int, Int, Int)) -> Int {
    values[2]
}

fn nested_mutate_256x2(values: List<List<Int>>) -> Int {
    var outer = values
    var inner = outer[0]
    inner[0] = 77
    inner[0]
}
";

fn compile_source() -> Vm {
    let parsed = parse(SOURCE);
    assert!(
        parsed.diagnostics.is_empty(),
        "parse diagnostics: {:?}",
        parsed.diagnostics
    );
    let checked = check(&parsed.module);
    assert!(
        !checked.has_errors(),
        "semantic diagnostics: {:?}",
        checked.diagnostics
    );
    let lowered = lower(&parsed.module);
    assert!(
        lowered.diagnostics.is_empty(),
        "IR diagnostics: {:?}",
        lowered.diagnostics
    );
    Vm::new(compile(&lowered.program))
}

fn measure(
    vm: &Vm,
    function: &str,
    mut arguments: impl FnMut() -> Vec<Value>,
    iterations: u32,
) -> f64 {
    for _ in 0..50 {
        black_box(vm.run(function, arguments()).expect("warmup VM run"));
    }
    let inputs = (0..iterations).map(|_| arguments()).collect::<Vec<_>>();
    let started = Instant::now();
    for args in inputs {
        black_box(vm.run(function, args).expect("measured VM run"));
    }
    started.elapsed().as_secs_f64() * 1_000_000_000.0 / f64::from(iterations)
}

fn list_input(size: usize) -> Value {
    Value::list(
        (0..size)
            .map(|index| Value::Int(i64::try_from(index).expect("index fits i64")))
            .collect(),
    )
}

fn map_input(size: usize) -> Value {
    Value::map(
        (0..size)
            .map(|index| {
                let key = i64::try_from(index).expect("index fits i64");
                (MapKey::Int(key), Value::Int(key))
            })
            .collect::<BTreeMap<_, _>>(),
    )
}

fn set_input(size: usize) -> Value {
    Value::set(
        (0..size)
            .map(|index| MapKey::Int(i64::try_from(index).expect("index fits i64")))
            .collect::<BTreeSet<_>>(),
    )
}

fn main() {
    let vm = compile_source();
    let list = list_input(1_024);
    let map = map_input(1_024);
    let set = set_input(1_024);
    let tuple = Value::tuple(vec![
        Value::Int(1),
        Value::Int(2),
        Value::Int(3),
        Value::Int(4),
    ]);
    let nested = Value::list(vec![list_input(256), list_input(256)]);

    println!("Astra VM representative workload benchmark");
    println!(
        "mode: optimized cargo bench; compile time excluded; 50 warmups; 5 samples per workload"
    );
    println!("workload,sample,iterations,ns_per_run");
    for workload in [
        ("scalar", 500_u32, 0_u8),
        ("closure_calls", 500, 0),
        ("list_clone_1024", 1_000, 1),
        ("list_read_1024", 1_000, 1),
        ("list_mutate_1024", 1_000, 1),
        ("map_lookup_1024", 1_000, 2),
        ("map_insert_1024", 1_000, 2),
        ("map_iterate_1024", 20, 2),
        ("set_contains_1024", 1_000, 3),
        ("set_iterate_1024", 200, 3),
        ("tuple_access", 1_000, 4),
        ("nested_mutate_256x2", 500, 5),
    ] {
        for sample in 1..=5 {
            let ns = measure(
                &vm,
                workload.0,
                || match workload.2 {
                    0 => Vec::new(),
                    1 => vec![list.clone()],
                    2 => vec![map.clone()],
                    3 => vec![set.clone()],
                    4 => vec![tuple.clone()],
                    5 => vec![nested.clone()],
                    _ => unreachable!(),
                },
                workload.1,
            );
            println!("{},{sample},{},{ns:.1}", workload.0, workload.1);
        }
    }
}
