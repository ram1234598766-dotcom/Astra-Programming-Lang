use astra_pkg::{LockedPackage, Lockfile, TreeEntry, canonical_tree_sha256, write_cache_archive};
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
fn package_resolve_writes_a_deterministic_lockfile_and_can_replace_it() {
    let root = fixture_dir();
    let manifest = root.join("astra.toml");
    std::fs::write(
        &manifest,
        "[package]\nname = \"resolve-smoke\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    )
    .unwrap();

    let first = Command::new(env!("CARGO_BIN_EXE_astra"))
        .args(["package", "resolve", manifest.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(
        first.status.success(),
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );
    let lock_path = root.join("astra.lock");
    let first_lock = std::fs::read_to_string(&lock_path).unwrap();
    assert!(first_lock.contains("lock_version = 1"));
    assert!(first_lock.contains("packages = []"));

    let second = Command::new(env!("CARGO_BIN_EXE_astra"))
        .args(["package", "resolve", manifest.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(
        second.status.success(),
        "{}",
        String::from_utf8_lossy(&second.stderr)
    );
    assert_eq!(std::fs::read_to_string(&lock_path).unwrap(), first_lock);
    std::fs::remove_dir_all(root).unwrap();
}
#[test]
fn package_remove_updates_manifest_and_resolves_an_empty_lock() {
    let root = fixture_dir();
    let manifest = root.join("astra.toml");
    std::fs::write(
        &manifest,
        "[package]\nname = \"remove-smoke\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[dependencies]\ntext = { git = \"https://github.com/example/text.git\", version = \"^1.0\" }\n",
    ).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_astra"))
        .args(["package", "remove", "text", manifest.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let updated = std::fs::read_to_string(&manifest).unwrap();
    assert!(!updated.contains("text ="));
    let lock = Lockfile::parse(&std::fs::read_to_string(root.join("astra.lock")).unwrap()).unwrap();
    assert_eq!(lock.packages, Vec::<LockedPackage>::new());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn package_add_rejects_duplicate_alias_and_invalid_requirement_without_mutation() {
    let root = fixture_dir();
    let manifest = root.join("astra.toml");
    let original = "[package]\nname = \"add-smoke\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[dependencies]\ntext = { git = \"https://github.com/example/text.git\", version = \"^1.0\" }\n";
    std::fs::write(&manifest, original).unwrap();
    let duplicate = Command::new(env!("CARGO_BIN_EXE_astra"))
        .args([
            "package",
            "add",
            "text",
            "https://github.com/example/other.git",
            "^1.0",
            manifest.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(duplicate.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&duplicate.stderr).contains("already exists"));
    let invalid = Command::new(env!("CARGO_BIN_EXE_astra"))
        .args([
            "package",
            "add",
            "other",
            "https://github.com/example/other.git",
            "not-semver",
            manifest.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(invalid.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&invalid.stderr).contains("invalid version requirement"));
    assert_eq!(std::fs::read_to_string(&manifest).unwrap(), original);
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn package_update_resolves_and_rewrites_lock_for_empty_project() {
    let root = fixture_dir();
    let manifest = root.join("astra.toml");
    std::fs::write(
        &manifest,
        "[package]\nname = \"update-smoke\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    )
    .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_astra"))
        .args(["package", "update", manifest.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let lock = Lockfile::parse(&std::fs::read_to_string(root.join("astra.lock")).unwrap()).unwrap();
    assert_eq!(lock.packages, Vec::<LockedPackage>::new());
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

#[test]
fn package_install_locked_offline_materializes_verified_cached_source() {
    let root = fixture_dir();
    let entries = vec![
        TreeEntry {
            path: "README.md".into(),
            mode: 0o100_644,
            bytes: b"cached package source".to_vec(),
        },
        TreeEntry {
            path: "src/lib.astra".into(),
            mode: 0o100_644,
            bytes: b"pub fn answer() -> Int { 42 }".to_vec(),
        },
    ];
    let hash = canonical_tree_sha256(&entries).unwrap();
    let mut package = locked_package(true);
    package.tree_sha256 = hash.clone();
    package.required_capabilities.clear();
    package.approved_capabilities.clear();
    let lock = Lockfile {
        lock_version: 1,
        packages: vec![package],
    };
    let lock_path = root.join("astra.lock");
    std::fs::write(&lock_path, lock.to_toml().unwrap()).unwrap();
    let cache = root
        .join(".astra/cache/sha256")
        .join(format!("{hash}.aspk"));
    write_cache_archive(&cache, &entries, &hash).unwrap();

    let output = Command::new(env!("CARGO_BIN_EXE_astra"))
        .args([
            "package",
            "install",
            "--locked",
            "--offline",
            lock_path.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        String::from_utf8(output.stdout)
            .unwrap()
            .contains("1 newly installed")
    );
    assert_eq!(
        std::fs::read(root.join(".astra/packages/text/README.md")).unwrap(),
        b"cached package source"
    );

    let second = Command::new(env!("CARGO_BIN_EXE_astra"))
        .args([
            "package",
            "install",
            "--locked",
            "--offline",
            lock_path.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        second.status.success(),
        "{}",
        String::from_utf8_lossy(&second.stderr)
    );
    assert!(
        String::from_utf8(second.stdout)
            .unwrap()
            .contains("1 already present")
    );
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn package_install_locked_offline_fails_on_missing_cache_and_unapproved_capabilities() {
    let root = fixture_dir();
    let lock_path = root.join("astra.lock");
    let missing_cache = Lockfile {
        lock_version: 1,
        packages: vec![locked_package(true)],
    };
    std::fs::write(&lock_path, missing_cache.to_toml().unwrap()).unwrap();
    let missing = Command::new(env!("CARGO_BIN_EXE_astra"))
        .args([
            "package",
            "install",
            "--locked",
            "--offline",
            lock_path.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(missing.status.code(), Some(1));
    assert!(
        String::from_utf8(missing.stderr)
            .unwrap()
            .contains("offline cache miss")
    );
    assert!(!root.join(".astra/packages/text").exists());

    let unapproved = Lockfile {
        lock_version: 1,
        packages: vec![locked_package(false)],
    };
    std::fs::write(&lock_path, unapproved.to_toml().unwrap()).unwrap();
    let approval = Command::new(env!("CARGO_BIN_EXE_astra"))
        .args([
            "package",
            "install",
            "--locked",
            "--offline",
            lock_path.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert_eq!(approval.status.code(), Some(1));
    assert!(
        String::from_utf8(approval.stderr)
            .unwrap()
            .contains("explicit approval")
    );
    assert!(!root.join(".astra").exists());
    std::fs::remove_dir_all(root).unwrap();
}
