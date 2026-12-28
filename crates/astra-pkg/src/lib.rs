//! Secure, reproducible package-management primitives for Astra.
//!
//! Package installation is data-only: this crate never executes package code,
//! build scripts, or dependency-provided commands.

use semver::{Version, VersionReq};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_TEMP_DIRECTORY: AtomicU64 = AtomicU64::new(0);
#[cfg(windows)]
const DISABLED_HOOKS_CONFIG: &str = "core.hooksPath=NUL";
#[cfg(not(windows))]
const DISABLED_HOOKS_CONFIG: &str = "core.hooksPath=/dev/null";

const MAX_FILES: usize = 10_000;
const MAX_PACKAGES: usize = 1_024;
const MAX_DIRECT_DEPENDENCIES: usize = 256;
const MAX_TREE_LISTING_BYTES: usize = 2 * 1024 * 1024;
const MAX_TREE_ARCHIVE_BYTES: u64 = 128 * 1024 * 1024;
const TREE_ARCHIVE_MAGIC: &[u8] = b"ASTRAPKG\0\x01";
const MAX_FILE_BYTES: u64 = 16 * 1024 * 1024;
const MAX_TREE_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub package: Package,
    #[serde(default)]
    pub dependencies: BTreeMap<String, Dependency>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Package {
    pub name: String,
    pub version: String,
    #[serde(default = "default_edition")]
    pub edition: String,
    #[serde(default)]
    pub capabilities: Capabilities,
}

fn default_edition() -> String {
    "2024".to_owned()
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Capabilities {
    #[serde(default)]
    pub required: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Dependency {
    #[serde(default)]
    pub package: Option<String>,
    pub git: String,
    pub version: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Lockfile {
    pub lock_version: u32,
    pub packages: Vec<LockedPackage>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct LockedPackage {
    pub name: String,
    pub alias: String,
    pub version: String,
    pub source: String,
    pub tag: String,
    pub commit: String,
    pub tree_sha256: String,
    #[serde(default)]
    pub dependencies: BTreeMap<String, String>,
    #[serde(default)]
    pub required_capabilities: BTreeSet<String>,
    #[serde(default)]
    pub approved_capabilities: BTreeSet<String>,
}

impl Manifest {
    /// Parse and validate an `astra.toml` manifest.
    ///
    /// # Errors
    /// Returns an error for malformed TOML or invalid package fields.
    pub fn parse(source: &str) -> Result<Self, PackageError> {
        let manifest: Self = toml::from_str(source)
            .map_err(|error| PackageError::InvalidManifest(error.to_string()))?;
        manifest.validate()?;
        Ok(manifest)
    }

    /// Validate all package fields and cross-field invariants.
    ///
    /// # Errors
    /// Returns an error when a field violates the package contract.
    pub fn validate(&self) -> Result<(), PackageError> {
        validate_package_name(&self.package.name)?;
        Version::parse(&self.package.version).map_err(|error| {
            PackageError::InvalidManifest(format!("invalid package version: {error}"))
        })?;
        if self.package.edition != "2024" {
            return Err(PackageError::InvalidManifest(format!(
                "unsupported package edition '{}'; supported edition is 2024",
                self.package.edition
            )));
        }
        validate_capabilities(&self.package.capabilities.required)?;
        if self.dependencies.len() > MAX_DIRECT_DEPENDENCIES {
            return Err(PackageError::InvalidManifest(
                "package declares too many direct dependencies".into(),
            ));
        }
        let mut aliases = BTreeSet::new();
        for (alias, dependency) in &self.dependencies {
            validate_alias(alias)?;
            if !aliases.insert(alias) {
                return Err(PackageError::InvalidManifest(format!(
                    "duplicate dependency alias '{alias}'"
                )));
            }
            if let Some(name) = &dependency.package {
                validate_package_name(name)?;
            }
            validate_git_source(&dependency.git)?;
            let requirement = VersionReq::parse(&dependency.version).map_err(|error| {
                PackageError::InvalidManifest(format!(
                    "dependency '{alias}' has invalid version requirement: {error}"
                ))
            })?;
            if let Some(tag) = pinned_git_tag(&dependency.git)? {
                let tag_version = Version::parse(tag.strip_prefix('v').unwrap_or(&tag))
                    .map_err(|error| PackageError::InvalidManifest(error.to_string()))?;
                if !requirement.matches(&tag_version) {
                    return Err(PackageError::InvalidManifest(format!(
                        "dependency '{alias}' pinned tag {tag} does not satisfy {}",
                        dependency.version
                    )));
                }
            }
        }
        Ok(())
    }
}

impl Lockfile {
    /// Parse and validate an `astra.lock` document.
    ///
    /// # Errors
    /// Returns an error for malformed TOML or invalid package fields.
    pub fn parse(source: &str) -> Result<Self, PackageError> {
        let lock: Self = toml::from_str(source)
            .map_err(|error| PackageError::InvalidLockfile(error.to_string()))?;
        lock.validate()?;
        Ok(lock)
    }

    /// Validate lockfile identities, Git references, hashes, dependency edges, and approvals.
    ///
    /// # Errors
    /// Returns an error when a field violates the package contract.
    #[allow(clippy::too_many_lines)]
    pub fn validate(&self) -> Result<(), PackageError> {
        if self.packages.len() > MAX_PACKAGES {
            return Err(PackageError::InvalidLockfile(
                "lockfile contains too many packages".into(),
            ));
        }
        if self.lock_version != 1 {
            return Err(PackageError::InvalidLockfile(format!(
                "unsupported lockfile version {}",
                self.lock_version
            )));
        }
        let mut identities = BTreeSet::new();
        let mut aliases = BTreeSet::new();
        for package in &self.packages {
            validate_package_name(&package.name)?;
            validate_alias(&package.alias)?;
            let version = Version::parse(&package.version)
                .map_err(|error| PackageError::InvalidLockfile(error.to_string()))?;
            let identity = (package.name.clone(), version.major);
            if !identities.insert(identity) {
                return Err(PackageError::InvalidLockfile(format!(
                    "duplicate package-major identity '{}'",
                    package.alias
                )));
            }
            if !aliases.insert(package.alias.clone()) {
                return Err(PackageError::InvalidLockfile(format!(
                    "duplicate package alias '{}'",
                    package.alias
                )));
            }
            let canonical_source = validate_git_source(&package.source)?;
            if canonical_source != package.source || !package.source.starts_with("https://") {
                return Err(PackageError::InvalidLockfile(format!(
                    "package '{}' source is not a canonical HTTPS URL",
                    package.alias
                )));
            }
            if package.tag.is_empty()
                || package.tag.starts_with('-')
                || package.tag.contains('/')
                || package.tag.contains('\\')
                || package
                    .tag
                    .bytes()
                    .any(|byte| byte.is_ascii_whitespace() || byte.is_ascii_control())
            {
                return Err(PackageError::InvalidLockfile(format!(
                    "package '{}' has an invalid Git tag",
                    package.alias
                )));
            }
            let tag_version = package.tag.strip_prefix('v').unwrap_or(&package.tag);
            if Version::parse(tag_version).map_or(true, |tag_version| tag_version != version) {
                return Err(PackageError::InvalidLockfile(format!(
                    "package '{}' tag does not match locked version {}",
                    package.alias, package.version
                )));
            }
            if !(package.commit.len() == 40 || package.commit.len() == 64)
                || !package.commit.bytes().all(|byte| byte.is_ascii_hexdigit())
            {
                return Err(PackageError::InvalidLockfile(format!(
                    "package '{}' has an invalid full commit SHA",
                    package.alias
                )));
            }
            if package.tree_sha256.len() != 64
                || !package
                    .tree_sha256
                    .bytes()
                    .all(|byte| byte.is_ascii_hexdigit())
                || package.tree_sha256 != package.tree_sha256.to_ascii_lowercase()
            {
                return Err(PackageError::InvalidLockfile(format!(
                    "package '{}' has an invalid SHA-256 tree hash",
                    package.alias
                )));
            }
            validate_capabilities(
                &package
                    .required_capabilities
                    .iter()
                    .cloned()
                    .collect::<Vec<_>>(),
            )?;
            validate_capabilities(
                &package
                    .approved_capabilities
                    .iter()
                    .cloned()
                    .collect::<Vec<_>>(),
            )?;
            if package
                .approved_capabilities
                .iter()
                .any(|capability| !package.required_capabilities.contains(capability))
            {
                return Err(PackageError::InvalidLockfile(format!(
                    "package '{}' approves a capability it does not require",
                    package.alias
                )));
            }
        }
        let mut graph = BTreeMap::new();
        for package in &self.packages {
            let mut edges = Vec::new();
            for (dependency_alias, target_alias) in &package.dependencies {
                validate_alias(dependency_alias)?;
                validate_alias(target_alias)?;
                let Some(_) = self
                    .packages
                    .iter()
                    .find(|candidate| candidate.alias == *target_alias)
                else {
                    return Err(PackageError::InvalidLockfile(format!(
                        "package '{}' dependency '{}' points to missing package alias '{}'",
                        package.alias, dependency_alias, target_alias
                    )));
                };
                edges.push(target_alias.clone());
            }
            graph.insert(package.alias.clone(), edges);
        }
        if let Some(cycle) = find_dependency_cycle(&graph) {
            return Err(PackageError::InvalidLockfile(format!(
                "dependency cycle: {}",
                cycle.join(" -> ")
            )));
        }
        Ok(())
    }

    /// Serialize this validated lockfile in deterministic pretty TOML form.
    ///
    /// # Errors
    /// Returns an error if validation or TOML serialization fails.
    pub fn to_toml(&self) -> Result<String, PackageError> {
        self.validate()?;
        let mut canonical = self.clone();
        canonical.packages.sort_by(|left, right| {
            let left_major = Version::parse(&left.version).map_or(0, |version| version.major);
            let right_major = Version::parse(&right.version).map_or(0, |version| version.major);
            (&left.name, left_major, &left.alias).cmp(&(&right.name, right_major, &right.alias))
        });
        toml::to_string_pretty(&canonical)
            .map_err(|error| PackageError::InvalidLockfile(error.to_string()))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PackageError {
    InvalidManifest(String),
    InvalidLockfile(String),
    InvalidSource(String),
    Resolution(String),
    Git(String),
    UnsafeTree(String),
    Io(String),
}

impl std::fmt::Display for PackageError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (kind, message) = match self {
            Self::InvalidManifest(message) => ("invalid manifest", message),
            Self::InvalidLockfile(message) => ("invalid lockfile", message),
            Self::InvalidSource(message) => ("invalid package source", message),
            Self::Resolution(message) => ("dependency resolution failed", message),
            Self::Git(message) => ("Git operation failed", message),
            Self::UnsafeTree(message) => ("unsafe package tree", message),
            Self::Io(message) => ("package I/O failed", message),
        };
        write!(formatter, "{kind}: {message}")
    }
}

impl std::error::Error for PackageError {}

fn validate_package_name(name: &str) -> Result<(), PackageError> {
    if name.is_empty()
        || name.len() > 64
        || !name
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        || name.starts_with('-')
        || name.ends_with('-')
        || name.contains("--")
    {
        return Err(PackageError::InvalidManifest(format!(
            "invalid canonical package name '{name}'; use lowercase ASCII letters, digits, and single hyphens"
        )));
    }
    Ok(())
}

fn validate_alias(alias: &str) -> Result<(), PackageError> {
    if alias.is_empty()
        || alias.len() > 64
        || !alias
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        || !alias.as_bytes()[0].is_ascii_alphabetic() && !alias.starts_with('_')
    {
        return Err(PackageError::InvalidManifest(format!(
            "invalid dependency alias '{alias}'"
        )));
    }
    Ok(())
}

fn validate_capabilities(capabilities: &[String]) -> Result<(), PackageError> {
    let mut seen = BTreeSet::new();
    for capability in capabilities {
        let valid = !capability.is_empty()
            && capability.len() <= 96
            && capability.split('.').all(|part| {
                !part.is_empty()
                    && part.bytes().all(|byte| {
                        byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_'
                    })
            });
        if !valid || !seen.insert(capability) {
            return Err(PackageError::InvalidManifest(format!(
                "invalid or duplicate capability '{capability}'"
            )));
        }
    }
    Ok(())
}

/// Canonicalize and validate a Git package source. Credentials and non-HTTPS URLs are rejected.
///
/// # Errors
/// Returns an error for unsupported schemes, credentials, traversal, or malformed shorthand.
pub fn validate_git_source(source: &str) -> Result<String, PackageError> {
    if let Some(rest) = source.strip_prefix("github:") {
        let (repository, reference) = rest.rsplit_once('@').ok_or_else(|| {
            PackageError::InvalidSource("github source must include @<version-or-tag>".into())
        })?;
        let mut parts = repository.split('/');
        let owner = parts.next().unwrap_or_default();
        let repo = parts.next().unwrap_or_default();
        if owner.is_empty()
            || repo.is_empty()
            || parts.next().is_some()
            || !owner
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
            || !repo.bytes().all(|byte| {
                byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'.' || byte == b'_'
            })
            || reference.is_empty()
            || reference.contains('/')
            || reference.contains('\\')
        {
            return Err(PackageError::InvalidSource(format!(
                "invalid GitHub source '{source}'"
            )));
        }
        let tag_version = reference.strip_prefix('v').unwrap_or(reference);
        Version::parse(tag_version).map_err(|error| {
            PackageError::InvalidSource(format!("GitHub shorthand requires a SemVer tag: {error}"))
        })?;
        return Ok(format!("https://github.com/{owner}/{repo}.git"));
    }
    let parsed = source.strip_prefix("https://").ok_or_else(|| {
        PackageError::InvalidSource(
            "only github: shorthand and HTTPS Git URLs are supported".into(),
        )
    })?;
    if parsed.is_empty()
        || parsed.contains('@')
        || parsed.contains('?')
        || parsed.contains('#')
        || parsed.contains('\\')
        || parsed.split('/').any(|part| part == ".." || part == ".")
        || parsed
            .bytes()
            .any(|byte| byte.is_ascii_whitespace() || byte.is_ascii_control())
    {
        return Err(PackageError::InvalidSource(
            "HTTPS Git URL contains credentials, query/fragment, traversal, or invalid characters"
                .into(),
        ));
    }
    Ok(source.trim_end_matches('/').to_owned())
}

/// Return the exact `SemVer` tag embedded in a GitHub shorthand source, if present.
///
/// # Errors
/// Returns an error if the source or its pinned tag is invalid.
pub fn pinned_git_tag(source: &str) -> Result<Option<String>, PackageError> {
    validate_git_source(source)?;
    let Some(rest) = source.strip_prefix("github:") else {
        return Ok(None);
    };
    let (_, tag) = rest.rsplit_once('@').ok_or_else(|| {
        PackageError::InvalidSource("github source must include a SemVer tag".into())
    })?;
    Ok(Some(tag.to_owned()))
}
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct PackageIdentity {
    pub name: String,
    pub major: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VersionCandidate {
    pub version: Version,
    pub tag: String,
}

/// Select the highest compatible candidate satisfying every requirement for one package-major identity.
///
/// # Errors
/// Returns an error when no candidate satisfies all constraints.
pub fn resolve_version(
    identity: &PackageIdentity,
    requirements: &[VersionReq],
    candidates: &[VersionCandidate],
) -> Result<VersionCandidate, PackageError> {
    let mut compatible = candidates
        .iter()
        .filter(|candidate| {
            candidate.version.major == identity.major
                && requirements
                    .iter()
                    .all(|requirement| requirement.matches(&candidate.version))
        })
        .cloned()
        .collect::<Vec<_>>();
    compatible.sort_by(|left, right| {
        right
            .version
            .cmp(&left.version)
            .then_with(|| left.tag.cmp(&right.tag))
    });
    compatible.into_iter().next().ok_or_else(|| {
        PackageError::Resolution(format!(
            "no version of '{}' major {} satisfies all constraints: {}",
            identity.name,
            identity.major,
            requirements
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(", ")
        ))
    })
}

/// Detect a dependency cycle and return the closed cycle path, if one exists.
#[must_use]
pub fn find_dependency_cycle(graph: &BTreeMap<String, Vec<String>>) -> Option<Vec<String>> {
    fn visit(
        node: &str,
        graph: &BTreeMap<String, Vec<String>>,
        active: &mut Vec<String>,
        complete: &mut BTreeSet<String>,
    ) -> Option<Vec<String>> {
        if let Some(position) = active.iter().position(|entry| entry == node) {
            let mut cycle = active[position..].to_vec();
            cycle.push(node.to_owned());
            return Some(cycle);
        }
        if complete.contains(node) {
            return None;
        }
        active.push(node.to_owned());
        if let Some(dependencies) = graph.get(node) {
            for dependency in dependencies {
                if let Some(cycle) = visit(dependency, graph, active, complete) {
                    return Some(cycle);
                }
            }
        }
        active.pop();
        complete.insert(node.to_owned());
        None
    }
    let mut complete = BTreeSet::new();
    for node in graph.keys() {
        if let Some(cycle) = visit(node, graph, &mut Vec::new(), &mut complete) {
            return Some(cycle);
        }
    }
    None
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeEntry {
    pub path: String,
    pub mode: u32,
    pub bytes: Vec<u8>,
}

/// Hash a sorted tree with unambiguous length-prefix framing. Timestamps and host enumeration order are excluded.
///
/// # Errors
/// Returns an error for unsafe paths/modes, duplicate paths, or file/total size limits.
pub fn canonical_tree_sha256(entries: &[TreeEntry]) -> Result<String, PackageError> {
    if entries.len() > MAX_FILES {
        return Err(PackageError::UnsafeTree(
            "package contains too many files".into(),
        ));
    }
    let mut sorted = entries.to_vec();
    sorted.sort_by(|left, right| left.path.as_bytes().cmp(right.path.as_bytes()));
    let mut hasher = Sha256::new();
    hasher.update(b"ASTRA-PACKAGE-TREE\0\x01");
    let mut total = 0_u64;
    let mut previous: Option<&str> = None;
    let mut folded_paths: BTreeSet<String> = BTreeSet::new();
    for entry in &sorted {
        validate_tree_path(&entry.path)?;
        if !matches!(entry.mode, 0o100_644 | 0o100_755) {
            return Err(PackageError::UnsafeTree(format!(
                "unsupported file mode {:o} for '{}'",
                entry.mode, entry.path
            )));
        }
        if previous == Some(entry.path.as_str()) {
            return Err(PackageError::UnsafeTree(format!(
                "duplicate package path '{}'",
                entry.path
            )));
        }
        let components = entry.path.split('/').collect::<Vec<_>>();
        let mut parent = String::new();
        for component in components.iter().take(components.len().saturating_sub(1)) {
            if !parent.is_empty() {
                parent.push('/');
            }
            parent.push_str(component);
            if folded_paths.contains(&parent.to_lowercase()) {
                return Err(PackageError::UnsafeTree(format!(
                    "file/directory path collision at '{}'",
                    entry.path
                )));
            }
        }
        if !folded_paths.insert(entry.path.to_lowercase()) {
            return Err(PackageError::UnsafeTree(format!(
                "case-insensitive package path collision at '{}'",
                entry.path
            )));
        }
        previous = Some(&entry.path);
        let length = u64::try_from(entry.bytes.len())
            .map_err(|_| PackageError::UnsafeTree("file length overflow".into()))?;
        if length > MAX_FILE_BYTES {
            return Err(PackageError::UnsafeTree(format!(
                "file '{}' exceeds the per-file size limit",
                entry.path
            )));
        }
        total = total
            .checked_add(length)
            .ok_or_else(|| PackageError::UnsafeTree("package size overflow".into()))?;
        if total > MAX_TREE_BYTES {
            return Err(PackageError::UnsafeTree(
                "package exceeds the expanded size limit".into(),
            ));
        }
        hasher.update(
            u64::try_from(entry.path.len())
                .unwrap_or(u64::MAX)
                .to_be_bytes(),
        );
        hasher.update(entry.path.as_bytes());
        hasher.update(entry.mode.to_be_bytes());
        hasher.update(length.to_be_bytes());
        hasher.update(&entry.bytes);
    }
    Ok(hex::encode(hasher.finalize()))
}

fn validate_tree_path(path: &str) -> Result<(), PackageError> {
    if path.is_empty()
        || path.split('/').any(str::is_empty)
        || path.starts_with('/')
        || path.starts_with('\\')
        || path.contains('\\')
        || path.contains(':')
        || path
            .bytes()
            .any(|byte| byte == 0 || byte.is_ascii_control())
    {
        return Err(PackageError::UnsafeTree(format!(
            "invalid package path '{path}'"
        )));
    }
    let parsed = Path::new(path);
    for component in parsed.components() {
        match component {
            Component::Normal(value) => {
                let part = value.to_str().ok_or_else(|| {
                    PackageError::UnsafeTree("package path is not valid UTF-8".into())
                })?;
                if part.is_empty()
                    || part == "."
                    || part == ".."
                    || part.ends_with('.')
                    || part.ends_with(' ')
                    || is_windows_reserved_name(part)
                {
                    return Err(PackageError::UnsafeTree(format!(
                        "unsafe path component '{part}'"
                    )));
                }
            }
            _ => {
                return Err(PackageError::UnsafeTree(format!(
                    "unsafe package path '{path}'"
                )));
            }
        }
    }
    if parsed.components().count() == 0 {
        return Err(PackageError::UnsafeTree("empty package path".into()));
    }
    Ok(())
}

fn is_windows_reserved_name(name: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .to_ascii_uppercase();
    matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (stem.len() == 4
            && (stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.as_bytes()[3].is_ascii_digit()
            && stem.as_bytes()[3] != b'0')
}

/// Run Git with hooks disabled, prompts disabled, and submodule recursion disabled.
///
/// # Errors
/// Returns an error if Git cannot be started or the command exits unsuccessfully.
pub fn git_output(repository: &Path, arguments: &[&str]) -> Result<Output, PackageError> {
    let mut command = Command::new("git");
    command
        .current_dir(repository)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args([
            "-c",
            DISABLED_HOOKS_CONFIG,
            "-c",
            "protocol.file.allow=never",
            "-c",
            "submodule.recurse=false",
        ])
        .args(arguments);
    let output = command
        .output()
        .map_err(|error| PackageError::Git(error.to_string()))?;
    if !output.status.success() {
        return Err(PackageError::Git(
            String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        ));
    }
    Ok(output)
}

/// Read a commit tree without checkout, rejecting symlinks, gitlinks, special modes, and unsafe paths.
///
/// # Errors
/// Returns an error for invalid commits, unsafe entries, oversized objects, or Git failures.
pub fn read_git_tree(repository: &Path, commit: &str) -> Result<Vec<TreeEntry>, PackageError> {
    if !(commit.len() == 40 || commit.len() == 64)
        || !commit.bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        return Err(PackageError::Git(
            "expected a full 40-character commit SHA".into(),
        ));
    }
    let listing = git_output(repository, &["ls-tree", "-rz", "--full-tree", "-r", commit])?;
    if listing.stdout.len() > MAX_TREE_LISTING_BYTES {
        return Err(PackageError::UnsafeTree(
            "Git tree listing exceeds the metadata size limit".into(),
        ));
    }
    let mut entries = Vec::new();
    let mut total = 0_u64;
    for record in listing
        .stdout
        .split(|byte| *byte == 0)
        .filter(|record| !record.is_empty())
    {
        let separator = record
            .iter()
            .position(|byte| *byte == b'\t')
            .ok_or_else(|| PackageError::UnsafeTree("malformed Git tree record".into()))?;
        let metadata = std::str::from_utf8(&record[..separator])
            .map_err(|_| PackageError::UnsafeTree("malformed Git tree metadata".into()))?;
        let mut fields = metadata.split_whitespace();
        let mode = u32::from_str_radix(fields.next().unwrap_or_default(), 8)
            .map_err(|_| PackageError::UnsafeTree("invalid Git tree mode".into()))?;
        let object_type = fields.next().unwrap_or_default();
        let object = fields.next().unwrap_or_default();
        if object_type != "blob" || !matches!(mode, 0o100_644 | 0o100_755) {
            return Err(PackageError::UnsafeTree(format!(
                "Git tree contains unsupported entry mode/type {mode:o}/{object_type}"
            )));
        }
        let path = std::str::from_utf8(&record[separator + 1..])
            .map_err(|_| PackageError::UnsafeTree("package path is not valid UTF-8".into()))?
            .to_owned();
        validate_tree_path(&path)?;
        if entries.len() >= MAX_FILES {
            return Err(PackageError::UnsafeTree(
                "package contains too many files".into(),
            ));
        }
        let size_output = git_output(repository, &["cat-file", "-s", object])?;
        let size = std::str::from_utf8(&size_output.stdout)
            .map_err(|_| PackageError::Git("invalid Git object size".into()))?
            .trim()
            .parse::<u64>()
            .map_err(|_| PackageError::Git("invalid Git object size".into()))?;
        if size > MAX_FILE_BYTES {
            return Err(PackageError::UnsafeTree(format!(
                "file '{path}' exceeds the per-file size limit"
            )));
        }
        total = total
            .checked_add(size)
            .ok_or_else(|| PackageError::UnsafeTree("package size overflow".into()))?;
        if total > MAX_TREE_BYTES {
            return Err(PackageError::UnsafeTree(
                "package exceeds the expanded size limit".into(),
            ));
        }
        let content = git_output(repository, &["cat-file", "blob", object])?;
        if u64::try_from(content.stdout.len()).unwrap_or(u64::MAX) != size {
            return Err(PackageError::Git(format!(
                "blob size changed while reading '{path}'"
            )));
        }
        entries.push(TreeEntry {
            path,
            mode,
            bytes: content.stdout,
        });
    }
    canonical_tree_sha256(&entries)?;
    Ok(entries)
}

fn ensure_no_symlink_components(path: &Path) -> Result<(), PackageError> {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map_err(|error| PackageError::Io(error.to_string()))?
            .join(path)
    };
    let mut current = PathBuf::new();
    for component in absolute.components() {
        current.push(component);
        match std::fs::symlink_metadata(&current) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                return Err(PackageError::Io(format!(
                    "refusing package destination under symlink '{}'",
                    current.display()
                )));
            }
            Ok(metadata) if !metadata.is_dir() => {
                return Err(PackageError::Io(format!(
                    "package destination parent '{}' is not a directory",
                    current.display()
                )));
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(PackageError::Io(error.to_string())),
        }
    }
    Ok(())
}
/// Materialize a previously validated tree into a new destination via a same-parent temporary directory.
///
/// # Errors
/// Returns an error for unsafe entries, existing destinations, or filesystem failures.
pub fn materialize_tree(entries: &[TreeEntry], destination: &Path) -> Result<String, PackageError> {
    let hash = canonical_tree_sha256(entries)?;
    if destination.exists() || destination.symlink_metadata().is_ok() {
        return Err(PackageError::Io(format!(
            "destination '{}' already exists",
            destination.display()
        )));
    }
    let parent = destination
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    ensure_no_symlink_components(parent)?;
    std::fs::create_dir_all(parent).map_err(|error| PackageError::Io(error.to_string()))?;
    ensure_no_symlink_components(parent)?;
    let name = destination
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| PackageError::Io("invalid destination name".into()))?;
    let sequence = NEXT_TEMP_DIRECTORY.fetch_add(1, Ordering::Relaxed);
    let temporary = parent.join(format!(
        ".{name}.astra-tmp-{}-{sequence}",
        std::process::id()
    ));
    std::fs::create_dir(&temporary).map_err(|error| {
        PackageError::Io(format!("cannot create isolated staging directory: {error}"))
    })?;
    let result = (|| {
        let mut seen = BTreeSet::new();
        for entry in entries {
            validate_tree_path(&entry.path)?;
            let folded = entry.path.to_lowercase();
            if !seen.insert(folded) {
                return Err(PackageError::UnsafeTree(format!(
                    "case-insensitive path collision at '{}'",
                    entry.path
                )));
            }
            let path = temporary.join(&entry.path);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|error| PackageError::Io(error.to_string()))?;
            }
            std::fs::write(&path, &entry.bytes)
                .map_err(|error| PackageError::Io(error.to_string()))?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let mode = if entry.mode == 0o100_755 {
                    0o755
                } else {
                    0o644
                };
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode))
                    .map_err(|error| PackageError::Io(error.to_string()))?;
            }
        }
        std::fs::rename(&temporary, destination)
            .map_err(|error| PackageError::Io(error.to_string()))?;
        Ok(hash.clone())
    })();
    if result.is_err() {
        let _ = std::fs::remove_dir_all(&temporary);
    }
    result
}

/// List stable and pre-release `SemVer` tags exposed by a remote Git repository.
///
/// # Errors
/// Returns an error if Git is unavailable or the remote cannot be queried.
pub fn list_git_tags(source: &str) -> Result<Vec<VersionCandidate>, PackageError> {
    let source = validate_git_source(source)?;
    let output = Command::new("git")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args([
            "-c",
            DISABLED_HOOKS_CONFIG,
            "-c",
            "protocol.file.allow=never",
            "ls-remote",
            "--tags",
            "--refs",
            &source,
        ])
        .output()
        .map_err(|error| PackageError::Git(error.to_string()))?;
    if !output.status.success() {
        return Err(PackageError::Git(
            String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        ));
    }
    if output.stdout.len() > MAX_TREE_LISTING_BYTES {
        return Err(PackageError::Git(
            "remote tag listing exceeds the metadata size limit".into(),
        ));
    }
    let mut candidates = Vec::new();
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        let Some((_, reference)) = line.split_once('\t') else {
            continue;
        };
        let Some(tag) = reference.strip_prefix("refs/tags/") else {
            continue;
        };
        let version_text = tag.strip_prefix('v').unwrap_or(tag);
        let Ok(version) = Version::parse(version_text) else {
            continue;
        };
        candidates.push(VersionCandidate {
            version,
            tag: tag.to_owned(),
        });
    }
    candidates.sort_by(|left, right| {
        right
            .version
            .cmp(&left.version)
            .then_with(|| left.tag.cmp(&right.tag))
    });
    candidates.dedup_by(|left, right| left.version == right.version);
    Ok(candidates)
}

/// Fetch one exact tag into a fresh bare repository and return its full commit SHA.
///
/// # Errors
/// Returns an error for invalid input, an existing destination, or a failed Git operation.
pub fn fetch_git_tag(source: &str, tag: &str, destination: &Path) -> Result<String, PackageError> {
    let source = validate_git_source(source)?;
    if tag.is_empty()
        || tag.starts_with('-')
        || tag.contains('/')
        || tag.contains('\\')
        || tag
            .bytes()
            .any(|byte| byte.is_ascii_control() || byte.is_ascii_whitespace())
    {
        return Err(PackageError::InvalidSource("invalid Git tag name".into()));
    }
    if destination.exists() || destination.symlink_metadata().is_ok() {
        return Err(PackageError::Io(format!(
            "Git cache destination '{}' already exists",
            destination.display()
        )));
    }
    let parent = destination
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    ensure_no_symlink_components(parent)?;
    std::fs::create_dir_all(parent).map_err(|error| PackageError::Io(error.to_string()))?;
    ensure_no_symlink_components(parent)?;
    std::fs::create_dir(destination).map_err(|error| PackageError::Io(error.to_string()))?;
    let initialized = git_output(destination, &["init", "--bare"]);
    if let Err(error) = initialized {
        let _ = std::fs::remove_dir_all(destination);
        return Err(error);
    }
    let refspec = format!("refs/tags/{tag}");
    if let Err(error) = git_output(
        destination,
        &[
            "fetch",
            "--no-recurse-submodules",
            "--no-tags",
            "--depth=1",
            &source,
            &refspec,
        ],
    ) {
        let _ = std::fs::remove_dir_all(destination);
        return Err(error);
    }
    let output = match git_output(destination, &["rev-parse", "FETCH_HEAD^{commit}"]) {
        Ok(output) => output,
        Err(error) => {
            let _ = std::fs::remove_dir_all(destination);
            return Err(error);
        }
    };
    let commit = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    if !(commit.len() == 40 || commit.len() == 64)
        || !commit.bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        let _ = std::fs::remove_dir_all(destination);
        return Err(PackageError::Git(
            "Git returned an invalid commit identity".into(),
        ));
    }
    Ok(commit)
}

/// Summary of a locked package installation.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InstallReport {
    pub packages: usize,
    pub cache_hits: usize,
    pub fetched: usize,
    pub installed: usize,
    pub already_installed: usize,
}

/// Encode a validated package tree in the versioned Astra cache-archive format.
///
/// # Errors
/// Returns an error if any path, mode, or size violates the package tree limits.
pub fn encode_tree_archive(entries: &[TreeEntry]) -> Result<Vec<u8>, PackageError> {
    let _ = canonical_tree_sha256(entries)?;
    let mut sorted = entries.to_vec();
    sorted.sort_by(|left, right| left.path.as_bytes().cmp(right.path.as_bytes()));
    let mut output = Vec::new();
    output.extend_from_slice(TREE_ARCHIVE_MAGIC);
    output.extend_from_slice(
        &u32::try_from(sorted.len())
            .map_err(|_| PackageError::UnsafeTree("too many files".into()))?
            .to_be_bytes(),
    );
    for entry in sorted {
        let path = entry.path.as_bytes();
        let path_len = u32::try_from(path.len())
            .map_err(|_| PackageError::UnsafeTree("package path is too long".into()))?;
        output.extend_from_slice(&path_len.to_be_bytes());
        output.extend_from_slice(path);
        output.extend_from_slice(&entry.mode.to_be_bytes());
        output.extend_from_slice(
            &u64::try_from(entry.bytes.len())
                .map_err(|_| PackageError::UnsafeTree("file length overflow".into()))?
                .to_be_bytes(),
        );
        output.extend_from_slice(&entry.bytes);
        if u64::try_from(output.len()).unwrap_or(u64::MAX) > MAX_TREE_ARCHIVE_BYTES {
            return Err(PackageError::UnsafeTree(
                "encoded package archive exceeds the size limit".into(),
            ));
        }
    }
    Ok(output)
}

/// Decode and validate an Astra package cache archive.
///
/// # Errors
/// Returns an error for invalid framing, unsafe paths/modes, size abuse, or trailing bytes.
pub fn decode_tree_archive(bytes: &[u8]) -> Result<Vec<TreeEntry>, PackageError> {
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > MAX_TREE_ARCHIVE_BYTES {
        return Err(PackageError::UnsafeTree(
            "package archive exceeds the size limit".into(),
        ));
    }
    if !bytes.starts_with(TREE_ARCHIVE_MAGIC) {
        return Err(PackageError::UnsafeTree(
            "invalid Astra package archive magic/version".into(),
        ));
    }
    let mut cursor = TREE_ARCHIVE_MAGIC.len();
    let count = read_archive_u32(bytes, &mut cursor)? as usize;
    if count > MAX_FILES {
        return Err(PackageError::UnsafeTree(
            "package archive contains too many files".into(),
        ));
    }
    let mut entries = Vec::with_capacity(count);
    let mut previous: Option<String> = None;
    let mut total = 0_u64;
    for _ in 0..count {
        let path_len = read_archive_u32(bytes, &mut cursor)? as usize;
        if path_len == 0 || path_len > 4_096 {
            return Err(PackageError::UnsafeTree(
                "invalid package archive path length".into(),
            ));
        }
        let path_bytes = read_archive_slice(bytes, &mut cursor, path_len)?;
        let path = std::str::from_utf8(path_bytes)
            .map_err(|_| PackageError::UnsafeTree("package archive path is not UTF-8".into()))?
            .to_owned();
        validate_tree_path(&path)?;
        if previous
            .as_ref()
            .is_some_and(|previous| previous.as_bytes() >= path.as_bytes())
        {
            return Err(PackageError::UnsafeTree(
                "package archive paths are not unique and canonically sorted".into(),
            ));
        }
        previous = Some(path.clone());
        let mode = read_archive_u32(bytes, &mut cursor)?;
        if !matches!(mode, 0o100_644 | 0o100_755) {
            return Err(PackageError::UnsafeTree(format!(
                "unsupported package archive mode {mode:o}"
            )));
        }
        let length = read_archive_u64(bytes, &mut cursor)?;
        if length > MAX_FILE_BYTES {
            return Err(PackageError::UnsafeTree(format!(
                "package archive file '{path}' exceeds the per-file size limit"
            )));
        }
        total = total
            .checked_add(length)
            .ok_or_else(|| PackageError::UnsafeTree("package archive size overflow".into()))?;
        if total > MAX_TREE_BYTES {
            return Err(PackageError::UnsafeTree(
                "package archive exceeds the expanded size limit".into(),
            ));
        }
        let content = read_archive_slice(
            bytes,
            &mut cursor,
            usize::try_from(length)
                .map_err(|_| PackageError::UnsafeTree("file length overflow".into()))?,
        )?
        .to_vec();
        entries.push(TreeEntry {
            path,
            mode,
            bytes: content,
        });
    }
    if cursor != bytes.len() {
        return Err(PackageError::UnsafeTree(
            "package archive contains trailing data".into(),
        ));
    }
    canonical_tree_sha256(&entries)?;
    Ok(entries)
}

fn read_archive_slice<'a>(
    bytes: &'a [u8],
    cursor: &mut usize,
    length: usize,
) -> Result<&'a [u8], PackageError> {
    let end = cursor
        .checked_add(length)
        .ok_or_else(|| PackageError::UnsafeTree("package archive offset overflow".into()))?;
    let slice = bytes
        .get(*cursor..end)
        .ok_or_else(|| PackageError::UnsafeTree("truncated package archive".into()))?;
    *cursor = end;
    Ok(slice)
}

fn read_archive_u32(bytes: &[u8], cursor: &mut usize) -> Result<u32, PackageError> {
    let raw: [u8; 4] = read_archive_slice(bytes, cursor, 4)?
        .try_into()
        .map_err(|_| PackageError::UnsafeTree("truncated package archive integer".into()))?;
    Ok(u32::from_be_bytes(raw))
}

fn read_archive_u64(bytes: &[u8], cursor: &mut usize) -> Result<u64, PackageError> {
    let raw: [u8; 8] = read_archive_slice(bytes, cursor, 8)?
        .try_into()
        .map_err(|_| PackageError::UnsafeTree("truncated package archive integer".into()))?;
    Ok(u64::from_be_bytes(raw))
}

/// Write a verified tree to its content-addressed cache archive using an atomic same-directory rename.
///
/// # Errors
/// Returns an error for hash mismatch, unsafe parent directories, existing corrupt entries, or I/O failures.
pub fn write_cache_archive(
    path: &Path,
    entries: &[TreeEntry],
    expected_hash: &str,
) -> Result<(), PackageError> {
    let actual_hash = canonical_tree_sha256(entries)?;
    if actual_hash != expected_hash {
        return Err(PackageError::UnsafeTree(
            "refusing to cache a tree whose SHA-256 does not match the lockfile".into(),
        ));
    }
    let archive = encode_tree_archive(entries)?;
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    ensure_no_symlink_components(parent)?;
    std::fs::create_dir_all(parent).map_err(|error| PackageError::Io(error.to_string()))?;
    ensure_no_symlink_components(parent)?;
    if path.exists() || path.symlink_metadata().is_ok() {
        let cached = read_cache_archive(path, expected_hash)?;
        if canonical_tree_sha256(&cached)? == expected_hash {
            return Ok(());
        }
        return Err(PackageError::UnsafeTree(
            "existing content-addressed cache entry is corrupt".into(),
        ));
    }
    let sequence = NEXT_TEMP_DIRECTORY.fetch_add(1, Ordering::Relaxed);
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| PackageError::Io("invalid cache archive name".into()))?;
    let temporary = parent.join(format!(
        ".{file_name}.tmp-{}-{sequence}",
        std::process::id()
    ));
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)
        .map_err(|error| PackageError::Io(format!("cannot create cache staging file: {error}")))?;
    let result = (|| {
        file.write_all(&archive)
            .map_err(|error| PackageError::Io(error.to_string()))?;
        file.sync_all()
            .map_err(|error| PackageError::Io(error.to_string()))?;
        drop(file);
        std::fs::rename(&temporary, path).map_err(|error| PackageError::Io(error.to_string()))?;
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&temporary);
        if path.exists() || path.symlink_metadata().is_ok() {
            return read_cache_archive(path, expected_hash).map(|_| ());
        }
    }
    result
}

/// Read a content-addressed archive and verify its canonical tree hash against the lockfile.
///
/// # Errors
/// Returns an error for symlinked/non-file cache entries, malformed archives, or integrity mismatches.
pub fn read_cache_archive(
    path: &Path,
    expected_hash: &str,
) -> Result<Vec<TreeEntry>, PackageError> {
    let metadata =
        std::fs::symlink_metadata(path).map_err(|error| PackageError::Io(error.to_string()))?;
    if metadata.file_type().is_symlink()
        || !metadata.is_file()
        || metadata.len() > MAX_TREE_ARCHIVE_BYTES
    {
        return Err(PackageError::UnsafeTree(
            "cache entry is not a regular bounded archive file".into(),
        ));
    }
    let bytes = std::fs::read(path).map_err(|error| PackageError::Io(error.to_string()))?;
    let entries = decode_tree_archive(&bytes)?;
    let actual_hash = canonical_tree_sha256(&entries)?;
    if actual_hash != expected_hash {
        return Err(PackageError::UnsafeTree(format!(
            "cache integrity mismatch: expected {expected_hash}, found {actual_hash}"
        )));
    }
    Ok(entries)
}

/// Install every package in a validated lockfile from verified cache entries or exact Git tags.
///
/// The operation is data-only: no package source, build script, hook, or executable is run.
/// With offline mode enabled, this function never invokes Git or attempts network access.
///
/// # Errors
/// Returns an error for missing capability consent, cache misses in offline mode, tag/commit drift,
/// content-hash mismatches, unsafe installed trees, or filesystem/Git failures.
#[allow(clippy::too_many_lines)] // Keep lock, consent, cache preflight, fetch, and install ordering explicit.
pub fn install_locked_packages(
    lock: &Lockfile,
    project_root: &Path,
    offline: bool,
) -> Result<InstallReport, PackageError> {
    lock.validate()?;
    for package in &lock.packages {
        let missing = package
            .required_capabilities
            .difference(&package.approved_capabilities)
            .cloned()
            .collect::<Vec<_>>();
        if !missing.is_empty() {
            return Err(PackageError::Resolution(format!(
                "package '{}' requires explicit approval for: {}",
                package.alias,
                missing.join(", ")
            )));
        }
    }

    ensure_no_symlink_components(project_root)?;
    let cache_root = project_root.join(".astra/cache/sha256");
    let packages_root = project_root.join(".astra/packages");
    let temp_root = project_root.join(".astra/tmp");
    let mut packages = lock.packages.iter().collect::<Vec<_>>();
    packages.sort_by(|left, right| left.alias.cmp(&right.alias));

    // Offline mode validates every archive before creating or modifying the install tree.
    if offline {
        for package in &packages {
            let cache_path = cache_root.join(format!("{}.aspk", package.tree_sha256));
            let parent = cache_path
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty())
                .unwrap_or_else(|| Path::new("."));
            ensure_no_symlink_components(parent)?;
            match std::fs::symlink_metadata(&cache_path) {
                Ok(_) => {
                    read_cache_archive(&cache_path, &package.tree_sha256)?;
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    return Err(PackageError::Resolution(format!(
                        "offline cache miss for '{}' (tree {})",
                        package.alias, package.tree_sha256
                    )));
                }
                Err(error) => return Err(PackageError::Io(error.to_string())),
            }
        }
    }

    for directory in [&cache_root, &packages_root, &temp_root] {
        ensure_no_symlink_components(directory)?;
        std::fs::create_dir_all(directory).map_err(|error| PackageError::Io(error.to_string()))?;
        ensure_no_symlink_components(directory)?;
    }

    let mut report = InstallReport {
        packages: packages.len(),
        ..InstallReport::default()
    };

    // Resolve/fetch and verify every locked tree before installing any package source.
    for package in &packages {
        let cache_path = cache_root.join(format!("{}.aspk", package.tree_sha256));
        match std::fs::symlink_metadata(&cache_path) {
            Ok(_) => {
                read_cache_archive(&cache_path, &package.tree_sha256)?;
                report.cache_hits += 1;
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                if offline {
                    return Err(PackageError::Resolution(format!(
                        "offline cache miss for '{}' (tree {})",
                        package.alias, package.tree_sha256
                    )));
                }
                let sequence = NEXT_TEMP_DIRECTORY.fetch_add(1, Ordering::Relaxed);
                let repository = temp_root.join(format!(
                    "git-{}-{}-{sequence}",
                    package.alias,
                    std::process::id()
                ));
                let result = (|| {
                    let commit = fetch_git_tag(&package.source, &package.tag, &repository)?;
                    if !commit.eq_ignore_ascii_case(&package.commit) {
                        return Err(PackageError::Git(format!(
                            "tag '{}' for '{}' moved: lock records {}, remote resolves to {}",
                            package.tag, package.alias, package.commit, commit
                        )));
                    }
                    let entries = read_git_tree(&repository, &commit)?;
                    let actual_hash = canonical_tree_sha256(&entries)?;
                    if actual_hash != package.tree_sha256 {
                        return Err(PackageError::UnsafeTree(format!(
                            "package '{}' content hash mismatch: lock records {}, fetched tree is {}",
                            package.alias, package.tree_sha256, actual_hash
                        )));
                    }
                    Ok(entries)
                })();
                let _ = std::fs::remove_dir_all(&repository);
                let entries = result?;
                write_cache_archive(&cache_path, &entries, &package.tree_sha256)?;
                report.fetched += 1;
            }
            Err(error) => return Err(PackageError::Io(error.to_string())),
        }
    }

    // Preflight existing install destinations before writing any new package directory.
    for package in &packages {
        let destination = packages_root.join(&package.alias);
        match std::fs::symlink_metadata(&destination) {
            Ok(_) => {
                let expected = read_cache_archive(
                    &cache_root.join(format!("{}.aspk", package.tree_sha256)),
                    &package.tree_sha256,
                )?;
                let installed = read_directory_tree(&destination)?;
                if !same_tree_content(&expected, &installed) {
                    return Err(PackageError::UnsafeTree(format!(
                        "installed package '{}' differs from its locked content; refusing to overwrite it",
                        package.alias
                    )));
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(PackageError::Io(error.to_string())),
        }
    }

    for package in &packages {
        let cache_path = cache_root.join(format!("{}.aspk", package.tree_sha256));
        let entries = read_cache_archive(&cache_path, &package.tree_sha256)?;
        let destination = packages_root.join(&package.alias);
        match std::fs::symlink_metadata(&destination) {
            Ok(_) => report.already_installed += 1,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                materialize_tree(&entries, &destination)?;
                report.installed += 1;
            }
            Err(error) => return Err(PackageError::Io(error.to_string())),
        }
    }
    Ok(report)
}
/// Verify that an installed package directory is a safe regular-file tree with the locked hash.
///
/// # Errors
/// Returns an error if the directory is missing, contains unsafe entries, or differs from the lock.
pub fn verify_installed_package(root: &Path, expected_hash: &str) -> Result<(), PackageError> {
    let entries = read_directory_tree(root)?;
    let actual_hash = canonical_tree_sha256(&entries)?;
    if actual_hash != expected_hash {
        return Err(PackageError::UnsafeTree(format!(
            "installed package hash mismatch: expected {expected_hash}, found {actual_hash}"
        )));
    }
    Ok(())
}
fn read_directory_tree(root: &Path) -> Result<Vec<TreeEntry>, PackageError> {
    let root_metadata =
        std::fs::symlink_metadata(root).map_err(|error| PackageError::Io(error.to_string()))?;
    if root_metadata.file_type().is_symlink() || !root_metadata.is_dir() {
        return Err(PackageError::UnsafeTree(format!(
            "installed package path '{}' is not a real directory",
            root.display()
        )));
    }
    let mut pending = vec![root.to_path_buf()];
    let mut entries = Vec::new();
    let mut total = 0_u64;
    while let Some(directory) = pending.pop() {
        let mut children = std::fs::read_dir(&directory)
            .map_err(|error| PackageError::Io(error.to_string()))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| PackageError::Io(error.to_string()))?;
        children.sort_by_key(std::fs::DirEntry::file_name);
        for child in children {
            let path = child.path();
            let metadata = std::fs::symlink_metadata(&path)
                .map_err(|error| PackageError::Io(error.to_string()))?;
            if metadata.file_type().is_symlink() {
                return Err(PackageError::UnsafeTree(format!(
                    "installed package contains symlink '{}'",
                    path.display()
                )));
            }
            if metadata.is_dir() {
                pending.push(path);
            } else if metadata.is_file() {
                if entries.len() >= MAX_FILES {
                    return Err(PackageError::UnsafeTree(
                        "installed package contains too many files".into(),
                    ));
                }
                let relative = path
                    .strip_prefix(root)
                    .map_err(|error| PackageError::Io(error.to_string()))?;
                let relative = relative
                    .to_str()
                    .ok_or_else(|| {
                        PackageError::UnsafeTree("installed package path is not UTF-8".into())
                    })?
                    .replace('\\', "/");
                validate_tree_path(&relative)?;
                if metadata.len() > MAX_FILE_BYTES {
                    return Err(PackageError::UnsafeTree(format!(
                        "installed package file '{relative}' exceeds the size limit"
                    )));
                }
                total = total.checked_add(metadata.len()).ok_or_else(|| {
                    PackageError::UnsafeTree("installed package size overflow".into())
                })?;
                if total > MAX_TREE_BYTES {
                    return Err(PackageError::UnsafeTree(
                        "installed package exceeds the size limit".into(),
                    ));
                }
                let bytes =
                    std::fs::read(&path).map_err(|error| PackageError::Io(error.to_string()))?;
                #[cfg(unix)]
                let mode = {
                    use std::os::unix::fs::PermissionsExt;
                    if metadata.permissions().mode() & 0o111 != 0 {
                        0o100_755
                    } else {
                        0o100_644
                    }
                };
                #[cfg(not(unix))]
                let mode = 0o100_644;
                entries.push(TreeEntry {
                    path: relative,
                    mode,
                    bytes,
                });
            } else {
                return Err(PackageError::UnsafeTree(format!(
                    "installed package contains a special file '{}'",
                    path.display()
                )));
            }
        }
    }
    entries.sort_by(|left, right| left.path.as_bytes().cmp(right.path.as_bytes()));
    canonical_tree_sha256(&entries)?;
    Ok(entries)
}
fn same_tree_content(expected: &[TreeEntry], actual: &[TreeEntry]) -> bool {
    if expected.len() != actual.len() {
        return false;
    }
    let mut expected = expected.iter().collect::<Vec<_>>();
    let mut actual = actual.iter().collect::<Vec<_>>();
    expected.sort_by(|left, right| left.path.as_bytes().cmp(right.path.as_bytes()));
    actual.sort_by(|left, right| left.path.as_bytes().cmp(right.path.as_bytes()));
    expected
        .iter()
        .zip(actual.iter())
        .all(|(left, right)| left.path == right.path && left.bytes == right.bytes)
}
const MAX_RESOLUTION_ROUNDS: usize = 32;

/// A package candidate whose manifest and immutable Git tree have been verified.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackageCandidate {
    pub source: String,
    pub version: Version,
    pub tag: String,
    pub commit: String,
    pub tree_sha256: String,
    pub manifest: Manifest,
}

/// Supplies package candidates for a Git source and a set of version constraints.
pub trait PackageCatalog {
    /// Return candidates that satisfy at least one supplied requirement.
    ///
    /// # Errors
    /// Returns an error when source metadata or candidate retrieval fails.
    fn candidates(
        &mut self,
        source: &str,
        requirements: &[VersionReq],
    ) -> Result<Vec<PackageCandidate>, PackageError>;
}

/// Git-backed catalog that reads package manifests from exact tag trees without checkout.
pub struct GitPackageCatalog {
    temp_root: PathBuf,
    loaded: BTreeMap<(String, String), PackageCandidate>,
}

impl GitPackageCatalog {
    /// Create a catalog whose temporary bare repositories are placed under `temp_root`.
    #[must_use]
    pub fn new(temp_root: impl Into<PathBuf>) -> Self {
        Self {
            temp_root: temp_root.into(),
            loaded: BTreeMap::new(),
        }
    }
}

impl PackageCatalog for GitPackageCatalog {
    fn candidates(
        &mut self,
        source: &str,
        requirements: &[VersionReq],
    ) -> Result<Vec<PackageCandidate>, PackageError> {
        let canonical_source = validate_git_source(source)?;
        let tags = if let Some(pinned) = pinned_git_tag(source)? {
            let version = Version::parse(pinned.strip_prefix('v').unwrap_or(&pinned))
                .map_err(|error| PackageError::InvalidSource(error.to_string()))?;
            vec![VersionCandidate {
                version,
                tag: pinned,
            }]
        } else {
            list_git_tags(&canonical_source)?
        };
        let selected_tag = tags.into_iter().find(|candidate| {
            requirements
                .iter()
                .all(|requirement| requirement.matches(&candidate.version))
        });
        if let Some(tag) = selected_tag {
            let key = (canonical_source.clone(), tag.tag.clone());
            if !self.loaded.contains_key(&key) {
                let sequence = NEXT_TEMP_DIRECTORY.fetch_add(1, Ordering::Relaxed);
                let repository = self.temp_root.join(format!(
                    "resolve-{}-{}-{}-{sequence}",
                    short_sha256(&canonical_source),
                    short_sha256(&tag.tag),
                    std::process::id()
                ));
                let result = (|| {
                    let commit = fetch_git_tag(&canonical_source, &tag.tag, &repository)?;
                    let entries = read_git_tree(&repository, &commit)?;
                    let manifest_entry = entries
                        .iter()
                        .find(|entry| entry.path == "astra.toml")
                        .ok_or_else(|| {
                            PackageError::Resolution(format!(
                                "Git tag '{}' from '{}' has no root astra.toml manifest",
                                tag.tag, canonical_source
                            ))
                        })?;
                    let manifest_text =
                        std::str::from_utf8(&manifest_entry.bytes).map_err(|_| {
                            PackageError::InvalidManifest(format!(
                                "package manifest at tag '{}' is not UTF-8",
                                tag.tag
                            ))
                        })?;
                    let manifest = Manifest::parse(manifest_text)?;
                    let manifest_version = Version::parse(&manifest.package.version)
                        .map_err(|error| PackageError::InvalidManifest(error.to_string()))?;
                    if manifest_version != tag.version {
                        return Err(PackageError::Resolution(format!(
                            "Git tag '{}' advertises {}, but its manifest declares {}",
                            tag.tag, tag.version, manifest_version
                        )));
                    }
                    let tree_sha256 = canonical_tree_sha256(&entries)?;
                    Ok(PackageCandidate {
                        source: canonical_source.clone(),
                        version: tag.version.clone(),
                        tag: tag.tag.clone(),
                        commit,
                        tree_sha256,
                        manifest,
                    })
                })();
                let _ = std::fs::remove_dir_all(&repository);
                self.loaded.insert(key, result?);
            }
        }
        let mut candidates = self
            .loaded
            .iter()
            .filter(|((candidate_source, _), candidate)| {
                candidate_source == &canonical_source
                    && requirements
                        .iter()
                        .all(|requirement| requirement.matches(&candidate.version))
            })
            .map(|(_, candidate)| candidate.clone())
            .collect::<Vec<_>>();
        candidates.sort_by(|left, right| {
            right
                .version
                .cmp(&left.version)
                .then_with(|| left.tag.cmp(&right.tag))
        });
        Ok(candidates)
    }
}
fn short_sha256(value: &str) -> String {
    let digest = Sha256::digest(value.as_bytes());
    hex::encode(&digest[..8])
}

#[derive(Clone)]
struct PendingDependency {
    parent: Option<PackageIdentity>,
    parent_alias: Option<String>,
    local_alias: String,
    dependency: Dependency,
    path: Vec<String>,
}

/// Resolve root and transitive dependencies to one version per package-major identity.
///
/// Root dependency aliases are preserved. Transitive aliases are namespaced by their first
/// deterministic parent; repeated references to the same package-major identity share one lock entry.
/// Different major versions may coexist under distinct aliases.
///
/// # Errors
/// Returns an error for missing candidates, incompatible constraints, source disagreement,
/// alias collisions, non-convergent graphs, or invalid dependency cycles.
#[allow(clippy::too_many_lines)]
pub fn resolve_graph<C: PackageCatalog>(
    root: &Manifest,
    catalog: &mut C,
    approved_capabilities: &BTreeMap<String, BTreeSet<String>>,
) -> Result<Lockfile, PackageError> {
    root.validate()?;
    let mut selected = BTreeMap::<PackageIdentity, PackageCandidate>::new();
    let mut final_aliases = BTreeMap::<PackageIdentity, String>::new();
    let mut final_edges = BTreeMap::<PackageIdentity, BTreeMap<String, String>>::new();

    for round in 0..MAX_RESOLUTION_ROUNDS {
        let mut requirements = BTreeMap::<PackageIdentity, Vec<VersionReq>>::new();
        let mut constraint_paths = BTreeMap::<PackageIdentity, Vec<String>>::new();
        let mut sources = BTreeMap::<PackageIdentity, String>::new();
        let mut aliases = BTreeMap::<PackageIdentity, String>::new();
        let mut used_aliases = BTreeMap::<String, PackageIdentity>::new();
        let mut edges = BTreeMap::<PackageIdentity, BTreeMap<String, String>>::new();
        let mut expanded = BTreeSet::<PackageIdentity>::new();
        let mut queue = VecDeque::new();

        for (alias, dependency) in &root.dependencies {
            queue.push_back(PendingDependency {
                parent: None,
                parent_alias: None,
                local_alias: alias.clone(),
                dependency: dependency.clone(),
                path: vec![root.package.name.clone(), alias.clone()],
            });
        }

        while let Some(pending) = queue.pop_front() {
            let requirement = VersionReq::parse(&pending.dependency.version).map_err(|error| {
                PackageError::InvalidManifest(format!(
                    "dependency '{}' has invalid version requirement: {error}",
                    pending.local_alias
                ))
            })?;
            let package_name = pending
                .dependency
                .package
                .clone()
                .unwrap_or_else(|| pending.local_alias.clone());
            validate_package_name(&package_name)?;
            let canonical_source = validate_git_source(&pending.dependency.git)?;
            let candidates =
                catalog.candidates(&pending.dependency.git, std::slice::from_ref(&requirement))?;
            let candidate = choose_package_candidate(
                &package_name,
                None,
                std::slice::from_ref(&requirement),
                candidates,
            )?;
            if candidate.source != canonical_source {
                return Err(PackageError::Resolution(format!(
                    "catalog returned source '{}' for requested source '{}'",
                    candidate.source, canonical_source
                )));
            }
            let manifest_version = Version::parse(&candidate.manifest.package.version)
                .map_err(|error| PackageError::InvalidManifest(error.to_string()))?;
            if candidate.manifest.package.name != package_name
                || manifest_version != candidate.version
            {
                return Err(PackageError::Resolution(format!(
                    "candidate {} v{} does not match requested package '{}'",
                    candidate.manifest.package.name, candidate.version, package_name
                )));
            }
            let identity = PackageIdentity {
                name: package_name,
                major: candidate.version.major,
            };
            if let Some(existing_source) = sources.get(&identity) {
                if existing_source != &pending.dependency.git {
                    return Err(PackageError::Resolution(format!(
                        "package '{} major {}' is referenced through different Git source selectors",
                        identity.name, identity.major
                    )));
                }
            } else {
                sources.insert(identity.clone(), pending.dependency.git.clone());
            }
            requirements
                .entry(identity.clone())
                .or_default()
                .push(requirement.clone());
            constraint_paths
                .entry(identity.clone())
                .or_default()
                .push(pending.path.join(" -> "));

            let alias = if let Some(existing_alias) = aliases.get(&identity) {
                if pending.parent.is_none() && existing_alias != &pending.local_alias {
                    return Err(PackageError::Resolution(format!(
                        "package '{} major {}' is declared with both root aliases '{}' and '{}'; use one alias per major version",
                        identity.name, identity.major, existing_alias, pending.local_alias
                    )));
                }
                existing_alias.clone()
            } else {
                let desired = if let Some(parent_alias) = &pending.parent_alias {
                    generated_package_alias(parent_alias, &pending.local_alias, &used_aliases)
                } else {
                    pending.local_alias.clone()
                };
                if let Some(other_identity) = used_aliases.get(&desired) {
                    if other_identity != &identity {
                        return Err(PackageError::Resolution(format!(
                            "package alias '{desired}' identifies more than one package-major identity"
                        )));
                    }
                }
                validate_alias(&desired)?;
                used_aliases.insert(desired.clone(), identity.clone());
                aliases.insert(identity.clone(), desired.clone());
                desired
            };

            if let Some(parent) = &pending.parent {
                edges
                    .entry(parent.clone())
                    .or_default()
                    .insert(pending.local_alias.clone(), alias.clone());
            }

            let expansion = selected.get(&identity).unwrap_or(&candidate);
            if expanded.insert(identity.clone()) {
                for (child_alias, child_dependency) in &expansion.manifest.dependencies {
                    let mut path = pending.path.clone();
                    path.push(child_alias.clone());
                    queue.push_back(PendingDependency {
                        parent: Some(identity.clone()),
                        parent_alias: Some(alias.clone()),
                        local_alias: child_alias.clone(),
                        dependency: child_dependency.clone(),
                        path,
                    });
                }
            }
            if requirements.len() > MAX_PACKAGES {
                return Err(PackageError::Resolution(
                    "resolved dependency graph exceeds the package limit".into(),
                ));
            }
        }

        let mut next_selected = BTreeMap::new();
        for (identity, constraints) in &requirements {
            let source = sources.get(identity).ok_or_else(|| {
                PackageError::Resolution("internal package source mapping is incomplete".into())
            })?;
            let candidates = catalog.candidates(source, constraints)?;
            let candidate = choose_package_candidate(
                &identity.name,
                Some(identity.major),
                constraints,
                candidates,
            )
            .map_err(|error| {
                let paths = constraint_paths.get(identity).map_or_else(
                    || "unknown dependency path".into(),
                    |paths| paths.join("; "),
                );
                PackageError::Resolution(format!("{error}; dependency paths: {paths}"))
            })?;
            next_selected.insert(identity.clone(), candidate);
        }

        if next_selected == selected {
            final_aliases = aliases;
            final_edges = edges;
            selected = next_selected;
            break;
        }
        selected = next_selected;
        if round + 1 == MAX_RESOLUTION_ROUNDS {
            return Err(PackageError::Resolution(
                "dependency graph did not converge within the resolution-round limit".into(),
            ));
        }
    }

    let mut packages = Vec::with_capacity(selected.len());
    for (identity, candidate) in selected {
        let alias = final_aliases.get(&identity).ok_or_else(|| {
            PackageError::Resolution(format!(
                "resolved package '{} major {}' has no deterministic alias",
                identity.name, identity.major
            ))
        })?;
        let required_capabilities = candidate
            .manifest
            .package
            .capabilities
            .required
            .iter()
            .cloned()
            .collect::<BTreeSet<_>>();
        let approved = approved_capabilities
            .get(alias)
            .cloned()
            .unwrap_or_default();
        let dependencies = final_edges.remove(&identity).unwrap_or_default();
        packages.push(LockedPackage {
            name: identity.name,
            alias: alias.clone(),
            version: candidate.version.to_string(),
            source: candidate.source,
            tag: candidate.tag,
            commit: candidate.commit,
            tree_sha256: candidate.tree_sha256,
            dependencies,
            required_capabilities,
            approved_capabilities: approved,
        });
    }
    let lock = Lockfile {
        lock_version: 1,
        packages,
    };
    lock.validate()?;
    Ok(lock)
}

fn choose_package_candidate(
    package_name: &str,
    major: Option<u64>,
    requirements: &[VersionReq],
    candidates: Vec<PackageCandidate>,
) -> Result<PackageCandidate, PackageError> {
    let mut compatible = candidates
        .into_iter()
        .filter(|candidate| {
            candidate.manifest.package.name == package_name
                && major.is_none_or(|major| candidate.version.major == major)
                && requirements
                    .iter()
                    .all(|requirement| requirement.matches(&candidate.version))
        })
        .collect::<Vec<_>>();
    compatible.sort_by(|left, right| {
        right
            .version
            .cmp(&left.version)
            .then_with(|| left.tag.cmp(&right.tag))
    });
    compatible.into_iter().next().ok_or_else(|| {
        PackageError::Resolution(format!(
            "no version of package '{package_name}' satisfies all constraints: {}",
            requirements
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(", ")
        ))
    })
}

fn generated_package_alias(
    parent_alias: &str,
    local_alias: &str,
    used: &BTreeMap<String, PackageIdentity>,
) -> String {
    let raw = format!("{parent_alias}__{local_alias}");
    let base = if raw.len() <= 128 {
        raw
    } else {
        let digest = short_sha256(&raw);
        let keep = 128 - digest.len() - 2;
        format!(
            "{}__{digest}",
            &parent_alias[..parent_alias.len().min(keep)]
        )
    };
    let mut candidate = base.clone();
    let mut suffix = 2_u32;
    while used.contains_key(&candidate) {
        let ending = format!("_{suffix}");
        let keep = 128_usize.saturating_sub(ending.len());
        candidate = format!("{}{ending}", &base[..base.len().min(keep)]);
        suffix += 1;
    }
    candidate
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_manifest_and_rejects_unknown_fields() {
        let source = r#"[package]
name = "text-kit"
version = "1.2.3"
edition = "2024"
[package.capabilities]
required = ["files.read"]
[dependencies]
text = { git = "github:astra/text-kit@v1.2.3", version = "^1.0" }
"#;
        let manifest = Manifest::parse(source).unwrap();
        assert_eq!(manifest.package.name, "text-kit");
        assert_eq!(
            manifest.dependencies["text"].git,
            "github:astra/text-kit@v1.2.3"
        );
        assert!(Manifest::parse("[package]\nname='bad_name'\nversion='1.0.0'\n").is_err());
        assert!(Manifest::parse("[package]\nname='ok'\nversion='1.0.0'\nunknown=true\n").is_err());
    }

    #[test]
    fn validates_sources_without_accepting_credentials_or_traversal() {
        assert_eq!(
            validate_git_source("github:owner/repo@v1.2.3").unwrap(),
            "https://github.com/owner/repo.git"
        );
        assert!(validate_git_source("https://user:pass@example.com/repo.git").is_err());
        assert!(validate_git_source("https://example.com/a/../b.git").is_err());
        assert!(validate_git_source("file:///tmp/repo").is_err());
    }

    #[test]
    fn resolves_highest_stable_version_matching_every_constraint() {
        let identity = PackageIdentity {
            name: "text-kit".into(),
            major: 1,
        };
        let requirements = vec![
            VersionReq::parse("^1.2").unwrap(),
            VersionReq::parse("<1.5").unwrap(),
        ];
        let candidates = [
            "1.2.0",
            "1.3.0",
            "1.4.9",
            "1.5.0",
            "2.0.0",
            "1.4.10-alpha.1",
        ]
        .into_iter()
        .map(|version| VersionCandidate {
            version: Version::parse(version).unwrap(),
            tag: format!("v{version}"),
        })
        .collect::<Vec<_>>();
        assert_eq!(
            resolve_version(&identity, &requirements, &candidates)
                .unwrap()
                .version,
            Version::parse("1.4.9").unwrap()
        );
    }

    #[test]
    fn reports_dependency_cycles_with_closed_path() {
        let graph = BTreeMap::from([
            ("app".into(), vec!["a".into()]),
            ("a".into(), vec!["b".into()]),
            ("b".into(), vec!["a".into()]),
        ]);
        assert_eq!(find_dependency_cycle(&graph).unwrap(), vec!["a", "b", "a"]);
    }

    #[test]
    fn canonical_hash_is_order_independent_and_path_sensitive() {
        let first = TreeEntry {
            path: "src/lib.astra".into(),
            mode: 0o100_644,
            bytes: b"pub fn value() {}".to_vec(),
        };
        let second = TreeEntry {
            path: "README.md".into(),
            mode: 0o100_644,
            bytes: b"Astra".to_vec(),
        };
        assert_eq!(
            canonical_tree_sha256(&[first.clone(), second.clone()]).unwrap(),
            canonical_tree_sha256(&[second.clone(), first.clone()]).unwrap()
        );
        let changed = TreeEntry {
            path: "src/main.astra".into(),
            ..first
        };
        assert_ne!(
            canonical_tree_sha256(&[changed, second.clone()]).unwrap(),
            canonical_tree_sha256(&[second]).unwrap()
        );
    }

    #[test]
    fn rejects_unsafe_tree_entries() {
        for path in [
            "../escape",
            "/absolute",
            "C:/drive",
            "a\\b",
            "CON.txt",
            "trailing.",
            "a//b",
            "a/",
        ] {
            assert!(
                canonical_tree_sha256(&[TreeEntry {
                    path: path.into(),
                    mode: 0o100_644,
                    bytes: vec![]
                }])
                .is_err(),
                "{path}"
            );
        }
        assert!(
            canonical_tree_sha256(&[TreeEntry {
                path: "link".into(),
                mode: 0o120_000,
                bytes: b"target".to_vec()
            }])
            .is_err()
        );
    }
    fn locked_package(alias: &str, version: &str) -> LockedPackage {
        LockedPackage {
            name: "shared-lib".into(),
            alias: alias.into(),
            version: version.into(),
            source: "https://github.com/example/shared-lib.git".into(),
            tag: format!("v{version}"),
            commit: "a".repeat(40),
            tree_sha256: "b".repeat(64),
            dependencies: BTreeMap::new(),
            required_capabilities: BTreeSet::from(["files.read".into()]),
            approved_capabilities: BTreeSet::from(["files.read".into()]),
        }
    }

    #[test]
    fn lockfile_allows_side_by_side_majors_but_not_duplicate_major_identity() {
        let lock = Lockfile {
            lock_version: 1,
            packages: vec![
                locked_package("legacy", "1.9.0"),
                locked_package("current", "2.0.0"),
            ],
        };
        assert!(lock.validate().is_ok());
        let duplicate = Lockfile {
            lock_version: 1,
            packages: vec![
                locked_package("first", "1.2.0"),
                locked_package("second", "1.8.0"),
            ],
        };
        assert!(duplicate.validate().is_err());
    }

    #[test]
    fn lockfile_serialization_is_canonical_and_capability_approvals_are_bounded() {
        let lock = Lockfile {
            lock_version: 1,
            packages: vec![
                locked_package("zeta", "2.0.0"),
                locked_package("alpha", "1.0.0"),
            ],
        };
        let serialized = lock.to_toml().unwrap();
        assert!(serialized.find("alpha").unwrap() < serialized.find("zeta").unwrap());
        let mut invalid = locked_package("bad", "1.0.0");
        invalid
            .approved_capabilities
            .insert("network.connect".into());
        assert!(
            Lockfile {
                lock_version: 1,
                packages: vec![invalid]
            }
            .validate()
            .is_err()
        );
    }

    #[test]
    fn prerelease_versions_require_an_explicit_prerelease_constraint() {
        let identity = PackageIdentity {
            name: "shared-lib".into(),
            major: 1,
        };
        let candidates = ["1.3.0-alpha.1", "1.2.9"]
            .into_iter()
            .map(|version| VersionCandidate {
                version: Version::parse(version).unwrap(),
                tag: format!("v{version}"),
            })
            .collect::<Vec<_>>();
        let stable = resolve_version(
            &identity,
            &[VersionReq::parse("^1.2").unwrap()],
            &candidates,
        )
        .unwrap();
        assert_eq!(stable.version, Version::parse("1.2.9").unwrap());
        let prerelease = resolve_version(
            &identity,
            &[VersionReq::parse("=1.3.0-alpha.1").unwrap()],
            &candidates,
        )
        .unwrap();
        assert_eq!(prerelease.version, Version::parse("1.3.0-alpha.1").unwrap());
    }

    #[test]
    fn reads_git_objects_without_checkout_and_materializes_only_verified_files() {
        let root = std::env::temp_dir().join(format!(
            "astra-pkg-tree-{}-{}",
            std::process::id(),
            NEXT_TEMP_DIRECTORY.fetch_add(1, Ordering::Relaxed)
        ));
        let repository = root.join("repo");
        std::fs::create_dir_all(&repository).unwrap();
        let run = |arguments: &[&str]| {
            let output = Command::new("git")
                .current_dir(&repository)
                .args(arguments)
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            output
        };
        run(&["init", "--quiet"]);
        run(&["config", "user.name", "Astra Tests"]);
        run(&["config", "user.email", "astra-tests@example.invalid"]);
        std::fs::create_dir_all(repository.join("src")).unwrap();
        std::fs::write(repository.join("README.md"), b"Astra package fixture\\n").unwrap();
        std::fs::write(
            repository.join("src/lib.astra"),
            b"pub fn answer() -> Int { 42 }\\n",
        )
        .unwrap();
        run(&["add", "README.md", "src/lib.astra"]);
        run(&["commit", "--quiet", "-m", "fixture"]);
        let commit = String::from_utf8(run(&["rev-parse", "HEAD"]).stdout)
            .unwrap()
            .trim()
            .to_owned();
        let entries = read_git_tree(&repository, &commit).unwrap();
        assert_eq!(entries.len(), 2);
        let expected = canonical_tree_sha256(&entries).unwrap();
        let installed = root.join("installed");
        assert_eq!(materialize_tree(&entries, &installed).unwrap(), expected);
        assert_eq!(
            std::fs::read(installed.join("README.md")).unwrap(),
            b"Astra package fixture\\n"
        );
        std::fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn lockfile_rejects_missing_dependency_aliases_and_cycles() {
        let mut app = locked_package("app", "1.0.0");
        app.name = "sample-app".into();
        app.dependencies.insert("missing".into(), "missing".into());
        let missing = Lockfile {
            lock_version: 1,
            packages: vec![app.clone()],
        };
        assert!(missing.validate().is_err());

        let mut first = locked_package("first", "1.0.0");
        first.name = "first-lib".into();
        first.dependencies.insert("second".into(), "second".into());
        let mut second = locked_package("second", "1.0.0");
        second.name = "second-lib".into();
        second.dependencies.insert("first".into(), "first".into());
        let cycle = Lockfile {
            lock_version: 1,
            packages: vec![first, second],
        };
        assert!(
            matches!(cycle.validate(), Err(PackageError::InvalidLockfile(message)) if message.contains("first -> second -> first") || message.contains("second -> first -> second"))
        );
    }
    #[test]
    fn rejects_file_directory_prefix_collisions() {
        let entries = [
            TreeEntry {
                path: "a".into(),
                mode: 0o100_644,
                bytes: vec![],
            },
            TreeEntry {
                path: "a/b".into(),
                mode: 0o100_644,
                bytes: vec![],
            },
        ];
        assert!(canonical_tree_sha256(&entries).is_err());
    }

    #[test]
    fn lockfile_tag_must_match_the_locked_semver_version() {
        let mut package = locked_package("text", "1.2.3");
        package.tag = "v1.2.4".into();
        let lock = Lockfile {
            lock_version: 1,
            packages: vec![package],
        };
        assert!(lock.validate().is_err());
    }
    #[test]
    fn pinned_github_tag_must_satisfy_the_declared_version_range() {
        let valid = r#"[package]
name = "sample-app"
version = "0.1.0"
[dependencies]
text = { git = "github:owner/text@v1.2.3", version = "^1.2" }
"#;
        assert!(Manifest::parse(valid).is_ok());
        let mismatch = r#"[package]
name = "sample-app"
version = "0.1.0"
[dependencies]
text = { git = "github:owner/text@v2.0.0", version = "^1.2" }
"#;
        assert!(Manifest::parse(mismatch).is_err());
        assert!(validate_git_source("github:owner/text@main").is_err());
    }
    #[test]
    fn cache_archive_roundtrips_and_rejects_trailing_data() {
        let entries = vec![
            TreeEntry {
                path: "src/lib.astra".into(),
                mode: 0o100_644,
                bytes: b"pub fn answer() -> Int { 42 }".to_vec(),
            },
            TreeEntry {
                path: "README.md".into(),
                mode: 0o100_644,
                bytes: b"Astra package".to_vec(),
            },
        ];
        let archive = encode_tree_archive(&entries).unwrap();
        let decoded = decode_tree_archive(&archive).unwrap();
        assert_eq!(
            canonical_tree_sha256(&decoded).unwrap(),
            canonical_tree_sha256(&entries).unwrap()
        );
        let mut trailing = archive.clone();
        trailing.push(0);
        assert!(decode_tree_archive(&trailing).is_err());
        let mut wrong_magic = archive;
        wrong_magic[0] ^= 0xff;
        assert!(decode_tree_archive(&wrong_magic).is_err());
    }

    #[test]
    fn offline_locked_install_uses_verified_cache_and_is_idempotent() {
        let project = std::env::temp_dir().join(format!(
            "astra-pkg-install-{}-{}",
            std::process::id(),
            NEXT_TEMP_DIRECTORY.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&project).unwrap();
        let entries = vec![
            TreeEntry {
                path: "src/lib.astra".into(),
                mode: 0o100_644,
                bytes: b"pub fn answer() -> Int { 42 }".to_vec(),
            },
            TreeEntry {
                path: "README.md".into(),
                mode: 0o100_644,
                bytes: b"Astra package".to_vec(),
            },
        ];
        let hash = canonical_tree_sha256(&entries).unwrap();
        let mut package = locked_package("text", "1.2.3");
        package.tree_sha256 = hash.clone();
        package.required_capabilities.clear();
        package.approved_capabilities.clear();
        let lock = Lockfile {
            lock_version: 1,
            packages: vec![package],
        };
        let cache = project
            .join(".astra/cache/sha256")
            .join(format!("{hash}.aspk"));
        write_cache_archive(&cache, &entries, &hash).unwrap();

        let first = install_locked_packages(&lock, &project, true).unwrap();
        assert_eq!(first.cache_hits, 1);
        assert_eq!(first.installed, 1);
        assert_eq!(
            std::fs::read(project.join(".astra/packages/text/README.md")).unwrap(),
            b"Astra package"
        );

        let second = install_locked_packages(&lock, &project, true).unwrap();
        assert_eq!(second.cache_hits, 1);
        assert_eq!(second.already_installed, 1);
        std::fs::remove_dir_all(project).unwrap();
    }

    #[test]
    fn offline_install_fails_closed_on_cache_miss_or_missing_capability_approval() {
        let project = std::env::temp_dir().join(format!(
            "astra-pkg-offline-{}-{}",
            std::process::id(),
            NEXT_TEMP_DIRECTORY.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&project).unwrap();
        let mut package = locked_package("text", "1.2.3");
        package.required_capabilities.clear();
        package.approved_capabilities.clear();
        let lock = Lockfile {
            lock_version: 1,
            packages: vec![package.clone()],
        };
        assert!(
            matches!(install_locked_packages(&lock, &project, true), Err(PackageError::Resolution(message)) if message.contains("offline cache miss"))
        );

        package.required_capabilities.insert("files.read".into());
        let unapproved = Lockfile {
            lock_version: 1,
            packages: vec![package],
        };
        assert!(
            matches!(install_locked_packages(&unapproved, &project, true), Err(PackageError::Resolution(message)) if message.contains("explicit approval"))
        );
        std::fs::remove_dir_all(project).unwrap();
    }

    #[test]
    fn cache_integrity_and_installed_tree_are_checked_before_reuse() {
        let project = std::env::temp_dir().join(format!(
            "astra-pkg-cache-tamper-{}-{}",
            std::process::id(),
            NEXT_TEMP_DIRECTORY.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&project).unwrap();
        let entries = vec![TreeEntry {
            path: "README.md".into(),
            mode: 0o100_644,
            bytes: b"locked".to_vec(),
        }];
        let hash = canonical_tree_sha256(&entries).unwrap();
        let mut package = locked_package("text", "1.2.3");
        package.tree_sha256 = hash.clone();
        package.required_capabilities.clear();
        package.approved_capabilities.clear();
        let lock = Lockfile {
            lock_version: 1,
            packages: vec![package],
        };
        let cache = project
            .join(".astra/cache/sha256")
            .join(format!("{hash}.aspk"));
        write_cache_archive(&cache, &entries, &hash).unwrap();
        let mut corrupted = std::fs::read(&cache).unwrap();
        corrupted.push(0);
        std::fs::write(&cache, corrupted).unwrap();
        assert!(install_locked_packages(&lock, &project, true).is_err());
        assert!(!project.join(".astra/packages/text").exists());
        std::fs::remove_file(&cache).unwrap();
        write_cache_archive(&cache, &entries, &hash).unwrap();
        let installed = project.join(".astra/packages/text");
        install_locked_packages(&lock, &project, true).unwrap();
        std::fs::write(installed.join("README.md"), b"modified").unwrap();
        assert!(install_locked_packages(&lock, &project, true).is_err());
        std::fs::remove_dir_all(project).unwrap();
    }
    #[derive(Default)]
    struct FakeCatalog {
        candidates: BTreeMap<String, Vec<PackageCandidate>>,
    }

    impl PackageCatalog for FakeCatalog {
        fn candidates(
            &mut self,
            source: &str,
            requirements: &[VersionReq],
        ) -> Result<Vec<PackageCandidate>, PackageError> {
            let source = validate_git_source(source)?;
            Ok(self
                .candidates
                .get(&source)
                .cloned()
                .unwrap_or_default()
                .into_iter()
                .filter(|candidate| {
                    requirements.is_empty()
                        || requirements
                            .iter()
                            .any(|requirement| requirement.matches(&candidate.version))
                })
                .collect())
        }
    }

    fn fake_candidate(
        source: &str,
        name: &str,
        version: &str,
        dependencies: &str,
    ) -> PackageCandidate {
        let manifest_source =
            format!("[package]\nname = \"{name}\"\nversion = \"{version}\"\n{dependencies}");
        let manifest = Manifest::parse(&manifest_source).unwrap();
        let version = Version::parse(&manifest.package.version).unwrap();
        PackageCandidate {
            source: validate_git_source(source).unwrap(),
            tag: format!("v{version}"),
            commit: "a".repeat(40),
            tree_sha256: "b".repeat(64),
            version,
            manifest,
        }
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn resolves_transitive_graph_with_intersections_and_side_by_side_majors() {
        let core_source = "https://example.invalid/core.git";
        let ui_source = "https://example.invalid/ui.git";
        let util_source = "https://example.invalid/util.git";
        let root = Manifest::parse(
            r#"[package]
name = "sample-app"
version = "0.1.0"
[dependencies]
core = { package = "core-lib", git = "https://example.invalid/core.git", version = ">=1.0.0, <2.0.0" }
core_v2 = { package = "core-lib", git = "https://example.invalid/core.git", version = "^2.0" }
ui = { package = "ui-kit", git = "https://example.invalid/ui.git", version = "^1.0" }
"#,
        )
        .unwrap();
        let mut catalog = FakeCatalog::default();
        catalog.candidates.insert(
            core_source.into(),
            vec![
                fake_candidate(
                    core_source,
                    "core-lib",
                    "1.1.0",
                    "[dependencies]\nutil = { package = \"util-kit\", git = \"https://example.invalid/util.git\", version = \"^1.0\" }\n",
                ),
                fake_candidate(
                    core_source,
                    "core-lib",
                    "1.3.0",
                    "[dependencies]\nutil = { package = \"util-kit\", git = \"https://example.invalid/util.git\", version = \"^1.0\" }\n",
                ),
                fake_candidate(
                    core_source,
                    "core-lib",
                    "1.4.0",
                    "[dependencies]\nutil = { package = \"util-kit\", git = \"https://example.invalid/util.git\", version = \"^1.0\" }\n",
                ),
                fake_candidate(
                    core_source,
                    "core-lib",
                    "2.1.0",
                    "[dependencies]\nutil = { package = \"util-kit\", git = \"https://example.invalid/util.git\", version = \"^2.0\" }\n",
                ),
            ],
        );
        catalog.candidates.insert(
            ui_source.into(),
            vec![fake_candidate(
                ui_source,
                "ui-kit",
                "1.0.0",
                "[dependencies]\ncorelib = { package = \"core-lib\", git = \"https://example.invalid/core.git\", version = \">=1.2.0, <1.4.0\" }\n",
            )],
        );
        catalog.candidates.insert(
            util_source.into(),
            vec![
                fake_candidate(util_source, "util-kit", "1.4.0", ""),
                fake_candidate(util_source, "util-kit", "2.2.0", ""),
            ],
        );

        let lock = resolve_graph(&root, &mut catalog, &BTreeMap::new()).unwrap();
        assert_eq!(lock.packages.len(), 5);
        let core = lock
            .packages
            .iter()
            .find(|package| package.alias == "core")
            .unwrap();
        assert_eq!(core.version, "1.3.0");
        assert_eq!(
            core.dependencies.get("util").map(String::as_str),
            Some("core__util")
        );
        let core_v2 = lock
            .packages
            .iter()
            .find(|package| package.alias == "core_v2")
            .unwrap();
        assert_eq!(core_v2.version, "2.1.0");
        assert_eq!(
            core_v2.dependencies.get("util").map(String::as_str),
            Some("core_v2__util")
        );
        let ui = lock
            .packages
            .iter()
            .find(|package| package.alias == "ui")
            .unwrap();
        assert_eq!(
            ui.dependencies.get("corelib").map(String::as_str),
            Some("core")
        );
        assert!(
            lock.packages
                .iter()
                .any(|package| package.alias == "core__util" && package.version == "1.4.0")
        );
        assert!(
            lock.packages
                .iter()
                .any(|package| package.alias == "core_v2__util" && package.version == "2.2.0")
        );
        lock.validate().unwrap();
    }

    #[test]
    fn resolver_rejects_incompatible_constraints_for_one_package_major() {
        let core_source = "https://example.invalid/core.git";
        let ui_source = "https://example.invalid/ui.git";
        let root = Manifest::parse(
            r#"[package]
name = "sample-app"
version = "0.1.0"
[dependencies]
core = { package = "core-lib", git = "https://example.invalid/core.git", version = ">=1.0.0, <1.3.0" }
ui = { package = "ui-kit", git = "https://example.invalid/ui.git", version = "^1.0" }
"#,
        )
        .unwrap();
        let mut catalog = FakeCatalog::default();
        catalog.candidates.insert(
            core_source.into(),
            vec![
                fake_candidate(core_source, "core-lib", "1.2.0", ""),
                fake_candidate(core_source, "core-lib", "1.3.0", ""),
            ],
        );
        catalog.candidates.insert(
            ui_source.into(),
            vec![fake_candidate(
                ui_source,
                "ui-kit",
                "1.0.0",
                "[dependencies]\ncorelib = { package = \"core-lib\", git = \"https://example.invalid/core.git\", version = \">=1.3.0, <1.4.0\" }\n",
            )],
        );
        assert!(matches!(
            resolve_graph(&root, &mut catalog, &BTreeMap::new()),
            Err(PackageError::Resolution(message)) if message.contains("no version")
                && message.contains("sample-app -> core")
                && message.contains("sample-app -> ui -> corelib")
        ));
    }

    #[test]
    fn resolver_detects_transitive_cycles_before_returning_a_lockfile() {
        let a_source = "https://example.invalid/a.git";
        let b_source = "https://example.invalid/b.git";
        let root = Manifest::parse(
            "[package]\nname = \"sample-app\"\nversion = \"0.1.0\"\n[dependencies]\na = { package = \"package-a\", git = \"https://example.invalid/a.git\", version = \"^1.0\" }\n",
        )
        .unwrap();
        let mut catalog = FakeCatalog::default();
        catalog.candidates.insert(
            a_source.into(),
            vec![fake_candidate(
                a_source,
                "package-a",
                "1.0.0",
                "[dependencies]\nb = { package = \"package-b\", git = \"https://example.invalid/b.git\", version = \"^1.0\" }\n",
            )],
        );
        catalog.candidates.insert(
            b_source.into(),
            vec![fake_candidate(
                b_source,
                "package-b",
                "1.0.0",
                "[dependencies]\na = { package = \"package-a\", git = \"https://example.invalid/a.git\", version = \"^1.0\" }\n",
            )],
        );
        assert!(matches!(
            resolve_graph(&root, &mut catalog, &BTreeMap::new()),
            Err(PackageError::InvalidLockfile(message)) if message.contains("dependency cycle")
        ));
    }
}
