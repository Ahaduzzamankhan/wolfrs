# WOLFRS Technical Research Report

> **Document Status:** Authoritative Research Baseline  
> **Project:** WOLFRS (`wolfrs`) — Next-Generation Rust Package Manager & Development Toolchain  
> **Research Access Date:** 2026-12-04  
> **Epistemic Tag Legend:**
> - `[VERIFIED FACT]` — Observed directly in official documentation, specifications, source repositories, or crates.io metadata during research on 2026-12-04.
> - `[ENGINEERING RECOMMENDATION]` — Architectural or design decision derived from verified facts and systems engineering trade-off analysis.
> - `[HYPOTHESIS]` — Plausible engineering expectation requiring empirical measurement via benchmarks or prototypes before claiming superiority.
> - `[OPEN QUESTION]` — Unresolved trade-off or ecosystem dependency requiring a dedicated spike or RFC.

---

## 1. Executive Summary

WOLFRS is an initiative to build a high-performance, security-first, resource-aware Rust package manager, dependency orchestrator, and unified developer toolchain (`wolfrs`) licensed under `FPSCL-1.0` *(supersedes the earlier `MIT OR Apache-2.0` preference per `TD-010`)*. Inspired by Bun's integrated developer experience and fast local I/O mechanics—while remaining strictly grounded in Rust's compilation model and Cargo ecosystem compatibility—WOLFRS targets Windows x86_64, Linux x86_64/ARM64, and macOS ARM64/x86_64.

Key research findings shape the architecture:

1. **Where Cargo already excels vs. where gaps remain:** `[VERIFIED FACT]` Modern Cargo has closed several historical bottlenecks by adopting the HTTP sparse index (`index.crates.io`) with `ETag`/`If-None-Match` conditional caching, `gitoxide` (`gix`) components for Git transport, pipelined `.rmeta` compilation, MSRV-aware `resolver = "3"`, `Cargo.lock` v4, and `rust-lld` as the default linker on `x86_64-unknown-linux-gnu` (since Rust 1.90). However, `[VERIFIED FACT]` Cargo still extracts `.crate` archives directly into `$CARGO_HOME/registry/src` per toolchain/home without a cross-project content-addressed file-level deduplication store, lacks an adaptive memory-pressure-aware compiler job scheduler (relying on static `-j` jobserver tokens), has no built-in sandboxing for arbitrary compile-time execution in `build.rs` and `proc-macro` crates, and relies on external subcommands (`cargo-audit`, `cargo-deny`, `cargo-nextest`, `sccache`) for security auditing, isolated test execution, and compiler artifact caching.
2. **Bun's transferable ideas vs. Rust's constraints:** `[VERIFIED FACT]` Bun achieves dramatic install speedups via a single-binary native runtime, a global cache (`~/.bun/install/cache`), OS-specific zero-copy/hardlink installation backends (`clonefile` on macOS, `hardlink` on Linux/Windows, `copyfile` fallback), and default-blocked lifecycle scripts (`trustedDependencies`). `[ENGINEERING RECOMMENDATION]` WOLFRS can adapt the global content-addressed store, bounded single-flight HTTP/2 downloads, and explicit trust policies. However, unlike JavaScript where blocking `postinstall` stops most install-time attacks, Rust executes arbitrary code *during compilation* via `build.rs` and `proc-macro` dynamic libraries. Therefore, WOLFRS must enforce trust policies at **build-time** (via OS sandboxing and capability declarations), not merely at download/extract time.
3. **Compilation orchestration strategy:** `[ENGINEERING RECOMMENDATION]` WOLFRS must **not** replace `rustc`, nor should it prematurely reimplement Cargo's complex `rustc` invocation graph in Phase 1. A three-stage evolution is warranted: **Stage 1** delegates compilation to Cargo while owning resolution, downloading, verified storage, and security policy; **Stage 2** introduces `WolfPilot`, an adaptive resource controller modulating jobserver concurrency tokens and `CARGO_BUILD_JOBS` / `build-dir` dynamically from live memory/CPU telemetry; **Stage 3** introduces an independent `rustc` DAG orchestrator with native content-addressed artifact caching (`wolfrs-cache`) designed to address `sccache`'s limitations (such as `CARGO_INCREMENTAL=1` conflicts and `proc-macro` chokepoints).
4. **Critical licensing & MSRV findings:** `[VERIFIED FACT]` The `pubgrub` crate is licensed under `MPL-2.0` (weak file-level copyleft), whereas `wolfrs` uses `FPSCL-1.0` (`TD-010`, superseded by `LICENSE` = FPSCL-1.0). `[ENGINEERING RECOMMENDATION]` Isolate `pubgrub` cleanly inside `wolfrs-resolver` and preserve MPL-2.0 headers if any `pubgrub` source is adapted, or evaluate `pubgrub` as an unmodified library dependency (compatibility verified by legal review before release). Additionally, `[VERIFIED FACT]` `std::fs::File::lock` / `lock_shared` / `try_lock` stabilized in Rust 1.89, rendering the unmaintained `fs2` crate unnecessary when targeting MSRV >= 1.89.

---

## 2. Rust Package Management Ecosystem Analysis

### 2.1 Current Ecosystem Topology

`[VERIFIED FACT]` The Rust toolchain splits responsibilities across several tools:
- `rustup`: Toolchain multiplexer (`rustc`, `cargo`, `rustfmt`, `clippy`, `rustdoc`, `rust-lld`).
- `cargo`: Package manager, resolver, manifest/lockfile manager, build orchestrator, test/bench runner, and publisher.
- `crates.io`: Default public package registry (`index.crates.io` sparse index, `static.crates.io` CDN for `.crate` tarballs, `crates.io` web/publish API).
- Fragmented third-party workflow tools: `cargo-audit` / `cargo-deny` (RustSec advisories and license/source policies), `cargo-nextest` (process-per-test runner), `sccache` (compiler wrapper cache), `cargo-vet` (human audit attestations), `cargo-cache` (cache inspection/GC), and `cargo-binstall` (binary distribution).

### 2.2 Structural Pain Points & Opportunities

| Dimension | Current Ecosystem State | Opportunity for WOLFRS |
| :--- | :--- | :--- |
| **Package Storage** | `[VERIFIED FACT]` Cargo caches `.crate` tarballs in `$CARGO_HOME/registry/cache` and unpacks source trees into `$CARGO_HOME/registry/src`. | `[ENGINEERING RECOMMENDATION]` Content-addressed immutable store with BLAKE3 integrity indexing, atomic staging, and hardlink/CoW projection for vendor/local trees. |
| **Resource Control** | `[VERIFIED FACT]` Static `-j N` / GNU jobserver token pool; heavy LTO/codegen or C++ `build.rs` crates can cause OOM thrashing on constrained laptops/CI containers. | `[HYPOTHESIS]` Adaptive concurrency (`WolfPilot`) throttling compiler jobs based on live available RAM, swap pressure, CPU load, and DAG critical-path priority. |
| **Security Model** | `[VERIFIED FACT]` SHA-256 checks verify tarball integrity against index metadata, but `build.rs` and `proc-macro`s run unsandboxed with full user privileges by default. | `[ENGINEERING RECOMMENDATION]` Built-in trust policies (`Default`, `Trusted`, `Strict`, `Custom`), integrated RustSec/license gates, and OS-level build sandboxing. |
| **Toolchain UX** | `[VERIFIED FACT]` Requires installing and coordinating multiple separate `cargo-*` plugins with inconsistent flags, configs, and output schemas. | `[ENGINEERING RECOMMENDATION]` Single cohesive `wolfrs` binary with unified diagnostics, JSON event output, built-in `audit`, `doctor`, `analyze`, `fmt`, `clippy`, and `cache` commands. |
| **Artifact Caching** | `[VERIFIED FACT]` `sccache` skips `bin`/`dylib`/`cdylib`/`proc-macro` crates, skips `build.rs`, and conflicts with `CARGO_INCREMENTAL=1`. | `[ENGINEERING RECOMMENDATION]` Native build-unit fingerprinting separating `target-dir` vs `build-dir`, supporting safe local/remote caching of `rlib`/`rmeta` units alongside `sccache` interop. |

---

## 3. Cargo Architecture Research

`[VERIFIED FACT]` Based on The Cargo Book (`doc.rust-lang.org/cargo/`) and `rust-lang/cargo`:

### 3.1 Core Subsystems in Cargo
1. **Manifest & Workspace Engine:** Parses `Cargo.toml` (`[package]`, `[workspace]`, `[dependencies]`, `[dev-dependencies]`, `[build-dependencies]`, `[target.<cfg>.dependencies]`, `[features]`, `[profile.*]`, `[patch]`, `[replace]`). Uses `toml_edit` for format-preserving edits (`cargo add`, `cargo remove`).
2. **Configuration Precedence:** `[VERIFIED FACT]` Hierarchical `.cargo/config.toml` discovery walking upward from the current working directory to the filesystem root, then `$CARGO_HOME/config.toml`, overridden by `CARGO_*` environment variables (where `foo.bar` maps to `CARGO_FOO_BAR`) and `--config KEY=VALUE` CLI flags.
3. **Dependency & Feature Resolution:**
   - `resolver = "1"` (legacy): Unified features across normal, dev, and build dependencies.
   - `resolver = "2"` (default in Edition 2021): Decouples host (`build-dependencies` / `proc-macro`) features from target features, and dev-dependency features when not testing.
   - `resolver = "3"` (stabilized with Edition 2024 / Rust 1.84–1.85): `[VERIFIED FACT]` Makes resolution MSRV-aware by changing `resolver.incompatible-rust-versions` default from `allow` to `fallback`, preferring crate versions compatible with the package's `rust-version`.
   - `pubgrub` integration: `[VERIFIED FACT]` Cargo has actively integrated `pubgrub`-based solving mechanics to improve solver performance and conflict diagnostics.
4. **Lockfile (`Cargo.lock`):** `[VERIFIED FACT]` Version 3 introduced URL query encoding for Git branch/tag/rev (`git+https://...?branch=main#<sha>`) and normalized `version = 3`. Version 4 (stabilized in Rust 1.78, standard in 1.83+) updated lockfile schema handling; older toolchains (< 1.78) reject `version = 4`.
5. **Unit Graph & Compilation Orchestration:** Cargo lowers resolved packages + active features + profiles + targets into a DAG of `Unit`s (`lib`, `bin`, `test`, `bench`, `build-script`, `proc-macro`). It uses pipelined compilation: `rustc` emits `.rmeta` early so downstream crates begin compiling before upstream codegen finishes.
6. **Build Fingerprinting & Cache Layout:** Cargo computes hashes over source timestamps/contents, `RUSTFLAGS`, environment variables tracked via `cargo::rerun-if-env-changed`, file paths via `cargo::rerun-if-changed`, and dependency unit hashes, storing them under `.fingerprint/` inside `target/` (or `build.build-dir` in newer Cargo separation of `target-dir` vs `build-dir`).
7. **Git & Registry Transport:** `[VERIFIED FACT]` Cargo uses `gitoxide` (`gix`) components alongside `libgit2`/`curl` to fetch Git dependencies and supports `sparse+https://` HTTP registries as default for `crates.io`.

### 3.2 Reuse vs. Improve vs. Replace Matrix

| Cargo Capability | WOLFRS Strategy | Rationale |
| :--- | :--- | :--- |
| `Cargo.toml` & `Cargo.lock` v3/v4 schemas | **Reuse 100%** | Mandatory for drop-in ecosystem adoption. |
| `.cargo/config.toml` precedence & `CARGO_*` env vars | **Reuse + Extend** | Respect existing Cargo configs; layer `.wolfrs/config.toml` cleanly. |
| Sparse registry protocol & `config.json` | **Reuse** | Compatible with `index.crates.io` and private registries. |
| Resolver v2/v3 semantics + `pubgrub` | **Implement independently (compatible)** | `wolfrs-resolver` implements exact Cargo v2/v3 feature & MSRV semantics with single-flight index prefetching. |
| Download & `$CARGO_HOME/registry/src` storage | **Replace / Improve** | Replace with `wolfrs-download` (HTTP/2 single-flight) and `wolfrs-store` (CAS + hardlink/CoW + safe extraction). |
| Compilation backend (`rustc` invocation) | **Staged (Delegate -> Wrap -> Native)** | Avoid breaking complex `build.rs`/cross-compile invariants early; innovate via `WolfPilot` and `wolfrs-cache`. |

---

## 4. Bun Architecture Research

`[VERIFIED FACT]` Based on official Bun documentation (`bun.com/docs`, `bun.com/docs/pm/cli/install`):

### 4.1 Mechanics Behind Bun's Speed & UX
1. **Single Native Binary:** Written in Zig/C++, eliminating runtime startup overhead and unifying package install, test runner, bundler, and script execution behind one CLI.
2. **Global Package Cache (`~/.bun/install/cache`):** Stores extracted packages under `${name}@${version}` (configurable via `BUN_INSTALL_CACHE_DIR` / `bunfig.toml`), avoiding repeated network fetches across repositories.
3. **OS-Optimized Filesystem Materialization (`--backend`):**
   - `clonefile` (default on macOS APFS): Copy-on-write directory/file cloning with zero initial duplicate blocks and safe write isolation.
   - `hardlink` (default on Linux and Windows): Links project files directly to the global cache inode/file-record, saving disk space and avoiding byte copies.
   - `copyfile` (universal fallback using `fcopyfile()` on macOS or `copy_file_range()` on Linux) and `symlink` modes.
4. **Lockfile Evolution (`bun.lock`):** `[VERIFIED FACT]` Bun migrated from a binary `bun.lockb` format to a human-readable text-based JSONC lockfile (`bun.lock`) to eliminate Git merge conflicts and inspectability complaints—a critical lesson for WOLFRS: **never adopt an opaque binary lockfile format; preserve `Cargo.lock` text compatibility**.
5. **Security (`trustedDependencies`):** `[VERIFIED FACT]` Bun blocks npm lifecycle scripts (`postinstall`, `prepare`) by default unless the package is on a built-in default allowlist or explicitly listed in `trustedDependencies` in `package.json` (`bun pm trust <pkg>`).

### 4.2 Adapting Bun to Rust (Without Blind Copying)

| Bun Concept | Adaptation to WOLFRS | Why Rust Differs |
| :--- | :--- | :--- |
| Unified CLI UX (`install`, `add`, `test`, `run`) | **Adopt** (`wolfrs add`, `test`, `audit`, `doctor`) | Reduces Rust toolchain fragmentation across 6+ external `cargo-*` tools. |
| Global store + `clonefile`/`hardlink` backends | **Adopt with CAS** | Rust crates do not need a per-project `node_modules` tree by default, *except* for `vendor` or isolated build sandboxes where hardlinks/CoW cut I/O dramatically. |
| Binary lockfile (`bun.lockb`) | **Reject** | Bun itself abandoned binary lockfiles for `bun.lock`. Rust already has `Cargo.lock` v3/v4. |
| Default-blocked `postinstall` scripts | **Adapt to Build-Time Policy** | Rust has no `postinstall` hook, but `build.rs` and `proc-macro` run arbitrary code during `cargo build`/`check`. Trust policies must gate build-time execution, not just extraction. |

---

## 5. `crates.io` and Registry Protocol Research

`[VERIFIED FACT]` Based on The Cargo Book (*Registries* & *Registry Index* specifications):

1. **Sparse Registry Protocol (`sparse+https://index.crates.io/`):**
   - Root `config.json` defines:
     - `"dl"`: Download URL template supporting `{crate}`, `{version}`, `{prefix}`, `{lowerprefix}`, `{sha256-checksum}` (defaulting to `/{crate}/{version}/download` suffix if no markers are present).
     - `"api"`: Base URL for publish, yank, search, and owner APIs (`https://crates.io`).
     - `"auth-required"`: Optional boolean requiring bearer/credential auth for index & downloads.
   - **Prefix Routing Rules:**
     - 1-char crate: `1/<name>`
     - 2-char crate: `2/<name>`
     - 3-char crate: `3/<first-char>/<name>`
     - 4+ char crate: `<first-two>/<second-two>/<name>` (e.g., `cargo` -> `ca/rg/cargo`).
     - `{lowerprefix}` normalizes prefix characters to lowercase; `{prefix}` preserves case.
   - **Index Line Format:** Newline-delimited JSON objects, one per published version, containing `name`, `vers`, `deps`, `cksum` (authoritative SHA-256 hex digest of `.crate`), `features`, `features2`, `yanked`, `links`, `rust_version` (MSRV), and `v` (schema version, e.g., `2`).
   - **HTTP Caching:** Cargo stores `ETag` and `Last-Modified` headers from index responses (prioritizing `ETag`), sending `If-None-Match` / `If-Modified-Since` on refresh to obtain `304 Not Modified`.
2. **`.crate` Archive Format:** Gzip-compressed TAR archive (`application/x-tar` + gzip) containing `<name>-<version>/Cargo.toml`, `src/`, and packaged files.
3. **Authentication & Publishing:**
   - `[VERIFIED FACT]` Credential providers (`registry.global-credential-providers`, OS keychains, `cargo:token`, or asymmetric tokens).
   - `[VERIFIED FACT]` **Trusted Publishing (RFC 3691)** on `crates.io` uses OpenID Connect (OIDC) from CI providers (GitHub Actions, GitLab CI) to mint short-lived publishing tokens without static secrets.
4. **Compatibility Requirement:** `[ENGINEERING RECOMMENDATION]` WOLFRS must normalize `crates.io` sparse index URLs to `registry+https://github.com/rust-lang/crates.io-index` inside `Cargo.lock` so lockfiles generated by `wolfrs` remain 100% compatible with `cargo`.

---

## 6. Dependency Resolution Research

`[VERIFIED FACT]` Rust dependency resolution differs from npm/JS in a fundamental invariant: **a single crate version can normally appear only once per major SemVer-incompatible slot unless explicitly differentiated, and Cargo unifies features across all dependents of the same `(package, version, source)` instance** (with Resolver v2/v3 separating host/build vs. target vs. dev edges).

1. **PubGrub Algorithm:** `[VERIFIED FACT]` Originating in Dart's `pub` and adopted by Python's `uv` and Rust's `pubgrub` crate (`pubgrub-rs`), PubGrub uses Conflict-Driven Clause Learning (CDCL) over version-set incompatibilities. It avoids exponential backtracking on common graphs and emits causal derivation trees explaining *why* no solution exists.
2. **Cargo Resolver v2 & v3 Semantics:**
   - **Feature Unification:** Target dependencies, host/build dependencies (`build-dependencies`, `proc-macro`), and `dev-dependencies` must maintain separate feature activation sets (Resolver v2) so host-only features (e.g., `serde/std`) do not leak into `no_std` targets.
   - **MSRV Awareness (Resolver v3):** When `rust-version` is set on the workspace/package or active toolchain, candidates whose `rust_version` exceeds the target MSRV are penalized/filtered via fallback preference rather than unconditional selection.
   - **Link Conflicts (`links = "..."`):** Only one package in a resolved graph may claim a given native library `links` key.
3. **Pipelined Index Prefetching:** `[HYPOTHESIS]` Because sparse index resolution is latency-bound by sequential HTTP round-trips as transitive dependencies are discovered, `wolfrs-resolver` can issue speculative concurrent sparse-index lookups for newly discovered dependencies in batches while PubGrub evaluates current constraints, bounded by a semaphore to avoid thundering-herd requests.

---

## 7. Registry Compatibility Research

`[ENGINEERING RECOMMENDATION]` Rather than hardcoding `crates.io`, `wolfrs-registry` defines a trait-based `RegistryBackend` abstraction supporting:
- **Sparse HTTP Registries (`sparse+https://...`):** Default for `crates.io` and modern private registries (Cloudsmith, Kellnr, Artifactory, Shipyard).
- **Legacy Git Index Registries:** Supported via `gix` (`gitoxide`) for enterprise air-gapped or older private registries.
- **Local Directory / Vendor Registries:** Cargo `[source.<name>]` replacement (`directory = "vendor"`) and local `.crate` registries (`local-registry`).
- **Offline Cache Backend:** Resolves strictly against locally cached index snapshots and `wolfrs-store` without network sockets.
- **No New Public Marketplace:** Per directive, WOLFRS uses `crates.io` as its default public registry and does not fragment the Rust ecosystem with a competing public registry.

---

## 8. Download Performance Research

`[ENGINEERING RECOMMENDATION]` The download engine (`wolfrs-download`) addresses three bottlenecks in cold/warm dependency fetching:

1. **HTTP/2 Multiplexing & Connection Pooling:** Using `reqwest` + `hyper` + `rustls` with HTTP/2 ALPN negotiation enables multiple concurrent index and `.crate` streams over a single TLS connection to `index.crates.io` and `static.crates.io`, eliminating TCP/TLS handshake overhead per crate.
2. **Single-Flight Request Coordination:** Multiple tasks (e.g., workspace members or parallel resolution probes) requesting the same `(RegistryId, CrateName, Version)` share one in-flight `tokio::sync::watch` / broadcast future. The artifact is downloaded once, verified once, and fanned out.
3. **Bounded Concurrency & Bandwidth Shaping:** Unbounded `join_all` saturates file descriptors and triggers CDN rate limits (HTTP 429). `wolfrs-download` uses a configurable `Semaphore` (default e.g. 16–32 concurrent transfers, adaptive to HTTP/2 stream limits), token-bucket bandwidth throttling (`--max-bandwidth`), and jittered exponential backoff honoring `Retry-After` headers.
4. **Streaming Verification & Atomic Temp Staging:** Data streams directly from the HTTP response body through a dual-hasher (`Sha256` for authoritative registry verification + `Blake3` for internal CAS keying) into a temporary staging file, avoiding full in-memory buffering of large crates.
5. **HTTP Range Resume:** For large `.crate` payloads (>1 MiB) interrupted mid-transfer, `wolfrs-download` issues `Range: bytes=<offset>-` when the server advertises `Accept-Ranges: bytes` and an immutable `ETag` validator matches (`If-Match`).

---

## 9. Content-Addressed Storage (CAS) Research

### 9.1 Dual-Hash Strategy: SHA-256 vs. BLAKE3

`[VERIFIED FACT]` Registry indices (`crates.io`) publish **SHA-256** checksums (`cksum`) for `.crate` archives. Meanwhile, `[VERIFIED FACT]` `blake3` leverages tree-hashing and SIMD (AVX2, AVX-512, NEON), achieving multi-GB/s throughput—substantially faster than sequential SHA-256 (`sha2`, even with SHA-NI) on multi-core CPUs and large extracted trees.

`[ENGINEERING RECOMMENDATION]` **Do not conflate the two roles:**
- **Authoritative Trust Verification (`SHA-256`):** Mandatory whenever verifying a downloaded `.crate` archive against the registry index `cksum` or `Cargo.lock` `checksum`.
- **Internal CAS Keying & Corruption Scrubbing (`BLAKE3`):** Used to key unpacked file blobs and directory trees inside `wolfrs-store`, verify local cache reads at memory-bandwidth speed, and compute build-cache input fingerprints.

### 9.2 Store Layout, Extraction Safety & Cross-Platform Materialization

1. **Store Structure (`~/.wolfrs/store/v1/`):**
   - `blobs/blake3/<aa>/<bb>/<digest>`: Immutable, read-only individual extracted files (permission `0o444` on Unix).
   - `crates/sha256/<cksum>.crate`: Verified compressed archive cache (for offline repackaging/Cargo compatibility).
   - `manifests/<name>-<version>-<sha256>.json` (or SQLite metadata table): Maps package identity to file list, modes, and BLAKE3 digests.
2. **Safe Archive Extraction:** `[VERIFIED FACT]` Historical CVEs in `tar-rs` and async tar implementations demonstrated symlink-pivot attacks (modifying host directory permissions or writing outside extraction roots via symlinks followed by path entries) and `../` path traversal. `[ENGINEERING RECOMMENDATION]` `wolfrs-store` must:
   - Reject absolute paths, `..` components, Windows drive prefixes, reserved device names (`CON`, `NUL`, `AUX`, `PRN`, `COM1..9`, `LPT1..9`), and null bytes.
   - Reject **all** symbolic links, hardlinks, FIFOs, and device nodes inside `.crate` archives (or strictly verify within confined `cap-std` directory handles—noting `.crate` packages should contain regular files and directories; symlinks in published crates are a major supply-chain hazard and rejected by default under `Strict`/`Default` policies).
   - Enforce decompression bomb limits (maximum uncompressed size ratio and entry count limits).
   - Extract into a confined `cap_std::fs::Dir` staging directory, hash each file with BLAKE3, atomically move blobs into `blobs/`, and atomically commit the manifest record.
3. **Materialization Backends (Inspired by Bun/pnpm):**
   - **macOS (APFS):** `clonefile` (CoW) when supported; fallback to `hardlink`, then `copy`.
   - **Linux:** `hardlink` when on same filesystem; optional `FICLONE` ioctl (Btrfs/XFS reflink); cross-device fallback to `copy_file_range` / `std::fs::copy`.
   - **Windows (NTFS/ReFS):** `CreateHardLinkW` (`std::fs::hard_link`) when on the same volume; `DeviceIoControl` block-cloning on ReFS; cross-volume fallback to copy. Note Windows `MAX_PATH` (`\\?\` extended-length paths) and file-lock semantics when antivirus/indexers scan newly written files (mitigated by atomic write-then-rename + retry with short backoff on `ERROR_SHARING_VIOLATION` / `ERROR_ACCESS_DENIED`).
4. **Concurrency & Locking:** `[VERIFIED FACT]` Rust 1.89 stabilized `std::fs::File::lock`, `lock_shared`, `try_lock`, and `unlock`. `wolfrs-store` uses advisory file locks per package digest during extraction/GC, plus SQLite WAL mode for metadata indexing.

---

## 10. Compilation Performance Research

`[VERIFIED FACT]` Rust compilation time is dominated by:
1. **Frontend + Trait Solving + Macro Expansion:** Sequential per crate; `proc-macro` crates must compile and link as host shared libraries (`.so`/`.dylib`/`.dll`) before any downstream crate using them can begin macro expansion, creating graph chokepoints.
2. **LLVM Backend (Monomorphization & Codegen):** CPU- and RAM-intensive; `rustc` spawns parallel LLVM codegen units (`-C codegen-units=N`, default 16 for release / 256 for incremental debug), multiplying process memory usage when many `rustc` processes run concurrently.
3. **Build Scripts (`build.rs`):** Often invoke external C/C++ compilers (`cc` crate) or `bindgen`, which do not always participate cleanly in jobserver limits if misconfigured.
4. **Linking:** Historically slow with GNU `ld`; dramatically improved with `rust-lld`, `mold`, and `wild`.

### Staged Compilation Architecture Evaluation

| Option | Description | Pros | Cons | Recommendation |
| :--- | :--- | :--- | :--- | :--- |
| **A. Pure Cargo Delegation** | `wolfrs build` shells out to `cargo build`. | Immediate 100% compatibility with `build.rs`, proc-macros, cross-compilation, IDE `rust-analyzer`. | Limited control over memory pressure, job scheduling, and fine-grained artifact caching. | **Stage 1 (MVP / Phases 1–8)** |
| **B. Cargo + WolfPilot Wrapper** | WOLFRS pre-fetches/stages dependencies, `RUSTC_WRAPPER` admission gate (Cargo keeps its own GNU jobserver), sets `build-dir`, linker flags, and dynamically throttles tokens. | Preserves 100% Cargo `build.rs`/unit-graph compatibility while eliminating OOM thrashing and adding artifact caching. | Bounded by Cargo's internal unit scheduling order (`petgraph` prioritization is indirect via wrapper blocking). | **Stage 2 (Beta / Phases 9–10)** |
| **C. Independent `rustc` DAG Backend** | `wolfrs-build` computes the unit graph, runs `build.rs` in OS sandboxes, invokes `rustc` directly with `.rmeta` pipelining & native CAS artifact cache. | Full critical-path scheduling, build sandboxing, and native artifact caching without Cargo overhead. | High engineering surface area (`rustc` flags, `RUSTFLAGS`, `cargo::` directives, `dep-info` parsing, cross-target rules). | **Stage 3 (v1.0+ / Phase 11+ opt-in, stabilizing to default after parity suite passes)** |

---

## 11. Cargo Jobserver Research

`[VERIFIED FACT]` Cargo uses the GNU `make` jobserver protocol (`jobserver` crate) to coordinate parallel jobs across nested `rustc` instances (each running multiple LLVM codegen threads) and `build.rs` scripts (`cc` crate).
- **Mechanism:** On Unix, a pipe (`CARGO_MAKEFLAGS="--jobserver-auth=r,w"`) holds `N-1` single-byte tokens (1 implicit token belongs to the parent). On Windows, a named semaphore (`--jobserver-auth=semaphore_name`) is used.
- **Architectural Limitation in Cargo:** Cargo initializes a static token count (`-j`, defaulting to logical CPU count). It does not revoke or withhold tokens dynamically if system memory drops dangerously low (e.g., 16 `rustc` processes compiling `tokio`/`wgpu`/`syn` simultaneously, consuming 20+ GB RAM and triggering Linux OOM killer or severe swap thrashing).
- **WOLFRS Innovation (`WolfPilot`):** `[ENGINEERING RECOMMENDATION]` By acting as the parent jobserver (or interposing via a custom `jobserver` pipe/semaphore + `RUSTC_WRAPPER`), `WolfPilot` can dynamically *hold back* returned tokens in a token-controller loop whenever `wolfrs-build`'s live resource monitor detects memory pressure or swap activity, smoothly reducing active `rustc` concurrency without killing in-flight compilations.

---

## 12. Incremental Compilation Research

`[VERIFIED FACT]` `rustc` implements query-based incremental compilation (`-C incremental=<dir>`), storing dependency graphs (DepGraph) and query results on disk per crate.
- **Trade-offs:** Incremental compilation accelerates small edits in workspace crates, *but* increases disk I/O, increases `target/` size substantially, and reduces determinism for shared/remote artifact caches (which is why `sccache` errors on `CARGO_INCREMENTAL=1` by default).
- **WOLFRS Strategy:** `[ENGINEERING RECOMMENDATION]` Keep `-C incremental` enabled for **mutable workspace crates** during local `dev`/`check`/`test` loops, and **disable** incremental compilation for **immutable third-party crates** from `wolfrs-store`—making immutable dependency crates 100% eligible for deterministic content-addressed caching in `wolfrs-cache`.

---

## 13. Build Caching Research

### 13.1 Package Cache vs. Build Artifact Cache

`[ENGINEERING RECOMMENDATION]` These are strictly separate subsystems:
- **Package Store (`wolfrs-store`):** Stores immutable crate **source code** keyed by `(Name, Version, RegistrySHA256)` and `BLAKE3` file digests. Platform-independent.
- **Artifact Cache (`wolfrs-cache`):** Stores **compiled outputs** (`.rlib`, `.rmeta`, `.so`/`.dylib`/`.dll`, `.d` dep-info, `build.rs` stdout directives if pure) keyed by full compilation input fingerprint. Strictly scoped by `rustc` version/commit hash, host triple, target triple, profile, features, `RUSTFLAGS`, env vars, and transitive dependency ABI hashes.

### 13.2 `sccache` Analysis & Native Replacement Path

`[VERIFIED FACT]` `sccache` (Mozilla) acts as a `RUSTC_WRAPPER` supporting local disk, S3, GCS, Redis, Memcached, and Azure caches, plus `sccache-dist`. Its documented Rust limitations are:
1. Cannot cache `bin`, `dylib`, `cdylib`, or `proc-macro` crates.
2. Does not execute or cache `build.rs` scripts.
3. Conflicts with `CARGO_INCREMENTAL=1`.
4. `sccache-dist` requires homogeneous remote toolchain/sysroot environments and incurs serialization overhead that can exceed local compile time for tiny crates.

`[ENGINEERING RECOMMENDATION]`
- **Short-term (Stage 2):** Support optional `sccache` interop (detect existing `RUSTC_WRAPPER=sccache` and avoid double-wrapping) alongside Cargo's `build-dir` separation.
- **Long-term (Stage 3):** Build `wolfrs-cache` directly into the `wolfrs-build` unit scheduler:
  - Separate `target-dir` (final binaries/user artifacts) from global `build-dir` (intermediate artifacts).
  - Automatically disable `-C incremental` on immutable registry crates so every third-party `rlib`/`rmeta` is cacheable across all workspaces on the machine.
  - Validate cache integrity via `BLAKE3` + optional cryptographic HMAC/signature on remote cache entries to prevent **cache poisoning**.

---

## 14. Adaptive Scheduling Research (`WolfPilot`)

`[HYPOTHESIS]` Maximizing `-j` to logical core count (`num_cpus`) often degrades wall-clock performance on large Rust workspaces due to L3 cache contention, LLVM memory spikes (1–4 GB per heavy crate with LTO/generics), and swap thrashing.

### 14.1 WolfPilot Control Loop Architecture
`WolfPilot` combines static DAG intelligence with dynamic OS telemetry:
1. **Static DAG Weighting (`petgraph`):** Computes longest-path critical depth, downstream fan-out (unblocking score—prioritizing `proc-macro`s and root libraries like `syn`/`serde`/`tokio`), and historical/estimated memory footprint per crate.
2. **Dynamic Telemetry (`sysinfo` + OS pressure signals):** Polls available RAM, swap rate, CPU load average, and active child process RSS (`rustc`, `lld`, `cc`).
3. **Scheduling Profiles:**

| Profile | Target Concurrency | Memory Guardrail | Critical-Path Priority | Intended Use Case |
| :--- | :--- | :--- | :--- | :--- |
| **`fast`** | Up to `1.0x` physical+SMT effective capacity (capped by memory headroom) | Throttles new heavy jobs if free+reclaimable RAM < 15% or swap-in spikes | Strict critical-path & unblocking-score priority | Dedicated workstations, high-RAM CI runners |
| **`balanced`** *(Default)* | `~0.75x–0.9x` cores, leaving 1–2 cores headroom for OS/IDE | Throttles when free RAM < 25% or active `rustc` RSS approaches 70% available | Critical-path priority with fair progress | Everyday developer laptops/desktops with IDE + browser open |
| **`low-resource`** | `max(1, floor(cores * 0.5))`, capped low (e.g. `<= 4`) | Hard RSS budget (e.g. 50% RAM cap), `nice`/low process priority (`BELOW_NORMAL` on Windows, `nice +10` on Unix) | Serializes heavy LTO/codegen units to avoid swap | Battery mode, 8 GB RAM machines, background builds, shared VMs |

---

## 15. CPU and RAM Optimization Research

`[VERIFIED FACT]` Major memory spikes in Rust builds stem from:
- Multiple simultaneous `rustc` processes running 16–256 LLVM codegen units.
- Fat/Thin LTO linking (`lto = "fat"` or `"thin"`) consuming gigabytes in the linker.
- Debug info generation (`debug = 2` vs `debug = "line-tables-only"`).

`[ENGINEERING RECOMMENDATION]` WOLFRS mitigates CPU/RAM exhaustion by:
1. Bounding concurrent memory-heavy units (e.g., classifying LTO/link steps and large codegen crates as high-memory tokens in `WolfPilot`).
2. Tracking peak RSS per crate in `~/.wolfrs/telemetry/crate_profiles.sqlite` so subsequent builds predict heavy crates (like `wgpu-core`, `polars`, `aws-sdk-*`) before spawning 8 simultaneously.
3. Offering `wolfrs analyze` to surface critical-path bottlenecks, `codegen-units` memory trade-offs, and linker time vs. compile time.

---

## 16. Linker Research

`[VERIFIED FACT]` Linker selection significantly affects incremental rebuild latency:
- **`rust-lld`:** LLVM's linker. Became the **default linker on `x86_64-unknown-linux-gnu` in Rust 1.90**, replacing GNU `ld` (BFD) and yielding multi-fold speedups out-of-the-box. Also powers Windows (`lld-link` / MSVC `link.exe`).
- **`mold`:** Created by Rui Ueyama; rewritten into Rust in `mold` 3.0. Uses heavy parallelism, concurrent hash tables, and OS-level I/O optimizations (`fallocate`, huge pages), frequently achieving several-times faster linking than `lld` on huge workspaces and LTO binaries.
- **`wild`:** Pure-Rust linker by David Lattimore optimized for ultra-fast local debug iterative builds on Linux, competitive with `mold` on small-to-medium binaries, though historically trailing `mold` on advanced production/LTO linker script features.
- **macOS (`ld64` / `ld_prime`):** Apple's modern Xcode linker (`ld_prime`) is already multi-threaded; `lld` for Mach-O (`ld64.lld`) exists as an alternative but requires SDK compatibility care.

`[ENGINEERING RECOMMENDATION]`
- Default to `rust-lld` (or platform native default where `rust-lld` is unsupported, e.g., Apple `ld_prime` on macOS, MSVC/lld-link on Windows).
- Auto-detect `mold` or `wild` on Linux when installed and allow declarative opt-in via `wolfrs.toml` (`[build] linker = "auto" | "lld" | "mold" | "wild" | "system"`), never silently injecting unsupported linker flags during release LTO builds without verification.

---

## 17. Security Research

### 17.1 Threat Model: Why Checksums Alone Are Insufficient

`[VERIFIED FACT]` SHA-256 checksums verify *transport integrity* against a registry index—they **do not** establish package trustworthiness, maintainer honesty, or absence of malicious code. In Rust, any crate containing `build.rs` or `proc-macro = true` executes arbitrary native code with full user privileges at **compile time** (`cargo build`, `cargo check`, `cargo test`, `rust-analyzer` proc-macro expansion).

Core supply-chain threats addressed by `wolfrs-security`:
1. **Malicious `build.rs` & `proc-macro` execution:** Reading `~/.ssh`, `~/.aws`, cloud tokens, or exfiltrating secrets over DNS/HTTPS.
2. **Dependency confusion & registry impersonation:** Private internal crate name shadowed by a higher-versioned public crate on `crates.io`.
3. **Lockfile tampering & source substitution:** Modifying `Cargo.lock` `source` or `checksum` fields in PRs.
4. **Archive extraction attacks:** Path traversal (`../`), symlink pivots, decompression bombs.
5. **Known vulnerabilities & unsoundness:** Tracked in `rustsec/advisory-db` (`cargo-audit` / `cargo-deny`).
6. **Cache poisoning:** Corrupting or substituting build artifacts in shared/remote caches.

### 17.2 WOLFRS Trust Policies

`[ENGINEERING RECOMMENDATION]` WOLFRS enforces an explicit, configurable security policy (`wolfrs.toml` or CLI `--trust-policy`):

| Policy | Registry & Checksums | Advisories & Yanked | `build.rs` & `proc-macro` Execution | Network / FS During Build |
| :--- | :--- | :--- | :--- | :--- |
| **`Default`** | Mandatory SHA-256 verification; strict single-registry scoping (no silent cross-registry fallback). | Warns on RustSec advisories / yanked crates during `add`/`install`/`audit`; fails only on `wolfrs audit`. | Permitted for crates in lockfile; **prompts or logs warning** on newly introduced `build.rs`/`proc-macro` crates during `wolfrs add`. | Unsandboxed by default unless OS sandbox flag enabled (Stage 1/2), transitioning to default read-only FS sandbox where non-breaking. |
| **`Trusted`** | Mandatory SHA-256 + lockfile pinning (`--locked` semantics enforced). | Fails build on Critical/High RustSec advisories unless explicitly exempted. | Allowed **only** for crates listed in `[security.trusted]` allowlist (or signed provenance / vetted list); unapproved `build.rs`/`proc-macro` crates fail before compilation. | Executed inside OS sandbox (Landlock/seccomp on Linux, Seatbelt on macOS, Job Object/AppContainer on Windows) with egress network blocked unless explicitly granted. |
| **`Strict`** | Mandatory SHA-256 + strict registry allowlist + mandatory lockfile checksums + reject Git dependencies without pinned commit rev. | Fails build on **any** RustSec advisory, yanked crate, or banned license. | **Blocked by default** for all non-workspace crates unless explicitly declared with scoped capabilities (read paths, writable `OUT_DIR`, zero network). | Mandatory OS sandbox with **no network egress**, read-only workspace/store, writable `OUT_DIR` only. |
| **`Custom`** | Rule-based policy file (`wolfrs-policy.toml`) inspired by `cargo-deny` + capability grants. | Configurable severity thresholds, license SPDX expressions, banned/allowed crate lists. | Per-crate capability grants (`allow_network = false`, `allow_env = ["TARGET", ...]`, `allow_exec = ["cc"]`). | Enforced via OS sandbox backend; fails closed if sandbox backend unavailable when `fail_closed = true`. |

### 17.3 OS Sandboxing Primitives (Reality Check)

`[VERIFIED FACT]`
- **Linux:** Landlock LSM (filesystem confinement without root, kernel >= 5.13) + `seccomp-bpf` (syscall filtering, e.g., blocking `AF_INET`/`AF_INET6` sockets) + unprivileged user/network namespaces where enabled.
- **macOS:** Seatbelt (`sandbox-exec` / `sandbox_init`) profiles restricting filesystem reads/writes and network sockets. *(Note: `sandbox-exec` is marked deprecated by Apple in documentation though still widely used in tooling like Bazel/Nix/Chrome; App Sandbox requires code signing/entitlements).*
- **Windows:** Job Objects (process tree termination, memory/CPU caps) + Restricted Tokens / AppContainer (filesystem/network isolation).
- **WASM (`watt` / Wasmtime):** `[VERIFIED FACT]` Proven viable for pure `proc-macro`s (`watt`), but incompatible out-of-the-box with arbitrary existing `crates.io` `proc-macro`s or `build.rs` scripts invoking C toolchains (`cc`). `[ENGINEERING RECOMMENDATION]` Use OS-level sandboxing as the practical primary enforcement layer for `build.rs`/`proc-macro`, while supporting WASM proc-macro research in Phase 14+.

### 17.4 Provenance & Ecosystem Integration
- Integrate `rustsec` advisory database fetching and offline caching (`wolfrs audit`).
- Support license/ban/source rules compatible with `cargo-deny` concepts.
- Prepare extensible verification hooks in `wolfrs-security` for `crates.io` Trusted Publishing / Sigstore provenance attestations as the Rust RFC ecosystem matures.

---

## 18. Rust Crate Evaluation

All evaluations below reflect status verified on 2026-12-04.

### 18.1 `tokio`
1. **What it does:** Multi-threaded work-stealing async runtime, I/O driver, timers, sync primitives, process spawning.
2. **Why relevant:** Drives concurrent HTTP/2 registry lookups, downloads, and subprocess telemetry loops.
3. **Alternatives:** `smol`, `async-std` (discontinued/superseded), raw `mio`.
4. **Advantages:** Industry-standard, battle-tested HTTP/2 integration with `hyper`/`reqwest`, rich `sync` (`Semaphore`, `watch`, `Notify`) for single-flight coordination.
5. **Disadvantages:** Compile-time footprint; large feature surface if all features are enabled.
6. **Maintenance status:** Actively maintained (`tokio-rs/tokio`).
7. **License:** `MIT` `[VERIFIED FACT]`.
8. **MSRV compatibility:** Rolling MSRV policy (~N-2/N-3 minor releases; well below WOLFRS target MSRV 1.89).
9. **Security considerations:** Mature security response; enable only required features (`rt-multi-thread`, `macros`, `net`, `time`, `sync`, `process`, `fs`).
10. **Recommendation:** **ADOPT** in `wolfrs-download`, `wolfrs-registry`, and `wolfrs-build`.

### 18.2 `reqwest`
1. **What it does:** Ergonomic high-level HTTP client supporting HTTP/1.1, HTTP/2, connection pooling, redirects, gzip/brotli, proxies, and streaming.
2. **Why relevant:** Powers sparse index fetches, `.crate` downloads, and registry publish API calls.
3. **Alternatives:** Raw `hyper` + `hyper-util`, `ureq` (blocking), `curl` (FFI to libcurl).
4. **Advantages:** Pure-Rust TLS via `rustls` (no OpenSSL build friction on Windows/musl), HTTP/2 multiplexing, system proxy support.
5. **Disadvantages:** Pulls a moderately deep dependency tree; slightly less low-level control than raw `hyper`.
6. **Maintenance status:** Actively maintained (`seanmonstar/reqwest`).
7. **License:** `MIT OR Apache-2.0` `[VERIFIED FACT]`.
8. **MSRV compatibility:** Compatible with modern stable Rust.
9. **Security considerations:** Configure with `default-features = false` + `rustls-tls` (or `rustls-tls-native-roots`) to avoid OpenSSL CVEs and enforce HTTPS by default.
10. **Recommendation:** **ADOPT** with `rustls` backend (strictly no OpenSSL C dependency).

### 18.3 `rustls`
1. **What it does:** Modern pure-Rust TLS 1.2 / 1.3 implementation.
2. **Why relevant:** Secures all registry, download, and remote cache TLS connections without native OpenSSL linkage.
3. **Alternatives:** `native-tls` (SChannel/SecureTransport/OpenSSL), `openssl`.
4. **Advantages:** Memory-safe Rust TLS state machine, fast session resumption, cross-compiles cleanly to musl/Windows/macOS.
5. **Disadvantages:** Default crypto provider (`aws-lc-rs` or `ring`) still involves audited assembly/C; corporate proxies with custom root CAs require `rustls-native-roots` or `rustls-platform-verifier`.
6. **Maintenance status:** Actively maintained (`rustls/rustls`).
7. **License:** `Apache-2.0 OR MIT OR ISC` `[VERIFIED FACT]`.
8. **MSRV compatibility:** Compatible with modern stable Rust.
9. **Security considerations:** Use `rustls-platform-verifier` (or `rustls-native-roots`) so enterprise MITM/internal registry CAs work securely across Windows/macOS/Linux.
10. **Recommendation:** **ADOPT** via `reqwest` + platform root certificate verification.

### 18.4 `hyper`
1. **What it does:** Low-level, zero-copy HTTP/1 and HTTP/2 client/server library.
2. **Why relevant:** Underlying engine of `reqwest`; also directly useful if WOLFRS runs local loopback HTTP/IPC or custom remote cache protocols.
3. **Alternatives:** `h2` directly, `reqwest`.
4. **Advantages:** Best-in-class HTTP/2 throughput and correctness in Rust.
5. **Disadvantages:** Low-level API requires boilerplate (`hyper-util`) for connection pooling, redirects, and proxies.
6. **Maintenance status:** Actively maintained (`hyperium/hyper`, v1.x).
7. **License:** `MIT` `[VERIFIED FACT]`.
8. **MSRV compatibility:** Compatible with modern stable Rust.
9. **Security considerations:** Strict HTTP header/smuggling compliance.
10. **Recommendation:** **ADOPT indirectly via `reqwest`** (avoid duplicating pooling/proxy logic unless benchmarks prove a bottleneck).

### 18.5 `futures`
1. **What it does:** Core async abstractions (`Stream`, `Sink`, combinators like `FuturesUnordered`).
2. **Why relevant:** Useful for bounded concurrent streaming (`buffer_unordered`) in downloads and index prefetching.
3. **Alternatives:** `tokio_stream`, `futures-util` (subset), manual `JoinSet`.
4. **Advantages:** Zero-cost `Stream` traits used across `reqwest` byte streams.
5. **Disadvantages:** Full `futures` crate adds compile time; `tokio::task::JoinSet` covers many task fan-out needs natively.
6. **Maintenance status:** Actively maintained (`rust-lang/futures-rs`).
7. **License:** `MIT OR Apache-2.0` `[VERIFIED FACT]`.
8. **MSRV compatibility:** Broad MSRV support.
9. **Security considerations:** Minimal risk.
10. **Recommendation:** **ADOPT `futures-util` (minimal subset)** or `tokio::task::JoinSet` rather than the full `futures` umbrella crate.

### 18.6 `rayon`
1. **What it does:** Data-parallelism work-stealing thread pool for CPU-bound tasks.
2. **Why relevant:** Parallel BLAKE3 verification/extraction, lockfile/index batch parsing, parallel `wolfrs-store` scrubbing.
3. **Alternatives:** `std::thread::scope`, `tokio::task::spawn_blocking`.
4. **Advantages:** Ergonomic parallel iterators, work stealing avoids thread explosion.
5. **Disadvantages:** Separate thread pool from Tokio blocking pool; spawning both pools blindly risks oversubscription.
6. **Maintenance status:** Actively maintained (`rayon-rs/rayon`).
7. **License:** `MIT OR Apache-2.0` `[VERIFIED FACT]`.
8. **MSRV compatibility:** Broad MSRV support.
9. **Security considerations:** Safe Rust work-stealing.
10. **Recommendation:** **ADOPT selectively** in `wolfrs-store` / `wolfrs-build` with explicit thread cap coordinated by `WolfPilot` so Tokio + Rayon never oversubscribe CPU cores.

### 18.7 `petgraph`
1. **What it does:** Graph data structures (`DiGraph`, `GraphMap`) and algorithms (topological sort, SCC, shortest/critical paths).
2. **Why relevant:** Models workspace and unit dependency DAGs, detects cycles, computes critical-path weights for `WolfPilot` and `wolfrs tree` / `wolfrs analyze`.
3. **Alternatives:** Custom adjacency `Vec<Vec<usize>>` + Kahn's algorithm.
4. **Advantages:** Battle-tested Tarjan SCC, toposort, DFS/BFS visitors.
5. **Disadvantages:** Minor ergonomic boilerplate around `NodeIndex` stability on removal.
6. **Maintenance status:** Actively maintained (`petgraph/petgraph`).
7. **License:** `MIT OR Apache-2.0` `[VERIFIED FACT]`.
8. **MSRV compatibility:** Broad MSRV support.
9. **Security considerations:** Watch for stack overflow on adversarial deeply nested graphs -> prefer iterative traversals or depth caps.
10. **Recommendation:** **ADOPT** in `wolfrs-resolver` and `wolfrs-build`.

### 18.8 `blake3`
1. **What it does:** SIMD-accelerated, tree-parallel cryptographic hash function.
2. **Why relevant:** Keys `wolfrs-store` file blobs, `wolfrs-cache` artifact fingerprints, and verifies local cache integrity at multi-GB/s speed.
3. **Alternatives:** `sha2`, `xxhash` (non-cryptographic — unsafe against adversarial collisions).
4. **Advantages:** Orders of magnitude faster than SHA-256 on large files/trees while remaining cryptographically strong (256-bit security).
5. **Disadvantages:** Not used by `crates.io` index `cksum` fields (which mandate SHA-256).
6. **Maintenance status:** Actively maintained (`BLAKE3-team/BLAKE3`).
7. **License:** `CC0-1.0 OR Apache-2.0 OR Apache-2.0 WITH LLVM-exception` `[VERIFIED FACT]`.
8. **MSRV compatibility:** Modern stable Rust.
9. **Security considerations:** Cryptographically collision-resistant; note optional `rayon` feature exists for huge single files.
10. **Recommendation:** **ADOPT** as the internal CAS & build-cache hash algorithm.

### 18.9 `sha2`
1. **What it does:** Pure-Rust (with optional hardware SHA-NI/ARMv8 crypto ASM) SHA-256 / SHA-512 implementation.
2. **Why relevant:** Mandatory for verifying `.crate` downloads against `crates.io` sparse index `cksum` and `Cargo.lock` `checksum` fields.
3. **Alternatives:** `ring::digest`, `aws-lc-rs`.
4. **Advantages:** Lightweight, pure-Rust default with hardware acceleration, RustCrypto ecosystem standard.
5. **Disadvantages:** Slower than BLAKE3 on large streams due to sequential compression function.
6. **Maintenance status:** Actively maintained (`RustCrypto/hashes`).
7. **License:** `MIT OR Apache-2.0` `[VERIFIED FACT]`.
8. **MSRV compatibility:** Broad MSRV support.
9. **Security considerations:** Constant-time hash compression; strictly use for authoritative registry/lockfile SHA-256 checks.
10. **Recommendation:** **ADOPT** for all registry/lockfile SHA-256 verification.

### 18.10 `SQLite` / `rusqlite`
1. **What it does:** Embedded ACID transactional relational database (`SQLite`) with ergonomic Rust bindings (`rusqlite`).
2. **Why relevant:** Stores `wolfrs-store` package/blob reference counts (for safe GC), HTTP `ETag` index metadata cache, and `WolfPilot` crate resource telemetry history.
3. **Alternatives:** `redb` (pure Rust embedded KV), `heed` (LMDB), flat JSON/binary files.
4. **Advantages:** Rock-solid crash recovery, concurrent multi-process access via WAL mode, SQL queries for GC and telemetry analytics.
5. **Disadvantages:** `bundled` feature compiles C SQLite (~1–2 MB + C compiler required during build of `wolfrs` itself).
6. **Maintenance status:** Actively maintained (`rusqlite/rusqlite`).
7. **License:** `MIT` (SQLite C source is Public Domain) `[VERIFIED FACT]`.
8. **MSRV compatibility:** Modern stable Rust.
9. **Security considerations:** Use parameterized queries exclusively; enforce `PRAGMA trusted_schema = OFF`; handle `SQLITE_BUSY` with retry/backoff.
10. **Recommendation:** **ADOPT** with `bundled` feature in `wolfrs-store` / `wolfrs-cache` (or evaluate `redb` only if pure-Rust C-compiler-free bootstrap is prioritized later).

### 18.11 `sccache`
1. **What it does:** Compiler caching wrapper (`rustc`, `gcc`, `clang`) supporting local and cloud storage backends.
2. **Why relevant:** Existing Rust ecosystem benchmark for `rustc` artifact caching.
3. **Alternatives:** Custom `wolfrs-cache`, `bazel`/`buck2` remote execution.
4. **Advantages:** Mature cloud backend adapters (S3, GCS, Azure, Redis).
5. **Disadvantages:** `[VERIFIED FACT]` Skips `bin`/`dylib`/`cdylib`/`proc-macro`, skips `build.rs`, conflicts with `CARGO_INCREMENTAL=1`.
6. **Maintenance status:** Actively maintained (`mozilla/sccache`).
7. **License:** `Apache-2.0`.
8. **MSRV compatibility:** Binary tool (not a library dependency).
9. **Security considerations:** Remote caches without cryptographic signing risk cache poisoning.
10. **Recommendation:** **INTEROP in Stage 2 (external wrapper), DO NOT embed as library**; build native `wolfrs-cache` in Stage 3 targeting full `rlib`/`rmeta` + safe `build-dir` isolation.

### 18.12 `rustc`
1. **What it does:** Official Rust compiler.
2. **Why relevant:** Core compilation engine orchestrated by `wolfrs-build`.
3. **Alternatives:** None (replacing `rustc` is explicitly out of scope and non-viable).
4. **Advantages:** Canonical language semantics, `.rmeta` pipelining, incremental query engine.
5. **Disadvantages:** High RAM usage per invocation under heavy monomorphization/LTO.
6. **Maintenance status:** Official Rust project.
7. **License:** `MIT OR Apache-2.0`.
8. **MSRV compatibility:** WOLFRS targets `rustc >= 1.89` for building WOLFRS itself while supporting compiling user projects targeting any `rustup` toolchain.
9. **Security considerations:** Executes `proc-macro` DLLs inside the `rustc` process—requiring `rustc` itself to run sandboxed when `proc-macro`s are untrusted!
10. **Recommendation:** **ORCHESTRATE**, never replace.

### 18.13 `LLVM lld` (`rust-lld`), `mold`, and `wild`
1. **What they do:** High-performance ELF/COFF/Mach-O linkers.
2. **Why relevant:** Eliminates linker bottleneck on debug rebuilds and large workspaces.
3. **Alternatives:** GNU `ld` (BFD), `gold`, Apple `ld_prime`, MSVC `link.exe`.
4. **Advantages:** `[VERIFIED FACT]` `rust-lld` is bundled in Rust toolchains (default on `x86_64-unknown-linux-gnu` since Rust 1.90). `mold` (rewritten in Rust in 3.0) and `wild` (pure Rust) deliver further multi-fold link speedups on Linux.
5. **Disadvantages:** `mold` and `wild` are Linux/ELF-focused (though `mold` has historical macOS `sold` sibling, Apple `ld_prime` dominates macOS); `wild` lags `mold` on complex LTO/linker scripts.
6. **Maintenance status:** `lld` (LLVM, active), `mold` (active), `wild` (active).
7. **License:** `lld` (`Apache-2.0 WITH LLVM-exception`), `mold` (`MIT`), `wild` (`MIT OR Apache-2.0`).
8. **MSRV compatibility:** External binaries invoked by `rustc`.
9. **Security considerations:** Verify absolute path when auto-detecting system linkers; never pick up untrusted `mold`/`wild` from current working directory (`.` in PATH risk on Windows).
10. **Recommendation:** Default to `rust-lld` / platform default; support auto-detected `mold`/`wild` via explicit `wolfrs.toml` opt-in.

### 18.14 `sysinfo`
1. **What it does:** Cross-platform library reading CPU cores, CPU load, available/total RAM, swap, disk, and process RSS without shelling out.
2. **Why relevant:** Feeds live host and child-process telemetry into `WolfPilot`.
3. **Alternatives:** `procfs` (Linux-only), direct `sysconf`/`sysctl`/`GlobalMemoryStatusEx` OS calls.
4. **Advantages:** Single clean cross-platform API across Linux, Windows, macOS.
5. **Disadvantages:** Full process enumeration can allocate/cost CPU if polled too frequently; must use targeted `RefreshKind` (`MemoryRefreshKind`, specific PIDs only).
6. **Maintenance status:** Actively maintained (`GuillaumeGomez/sysinfo`).
7. **License:** `MIT` `[VERIFIED FACT]`.
8. **MSRV compatibility:** Modern stable Rust.
9. **Security considerations:** Read-only OS queries; avoid polling full system process table on every tick.
10. **Recommendation:** **ADOPT** in `wolfrs-build` (`WolfPilot`) with minimal targeted `RefreshKind` polling (e.g., 250–500 ms interval).

### 18.15 `cap-std`
1. **What it does:** Capability-based version of `std::fs` restricting all filesystem operations (`open`, `create_dir`, `rename`) relative to an open directory handle (`Dir`), preventing directory traversal and symlink escapes at the OS handle level.
2. **Why relevant:** Hardens `.crate` archive extraction and `build.rs`/`OUT_DIR` staging against symlink pivots and Zip-Slip/tar-slip vulnerabilities.
3. **Alternatives:** Manual `Path::components()` lexical checks + `symlink_metadata()`.
4. **Advantages:** Uses `openat2` (`RESOLVE_BENEATH`) on Linux and safe handle-relative traversal on Windows/macOS, preventing TOCTOU symlink races.
5. **Disadvantages:** Slightly more verbose API than `std::fs`; Windows behavior still requires care around junctions/reparse points.
6. **Maintenance status:** Actively maintained (`bytecodealliance/cap-std`).
7. **License:** `Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT` `[VERIFIED FACT]`.
8. **MSRV compatibility:** Modern stable Rust.
9. **Security considerations:** Gold standard for sandboxed archive extraction in Rust.
10. **Recommendation:** **ADOPT** in `wolfrs-store` for all untrusted `.crate` extraction paths.

### 18.16 `fs2` vs. `std::fs::File::lock`
1. **What it does:** Advisory cross-platform file locking (`flock` / `LockFileEx`).
2. **Why relevant:** Prevents concurrent `wolfrs` processes from corrupting store entries, lockfiles, or caches.
3. **Alternatives:** `std::fs::File::lock` (Rust 1.89+), `fd-lock`, `fslock`.
4. **Advantages of `std`:** Zero external dependencies, officially maintained by Rust libs-team.
5. **Disadvantages of `fs2`:** `[VERIFIED FACT]` `fs2` has long been **unmaintained**.
6. **Maintenance status:** `fs2` is unmaintained; `std::fs::File::lock` is part of Rust stdlib (1.89+).
7. **License:** `std` (`MIT OR Apache-2.0`).
8. **MSRV compatibility:** Requires Rust `>= 1.89`.
9. **Security considerations:** Advisory locks require all writers to cooperate; combine with atomic temp-file + `rename` so readers never observe partial files.
10. **Recommendation:** **REJECT `fs2`; ADOPT `std::fs::File::lock`** (and set WOLFRS MSRV >= 1.89).

### 18.17 Additional Core Dependencies Evaluated

| Crate | Purpose | License | Maintenance | Recommendation |
| :--- | :--- | :--- | :--- | :--- |
| **`pubgrub`** | CDCL dependency version solver | **`MPL-2.0`** `[VERIFIED FACT]` | Active (`pubgrub-rs`) | **ADOPT behind `wolfrs-resolver` trait boundary**; document MPL-2.0 compliance explicitly. |
| **`gix` (`gitoxide`)** | Pure-Rust Git clone/fetch/checkout for Git dependencies & legacy registries | `MIT OR Apache-2.0` | Active | **ADOPT** (subset crates, e.g., `gix` minimal features) over C `libgit2` to avoid OpenSSL/libssh2/C build friction. |
| **`toml_edit`** | Format-preserving `Cargo.toml` parser/editor | `MIT OR Apache-2.0` | Active | **ADOPT** in `wolfrs-manifest`. |
| **`semver`** | Cargo-compatible SemVer 2.0 parsing & requirement matching | `MIT OR Apache-2.0` | Active | **ADOPT** in `wolfrs-manifest` & `wolfrs-resolver`. |
| **`tar` + `flate2`** | `.crate` (`.tar.gz`) archive decoding & packaging | `MIT OR Apache-2.0` | Active | **ADOPT** (`flate2` with `zlib-rs` pure-Rust backend) wrapped by `cap-std` confinement. |
| **`clap`** | CLI parsing, help generation, shell completions | `MIT OR Apache-2.0` | Active | **ADOPT** (derive/builder) in `wolfrs-cli`. |
| **`jobserver`** | GNU make jobserver pipe/semaphore protocol | `MIT OR Apache-2.0` | Active | **ADOPT** in `wolfrs-build` (`WolfPilot`). |

---

## 19. Cross-Platform Engineering Research

Target platforms: **Windows x86_64**, **Linux x86_64**, **Linux ARM64**, **macOS ARM64**, **macOS x86_64**.

| Concern | Windows x86_64 | Linux x86_64 / ARM64 | macOS ARM64 / x86_64 |
| :--- | :--- | :--- | :--- |
| **File Linking / Materialization** | NTFS hardlinks (`CreateHardLinkW`, limit 1024 links per file!); ReFS `FSCTL_DUPLICATE_EXTENTS_TO_FILE`; fallback copy. | Hardlinks (same mount), `FICLONE` on Btrfs/XFS, `copy_file_range` cross-device fallback. | APFS `clonefile` (zero-block CoW), hardlink, `fcopyfile` fallback. |
| **Path Length & Reserved Names** | 260-char legacy `MAX_PATH` unless `\\?\` UNC extended paths used; case-insensitive NTFS; reserved names (`CON`, `NUL`, etc.). | Case-sensitive ext4/btrfs/xfs; 4096-byte path limit, 255-byte component limit. | Case-insensitive APFS by default (case-preserving); 1024-byte path limit. |
| **File Locking & Antivirus** | Mandatory file locks on open executables/DLLs; Defender scanning can transiently cause `ERROR_SHARING_VIOLATION` on atomic renames -> retry with short backoff. | Advisory `flock`; safe atomic `rename` over open readers. | Advisory `flock`; safe atomic `rename`. |
| **Default Linker** | `link.exe` (MSVC) or `rust-lld` (`lld-link`). | `rust-lld` default on x86_64 (Rust 1.90+); optional `mold`/`wild`. | Apple `ld` / `ld_prime` (Xcode CLT). |
| **Build Sandbox Primitive** | Job Objects + AppContainer / Restricted Token. | Landlock LSM + `seccomp-bpf` (+ user/net namespaces). | Seatbelt (`sandbox-exec` profile). |

*Note on Windows NTFS 1024 hardlink limit:* `[VERIFIED FACT]` Windows NTFS caps hard links to a single file at 1023/1024 links. If a developer has >1000 workspaces referencing the exact same file blob, `CreateHardLinkW` returns `ERROR_TOO_MANY_LINKS`. `wolfrs-store` must handle this gracefully by sharding or transparently falling back to copy/CoW.

---

## 20. Competitive Analysis

| Capability | **Cargo** | **Bun PM** | **pnpm** | **npm** | **Yarn (PnP)** | **sccache** | **WOLFRS (Target Architecture)** |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| **Ecosystem** | Rust | JS/TS | JS/TS | JS/TS | JS/TS | C/C++/Rust | **Rust** |
| **Global CAS Store** | Tarballs + unpacked `src/` (no file dedup) | Global cache + `clonefile`/`hardlink` | File-level CAS (`~/.pnpm-store`) + hardlinks | Per-project duplication (`_cacache` tarballs) | Zip archives + `.pnp.cjs` | Compiled `.rlib` cache only | **File-level BLAKE3 CAS + SHA-256 verified `.crate` store + CoW/hardlink** |
| **Download Engine** | `curl` / HTTP2 sequential/multi | Native Zig HTTP + parallel | Parallel HTTP | Parallel HTTP | Parallel HTTP | N/A | **Bounded HTTP/2 (`reqwest`/`rustls`) + single-flight + resume** |
| **Build Orchestration** | Static `-j` jobserver + `rustc` | JS runtime/bundler | External scripts | External scripts | External scripts | `RUSTC_WRAPPER` only | **Staged: Cargo compat -> `WolfPilot` adaptive scheduler -> native DAG** |
| **Build Cache** | Local `target/` fingerprints | N/A | N/A | N/A | N/A | Skips `proc-macro`, `bin`, `build.rs`, incremental | **Separated `build-dir`, immutable-crate cache, `sccache` interop** |
| **Resource Control** | Static `-j` | Fast native | Configurable concurrency | Configurable | Configurable | Local/dist workers | **`WolfPilot`: `fast` / `balanced` / `low-resource` via RAM/CPU telemetry** |
| **Security Policy** | SHA-256 check; unsandboxed `build.rs` | `trustedDependencies` blocks `postinstall` | `onlyBuiltDependencies` / script controls | Runs `postinstall` unless `--ignore-scripts` | Lifecycle controls | Unsigned remote cache risk | **Build-time trust policies + OS sandboxing + built-in RustSec/license audit** |

*WOLFRS must not claim measured superiority over Cargo or sccache until reproducible benchmarks in `benches/` validate each subsystem.*

---

## 21. Architectural Recommendations

### 21.1 Refined 12-Crate Workspace

The prompt proposed 18 crates. To avoid excessive fragmentation, circular dependencies, and compile-time boilerplate while maintaining clean boundaries, WOLFRS refines the workspace to **12 focused crates**:

1. `wolfrs-cli` — Binary entrypoint (`wolfrs`), `clap` command definitions, shell completions, command dispatch.
2. `wolfrs-core` — Shared domain identifiers (`PackageId`, `SourceId`, `TargetTriple`, `Profile`), unified error taxonomy, path normalization, tracing primitives.
3. `wolfrs-config` — Hierarchical config loader (`.wolfrs/config.toml`, `.cargo/config.toml`, `CARGO_*`/`WOLFRS_*` env vars, CLI `--config`), credential provider integration.
4. `wolfrs-manifest` — `Cargo.toml` lossless parser/editor (`toml_edit`), workspace member discovery, `Cargo.lock` v3/v4 parser and serializer.
5. `wolfrs-registry` — `RegistryBackend` trait, `crates.io` sparse HTTP index client (`ETag`/`If-None-Match`), Git transport (`gix`), publish/yank/owner APIs.
6. `wolfrs-resolver` — Cargo v2/v3 MSRV-aware resolver wrapping `pubgrub` (isolated MPL-2.0 boundary) and `petgraph` dependency DAG generation.
7. `wolfrs-download` — Bounded HTTP/2 download pool (`reqwest`/`hyper`/`rustls`), single-flight coordinator, streaming SHA-256+BLAKE3 hashing, retries, bandwidth cap, range resume.
8. `wolfrs-store` — Global content-addressed store, SQLite metadata index (`rusqlite`), `cap-std` safe tarball extraction, `std::fs::File::lock`, hardlink/CoW/copy projection, GC.
9. `wolfrs-security` — Trust policies (`Default`, `Trusted`, `Strict`, `Custom`), RustSec advisory & license auditing, OS sandboxing (`Landlock`/`seccomp`, `Seatbelt`, `Job Objects`/`AppContainer`).
10. `wolfrs-build` — Compilation orchestrator (Stage 1 Cargo delegation, Stage 2 `WolfPilot` adaptive jobserver + `sysinfo` telemetry, Stage 3 direct `rustc` DAG), linker selector, `fmt`/`clippy`/`doc`/`test` integration.
11. `wolfrs-cache` — Content-addressed compilation artifact cache (`build-dir` isolation, input fingerprinting, integrity verification, `sccache` interop, optional remote cache client).
12. `wolfrs-diagnostics` — Human-friendly error formatting (PubGrub conflict trees, `doctor` health checks, `analyze` build bottlenecks) and JSON structured event output.

*(Mapping from 18-crate draft: `wolfrs-integrity` + `wolfrs-installer` + `wolfrs-store` -> `wolfrs-store`; `wolfrs-workspace` + `wolfrs-lockfile` + `wolfrs-manifest` -> `wolfrs-manifest`; `wolfrs-scheduler` + `wolfrs-resource-monitor` + `wolfrs-build` -> `wolfrs-build`; `wolfrs-artifact-cache` -> `wolfrs-cache`.)*

### 21.2 Research Evidence Matrix

| Decision | Evidence | Source | Alternatives | Trade-offs | Confidence |
| :--- | :--- | :--- | :--- | :--- | :--- |
| Use `Cargo.lock` v3/v4 text format | Bun abandoned binary `bun.lockb` for text `bun.lock`; Cargo v4 is standard in Rust 1.83+ | bun.com/docs; Cargo Book | Custom binary lockfile | Text lockfiles keep diffs reviewable & 100% Cargo-compatible | **High** |
| Separate SHA-256 (registry) & BLAKE3 (CAS) | `crates.io` indices publish SHA-256 `cksum`; BLAKE3 achieves multi-GB/s SIMD hashing | Cargo Registry Spec; BLAKE3 repo | SHA-256 everywhere | Dual-hashing adds ~1 pass on download stream (negligible) for huge local store speedups | **High** |
| Use `std::fs::File::lock` over `fs2` | `std::fs::File::lock` stabilized in Rust 1.89; `fs2` is unmaintained | Rust 1.89 release notes; crates.io | `fd-lock`, `fslock` | Requires MSRV >= 1.89, removes unmaintained crate | **High** |
| Staged compilation (Cargo -> WolfPilot -> Native DAG) | `build.rs` and `proc-macro` semantics are complex; `sccache` shows wrapper pitfalls | Cargo Book; sccache docs | Immediate full Cargo replacement | Avoids multi-year parity delay; delivers value from Phase 8 | **High** |
| OS sandboxing for build scripts over WASM-only | `watt` covers pure proc-macros only; `build.rs` runs `cc`/system tools | `watt`, Landlock, Seatbelt, AppContainer docs | WASM-only (`watt`) | Requires platform-specific backends, but works on existing `crates.io` ecosystem | **Medium-High** |
| Isolate `pubgrub` in `wolfrs-resolver` | `pubgrub` crate is `MPL-2.0` while `wolfrs` is `FPSCL-1.0` (`TD-010`, superseded by `LICENSE` = FPSCL-1.0) | crates.io (`pubgrub`) | Write custom CDCL solver | Clean crate boundary simplifies legal review & optional replacement | **High** |

### 21.3 Architecture Diagrams (Mermaid)

#### 1. System Architecture
```mermaid
flowchart TD
    User["Developer / CI"] --> CLI["wolfrs-cli"]
    CLI --> Diag["wolfrs-diagnostics"]
    CLI --> Config["wolfrs-config"]
    CLI --> Manifest["wolfrs-manifest"]
    CLI --> Sec["wolfrs-security"]
    CLI --> Build["wolfrs-build (WolfPilot)"]

    Manifest --> Resolver["wolfrs-resolver (PubGrub + petgraph)"]
    Resolver --> Registry["wolfrs-registry (Sparse HTTP / Git)"]
    Resolver --> Download["wolfrs-download (HTTP/2 Single-Flight)"]
    Download --> Store["wolfrs-store (BLAKE3 CAS + cap-std)"]
    Registry --> Core["wolfrs-core"]
    Store --> Sec
    Build --> Store
    Build --> Cache["wolfrs-cache (Artifact Cache)"]
    Build --> Sec
    Build --> Rustc["rustc / cargo / lld / mold / wild"]
```

#### 2. Package Installation Flow
```mermaid
sequenceDiagram
    participant U as User / CLI
    participant M as wolfrs-manifest
    participant R as wolfrs-resolver
    participant Reg as wolfrs-registry
    participant D as wolfrs-download
    participant S as wolfrs-store
    participant Sec as wolfrs-security

    U->>M: wolfrs install / add
    M->>R: Parse Cargo.toml + Cargo.lock
    R->>Reg: Prefetch sparse index (If-None-Match)
    Reg-->>R: Index versions / 304 Not Modified
    R-->>Sec: Check RustSec advisories & trust policy
    Sec-->>R: Policy verdict (Allow / Warn / Block)
    R->>S: Check if SHA-256 verified crate in CAS
    alt Cache Miss
        S->>D: Request crate download (single-flight)
        D->>D: Stream + SHA-256 + BLAKE3 hash
        D-->>S: Verified .crate temp file
        S->>S: cap-std safe unpack + atomic commit + lock
    end
    S-->>M: Materialize/link & update Cargo.lock (v3/v4)
```

#### 3. Dependency Resolution Flow
```mermaid
flowchart LR
    Start["Root Manifest + Workspace Members"] --> LockCheck{"Cargo.lock exists and valid?"}
    LockCheck -- "Yes (--locked / clean)" --> Validate["Validate graph + MSRV + features"]
    LockCheck -- "No / Update" --> PubGrub["PubGrub Solver (v2/v3 MSRV-aware)"]
    PubGrub --> Prefetch["Async Batch Sparse Index Prefetch"]
    Prefetch --> PubGrub
    PubGrub -- "Conflict" --> Explain["Build Derivation Conflict Tree"]
    Explain --> DiagErr["wolfrs-diagnostics (Actionable Error)"]
    PubGrub -- "Solved" --> FeatureSplit["Resolver v2/v3 Host vs Target Feature Split"]
    FeatureSplit --> LinkCheck["Verify unique 'links' & cycle-free DAG"]
    LinkCheck --> OutGraph["Resolved Package DAG"]
```

#### 4. Download Pipeline
```mermaid
flowchart LR
    Req["Crate Download Request"] --> SF{"In-Flight Map?"}
    SF -- "Hit" --> Wait["Await shared watch::Receiver"]
    SF -- "Miss" --> Sem["Acquire Bounded Semaphore"]
    Sem --> Pool["HTTP/2 Connection Pool (reqwest + rustls)"]
    Pool --> Retry{"Transient 429/5xx/EOF?"}
    Retry -- "Yes" --> Backoff["Jittered Exponential Backoff (+ Range Resume)"]
    Backoff --> Pool
    Retry -- "200 / 206 Stream" --> DualHash["Streaming Dual Hash: SHA-256 + BLAKE3"]
    DualHash --> Verify{"SHA-256 == Index cksum?"}
    Verify -- "Mismatch" --> Abort["Delete Temp File & Fail IntegrityError"]
    Verify -- "Match" --> Commit["Hand off to wolfrs-store"]
```

#### 5. Build Scheduling Pipeline (`WolfPilot`)
```mermaid
flowchart TD
    Units["Compilation Unit DAG (petgraph)"] --> Crit["Score Units: Critical Path + Proc-Macro Fanout + Est. RAM"]
    Crit --> ReadyQ["Priority Ready Queue"]
    Mon["sysinfo Telemetry (RAM, Swap, CPU, Child RSS)"] --> Policy{"Profile: fast / balanced / low-resource"}
    Policy --> Budget["Compute Dynamic Token & Memory Budget"]
    Budget --> ReadyQ
    ReadyQ --> CacheCheck{"wolfrs-cache Hit? (immutable crates)"}
    CacheCheck -- "Hit" --> Restore["Link/Copy Cached .rmeta/.rlib"]
    CacheCheck -- "Miss" --> Sandbox{"Trust Policy Requires Sandbox?"}
    Sandbox -- "Yes" --> Cage["Spawn inside Landlock/Seatbelt/AppContainer"]
    Sandbox -- "No" --> Direct["Spawn rustc / build.rs with Jobserver Token"]
    Cage --> Pipe["Emit .rmeta -> Unblock Downstream Units"]
    Direct --> Pipe
    Pipe --> StoreCache["Store Deterministic Outputs in wolfrs-cache"]
```

#### 6. Security Verification Pipeline
```mermaid
flowchart TD
    Input["Package / Workspace Action"] --> SourceCheck["Verify Registry Scope & Prevent Dependency Confusion"]
    SourceCheck --> HashCheck["Verify Authoritative SHA-256 Checksum"]
    HashCheck --> TarGuard["cap-std Extraction Guard (No ../, No Symlinks, Size Cap)"]
    TarGuard --> AdvCheck["RustSec Advisory DB & License Policy Check"]
    AdvCheck --> TrustEval{"Evaluate Trust Policy: Default/Trusted/Strict/Custom"}
    TrustEval -- "Blocked" --> FailSec["Abort Before Any Code Execution"]
    TrustEval -- "Allowed with Sandbox" --> OSSandbox["Apply OS Sandbox (No Net, RO Store, RW OUT_DIR)"]
    TrustEval -- "Explicitly Trusted" --> Execute["Execute build.rs / proc-macro"]
```

#### 7. Cache Architecture
```mermaid
flowchart TD
    Root["~/.wolfrs/"] --> PkgStore["store/v1/ (Package Source CAS)"]
    Root --> BuildCache["cache/v1/ (Compilation Artifact Cache)"]
    Root --> IndexCache["registry/index/ (Sparse HTTP + ETag Cache)"]
    Root --> Telemetry["telemetry/crate_profiles.sqlite"]

    PkgStore --> Blobs["blobs/blake3/ (Read-only Deduplicated Files)"]
    PkgStore --> Archives["archives/sha256/ (Verified .crate Tarballs)"]
    PkgStore --> StoreDB["store.sqlite (Refcounts + GC Leases)"]

    BuildCache --> Units["units/blake3/ (.rmeta, .rlib, .d)"]
    BuildCache --> BuildDir["build-dir/ (Separated Intermediate Outputs)"]
```

#### 8. Error-Handling Architecture
```mermaid
flowchart TD
    LowErr["Subsystem Errors (thiserror typed enums)"] --> Boundary["Crate Boundary Translation"]
    Boundary --> WolfErr["wolfrs_core::WolfError (Code, Category, Cause, Context)"]
    WolfErr --> SecCode{"Severity & Exit Code Mapping"}
    SecCode --> Human["Human TTY Renderer (Colors, Source Spans, PubGrub Trees, Remediation Hints)"]
    SecCode --> JSON["Machine JSON Renderer (--message-format=json)"]
    SecCode --> Exit["Deterministic Exit Codes (0=OK, 1=General, 2=CLI, 3=Resolve, 4=Network, 5=Integrity/Security, 6=Build)"]
```

---

## 22. Risks and Limitations

1. **`rustc` ABI & Internal Stability:** `rustc` does not provide a stable crate ABI across compiler versions; artifact caches must strictly key on exact `rustc -Vv` commit hash and host/target triples.
2. **Cargo Parity Tail:** `Cargo.toml` edge cases (artifact dependencies, custom target JSON specs, `patch`, `links`, `cargo::` directives, `workspace.lints`) require continuous compatibility testing against real-world workspaces (`tokio`, `serde`, `Bevy`, `ripgrep`).
3. **Cross-Platform Sandboxing Parity:** Landlock requires Linux kernel >= 5.13; macOS `sandbox-exec` is marked deprecated by Apple; Windows AppContainer requires careful ACL setup for compiler/linker binaries. Fail-closed vs. fail-open defaults must be explicit per trust policy.
4. **Windows Hardlink & Antivirus Friction:** NTFS 1024-hardlink ceiling and Windows Defender file locks can break naive linking loops if fallback and retry logic are omitted.
5. **`pubgrub` `MPL-2.0` License Boundary:** Careful license compliance review is required when shipping `FPSCL-1.0` binaries linked against an `MPL-2.0` crate.

---

## 23. Open Research Questions

1. **Q1:** Should `wolfrs-store` project extracted crates into `$CARGO_HOME/registry/src` via hardlinks/CoW during Stage 1/2 Cargo delegation, or pass vendored `[source]` overrides to Cargo in a temporary workspace config? *(Requires Stage 1 prototype benchmark.)*
2. **Q2:** How effectively does `WolfPilot` dynamic jobserver token withholding reduce peak RSS and wall-clock time on 8 GB and 16 GB RAM machines compared to fixed `cargo build -j N`? *(Requires Phase 9 reproducible benchmark suite.)*
3. **Q3:** Can `wolfrs-cache` safely cache `build.rs` outputs when the script emits *only* deterministic `cargo::rustc-cfg`/`rustc-env` directives and writes strictly inside `OUT_DIR` under OS sandbox observation (recording all read paths via Landlock/strace/FS hook)?
4. **Q4:** Should `wolfrs` include a short alias binary `wolf` by default?
   - `[ENGINEERING RECOMMENDATION]` Offer `wolf` only as an **opt-in** symlink/alias during installation (`wolfrs self install-alias`), not as a forced default binary, because `wolf` risks colliding with existing user shell scripts or unrelated tools on PATH.

---

## 24. Source Bibliography

All sources inspected/verified on **2026-12-04**:

1. The Cargo Book — Official Reference: `https://doc.rust-lang.org/cargo/`
2. The Cargo Book — Commands Reference: `https://doc.rust-lang.org/cargo/commands/index.html`
3. The Cargo Book — Dependency Resolution (Resolver v2 & v3): `https://doc.rust-lang.org/cargo/reference/resolver.html`
4. The Cargo Book — Registries & Sparse Index Specification: `https://doc.rust-lang.org/cargo/reference/registries.html` & `https://doc.rust-lang.org/cargo/reference/registry-index.html`
5. The Cargo Book — `Cargo.lock` & Lockfile Versions: `https://doc.rust-lang.org/cargo/reference/lockfile.html`
6. The Cargo Book — Build Scripts (`build.rs`): `https://doc.rust-lang.org/cargo/reference/build-scripts.html`
7. The Cargo Book — Build Cache & `build-dir`: `https://doc.rust-lang.org/cargo/reference/build-cache.html`
8. The Cargo Book — Configuration & Environment Variables: `https://doc.rust-lang.org/cargo/reference/config.html` & `environment-variables.html`
9. `rust-lang/cargo` Repository: `https://github.com/rust-lang/cargo`
10. Bun Documentation — Package Manager & `bun install` / Global Cache / `bun.lock` / `trustedDependencies`: `https://bun.com/docs/pm/cli/install`
11. `oven-sh/bun` Repository: `https://github.com/oven-sh/bun`
12. `crates.io` & Sparse Index: `https://crates.io/`, `https://index.crates.io/`
13. Rust 1.89 (`std::fs::File::lock`) & Rust 1.90 (`rust-lld` default on `x86_64-unknown-linux-gnu`) Release Notes: `https://blog.rust-lang.org/`
14. `mozilla/sccache` Repository & Rust Limitations: `https://github.com/mozilla/sccache`
15. `BLAKE3-team/BLAKE3` Repository: `https://github.com/BLAKE3-team/BLAKE3`
16. `rui314/mold` (including mold 3.0 Rust rewrite) & `davidlattimore/wild` & LLVM `lld`: `https://github.com/rui314/mold`, `https://lld.llvm.org/`
17. RustSec Advisory Database, `cargo-audit`, `cargo-deny`: `https://rustsec.org/`, `https://github.com/EmbarkStudios/cargo-deny`
18. `crates.io` Trusted Publishing (RFC 3691) & Sigstore Provenance Discussions: `https://crates.io/`, `https://rust-lang.github.io/rfcs/`
19. `pubgrub-rs/pubgrub`, `tokio-rs/tokio`, `seanmonstar/reqwest`, `rustls/rustls`, `hyperium/hyper`, `petgraph/petgraph`, `rusqlite/rusqlite`, `GuillaumeGomez/sysinfo`, `bytecodealliance/cap-std`, `Byron/gitoxide`: `https://crates.io/`
20. Tar Extraction CVE Advisories (`tar-rs` / `async-tar` symlink & traversal): NVD / CVE databases (`nist.gov`, `cve.org`).
21. Rust Testing & QA Ecosystem (`cargo-nextest`, `proptest`, `cargo-fuzz`, `criterion`, `miri`): `https://nexte.st/`, `https://github.com/rust-lang/miri`.
