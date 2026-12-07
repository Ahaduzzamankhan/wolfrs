# WOLFRS Context

## What this is

WOLFRS (`wolfrs`) is a security-first, Cargo-compatible Rust package manager + adaptive build orchestrator + unified developer toolchain. MSRV `1.89.0`, Edition `2024`, `FPSCL-1.0` (Fluxenite Public Source Commercial License). Single `wolfrs` binary (optional `wolf` alias).

## Repository

- **Workspace root:** `C:\Users\Fluxenite\Documents\wolfrs`
- **Branch:** `main` (pushed to `origin`, `https://github.com/Ahaduzzamankhan/wolfrs`)
- **Rust toolchain:** pinned `1.89.0` (`rust-toolchain.toml`); `rustfmt` + `clippy`.
- **Cargo workspace** `resolver = "3"`, `edition = "2024"`, `default-members = ["crates/wolfrs-cli"]`.

## Crates (workspace members)

| Crate | Responsibility |
|---|---|
| `wolfrs-core` | `WolfError`, `ErrorCode`, `ErrorDomain`, `PackageId`, `PackageName`, `SourceId`, `TargetTriple`, exit codes `0..6`, `REDACTED`, `is_sensitive_key`, `redact_*` |
| `wolfrs-diagnostics` | human + NDJSON diagnostic rendering |
| `wolfrs-cli` | `clap` tree, `tokio` current-thread runtime, dispatch, `NotImplemented`, `wolfrs` binary |
| `wolfrs-config` | hierarchical Cargo-compatible config, `toml_edit`, `set_value`/`remove_value`, `ConfigLoader`, trust-policy security guard, `project_config_path`/`user_config_path`, `parse_value`, `render_toml_value`, `validate_key` |
| `wolfrs-manifest` | `Cargo.toml` typed `Manifest`, `toml_edit` `ManifestEditor`, `Workspace` discovery/inheritance, `Cargo.lock` `Lockfile` v3/v4, `init`/`new` scaffolding, `PackageName`, `Edition`, `Dependency`, `Inheritable`, `Lints`, `MAX_MANIFEST_BYTES` |
| `wolfrs-registry` | `RegistryBackend`, `SparseHttpRegistry`, sparse `config.json`, `crate_index_path`, `expand_dl_template`, `parse_index`, `parse_index_line`, `RegistryConfig`, `IndexVersion`, `IndexDependency`, `CrateInfo`, `SearchResult`, `IndexCache`, `ETag`, `304`, offline, `public`, `DEFAULT_SPARSE_URL`, `DEFAULT_API_BASE`, HTTPS |
| `wolfrs-resolver` | `ResolverKind::{V1,V2,V3}`, `SemverRange` + `pubgrub::VersionSet`, `VersionReq→Ranges`, `pubgrub::resolve`, `SnapshotProvider`, `pubgrub_select`, `resolve`, `resolve_with_target`, `resolve_with_msrv`, `Snapshot::from_registry`, `compute_features`, `feature_kind_allowed`, `target_matches`, `target_matches_with_features`, `links`, `petgraph`, `DependencyGraph`, `wolfrs tree`, `wolfrs metadata`, `metadata::CargoMetadata`, `ResolveError`, `proptest` |
| `wolfrs-download` | `DownloadCoordinator`, `Semaphore`, single-flight `watch` outcome, `RetryPolicy`, `Retry-After`, `retry_after`, jittered backoff, `429`, `5xx`, streaming dual SHA-256+BLAKE3, `.part`+`PartGuard`, `Registration` cleanup, committed-artifact reuse, `max_content_length`, header/read `with_read_timeout`, `with_cancellation_token`/`cancellation_token`/`cancel` (`tokio-util` `CancellationToken` + `tokio::select!`), `with_root_certificate_pem`, `with_http2_prior_knowledge`, redirect-hop `validate_url_transport`, `Oversized`, `Downgrade`, `INTEGRITY_MISMATCH`, `NETWORK`, `OVERSIZED`, `CANCELLED`, `DOWNGRADE`, `IO`, `TLS`, `wolfrs-core`, `reqwest`+`rustls`+HTTP/2 native roots, `sha2`, `blake3`, `httpdate`, `tokio`, `tokio-stream`, `tokio-util` |
| `wolfrs-store` | `Store`, `PackageId`, `StoredFile`, `Extraction`, `ExtractLimits`, `GcReport`, `VerifyReport`, BLAKE3 blob CAS (`blobs/blake3`), verified `archives/sha256`, SQLite WAL index (`packages`, `package_files`, `blobs.refcount`, `leases`), `cap-std` confined extraction, `std::fs::File::lock`, refcount GC, BLAKE3 scrubbing/quarantine, `cap-std`, `tar`, `flate2`, `rusqlite` (bundled), `blake3`, `sha2` |
| `wolfrs-security` | `CompileTimeFacts`, `PolicyDecision`, `TrustPolicyEngine`, `PreflightReport`, allowlist, manifest/archive/directory fact extraction, `SecurityError` |
| `wolfrs-build` | `SourceReplacement`, `VendorPackage`/`vendor`/`vendor_dir`, per-file SHA-256 `.cargo-checksum.json`, `CargoCommand`, `BuildOptions`, `CargoRunner`/`CargoOutcome`, `BuildError` |

Dependency DAG: `wolfrs-core` → nothing; `wolfrs-config`/`wolfrs-manifest` → `wolfrs-core`; `wolfrs-registry` → `wolfrs-core`+`wolfrs-config`; `wolfrs-resolver` → `wolfrs-core`+`wolfrs-manifest`+`wolfrs-registry`; `wolfrs-download` → `wolfrs-core`; `wolfrs-security` → `wolfrs-config`; `wolfrs-build` → `wolfrs-core`+`wolfrs-store`+`wolfrs-config` (`sysinfo`, `rusqlite`); `wolfrs-cli` → all. No crate depends on `wolfrs-cli`. `pubgrub` (MPL-2.0) isolated inside `wolfrs-resolver`, types not exposed.

## Implemented commands

- `wolfrs init [PATH] [--bin|--lib] [--name] [--edition 2021|2024] [--vcs git|none]`
- `wolfrs new <PATH> [--bin|--lib] [--name] [--edition] [--vcs]`
- `wolfrs config get|list|set|unset [--global] [--format toml|json] [--show-origin] [--show-secrets] [--force]`
- `wolfrs info <NAME> [--format human|json]`
- `wolfrs search <QUERY> [--limit N] [--format]`
- `wolfrs tree [--package NAME]`
- `wolfrs metadata [--format-version 1]`
- `wolfrs tree`/`metadata` resolve against the sparse index with bounded concurrent prefetch; `--offline`/`--frozen` use the warm index cache only (zero sockets) and fall back to the local workspace graph with an explicit stderr note when the index is incomplete.
- `wolfrs build|check|run|test|bench|doc|fix|clean|package [--release] [--target] [-p] [--workspace] [-F] [--all-features] [--no-default-features] [-j] [--allow-dirty] [--no-wolfpilot] [-- ARGS]` (Phase 8 Stage 1 Cargo delegation + Phase 9 `WolfPilot` scheduling for build/check/run/test/bench/doc).
- All other planned commands parse and return `WOLF-CLI-001` `NotImplemented`, never fake success.

## Not implemented / honest scope

- `wolfrs install <crate>`, `wolfrs uninstall`, `wolfrs fmt`, `wolfrs clippy`, `wolfrs publish`, `wolfrs audit`, `wolfrs cache`, `wolfrs analyze`, `wolfrs doctor`, and `wolfrs self` are `NotImplemented`.
- **Not** a Cargo replacement; `cargo metadata` schema **subset**; `Cargo.lock` subset; resolver not fully Cargo-exact; not production-ready.
- Builds are Stage 1 + Stage 2 `WolfPilot`: WOLFRS hydrates and policy-checks dependencies, sizes the compiler pool from telemetry, delegates to `cargo --offline` with a `RUSTC_WRAPPER` admission gate; there is no artifact cache (10), Stage 3 native `rustc` DAG, or OS sandbox (11). The roadmap's `WolfPilot` acceptance benchmark (fast/balanced/low-resource vs static `cargo -j` on low-RAM and multi-core machines) and the no-telemetry packet-capture audit are not run in this environment; pressure behaviour is tested with simulated snapshots (`WOLFRS_PILOT_MEMORY_OVERRIDE`). No `wolfrs-cache` (10) and no `wolfrs cache` CLI command (store GC/scrub APIs exist but are not wired to the CLI). The Phase 8 benchmark baseline and the 10+ real-world project build matrix are not run in this environment; build tests use generated projects and a mock sparse registry. Phase 7 adds deterministic `Cargo.lock` v3/v4 read/write, `wolfrs add`/`remove`/`update` (with `--precise`/`--dry-run`) and `wolfrs install --project` store hydration plus clonefile/hardlink/copy materialization; trust-policy preflight inspects registry crate archives for `build.rs` and `proc-macro` crate types before `add`/`install` (`Strict` blocks unapproved crates, `Default` warns, `Trusted`/`Custom` allow); binary install mode and `uninstall` remain `NotImplemented`. `cargo-fuzz` targets exist under `fuzz/` (`extract`, `archive_path`, `retry_after`); the roadmap's 10M-execution gate is not run in CI. Native TLS roots come from reqwest's `rustls-tls-native-roots` rather than a `rustls-platform-verifier` integration; `with_root_certificate_pem` adds explicit private-CA roots.
- `cargo deny check` cannot run on local pinned `1.89` toolchain; CI installs `cargo-deny`. `cargo audit` runs locally.

## Build & quality

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo check --workspace --all-targets
cargo test --workspace --all-targets
cargo test --workspace --doc
cargo bench -p wolfrs-download --bench download_bench
cargo deny check
cargo audit
```

## Rules

- `analysis/` specs are authoritative (`rules.md`, `agents.md`, `roadmap.md`, `feature.md`, `architecture.md`, `crate-design.md`, `technical-decisions.md`).
- No `unsafe`; no `.unwrap()`/`.expect()`/`panic!()` in production library code (clippy `unwrap_used`/`expect_used`/`panic`/`todo`/`unimplemented` deny); public APIs documented.
- No unnecessary dependencies; vetted license + MSRV.
- Conventional Commits; no secrets; `.wolfrs/` ignored; **direct commit + push to `main`, no PR** (unless asked).
- Keep changes scoped; don't modify unrelated files.

## Current state

Phase 9 implemented: `wolfrs-build::pilot` — cgroup v2/v1 memory+CPU limit parsing, `sysinfo` host RAM/swap sampling, a deterministic `fast`/`balanced`/`low-resource` token controller (critical pressure halves the budget and calm pressure ramps one slot at a time, heavy-crate history withholds slots), local SQLite per-crate peak-RSS profiles (`$WOLFRS_HOME/telemetry/crate_profiles.sqlite`, crate names and numbers only, opt-out via `telemetry.local=false`, off by default under `CI=true`), a `RUSTC_WRAPPER` slot-file admission gate that shrinks with live pressure and propagates compiler exit codes, and `PATH`-only linker detection for `rust-lld`/`mold`/`wild` (relative entries and `.` rejected; flags appended to `RUSTFLAGS`). `wolfrs build/check/run/test/bench/doc` install the plan (`CARGO_BUILD_JOBS`, `WOLFRS_PILOT_*`, `RUSTC_WRAPPER`), print a `wolfpilot:` note, and stay opt-out via `--no-wolfpilot`, `build.wolfpilot=false`, or `WOLFRS_PILOT_DISABLE`. `build.linker`, `build.wolfpilot`, `build.process-priority`, and `telemetry.local` are validated by `wolfrs config set`. The `jobserver` crate exposes no way to publish a client's auth string to children without unsafe fd handling, so WOLFRS does not host its own GNU `make` jobserver; withholding happens at the admission boundary (the `RUSTC_WRAPPER` slot pool, which holds a finished compiler's slot for a drain window of 40 ms elevated / 120 ms critical) while Cargo keeps its own jobserver; `build.process-priority = low` runs compilers through `nice +10` when `nice` resolves from a trusted absolute `PATH` entry on Unix, and on Windows creates the compiler with `BELOW_NORMAL_PRIORITY_CLASS` via the safe `CommandExt::creation_flags` API (no unsafe, no auxiliary binary). While `cargo` runs, a parent watch thread re-samples pressure every 500 ms and rewrites the granted slot count, so admission tightens mid-build rather than only at launch. A reproducible baseline covering debug, release, and simulated-critical runs is recorded in `analysis/benchmarking.md`, and the telemetry network audit is an automated proxy-counting test. Remaining Phase 9 limits: the benchmark has not been run inside a real 4/8 GiB cgroup (the critical row uses `WOLFRS_PILOT_MEMORY_OVERRIDE`) or against a large real-world workspace, and 5-platform CI cannot be executed on this machine.

Phase 8 implemented: `wolfrs-security` (manifest/archive/directory fact extraction, `TrustPolicyEngine` allowlist, preflight) and `wolfrs-build` (deterministic source replacement for crates.io and locked custom registry sources, store-to-vendor materialization with per-file SHA-256 `.cargo-checksum.json`, `CargoCommand`/`BuildOptions`/`CargoRunner`, exit mapping). `wolfrs build/check/run/test/bench/doc/fix/clean/package` regenerate the lockfile, hydrate and trust-check dependencies, write `target/wolfrs/build/source-replacement.toml`, and run `cargo --offline` with `CARGO_NET_OFFLINE=true`; `--offline`/`--frozen` with a complete lockfile + store hydrate without the registry index (verified by a zero-registry rebuild after `clean`). Compilation-shaped failures exit `6`; test/run/bench failures exit `1`. `wolfrs-install` now shares the hydration/policy path. Open Phase 8 gaps: reproducible benchmark baseline, 10+ real-world project build matrix, and cache/sandbox work from later phases.

Phases 0–6 implemented to their roadmap scope: resolver (`pubgrub`, v2/v3 features, `links`, MSRV ordering, `tree`/`metadata`, offline warm-cache resolution), download engine (single-flight with stored outcomes, cancellation token + cancellation-safe `.part` cleanup, timeouts, custom CA roots, HTTP/2 h2c test, fault-injection suite including cleartext redirects and chunked stream bombs, `cargo bench` 100-artifact harness), and store (BLAKE3 CAS, verified archives, SQLite WAL index, `cap-std` extraction with symlink/hardlink/traversal/reserved-name/bomb rejection, per-package `File::lock`, refcount GC, BLAKE3 scrubbing, 10-process stress test, `fuzz/` extraction target), plus OS-optimal materialization backends). `wolfrs-cli/tests/differential.rs` compares `wolfrs tree`/`wolfrs metadata` package closure, edges and resolve root against real `cargo metadata` and `cargo tree` on a local-path workspace. Honest limits: `metadata` is a documented subset of `cargo metadata` (only the resolved graph is differential-tested; the 25-crate public corpus is not), the fuzz gate is not run in CI; binary install mode, `uninstall`, full single-version-per-crate lock parity and multi-version lock parity are still open. `main`, `origin/main`, `HEAD` aligned. 5-platform CI + `release.yml`; community standards (`CONTRIBUTING`, `CODE_OF_CONDUCT`, `SECURITY`, `CHANGELOG`, `NOTICE`, `CODEOWNERS`, `.editorconfig`, `.gitattributes`, `rustfmt.toml`, `deny.toml`, `clippy.toml`).

## Docs

`README.md`, `analysis/`, `github.md`, `CHANGELOG.md`, `LICENSE`, `NOTICE`, `SECURITY.md`, `CONTRIBUTING.md`, `CODE_OF_CONDUCT.md`.
