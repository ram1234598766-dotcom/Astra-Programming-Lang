use std::{
    fs,
    process::Command,
    sync::atomic::{AtomicUsize, Ordering},
};

static NEXT_FILE: AtomicUsize = AtomicUsize::new(0);

fn source_file(source: &str) -> std::path::PathBuf {
    let id = NEXT_FILE.fetch_add(1, Ordering::Relaxed);
    let path =
        std::env::temp_dir().join(format!("astra-cli-d030-{}-{id}.astra", std::process::id()));
    fs::write(&path, source).expect("write temporary Astra source");
    path
}

#[test]
fn runtime_failure_reports_source_location_and_ordered_call_stack() {
    let source = "fn crash() -> Int { 1 // 0 }\nfn main() -> Int { crash() }";
    let path = source_file(source);
    let output = Command::new(env!("CARGO_BIN_EXE_astra"))
        .arg("run")
        .arg(&path)
        .output()
        .expect("run Astra CLI");
    let _ = fs::remove_file(&path);

    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("runtime error: integer overflow or division by zero"),
        "{stderr}"
    );
    assert!(
        stderr.contains(&format!("{}:1:21", path.display())),
        "{stderr}"
    );
    assert!(stderr.contains("at main ("), "{stderr}");
    assert!(stderr.contains("at crash ("), "{stderr}");
    assert!(
        stderr.find("at main (").unwrap() < stderr.find("at crash (").unwrap(),
        "{stderr}"
    );
}
