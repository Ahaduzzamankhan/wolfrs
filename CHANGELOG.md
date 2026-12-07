# Changelog

All notable changes are documented here. The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## [Unreleased]

### Changed
- `dev`/`test` profiles disable debug info so `target/` stays close to 1 GiB; incremental compilation remains enabled.

### Fixed
- `RUSTC_WRAPPER` detection accepts the bare compiler name Cargo uses when probing the wrapper on Apple Silicon (`<wrapper> rustc -vV`), not just an absolute compiler path. Previously every delegated build on `aarch64-apple-darwin` failed with `unrecognized subcommand 'rustc'`.
- Resolver target filtering honors the requested triple: `SnapshotProvider` now carries the target instead of re-evaluating `cfg(...)` against the host, so resolving `x86_64-unknown-linux-gnu` on Windows includes `cfg(unix)` edges (and the reverse).
- Optional-dependency re-feed receives the root feature requests and the active resolver kind, so a root that asks for an implicit optional-dependency feature (`features = ["extra"]`) now pulls that package in. Adds `SparseHttpRegistry::revalidate_crate_index` so the one-hour index freshness shortcut no longer hides `ETag` revalidation.
- `wolfrs-download` single-flight no longer hangs followers: the leader's terminal outcome is published through a `watch` channel that stores its value, replacing the `Notify::notify_waiters` wait that lost wakeups. Followers now receive their own destination (copying the leader's verified file) and the leader's failure is reported instead of blocking.

### Added
- `WolfPilot` withholds admission tokens under pressure: a compiler that finishes while memory is tight keeps its slot for a drain window (40 ms when elevated, 120 ms when critical) before releasing it, so the running compilation wave drains instead of being replaced one-for-one. The `jobserver` crate exposes no way to publish a client's auth string to children without unsafe fd handling, so WOLFRS does not host its own GNU `make` jobserver; Cargo keeps its own jobserver and withholding happens at the admission boundary.
- `build.process-priority = normal|low` launches compilers through a trusted `nice` (+10) on Unix when one is present on an absolute `PATH` entry (the working directory is never searched), and creates them with `BELOW_NORMAL_PRIORITY_CLASS` on Windows through the safe `CommandExt::creation_flags` API.
- `WolfPilot` now keeps its admission budget live: while `cargo` runs, a watch thread re-samples memory/CPU pressure every 500 ms, feeds the token controller, and rewrites the granted slot count for the next compiler launch, so concurrency tightens mid-build and recovers one slot at a time.
- Reproducible `WolfPilot` baseline: `cargo test -p wolfrs-cli --test pilot_benchmark -- --ignored --nocapture` measures wall time and peak process-tree RSS for `cargo -j`, `low-resource`, and `fast` builds in debug and release, plus a simulated-critical run. Release builds now show lower peak RSS than static `cargo -j`; debug builds still pay the per-launch wrapper cost.
- Network audit test: a telemetry-enabled build runs behind a counting HTTP proxy and asserts that no connection is attempted, confirming the profile store is file-only.
- `WolfPilot` adaptive scheduling (Stage 2): `wolfrs-build::pilot` reads cgroup v2/v1 memory and CPU limits plus `sysinfo` host RAM/swap telemetry, and a deterministic token controller sizes compiler concurrency for the `fast`, `balanced`, and `low-resource` profiles (critical pressure halves the budget, calm pressure ramps back one slot at a time). `--profile-resource`, `build.resource-profile`, and `-j` set the ceiling; `build.wolfpilot=false`, `WOLFRS_PILOT_DISABLE`, or `--no-wolfpilot` opt out.
- Compiler admission: `RUSTC_WRAPPER` points at `wolfrs`, which admits each `rustc` launch through an atomic slot-file pool that shrinks with live memory pressure, samples the compiler's peak RSS, records it in a local SQLite database (`$WOLFRS_HOME/telemetry/crate_profiles.sqlite`), and propagates the compiler exit code unchanged. Known-heavy crates from that history reduce the next build's job budget. Telemetry stores only crate names and numeric metrics; it is opt-out (`telemetry.local=false`), off by default under `CI=true`, and never uses the network.
- Linker selection: `build.linker = auto|lld|mold|wild|system` resolves `rust-lld`/`ld.lld`, `mold`, and `wild` only from absolute `PATH` entries (relative entries and `.` are discarded), injects the matching `RUSTFLAGS` without clobbering user flags, and never executes a linker from the working directory.
- Cgroup limits: `/sys/fs/cgroup/memory.max`, `memory.current`, `cpu.max` and the cgroup v1 `memory`/`cpu` fallbacks are parsed and bound the host totals, so container builds obey container quotas.
- Tests: cgroup parsers, token-throttling state machine under simulated pressure, linker path resolution rejecting `.`, slot admission and stale-slot behaviour, profile-database accumulation and crate-name validation, plus integration tests for a low-resource build under simulated critical pressure, per-crate profile recording, telemetry opt-out and CI defaults, `--no-wolfpilot`, rejection of an untrusted `./mold`, and invalid `build.linker` values.
- Stage 1 Cargo integration: `wolfrs build`, `wolfrs check`, `wolfrs run`, `wolfrs test`, `wolfrs bench`, `wolfrs doc`, `wolfrs fix`, `wolfrs clean`, and `wolfrs package` now hydrate verified store packages into `target/wolfrs/build/vendor`, write a source-replacement configuration for crates.io and every locked registry source, evaluate the trust policy before `cargo` runs, and delegate to `cargo --offline` with `CARGO_NET_OFFLINE=true`. `--offline`/`--frozen` builds hydrate directly from `Cargo.lock` plus the store and do not consult the registry index.
- `wolfrs-security`: compile-time fact extraction from manifests, `.crate` archives and extracted package directories; `TrustPolicyEngine` with a crate allowlist (`security.trusted-crates`); `Default` warns, `Strict` blocks, explicit allowlist entries are permitted.
- `wolfrs-build`: deterministic source-replacement rendering (custom registry sources are defined and replaced), store-to-vendor materialization with per-file SHA-256 `.cargo-checksum.json` files and the locked `.crate` checksum, Cargo argument construction, and command-specific exit mapping (compilation-shaped failures `6`, test/run/bench failures `1`).
- Tests: dependency-free build/check/run/test/clean/package, registry dependency vendored and built offline, zero-registry offline rebuild after `clean`, strict-policy block before Cargo executes, allowlisted build script, and exit-code propagation.
- Trust-policy preflight: registry crate archives are inspected (root `Cargo.toml`, root `build.rs`, `crate-type = ["proc-macro"]`) before a crate is added or installed. `Strict` blocks unapproved crates (manifest/store left untouched); `Default` warns; `Trusted`/`Custom` allow. New `wolfrs-cli` policy module with manifest/archive fact extraction, plus unit tests for the fact extraction and policy decisions.
- Mock sparse-registry integration tests for `add` (manifest + lockfile, range resolution to the highest matching version, default warning / strict block for `build.rs` and proc-macro crates) and `install` (store hydration, materialized `target/wolfrs/deps`, default warning / strict block), and `update` (re-resolution of existing manifest dependencies), and a `cargo check --locked` acceptance test proving the `wolfrs`-generated `Cargo.lock` is accepted without a diff (offline, zero network).
- Deterministic `Cargo.lock` v3/v4 read/write (Cargo-compatible rendering, semver package/dependency ordering, crates.io source normalization, v3 `[metadata]` preservation), lockfile checksum cross-checks against the registry index, and `Lockfile::load`/`save`/`load_optional`.
- `wolfrs add`, `wolfrs remove`, `wolfrs update` (incl. `--precise`, `--dry-run`), and `wolfrs install --project` (store hydration via download + extract; binary install mode and `uninstall` remain `NotImplemented`). Add/remove are transaction-safe: the manifest is restored if resolution or lockfile commit fails.
- Store materialization backends (clonefile via `cp -c` on macOS, hardlink with copy fallback across devices and on NTFS link-limit/privilege errors, portable copy), `Store::materialize`/`materialize_with`, `MaterializeBackend`/`MaterializeReport`, preferred-backend detection.
- Project license is FPSCL-1.0 (Fluxenite Public Source Commercial License): `LICENSE` holds the FPSCL-1.0 text (`LicenseRef-FPSCL-1.0` in `Cargo.toml`/`deny.toml`, README badge and context updated; TD-010 marked superseded).
- Download cooperative cancellation: a shared `tokio_util::sync::CancellationToken` (`with_cancellation_token`, `cancellation_token`, `cancel`) aborts semaphore waits, retries, headers, and body streams through `tokio::select!`, removing `.part` files. Tested against a stalled stream.
- Download custom trust: `with_root_certificate_pem` adds a private-CA root to the platform store (`DownloadError::Tls` / `WOLF-DL-007`); `with_http2_prior_knowledge` enables h2c, exercised by a local HTTP/2 transfer test.
- Redirect hops are transport-validated in the client's redirect policy, so a cleartext redirect is never requested; a stopped hop surfaces as `Downgrade`. A chunked stream without `Content-Length` that crosses the size cap now has an explicit fault-injection test.
- Fuzz targets `archive_path` (archive entry policy) and `retry_after` (Retry-After parsing plus URL transport policy) alongside the extraction target.
- `wolfrs-store`: immutable BLAKE3 blob CAS, verified `archives/sha256`, SQLite WAL metadata index (`packages`, `package_files`, refcounted `blobs`, `leases`), `cap-std`-confined `.crate` extraction, per-package `std::fs::File::lock`, refcount GC, BLAKE3 scrubbing with quarantine, archive checksum enforcement, and entry-count/file-size/total-size/decompression-ratio bounds.
- Store security tests: `..` traversal, absolute and drive-prefixed paths, backslash separators, Windows reserved device names, symlinks, hardlinks, oversized entries, ratio bombs, corrupt-blob quarantine, orphan-only GC, and a 10-process concurrent extraction stress test. `fuzz/fuzz_targets/extract.rs` scaffolds the `cargo-fuzz` extraction target.
- `crates/wolfrs-cli/tests/differential.rs` verifies `wolfrs tree`/`wolfrs metadata` package closure, normal/build edges and resolve root against real `cargo metadata` and `cargo tree` on a local-path workspace with a dev-only edge excluded.
- The download benchmark is a real harness: `cargo bench -p wolfrs-download --bench download_bench` (100 artifacts, one GET each), run on every CI target.
- `wolfrs tree` / `wolfrs metadata` resolve against the sparse index (bounded, concurrent `FEAT-RES-002` prefetch) with an explicit stderr note when falling back to workspace-only resolution.
- `--offline` / `--frozen` resolve from the warm index cache without opening a socket.
- Download: per-read and response-header idle timeouts, `sync_all` before commit, RAII `.part` and in-flight cleanup on cancellation, committed-artifact reuse, 100-artifact benchmark harness (`cargo bench`).
- Download tests: exactly-one-GET for 50 concurrent callers, follower fan-out, 429/`Retry-After`, 503, truncated stream, single-byte corruption, oversized body, stalled stream, cancellation cleanup.
- HTTP/2 with the platform root store enabled for the shared `reqwest` client.

## [0.1.0-alpha] - 2026-12-04

### Added
- Architecture/feature/roadmap specs under `analysis/`.
- `wolfrs-core`, `wolfrs-diagnostics`, `wolfrs-cli`, `clap`, error/exit contract, CI.
- `wolfrs-config`, `wolfrs-manifest`, hierarchical config, `toml_edit`, workspace inheritance, `init`/`new`/`config`, `Cargo.lock` v3/v4.
- `wolfrs-registry`, sparse HTTP, `ETag`, offline, `info`/`search`.
- `wolfrs-resolver`, `pubgrub` isolated, `SemverRange`, `pubgrub::resolve`, `proptest`, `petgraph`, `wolfrs tree`, `wolfrs metadata`.
- `wolfrs-download`, single-flight, dual SHA-256 + BLAKE3, `.part`, backoff, `Retry-After`, oversized/downgrade rejection.

### Security
- Credential redaction; `deny.toml`; HTTPS-only; no `.unwrap()` in production.
- Extraction rejects traversal, absolute paths, Windows device names, links, devices, and decompression bombs before writing bytes; archive SHA-256 is verified before any extraction.
