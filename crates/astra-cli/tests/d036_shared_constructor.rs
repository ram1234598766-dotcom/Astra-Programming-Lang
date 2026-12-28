use std::{
    fs,
    process::Command,
    sync::atomic::{AtomicUsize, Ordering},
};

static NEXT_FILE: AtomicUsize = AtomicUsize::new(0);

fn source_file(source: &str) -> std::path::PathBuf {
    let id = NEXT_FILE.fetch_add(1, Ordering::Relaxed);
    let path =
        std::env::temp_dir().join(format!("astra-cli-d036-{}-{id}.astra", std::process::id()));
    fs::write(&path, source).expect("write temporary Astra source");
    path
}

#[test]
fn shared_constructor_is_typed_and_executes_in_the_vm() {
    let path = source_file("fn main() -> Int { let value: Shared<Int> = Shared(42)\n 42 }\n");
    let output = Command::new(env!("CARGO_BIN_EXE_astra"))
        .arg("run")
        .arg(&path)
        .output()
        .expect("run Astra CLI");
    let _ = fs::remove_file(&path);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "42");
}

#[test]
fn shared_get_returns_a_snapshot_in_the_vm() {
    let path =
        source_file("fn main() -> Int { let value: Shared<Int> = Shared(42)\n value.get() }\n");
    let output = Command::new(env!("CARGO_BIN_EXE_astra"))
        .arg("run")
        .arg(&path)
        .output()
        .expect("run Astra CLI");
    let _ = fs::remove_file(&path);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "42");
}

#[test]
fn shared_set_replaces_the_payload_in_the_vm() {
    let path = source_file(
        "fn main() -> Int { let value: Shared<Int> = Shared(42)\n value.set(43)\n value.get() }\n",
    );
    let output = Command::new(env!("CARGO_BIN_EXE_astra"))
        .arg("run")
        .arg(&path)
        .output()
        .expect("run Astra CLI");
    let _ = fs::remove_file(&path);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "43");
}

#[test]
fn weak_upgrade_returns_the_live_shared_value_in_the_vm() {
    let path = source_file(
        "fn main() -> Int { let value: Shared<Int> = Shared(42)\n let weak: Weak<Int> = value.downgrade()\n match weak.upgrade() { Some(strong) => strong.get(), none => 0 } }\n",
    );
    let output = Command::new(env!("CARGO_BIN_EXE_astra"))
        .arg("run")
        .arg(&path)
        .output()
        .expect("run Astra CLI");
    let _ = fs::remove_file(&path);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "42");
}

#[test]
fn shared_update_invokes_a_typed_callback_in_the_vm() {
    let path = source_file(
        "fn main() -> Int { let value: Shared<Int> = Shared(41)\n let increment = 1\n value.update((current: Int) => current + increment)\n value.get() }\n",
    );
    let output = Command::new(env!("CARGO_BIN_EXE_astra"))
        .arg("run")
        .arg(&path)
        .output()
        .expect("run Astra CLI");
    let _ = fs::remove_file(&path);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "42");
}

#[test]
fn shared_update_rejects_a_callback_that_changes_the_observed_version() {
    let path = source_file(
        "fn main() -> Int { let value: Shared<Int> = Shared(41)\n value.update((current: Int) => { value.set(99)\n current + 1 })\n value.get() }\n",
    );
    let output = Command::new(env!("CARGO_BIN_EXE_astra"))
        .arg("run")
        .arg(&path)
        .output()
        .expect("run Astra CLI");
    let _ = fs::remove_file(&path);
    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr)
            .contains("changed while an update was being computed"),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}
