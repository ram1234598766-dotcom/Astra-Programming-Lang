use std::{
    fs,
    io::Write,
    process::{Command, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
};

static NEXT_FILE: AtomicUsize = AtomicUsize::new(0);

fn source_file(source: &str) -> std::path::PathBuf {
    let id = NEXT_FILE.fetch_add(1, Ordering::Relaxed);
    let path =
        std::env::temp_dir().join(format!("astra-cli-d025-{}-{id}.astra", std::process::id()));
    fs::write(&path, source).expect("write temporary Astra source");
    path
}

#[test]
fn run_exits_nonzero_for_unhandled_fallible_error() {
    let path = source_file("fn main() -> Int! { fail \"unavailable\" }");
    let output = Command::new(env!("CARGO_BIN_EXE_astra"))
        .arg("run")
        .arg(&path)
        .output()
        .expect("run Astra CLI");
    let _ = fs::remove_file(&path);

    assert_eq!(output.status.code(), Some(1));
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("unhandled fallible error: unavailable"),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn run_keeps_successful_fallible_result_at_zero_exit() {
    let path = source_file("fn main() -> Int! { 42 }");
    let output = Command::new(env!("CARGO_BIN_EXE_astra"))
        .arg("run")
        .arg(&path)
        .output()
        .expect("run Astra CLI");
    let _ = fs::remove_file(&path);

    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "Ok(42)");
}

#[test]
fn repl_displays_fallible_errors_without_exiting() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_astra"))
        .arg("repl")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start Astra REPL");
    child
        .stdin
        .take()
        .expect("REPL stdin")
        .write_all(b"fn failer() -> Int! { fail \"unavailable\" }\n:call failer\n:quit\n")
        .expect("write REPL input");
    let output = child.wait_with_output().expect("wait for Astra REPL");

    assert!(output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("Err(unavailable)"),
        "stdout: {stdout}; stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(stdout.contains("Goodbye."), "stdout: {stdout}");
}
