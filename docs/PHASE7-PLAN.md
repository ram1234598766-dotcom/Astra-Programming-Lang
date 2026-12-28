# Phase 7 plan proposal - package manager

**Status:** Architecture approved by the project owner on 2026-12-28 (D038-D040). Implementation is authorized within the scope and security boundaries below.

## Goal

Deliver a reproducible, secure, Git-backed dependency manager that resolves direct and transitive Astra packages, installs only verified source files, and makes package capabilities visible and explicitly approved. Integrate package aliases with Astra module identity without weakening type identity across major versions.

## Scope and non-goals

**In scope:** `astra.toml`, deterministic `astra.lock`, GitHub/Git source specifications, SemVer resolution, transitive dependency graph and cycle diagnostics, content-addressed cache, locked/offline installation, package module aliases, capability audit/approval, and archive/tree security tests.

**Not in scope for Phase 7:** a public package registry, package publishing website, package build scripts, automatic dependency task execution, prebuilt native binaries, Python/AI plugin installation, arbitrary install hooks, or automatic network access while compiling a package. Registry and publishing workflows can be considered after the Git-backed client is proven.

## Implementation progress - initial foundation

| Stage | Status | Implemented evidence |
|---|---|---|
| 1. Schema and diagnostics | Foundation complete | `astra-pkg` strict `astra.toml`/`astra.lock` models, unknown-field rejection, package/alias/source/capability validation, canonical lock serialization, CLI `package validate`. |
| 2. Resolver | Transitive solver implemented | Git-backed candidate catalog reads exact tag trees without checkout; deterministic graph convergence intersects constraints per package-major identity, preserves root aliases, namespaces transitive aliases, supports side-by-side majors, and reports dependency paths/cycles. |
| 3. Transport and cache | Foundation implemented | Remote SemVer tag discovery, exact-tag fetch with full commit identity, no-hook/no-submodule Git command wrapper, object-level tree reader, canonical SHA-256 tree hash, versioned content-addressed cache archives, and locked/offline installation with all-cache preflight. |
| 4. Security | Core safeguards implemented; acceptance pending | Reject unsafe paths, symlinks, gitlinks, special modes, case-insensitive and file/directory collisions, file-count/size abuse, corrupt/trailing cache data, and tampered installed trees; validate archives before atomic cache writes and same-parent package materialization. Cross-platform adversarial coverage remains. |
| 5. CLI and module integration | Partial; D041 approved, initial package-root function bridge implemented | `validate`, `resolve`, `add`, `remove`, `update`, `tree`, `audit`, and locked/offline `install`. Add/remove edit TOML atomically and roll back on resolver failure; update refreshes the complete graph. Approvals persist only for identical artifacts and unchanged declared capabilities. Selective update and CLI package-name override remain. D041 is approved. The compiler bridge verifies direct locked package roots and links one or more public functions, direct-call private helpers, and record/enum declarations from `src/lib.astra`. That function now receives a stable IR `canonical_id` of `(package name, major, module path, declaration name)`, proven invariant under source alias renaming. The VM compiler stores imported functions under canonical IDs and keeps a separate local-alias-to-canonical map for call resolution. Canonical nominal type IDs are applied to bytecode record/enum metadata, constructors, nested payload types, and function signatures. Qualified package type annotations and constructors are linked through alias-qualified local symbols, while runtime boundary validation distinguishes package-major identities. Function values/higher-order helper references, traits/impls, constants, nested modules, transitive package imports, and re-exports remain future work. |
| 6. Acceptance | Not started | Windows/Linux reproducibility, offline/cache proof, full security suite, and release gate remain outstanding. |

The initial Windows validation passed 44 targeted tests across `astra-pkg` and `astra-cli`, including a local Git object-tree fixture and end-to-end package CLI checks. The full workspace gate then passed **660 tests** (0 failed), workspace compilation, formatting, strict Clippy with warnings denied for `astra-sema`, `astra-pkg`, and `astra-cli`, and an optional Windows native-FFI compile. A targeted credential scan passed across 138 tracked/untracked source files; `git diff --check` passed. The transitive resolver adds 21 package-crate tests for constraint intersections, side-by-side majors, cycle rejection, and path-rich conflicts. The CLI resolve integration test verifies deterministic lock generation and replacement. A subsequent full Windows workspace run passed **679 tests** (0 failed), including all eight package CLI integration tests and nine CLI unit tests; formatting, diff checks, and strict Clippy for `astra-pkg`, `astra-cli`, `astra-ir`, and `astra-vm` passed. Workspace-wide strict Clippy still reports unrelated pre-existing findings in `astra-syntax` and `astra-ffi`. This is an implementation checkpoint, not Phase 7 acceptance or a release claim.
## Approved architecture decisions

### D038 - package identity and version resolution (approved 2026-12-28)

- Package identity is `(canonical package name, major version)`. The package's major version participates in module and nominal type identity.
- A dependency alias is explicit in the manifest. Two major versions of one package may coexist only under distinct aliases; values and types from those majors are never silently unified.
- Resolve one version per package-major identity. Intersect all semver constraints in the graph and select the highest compatible stable version. Pre-release tags are considered only when a constraint explicitly requests a pre-release.
- If constraints have no common version, report the full dependency path and conflicting constraints. Dependency cycles are rejected with a cycle path.
- A package's declared `name` and `version` in `astra.toml` must match the selected Git tag's semantic version and canonical identity.

### D039 - Git source, lockfile, and reproducible cache (approved 2026-12-28)

- Phase 7 initially supports Git sources only. The documented shorthand is `github:owner/repo@v1.2.0`; a full HTTPS Git URL is also accepted. A version requirement may be exact or a supported SemVer range.
- `astra add` resolves a tag to a full commit SHA. `astra.lock` records package name, alias, major/version, source URL, selected tag/ref, full commit SHA, canonical SHA-256 content-tree hash, dependency edges, and approved capabilities.
- The lockfile is deterministic, sorted, committed to version control, and is the authority for `astra install --locked` and offline installs.
- The content hash is computed from a canonical, sorted representation of installed paths, file modes, lengths, and bytes; timestamps and host filesystem enumeration order are excluded.
- A shared content-addressed cache stores verified package trees. Project installation materializes the locked tree under `.astra/packages/<alias>` without executing package code.
- If a locked tag no longer points to the recorded commit, or the content hash differs, installation fails with an integrity diagnostic. Only an explicit `astra update` may change the lock.
- The initial transport uses the system Git client with hooks disabled, submodules disabled, and no credential values written to logs or lockfiles. Missing Git produces an actionable diagnostic. Credential access is limited to the process environment/approved Git credential helper; no token is requested in chat or persisted by Astra.

### D040 - install security and capability approval (approved 2026-12-28)

- Installation is data-only. No package code, build script, task, bundled executable, or dependency-provided command runs during resolution, download, extraction, or installation.
- Reject symlinks, submodules/gitlinks, absolute paths, parent-directory traversal, special files, invalid UTF-8 paths, excessive file counts, and archives/trees exceeding configured compressed or expanded size limits.
- Verify commit identity and canonical content hash on every install, including cache hits. Extract into a temporary directory, validate completely, then atomically promote the verified tree into the cache/project directory.
- Each package declares its required capabilities in `astra.toml`. `astra add`/`install` displays the complete transitive capability set and requires explicit user approval. `astra.lock` records approved capabilities. An update that adds or broadens capabilities requires renewed approval; `astra audit` lists package, alias, transitive origin, and capabilities.
- `--locked` never changes the manifest or lockfile. `--offline` never attempts network access and fails clearly when an exact locked tree is absent from cache.

### D041 - Canonical package module and symbol identity (approved 2026-12-28)

- A package module has canonical identity `(canonical package name, major version, module path)`. Its source commit remains pinned by `astra.lock`, but a compatible minor/patch update within the same package major does not create a second nominal type identity.
- A declaration identity is `(canonical module identity, declaration name)`. Functions, records, and enums use deterministic internal symbol keys derived from that identity. Source aliases are lexical lookup names only; renaming an alias must not change a function symbol or nominal type identity.
- The root project's direct aliases resolve through `astra.toml` and `astra.lock`. A package's imports resolve only through that locked package's dependency-alias edges. The compiler must not search installed packages by display name or allow an undeclared transitive dependency to be imported directly.
- Use one shared canonical module graph for `check_project` and a project-aware IR linker (`lower_project`). The linker resolves `alias.function`, `alias.Type`, enum constructors/patterns, and public re-exports to canonical symbols. It must not flatten package declarations into a global namespace keyed only by source names.
- Package source layout is deterministic: `use dep` loads `src/lib.astra`; `use dep.parser` loads `src/parser.astra`; deeper paths map to matching nested `.astra` files under `src/`. No implicit `mod.astra`, fallback search, or path traversal is permitted in the first implementation.
- Compilation is local-only: it never resolves, fetches, or installs packages. It requires the lockfile and a completed `astra package install --locked`; it verifies the installed tree against the lock's canonical hash before reading package modules. Missing, unapproved, or modified package trees fail before semantic checking/lowering.
- Only public declarations are visible to importing modules. `pub use` re-exports preserve the target's canonical identity. A package's required capabilities remain governed by the lock's explicit approvals and the existing function-effect checks; module linking never grants a capability.
- Tests must prove alias-renaming invariance, same-name declarations in distinct packages, side-by-side major type separation, private symbol rejection, public re-export behavior, package-local transitive aliases, missing install diagnostics, and tampered-tree rejection.

**Trade-off:** this requires coordinated semantic/IR changes and a project-level lowering entry point, but avoids alias-based or flattened symbol identities that could make incompatible package types appear interchangeable. The owner approved D041 on 2026-12-28. The first compiler integration checkpoint deliberately supports only one direct dependency root module containing one public function. That function now uses canonical VM storage and call dispatch independent of its source alias. Canonical nominal IDs are applied to runtime record/enum metadata, constructors, nested payload types, and function signatures, with package-major boundary checks. Package type declaration imports, helpers, nested modules, transitive package imports, and re-exports remain required before D041 is fully implemented or Phase 7 can be accepted.
## Proposed manifest and lockfile shape

Illustrative manifest (exact TOML field names remain subject to approval):

```toml
[package]
name = "sample-app"
version = "0.1.0"
edition = "2024"

[package.capabilities]
# The package's own declared host requirements.
required = ["files.read"]

[dependencies]
textkit = { git = "https://github.com/example/textkit.git", version = "^1.2" }
legacy_text = { package = "textkit", git = "https://github.com/example/textkit.git", version = "^2.0" }
```

The lockfile is generated, not hand-edited. It records exact refs, commits, canonical content hashes, transitive dependency identities, and capability approvals. The package manager validates unknown fields and unsupported schema versions rather than silently ignoring them.

## CLI proposal

| Command | Intended behaviour |
|---|---|
| `astra add <spec>` | Resolve a source/version, add a manifest dependency, update the lock, and show capability requirements for approval. |
| `astra remove <alias>` | Remove the direct dependency and re-resolve the graph. |
| `astra install [--locked] [--offline]` | Materialize the locked dependency graph after integrity and capability checks. |
| `astra update [alias]` | Explicitly refresh selected or all compatible versions and rewrite the lock. |
| `astra tree` | Print the resolved dependency graph, aliases, versions, and source refs. |
| `astra audit` | List direct/transitive package capabilities and any unapproved additions. |

Package imports use the declared dependency alias (`use textkit.parser`). Package module paths are resolved relative to a validated package root; `pub` declarations alone are visible to dependents. The package identity is retained in type identity so two major versions cannot exchange nominal types accidentally.

## Crate and integration boundaries

- Add a dedicated `astra-pkg` crate for manifest/lock parsing, SemVer solving, graph validation, Git transport, cache, integrity, and safe extraction.
- Keep CLI orchestration in `astra-cli`; do not place package resolution or extraction logic in the parser, semantic checker, VM, or LLVM backend.
- Reuse `astra-diagnostics` for stable package error codes and source spans. Keep network/Git operations outside compiler checking and `comptime`.
- Integrate package module resolution only after the resolver produces a validated, immutable package graph and canonical module identities.

## Staged implementation

1. **Schema and diagnostics:** approve D038-D040; add `astra-pkg` manifest/lock models and validation with golden fixtures.
2. **Resolver:** implement SemVer/tag selection, package-major identities, aliases, transitive graph, conflict and cycle diagnostics using local fixture Git repositories.
3. **Transport and cache:** resolve full commits, create canonical tree hashes, cache verified trees, and implement locked/offline install.
4. **Security:** reject unsafe tree entries and size abuse; test tag movement, commit/hash mismatch, interrupted extraction, cache corruption, and capability escalation.
5. **CLI and module integration:** implement add/remove/install/update/tree/audit; resolve `use <alias>.<module>` through the validated package graph. The package-root function bridge, canonical VM dispatch, and direct-root record/enum type imports, multiple public functions, and direct-call private helpers are implemented; function values, traits/impls, constants, nested modules, transitive imports, and re-exports remain.
6. **Acceptance:** prove reproducible installs on Windows and Linux, a real Git dependency with a transitive dependency, offline locked installation, and the full security suite; update docs and publish the phase preview only after all CI gates pass.

## Acceptance gates

- A real Git package and at least one transitive dependency install reproducibly on Windows x64 and Linux x64; a clean install reproduces the same lock and content hashes.
- `astra install --locked --offline` succeeds from a populated cache and never accesses the network; missing cache entries fail without modifying the lock.
- Exact tags and SemVer ranges resolve deterministically; incompatible constraints, cycles, duplicate aliases, and implicit cross-major type use produce actionable diagnostics.
- Moved tags, changed content, cache corruption, and hash mismatches are detected before package code can be compiled or run.
- Security tests cover traversal, absolute paths, symlinks, gitlinks/submodules, special files, oversized trees, too many files, interrupted extraction, and unsafe archive entries.
- No package hook or build script executes. Capability approval and update escalation are tested; `astra audit` reports transitive origins.
- Formatting, workspace tests, strict Clippy, credential scan, and Windows/Linux CI pass. Network-dependent tests are separated from deterministic local fixture tests.

## Owner approval

The project owner approved D038, D039, and D040 on 2026-12-28. Phase 7 implementation is authorized for the scope above. This approval does not authorize package scripts, build hooks, arbitrary install-time execution, a public registry, or automatic network access during compilation. The language-level manifest/import contract and crate implementation must still pass the documented acceptance and security gates.