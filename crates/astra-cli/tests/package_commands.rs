use astra_pkg::{LockedPackage, Lockfile};
use std::collections::{BTreeMap, BTreeSet};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_FIXTURE: AtomicU64 = AtomicU64::new(0);

fn fixture_dir() -> std::path::PathBuf {
    let path = std::env::temp_dir().join(format!(
        "astra-cli-package-{}-{}",
        std::process::id(),
        NEXT_FIXTURE.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&path).unwrap();
    path
}

fn locked_package(approved: bool) -> LockedPackage {
    LockedPackage {
        name: "text-kit".into(),
        alias: "text".into(),
        version: "1.2.3".into(),
        source: "https://github.com/example/text-kit.git".into(),
        tag: "v1.2.3".into(),
        commit: "a".repeat(40),
        tree_sha256: "b".repeat(64),
        dependencies: BTreeMap::new(),
        required_capabilities: BTreeSet::from(["files.read".into()]),
        approved_capabilities: if approved {
            BTreeSet::from(["files.read".into()])
        } else {
            BTreeSet::new()
        },
    }
}

#[test]
fn package_validate_command_accepts_the_documented_manifest() {
    let root = fixture_dir();
    let manifest = root.join("astra.toml");
    std::fs::write(
        &manifest,
        include_str!("../../../examples/package-manager/astra.toml"),
    )
    .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_astra"))
        .args(["package", "validate", manifest.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert!(stdout.contains("valid package sample-app v0.1.0"));
    assert!(stdout.contains("2 direct dependencies"));
    assert!(stdout.contains("files.read"));
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn package_audit_requires_explicit_approval_and_tree_displays_locked_packages() {
    let root = fixture_dir();
    let lock_path = root.join("astra.lock");
    let unapproved = Lockfile {
        lock_version: 1,
        packages: vec![locked_package(false)],
    };
    std::fs::write(&lock_path, unapproved.to_toml().unwrap()).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_astra"))
        .args(["package", "audit", lock_path.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(
        String::from_utf8(output.stdout)
            .unwrap()
            .contains("approval required: files.read")
    );

    let approved = Lockfile {
        lock_version: 1,
        packages: vec![locked_package(true)],
    };
    std::fs::write(&lock_path, approved.to_toml().unwrap()).unwrap();
    let audit = Command::new(env!("CARGO_BIN_EXE_astra"))
        .args(["package", "audit", lock_path.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(audit.status.success());
    assert!(
        String::from_utf8(audit.stdout)
            .unwrap()
            .contains("approved: files.read")
    );

    let tree = Command::new(env!("CARGO_BIN_EXE_astra"))
        .args(["package", "tree", lock_path.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(tree.status.success());
    assert!(
        String::from_utf8(tree.stdout)
            .unwrap()
            .contains("text v1.2.3 [text-kit]")
    );
    std::fs::remove_dir_all(root).unwrap();
}
