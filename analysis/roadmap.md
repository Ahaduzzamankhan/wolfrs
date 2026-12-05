# WOLFRS Engineering Development Roadmap

> **Document Status:** Actionable Phased Roadmap  
> **Project:** WOLFRS (`wolfrs`)  
> **Aligned Specifications:** [research.md](file:///c:/Users/Fluxenite/Documents/wolfrs/analysis/research.md), [feature.md](file:///c:/Users/Fluxenite/Documents/wolfrs/analysis/feature.md), [agents.md](file:///c:/Users/Fluxenite/Documents/wolfrs/analysis/agents.md)  
> **Effort Sizing Legend:** `S` (Small, isolated crate/module), `M` (Medium, multi-module), `L` (Large, cross-crate + protocol/OS work), `XL` (Very Large, deep compiler/OS integration). *No arbitrary calendar dates are used.*

---

## 1. Release Milestones & Sequencing Overview

```mermaid
flowchart LR
    P0["Phase 0: Spec & Baseline"] --> P1["Phase 1: Workspace & CLI"]
    P1 --> P2["Phase 2: Manifest & Config"]
    P2 --> P3["Phase 3: Registry"]
    P2 --> P7["Phase 7: Lockfile & Installer"]
    P3 --> P4["Phase 4: Resolver"]
    P3 --> P5["Phase 5: Downloader"]
    P5 --> P6["Phase 6: CAS Store"]
    P4 --> P7
    P6 --> P7
    P7 --> P8["Phase 8: Cargo Build Integration (MVP)"]
    P8 --> P9["Phase 9: WolfPilot Scheduler"]
    P9 --> P10["Phase 10: Build Cache"]
    P8 --> P11["Phase 11: Security Engine"]
    P8 --> P12["Phase 12: Dev Tooling (Beta)"]
    P10 --> P13["Phase 13: Cross-Platform Parity"]
    P11 --> P13
    P12 --> P13
    P13 --> P14["Phase 14: Production v1.0"]
```

| Milestone | Included Phases | Target Outcome | Release Channel |
| :--- | :--- | :--- | :--- |
| **M0 — Specification** | Phase 0 | Verified architecture, crate boundaries, and research baseline | Internal |
| **M1 — MVP (`v0.1.0-alpha`)** | Phases 1–8 | End-to-end `init`/`new`/`add`/`remove`/`install`/`update`/`build`/`check`/`test` with sparse `crates.io`, single-flight download, BLAKE3 CAS, `Cargo.lock` v3/v4, Stage 1 Cargo delegation | Alpha |
| **M2 — Feature Beta (`v0.5.0-beta`)** | Phases 9–12 | `WolfPilot` adaptive scheduler, `build-dir`/cache foundation, Trust Policies + RustSec `audit` + Stage 2 OS sandboxing, `fmt`/`clippy`/`doc`/`doctor`/`analyze` | Beta |
| **M3 — Production (`v1.0.0`)** | Phases 13–14 | Full 5-target platform parity, Stage 3 native `rustc` backend validation, `self update`, signed releases, reproducible benchmarks | Stable v1.0 |
| **M4 — Future Research (`v1.x+`)** | Post-v1.0 | `FEAT-CACHE-002` (Remote signed artifact cache), `FEAT-SEC-004` (Sigstore provenance), `FEAT-DIST-001` (Distributed build workers) | Future |

---

## 2. Priority Matrix

| Priority | Scope | Gate Requirement |
| :--- | :--- | :--- |
| **P0 (Essential)** | Core CLI, `Cargo.toml`/`Cargo.lock` v3/v4, sparse registry, PubGrub v2/v3 resolver, single-flight HTTP/2 downloader, BLAKE3 CAS store, hardlink/CoW installer, Stage 1 Cargo build, `--offline`, basic trust gate | Must pass 100% compatibility + integrity tests before MVP |
| **P1 (Important)** | `WolfPilot` adaptive scheduler, `wolfrs audit`, Git (`gix`)/alt registries, linker auto-select, `fmt`/`clippy`/`doc`/`nextest`/`doctor`, CI mode, local telemetry, store GC | Must pass memory-pressure benchmarks & Beta audit gates |
| **P2 (Advanced)** | Stage 3 native `rustc` pipelined DAG, `wolfrs-cache` deterministic artifact cache, OS build sandboxing (`Landlock`/`Seatbelt`/`AppContainer`), `publish`, `analyze`, `self update`, range resume | Must pass 50-crate parity & red-team sandbox tests before v1.0 |
| **P3 (Future)** | Remote signed artifact cache, Sigstore/OIDC provenance verification, distributed execution workers | Post-v1.0 RFC & prototype validation |

---

## 3. Quality, Performance & Security Release Gates

### 3.1 Testing & CI Gates (All Phases)
1. **Formatting & Linting:** `cargo fmt --all --check` and `cargo clippy --workspace --all-targets -- -D warnings`.
2. **Test Execution:** `cargo nextest run --workspace` + `cargo test --workspace --doc`.
3. **Miri Gate:** `cargo +nightly miri test` on any `unsafe` primitives or lock/extraction helpers.
4. **Supply Chain Gate:** `cargo deny check` + `cargo audit` on `wolfrs` own `Cargo.lock` (tracking `pubgrub` `MPL-2.0` boundary explicitly).
5. **5-Platform CI Matrix:** GitHub Actions runners covering `x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu`, `x86_64-pc-windows-msvc`, `aarch64-apple-darwin`, `x86_64-apple-darwin`.

### 3.2 Benchmark Suite Specification (`benches/`)
To enforce **honest benchmarking**, every performance claim requires reproducible Criterion + end-to-end harness runs measuring:
- **Scenarios:** (1) Cold dependency install, (2) Warm dependency install, (3) Offline install, (4) Cold compilation, (5) Incremental compilation (1-line workspace edit), (6) Large workspace compilation (e.g., 50+ crates), (7) Low-memory compilation (4 GB RAM cgroup cap), (8) Concurrent downloads (100 crates), (9) Cache hit rates, (10) Disk usage (`du` / NTFS allocated bytes).
- **Mandatory Metrics:** Wall-clock time (median + p95 across N runs), Peak RSS (`maxrss` / Job Object peak working set), CPU utilization %, Network bytes transferred, Disk read/write bytes/IOPS, Cache hit ratio %, Peak concurrent `rustc` process count.
- **Baselines:** Compare directly against `cargo` (and `cargo` + `sccache` for cached builds) on pinned open-source fixtures (`ripgrep`, `tokio`, `axum`, synthetic 100-crate workspace).

### 3.3 Security Gates
- **Extraction Fuzz Gate:** `cargo-fuzz` corpus over `wolfrs-store` tar unpacker (`>= 10M` executions without panic or path/symlink escape).
- **Red-Team Sandbox Gate (v1.0):** Automated test crates attempting outbound TCP, reading `$HOME/.ssh`, and writing outside `OUT_DIR` must fail under `Strict`/`Trusted` policies on Linux, macOS, and Windows.
- **Zero Secret Leakage:** Structured log/JSON fuzz tests asserting credential tokens never appear in stdout/stderr/telemetry.

---

## 4. Detailed Phase Breakdown (Phases 0–14)

### Phase 0: Research and Specification
- **Effort:** `M` *(Complete in this assignment)*
- **Objective:** Establish verified technical research, unified 12-crate architecture, CLI/feature specifications, and engineering contracts before writing production code.
- **Features:** Research & Architecture Baseline.
- **Technical Design:** Four authoritative markdown specifications in `analysis/`.
- **Required Crates:** None (documentation only).
- **Dependencies:** None.
- **Implementation Tasks:** Inspect repo; research Cargo, Bun, `crates.io`, crates, linkers, sandboxing; author `research.md`, `feature.md`, `roadmap.md`, `agents.md`; cross-review.
- **Unit / Integration / Security Tests:** Cross-document consistency review; Mermaid syntax validation; fact-check audit.
- **Acceptance Criteria:** All Section 12 acceptance criteria satisfied.
- **Risks:** Ecosystem shifts (e.g., new Cargo features); mitigated by recording access date (`2026-12-04`) and MSRV baseline.
- **Completion Definition:** All 4 documents approved by lead maintainer.

---

### Phase 1: Workspace Foundation and CLI
- **Effort:** `S`
- **Objective:** Bootstrap the Cargo workspace, 12-crate skeleton (or incremental crate additions starting with core/cli/diagnostics), CI matrix, and core error/CLI framework.
- **Features:** `FEAT-CLI-001`.
- **Technical Design:** Initialize `Cargo.toml` workspace with MSRV `1.89`, `FPSCL-1.0` (LicenseRef-FPSCL-1.0) metadata, `rust-toolchain.toml`, `wolfrs-core` (`WolfError`, `PackageId`, `SourceId`, `TargetTriple`, exit codes), `wolfrs-diagnostics` (human/JSON sink), and `wolfrs-cli` (`clap` parser + `help` + `version`).
- **Required Crates:** `wolfrs-cli`, `wolfrs-core`, `wolfrs-diagnostics` (`clap`, `thiserror`, `serde`, `serde_json`, `tracing`).
- **Dependencies:** Phase 0.
- **Implementation Tasks:**
  1. Create workspace `Cargo.toml`, `rust-toolchain.toml`, `deny.toml` (using existing root `LICENSE`).
  2. Define `WolfError` taxonomy & deterministic exit code mapping (`0..6`).
  3. Implement `wolfrs-cli` command tree stubs (returning structured `NotImplementedYet` error—never fake success!).
  4. Configure GitHub Actions 5-platform CI (`fmt`, `clippy`, `nextest`, `deny`).
- **Unit Tests:** Error code mapping; CLI argument parsing & flag conflicts; `--help` / `--version`.
- **Integration Tests:** Binary invocation via `assert_cmd` / `trycmd` verifying exit codes and `--message-format=json`.
- **Security Tests:** Ensure env/arg redaction utilities scrub sensitive keys (`CARGO_REGISTRY_TOKEN`, `WOLFRS_TOKEN`).
- **Acceptance Criteria:** `cargo nextest run --workspace` and CI pass across Windows, Linux, macOS.
- **Risks:** Premature crate proliferation -> mitigated by creating only active phase crates or clean stubs without speculative traits.
- **Completion Definition:** Clean green CI on all 5 target platforms.

---

### Phase 2: Manifest and Configuration Engine
- **Effort:** `M`
- **Objective:** Implement Cargo-compatible hierarchical configuration, `Cargo.toml` lossless parsing/editing, workspace discovery, and `init`/`new` scaffolding.
- **Features:** `FEAT-PROJ-001`, `FEAT-MAN-001`, `FEAT-WS-001`, `FEAT-CFG-001`.
- **Technical Design:**
  - `wolfrs-config`: Merge CLI overrides -> `WOLFRS_*`/`CARGO_*` env -> `.wolfrs/config.toml` / `.cargo/config.toml` -> user home -> defaults.
  - `wolfrs-manifest`: Typed `Manifest` & `Workspace` discovery (globs, `exclude`, `workspace.dependencies`, `workspace.package`) + `toml_edit` mutator.
- **Required Crates:** `wolfrs-config`, `wolfrs-manifest`, `wolfrs-core`, `wolfrs-diagnostics` (`toml_edit`, `serde`, `semver`, `glob`).
- **Dependencies:** Phase 1.
- **Implementation Tasks:**
  1. Implement config discovery & precedence resolver + `wolfrs config get/list --show-origin`.
  2. Implement `Cargo.toml` parser covering `[package]`, dependencies, `[features]`, `[target]`, `[workspace]`.
  3. Implement `wolfrs init` and `wolfrs new`.
- **Unit Tests:** Config precedence tests; `toml_edit` comment-preservation round-trip tests; feature syntax edge cases.
- **Integration Tests:** Parse top 50 real-world open-source `Cargo.toml` manifests; verify `wolfrs new` projects compile under `cargo check`.
- **Security Tests:** Enforce manifest max-size limit; verify project-local `.wolfrs/config.toml` cannot downgrade CLI `--trust-policy strict`.
- **Acceptance Criteria:** 100% pass rate on workspace/manifest fixture suite.
- **Risks:** Complex Cargo manifest inheritance edge cases (`workspace = true` + overrides) -> test against real monorepo fixtures.
- **Completion Definition:** `wolfrs init`, `wolfrs new`, and `wolfrs config` fully tested and documented.

---

### Phase 3: Registry Integration
- **Effort:** `M`
- **Objective:** Build the replaceable `RegistryBackend` abstraction and Cargo-compatible `crates.io` sparse HTTP index client with ETag caching.
- **Features:** `FEAT-REG-001`, `FEAT-OFF-001` (index cache read path).
- **Technical Design:** `RegistryBackend` async trait (`get_config`, `fetch_crate_index`, `search`, `download_url`); prefix routing (`1/`, `2/`, `3/c/`, `aa/bb/`); SQLite/file index cache storing `ETag` / `Last-Modified` and issuing `If-None-Match` conditional GETs.
- **Required Crates:** `wolfrs-registry`, `wolfrs-config`, `wolfrs-core` (`reqwest` w/ `rustls`, `rusqlite`, `serde_json`).
- **Dependencies:** Phase 2.
- **Implementation Tasks:**
  1. Implement `RegistryBackend` trait & `SparseHttpRegistry`.
  2. Implement index line JSON parser (`cksum`, `deps`, `features`, `features2`, `yanked`, `links`, `rust_version`).
  3. Implement `ETag` conditional cache + `--offline` read-only cache mode.
  4. Implement `wolfrs info` and `wolfrs search` MVP paths.
- **Unit Tests:** Prefix routing for 1/2/3/4+ char & mixed-case crates; index JSON parsing; `config.json` `{sha256-checksum}` / `{lowerprefix}` URL expansion.
- **Integration Tests:** Local mock HTTP server testing `200 OK`, `304 Not Modified`, `404`, and `--offline`.
- **Security Tests:** Enforce HTTPS-only outside explicit opt-in localhost tests; reject malformed/oversized index lines; verify scoped private registry never falls back to `crates.io`.
- **Acceptance Criteria:** Passes Cargo sparse registry protocol test vectors.
- **Risks:** `crates.io` rate limiting during dev tests -> all CI tests must run against local mock HTTP server (`wiremock`/`axum`/`hyper`), with optional manual live smoke test.
- **Completion Definition:** `SparseHttpRegistry` reliably fetches and caches index metadata with `304` hits.

---

### Phase 4: Dependency Resolver
- **Effort:** `XL`
- **Objective:** Implement a deterministic, Cargo v2/v3 MSRV-aware dependency and feature resolver powered by `pubgrub` and `petgraph`.
- **Features:** `FEAT-RES-001`, `FEAT-RES-002` (prefetch), `FEAT-MAN-002`.
- **Technical Design:** Translate SemVer requirements into `pubgrub` version-set ranges; isolate `pubgrub` (`MPL-2.0`) behind `wolfrs-resolver` solver boundary; compute Resolver v2/v3 host-vs-target-vs-dev feature separation; validate `links` uniqueness; build `petgraph` DAG for `wolfrs tree` and `wolfrs metadata`.
- **Required Crates:** `wolfrs-resolver`, `wolfrs-registry`, `wolfrs-manifest`, `wolfrs-diagnostics` (`pubgrub`, `semver`, `petgraph`, `tokio`).
- **Dependencies:** Phase 2, Phase 3.
- **Implementation Tasks:**
  1. Implement `SemVer` <-> `pubgrub::Range` adapter and MSRV (`rust-version`) preference ordering.
  2. Implement Cargo Resolver v2/v3 feature unification pass (`dep:`, `foo?/bar`, host vs target).
  3. Implement bounded concurrent sparse index prefetcher during solve.
  4. Implement human-friendly PubGrub conflict derivation renderer + `wolfrs tree` + `wolfrs metadata --format-version 1`.
- **Unit Tests:** Property-based tests (`proptest`) on SemVer ranges; Resolver v2 feature-isolation tests; MSRV fallback tests; `links` conflict detection.
- **Integration Tests:** Differential comparison of resolved `(name, version, features)` graphs against `cargo metadata` on 25+ real-world crates (`serde`, `tokio`, `reqwest`, `clap`, `axum`).
- **Security Tests:** Deep/cyclic `dev-dependencies` graph boundedness tests (prevent exponential solver blowup/stack overflow).
- **Acceptance Criteria:** Differential graph parity with Cargo v2/v3 on all reference test crates; zero feature leakage between `build-dependencies` and `dependencies`.
- **Risks:** Subtle Cargo edge cases (weak optional features, `public` deps, renamed crates) -> mitigated via differential corpus testing against `cargo`.
- **Completion Definition:** `wolfrs tree` and `wolfrs metadata` match `cargo` outputs on reference suite.

---

### Phase 5: Download Engine
- **Effort:** `M`
- **Objective:** Build the high-throughput HTTP/2 single-flight streaming downloader with authoritative SHA-256 + internal BLAKE3 hashing.
- **Features:** `FEAT-DL-001`.
- **Technical Design:** `DownloadCoordinator` with `Semaphore`-bounded concurrency, `HashMap<DownloadKey, watch::Receiver>` single-flight deduplication, jittered exponential backoff + `Retry-After` handling, streaming dual-hash (`Sha256` + `Blake3`) directly to temp `.part` file.
- **Required Crates:** `wolfrs-download`, `wolfrs-core` (`reqwest` w/ `rustls`, `tokio`, `sha2`, `blake3`).
- **Dependencies:** Phase 3.
- **Implementation Tasks:**
  1. Build HTTP/2 client pool with `rustls-platform-verifier` / native roots.
  2. Implement single-flight request deduplication & cancellation cleanup (unlink `.part` on abort).
  3. Implement streaming dual-hasher verifying authoritative SHA-256 against registry `cksum` before returning staged file.
  4. Implement benchmark harness for 100-crate concurrent mock download.
- **Unit Tests:** Backoff/jitter math; `Retry-After` header parsing; SHA-256 mismatch rejection.
- **Integration Tests:** Fault-injection mock HTTP/2 server (50 concurrent identical requests -> 1 GET; dropped stream; HTTP 429; HTTPS-to-HTTP downgrade redirect rejection).
- **Security Tests:** Corrupt single byte in stream -> must reject and delete `.part`; oversized `Content-Length` / stream bomb protection.
- **Acceptance Criteria:** 100% single-flight deduplication; zero corrupted artifacts committed.
- **Risks:** Corporate proxy / custom CA incompatibilities on Windows/macOS -> test with `rustls-platform-verifier`.
- **Completion Definition:** Fault-injection suite and download benchmark harness pass on all 5 targets.

---

### Phase 6: Content-Addressed Storage
- **Effort:** `L`
- **Objective:** Build `wolfrs-store`: immutable BLAKE3 file-blob CAS, SQLite metadata index, `cap-std` safe tarball extraction, and advisory locking via `std::fs::File::lock`.
- **Features:** `FEAT-STORE-001`.
- **Technical Design:** Safe streaming `flate2` + `tar` extraction confined inside `cap_std::fs::Dir`; reject `..`, absolute paths, symlinks, hardlinks, device nodes, Windows reserved names, and decompression bombs; hash extracted files with BLAKE3 into `blobs/blake3/<prefix>/<digest>` (`0o444`); commit manifest in `store.sqlite` (WAL mode) protected by `std::fs::File::lock`.
- **Required Crates:** `wolfrs-store`, `wolfrs-core` (`cap-std`, `tar`, `flate2`, `blake3`, `sha2`, `rusqlite`).
- **Dependencies:** Phase 5.
- **Implementation Tasks:**
  1. Implement `store.sqlite` schema (packages, blobs, refcounts, leases) with WAL + busy timeout.
  2. Implement `cap-std` tar extractor with strict path/symlink/size guards.
  3. Implement `std::fs::File::lock` per-package extraction locking + atomic temp-dir staging.
  4. Set up `cargo-fuzz` target for `.crate` extraction.
- **Unit Tests:** Path validation (Unix + Windows edge cases); decompression ratio limit tests.
- **Integration Tests:** Multi-process concurrent extraction stress test (10 parallel processes unpacking identical/overlapping crates).
- **Security Tests:** Malicious `.crate` suite (symlink pivot, `../` traversal, Windows `CON`/`NUL`, tar bomb) + `cargo-fuzz` 10M+ exec run.
- **Acceptance Criteria:** Zero escapes/panics in fuzz & security tests; concurrent extractions never corrupt store.
- **Risks:** Windows Defender transient `ERROR_SHARING_VIOLATION` on atomic rename -> implement bounded retry with short backoff.
- **Completion Definition:** Store engine passes multi-process stress and fuzz gates on Windows, Linux, and macOS.

---

### Phase 7: Installer and Lockfile Compatibility
- **Effort:** `L`
- **Objective:** Implement OS-optimal file materialization (`clonefile`, `hardlink`, `copy` fallback), full `Cargo.lock` v3/v4 read/write parity, and `wolfrs add`/`remove`/`update`/`install --project`.
- **Features:** `FEAT-INST-001`, `FEAT-LOCK-001`, `FEAT-DEP-001`.
- **Technical Design:** Platform backend detector (`clonefile` on macOS APFS, `hardlink` on Linux/Windows with NTFS 1024-link fallback, `copy` cross-device); deterministic `Cargo.lock` v3/v4 serializer normalizing `crates.io` source URLs; `wolfrs add`/`remove`/`update` lossless manifest+lockfile transactions.
- **Required Crates:** `wolfrs-manifest`, `wolfrs-resolver`, `wolfrs-download`, `wolfrs-store`, `wolfrs-cli`.
- **Dependencies:** Phase 2, Phase 4, Phase 6.
- **Implementation Tasks:**
  1. Implement `Cargo.lock` v3/v4 parser/writer with byte-for-byte deterministic sorting.
  2. Implement materialization backends (`clonefile`, `hardlink`, `copy`) + NTFS 1024-link fallback.
  3. Wire `wolfrs add`, `wolfrs remove`, `wolfrs update`, and `wolfrs install` (project hydration mode).
- **Unit Tests:** `Cargo.lock` v3/v4 round-trip tests; NTFS hardlink limit error simulation; `toml_edit` transaction rollback tests.
- **Integration Tests:** Mock sparse-registry integration tests for `add`/`update`/`install` (manifest+lockfile, range resolution to the highest matching version, `Default` warning / `Strict` block for `build.rs` and `proc-macro` crates) and a `cargo check --locked` acceptance test (offline, zero network, lockfile unchanged).
- **Security Tests:** Lockfile checksum mismatch vs. registry index must abort with `IntegrityError`; verify `Default` policy warns when `add` introduces `build.rs`/`proc-macro`.
- **Acceptance Criteria:** `Cargo.lock` produced by `wolfrs` is 100% accepted by `cargo --locked` without diff.
- **Risks:** Subtle `Cargo.lock` whitespace/ordering differences -> test directly against Cargo's own serialization output.
- **Completion Definition:** Cold & warm dependency install benchmarks run end-to-end cleanly.

---


- **Status:** lockfile v3/v4 read/write (deterministic sorting, semver version ordering, crates.io source normalization, v3 `[metadata]` preservation, checksum cross-checks), `wolfrs add`/`remove`/`update` (incl. `--precise`, `--dry-run`) and `wolfrs install --project`, clonefile/hardlink/copy materialization backends, and trust-policy preflight for `build.rs`/`proc-macro` crates (`Default` warns, `Strict` blocks, checked in `add`, `update`, and `install` via a mock sparse-registry integration suite and unit tests for manifest/archive fact extraction) are implemented. Still open: NTFS 1024-link fallback, lockfile checksum mismatch abort, `--precise` end-to-end, install cold/warm benchmarks, full single-version-per-crate lock parity, and multi-version lock parity.
### Phase 8: Cargo Build Integration *(MVP Milestone)*
- **Effort:** `M`
- **Objective:** Deliver Stage 1 compilation orchestration (`build`, `check`, `run`, `test`, `bench`, `doc`, `fix`, `clean`) delegating safely to `cargo` using `wolfrs-store`-hydrated offline sources and pre-build trust policy gates.
- **Features:** `FEAT-BUILD-001`, `FEAT-TEST-001` (Cargo parity), `FEAT-SEC-001` (MVP policy gate), `FEAT-OFF-001`.
- **Technical Design:** Materialize verified workspace deps into isolated Cargo source-replacement tree (or hardlinked registry cache), evaluate trust policy (`Default`/`Strict` pre-flight check), invoke `cargo` with `--offline` + configured linker (`rust-lld` / user config), stream diagnostics cleanly.
- **Required Crates:** `wolfrs-build`, `wolfrs-security`, `wolfrs-store`, `wolfrs-cli`, `wolfrs-diagnostics`.
- **Dependencies:** Phase 7.
- **Implementation Tasks:**
  1. Implement `wolfrs-security` MVP policy preflight (`Default`, `Trusted` basic allowlist, `Strict` blocking unapproved `build.rs`/`proc-macro`).
  2. Implement `wolfrs-build` Stage 1 Cargo delegation with offline source-replacement config generation.
  3. Wire `build`, `check`, `run`, `test`, `bench`, `doc`, `fix`, `clean`, `package`.
  4. Run MVP benchmark baseline (`wolfrs` vs `cargo` cold/warm install & cold/incremental compile).
- **Unit Tests:** Source-replacement config generation; trust policy pre-flight matrix; exit code propagation (`run` vs `test` vs `build`).
- **Integration Tests:** Build & test 10+ real-world Rust projects (`ripgrep`, `tokio`, `serde` examples) using `wolfrs build` and `wolfrs test`.
- **Security Tests:** Verify `Strict` policy blocks a test fixture containing an unapproved `build.rs` *before* `cargo` executes any code; verify delegated `cargo` makes zero network connections.
- **Acceptance Criteria:** **MVP Release Gate** — All P0 features functional, tested across Windows/Linux/macOS, and reproducible benchmark baseline recorded.
- **Risks:** Conflicts with user's existing `.cargo/config.toml` `[source]` overrides -> merge carefully and warn explicitly on override precedence.
- **Completion Definition:** `v0.1.0-alpha` MVP tagged with reproducible benchmark report.

---

### Phase 9: WolfPilot Adaptive Scheduler
- **Effort:** `L`
- **Objective:** Implement `WolfPilot` adaptive resource controller (Stage 2 compilation orchestration) preventing OOM thrashing and optimizing critical-path throughput across `fast`, `balanced`, and `low-resource` profiles.
- **Features:** `FEAT-PILOT-001`, `FEAT-BUILD-002`, `FEAT-TEL-001`, `FEAT-CI-001`.
- **Technical Design:** Host GNU `make` jobserver (Unix pipe / Windows named semaphore) + `sysinfo` telemetry loop (RAM, swap, CPU, cgroup v1/v2 limits, child RSS) + SQLite historical crate RSS profiles + `petgraph` critical-path scoring + linker auto-detection (`rust-lld`/`mold`/`wild`).
- **Required Crates:** `wolfrs-build`, `wolfrs-config`, `wolfrs-diagnostics` (`sysinfo`, `jobserver`, `petgraph`, `rusqlite`).
- **Dependencies:** Phase 8.
- **Implementation Tasks:**
  1. Implement host/cgroup memory & CPU monitor (`sysinfo` + `/sys/fs/cgroup/memory.max`).
  2. Implement adaptive token controller (`fast` / `balanced` / `low-resource`) regulating jobserver tokens and `RUSTC_WRAPPER` admission.
  3. Record per-crate peak RSS locally in `~/.wolfrs/telemetry/crate_profiles.sqlite`.
  4. Implement linker auto-detection (`rust-lld`, `mold`, `wild`) + `CI=true` auto-detection.
- **Unit Tests:** Token-throttling state machine under simulated memory pressure; cgroup parser tests; linker path resolution (never executing from `.`).
- **Integration Tests:** Constrained-memory build test (4 GB cgroup / simulated pressure) verifying `low-resource` completes cleanly without OOM; `no-telemetry` network audit confirming zero outbound packets.
- **Security Tests:** Verify untrusted local `./mold` or `./wild` in CWD is never picked up as linker; telemetry scrubs env secrets.
- **Acceptance Criteria:** Reproducible benchmark comparing `WolfPilot` (`fast`/`balanced`/`low-resource`) vs static `cargo -j` on low-RAM and multi-core systems shows measurable peak-RAM control without regressions.
- **Risks:** `jobserver` edge cases with third-party `cc` build scripts -> ensure compliant GNU jobserver protocol (`CARGO_MAKEFLAGS`).
- **Completion Definition:** `WolfPilot` enabled cleanly as default Stage 2 orchestrator in Beta branch.

---

### Phase 10: Build Cache and Optimization
- **Effort:** `XL`
- **Objective:** Implement separated `build-dir` management, `sccache` interop, `wolfrs-cache` deterministic artifact caching, and opt-in Stage 3 direct `rustc` `.rmeta`-pipelined DAG execution.
- **Features:** `FEAT-CACHE-001`, `FEAT-BUILD-003`, `FEAT-STORE-002` (GC & scrub).
- **Technical Design:** Separate `target-dir` from global `build-dir`; disable `-C incremental` on immutable registry dependencies so `.rmeta`/`.rlib` outputs are 100% cacheable in `wolfrs-cache` keyed by BLAKE3 full-input fingerprint (`rustc -Vv`, flags, env, transitive ABI hashes); build native `rustc` unit DAG scheduler behind `--experimental-native-build`.
- **Required Crates:** `wolfrs-cache`, `wolfrs-build`, `wolfrs-store` (`blake3`, `rusqlite`, `petgraph`, `rayon`).
- **Dependencies:** Phase 9.
- **Implementation Tasks:**
  1. Implement `wolfrs cache info/gc/verify/clean` for store + artifact cache.
  2. Implement `wolfrs-cache` input fingerprint calculator & BLAKE3-verified store/restore.
  3. Implement Stage 2 `sccache` interop (avoid double-wrapping).
  4. Implement Stage 3 native `rustc` `.rmeta`-pipelined unit scheduler (`build.rs` runner + `cargo::` directive parser + `dep-info` tracker) behind opt-in flag.
- **Unit Tests:** Fingerprint sensitivity tests (rustc version, feature flag, env var, `RUSTFLAGS` change must miss cache); GC lease retention tests.
- **Integration Tests:** Cross-directory clean rebuild hitting `wolfrs-cache` (`--remap-path-prefix`); 50-crate differential parity suite comparing Stage 1 Cargo vs. Stage 3 native `rustc` backend.
- **Security Tests:** Inject corrupted byte in cached `.rlib` -> `wolfrs-cache` must detect BLAKE3 mismatch, purge entry, and recompile cleanly; test `build.rs` non-hermeticity guard.
- **Acceptance Criteria:** Stage 3 parity suite passes 100% on supported workspace fixtures; cache hit rates and clean rebuild speedups measured via Criterion/E2E benchmarks.
- **Risks:** Undocumented `cargo::` directives or complex cross-compile linker args -> keep Stage 1/2 fallback available until parity suite reaches 100%.
- **Completion Definition:** Native artifact cache + GC stable; Stage 3 backend passes differential parity suite.

---

### Phase 11: Security Engine
- **Effort:** `XL`
- **Objective:** Deliver full `wolfrs audit` (RustSec + SPDX licenses + banned crates), `Custom` capability policies, and cross-platform OS build-time sandboxing for `build.rs` and `proc-macro`s.
- **Features:** `FEAT-SEC-001` (Full), `FEAT-SEC-002`, `FEAT-SEC-003`.
- **Technical Design:**
  - RustSec `advisory-db` sync + lockfile matching + SPDX license evaluator.
  - Platform sandbox backends: Linux `Landlock` + `seccomp-bpf` (`AF_INET`/`AF_INET6` blocked), macOS `Seatbelt` profile, Windows `Job Objects` + `Restricted Token`/`AppContainer`.
  - Scoped `OUT_DIR` RW + readonly store/toolchain + zero network egress by default under `Trusted`/`Strict`.
- **Required Crates:** `wolfrs-security`, `wolfrs-build`, `wolfrs-registry`, `wolfrs-diagnostics` (`rustsec`, `spdx`, OS syscall bindings).
- **Dependencies:** Phase 8 (and Phase 10 for native sandboxed `build.rs`/`proc-macro` invocation).
- **Implementation Tasks:**
  1. Implement `wolfrs audit` with offline DB cache, severity filters, and license checks.
  2. Implement `Custom` (`wolfrs-policy.toml`) parser & capability evaluator.
  3. Implement OS sandbox wrappers for Linux, macOS, and Windows.
  4. Wire `rustc` `proc-macro` isolation and `build.rs` sandbox execution into build pipeline.
- **Unit Tests:** SPDX license expression evaluator; policy precedence & exemption expiry tests.
- **Integration Tests:** Known-CVE `Cargo.lock` fixture tests; sandboxed `cc` C-compilation fixture test (ensuring legitimate `build.rs` works when headers/compilers are readable).
- **Security Tests:** Red-team test suite (exfiltrate `~/.ssh`, open TCP socket, write `/tmp/pwned`, spawn background daemon) across Linux, macOS, and Windows under `Strict` policy.
- **Acceptance Criteria:** 100% red-team exfiltration blocks on all 3 OS families; `wolfrs audit` matches `cargo-audit` on reference CVE fixtures.
- **Risks:** Linux kernels <5.13 lacking Landlock, or Windows AppContainer ACL complexity with MSVC `cl.exe` -> document exact kernel/OS minimums and implement explicit fail-closed vs diagnostic behavior in `wolfrs doctor`.
- **Completion Definition:** Security test suite and `wolfrs audit` pass CI on all platforms.

---

### Phase 12: Developer Tooling *(Beta Milestone)*
- **Effort:** `M`
- **Objective:** Complete the unified developer experience with Git/alternative registries, `fmt`, `clippy`, `doc`, `nextest` runner integration, `install <crate>`/`uninstall`, `doctor`, and `analyze`.
- **Features:** `FEAT-CLI-002`, `FEAT-PROJ-002`, `FEAT-DEP-002`, `FEAT-REG-002`, `FEAT-INST-002`, `FEAT-TEST-001` (`nextest`), `FEAT-LINT-001`, `FEAT-FMT-001`, `FEAT-DOC-001`, `FEAT-DIAG-001` (`doctor` + `analyze`), `FEAT-CROSS-001`, `FEAT-RES-002`.
- **Technical Design:** `gix` Git transport + vendor/local-registry backend; toolchain wrappers for `rustfmt`, `clippy-driver`, `rustdoc`, `cargo-nextest`; comprehensive `doctor` probe suite; `analyze` DAG critical-path + RSS visualizer.
- **Required Crates:** `wolfrs-registry`, `wolfrs-build`, `wolfrs-diagnostics`, `wolfrs-cli` (`gix`).
- **Dependencies:** Phases 8, 9, 11.
- **Implementation Tasks:**
  1. Integrate `gix` for Git dependencies and legacy Git registries + local vendor registry.
  2. Implement `wolfrs fmt`, `wolfrs clippy`, `wolfrs doc`, `wolfrs test --runner nextest`, `wolfrs install <bin>`/`uninstall`.
  3. Implement `wolfrs doctor` (toolchain, linkers, TLS, filesystem CoW/hardlink, Landlock/sandbox check, cache health) and `wolfrs analyze`.
- **Unit Tests:** Git `Cargo.lock` URL encoding; `cfg(...)` cross-target evaluation; `doctor` check serialization.
- **Integration Tests:** Local bare Git dependency repo; cross-target `wolfrs check --target aarch64-unknown-linux-gnu`; `fmt --check` and `clippy -D warnings` fixtures.
- **Security Tests:** `Strict` mode rejects unpinned Git deps (missing `rev`); verify `gix` SSH/HTTP auth does not leak tokens.
- **Acceptance Criteria:** **Beta Release Gate** — All P0 + P1 features complete, unified CLI workflow validated end-to-end.
- **Risks:** `gix` feature flags inflating compile time -> enable minimal required `gix` features only.
- **Completion Definition:** `v0.5.0-beta` tagged and published for community testing.

---

### Phase 13: Cross-Platform Compatibility & Hardening
- **Effort:** `L`
- **Objective:** Validate and harden all 5 primary targets (Windows x86_64, Linux x86_64/ARM64, macOS ARM64/x86_64), plus publishing (`publish`), range resume (`FEAT-DL-002`), and full Stage 3 stabilization.
- **Features:** `FEAT-REG-003`, `FEAT-DL-002`, `FEAT-CLI-003`, Cross-platform parity hardening.
- **Technical Design:** Windows `\\?\` long-path handling, Defender retry resilience, NTFS 1024-link stress hardening, macOS APFS `clonefile` edge cases, Linux ARM64/musl verification, `publish`/`yank` API + credential providers, range resume.
- **Required Crates:** All 12 workspace crates.
- **Dependencies:** Phases 10, 11, 12.
- **Implementation Tasks:**
  1. Implement `wolfrs publish` + credential provider protocol (`cargo:token`, OS keychain) + `FEAT-DL-002` range resume.
  2. Run 5-platform cross-FS matrix tests (NTFS, ReFS, APFS, ext4, Btrfs, tmpfs, cross-mount).
  3. Execute long-path (>260 char) and Windows file-locking stress tests.
  4. Audit all `unsafe` blocks across workspace with `cargo +nightly miri test`.
- **Unit Tests:** Extended-length path normalization; `Range`/`If-Match` resume state machine; publish tarball manifest verification.
- **Integration Tests:** Mock `crates.io` publish API E2E test; 5-platform full compatibility suite.
- **Security Tests:** Credential token zeroization/redaction; range-resume full-stream re-hashing against partial disk tampering.
- **Acceptance Criteria:** Zero platform-specific test skips across all 5 primary targets; Miri clean.
- **Risks:** Platform CI runner differences (macOS SIP, Windows Defender delays) -> tune timeouts and deterministic temp fixtures.
- **Completion Definition:** 100% green 5-platform release candidate CI.

---

### Phase 14: Production Release (`v1.0.0`)
- **Effort:** `M`
- **Objective:** Finalize `wolfrs self update`, signed reproducible release artifacts, full benchmark report, migration guide from `cargo`, and `v1.0.0` stable release.
- **Features:** `FEAT-SELF-001`, `FEAT-CLI-003`, Production Documentation & Release Pipeline.
- **Technical Design:** Cryptographically signed release binaries (`cosign`/Minisign/SHA-256 checksums), `wolfrs self update` atomic binary swap (including Windows running-exe swap), reproducible builds (`SOURCE_DATE_EPOCH` / `--remap-path-prefix`), public benchmark & Cargo migration guide.
- **Required Crates:** `wolfrs-cli`, `wolfrs-download`, `wolfrs-security` + release automation.
- **Dependencies:** Phase 13.
- **Implementation Tasks:**
  1. Implement and test `wolfrs self update` + `install-alias` (`wolf`).
  2. Build reproducible release workflow generating signed artifacts for all 5 targets.
  3. Execute full `benches/` suite on reference hardware and publish raw reproducible data alongside methodology.
  4. Publish `v1.0.0` documentation, changelog, and Cargo migration guide.
- **Unit / Integration / Security Tests:** Signature tamper rejection in `self update`; downgrade protection test; binary reproducibility verification across clean rebuilds.
- **Acceptance Criteria:**
  - All P0, P1, P2 features verified.
  - All 5 platforms pass full unit, integration, compatibility, fuzz, and security gates.
  - Published benchmark report contains measured, reproducible numbers with zero fabricated claims.
- **Risks:** Post-release ecosystem regressions -> maintain `Stage 1` Cargo compatibility escape hatch flag (`--backend cargo`) during early `v1.x` rollout.
- **Completion Definition:** `v1.0.0` signed binaries, checksums, documentation, and benchmark report published.

---

## 5. Technical Risk Register

| ID | Risk | Likelihood | Impact | Mitigation |
| :--- | :--- | :--- | :--- | :--- |
| **R1** | Stage 3 native `rustc` backend diverges on obscure `build.rs` or target spec edge cases | High | High | Staged rollout (Cargo delegation in MVP -> `WolfPilot` wrapper in Beta -> opt-in native backend until 100% parity); retain `--backend cargo` fallback |
| **R2** | `pubgrub` (`MPL-2.0`) license incompatibility concern for `FPSCL-1.0` downstream consumers | Medium | High | Isolate `pubgrub` strictly inside `wolfrs-resolver` behind an internal trait; conduct formal OSS license audit before Beta/v1.0 binary distribution |
| **R3** | OS sandboxing breaks legitimate `build.rs` scripts (`cc`, `pkg-config`, system SDKs) | High | Medium | Provide clear `Default` (warn/opt-in sandbox) vs `Trusted`/`Strict`/`Custom` capability grants (`allow_exec`, `allow_read`) + `wolfrs doctor` diagnostics |
| **R4** | `WolfPilot` dynamic jobserver interacts poorly with non-jobserver-aware `build.rs` CMake/Ninja subprocesses | Medium | Medium | Monitor total process-tree RSS in `sysinfo` and throttle *new* `rustc` launches early when heavy C/C++ builds spike RAM |
| **R5** | Windows NTFS 1024-hardlink limit or Defender `ERROR_SHARING_VIOLATION` causes flaky installs | Medium | Medium | Automatic copy/ReFS fallback on `ERROR_TOO_MANY_LINKS` + bounded atomic rename retries |
