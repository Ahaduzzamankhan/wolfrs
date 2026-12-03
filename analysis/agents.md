# WOLFRS Engineering Contract & AI Agent Instructions (`agents.md`)

> **Document Status:** Mandatory Engineering Contract for All AI Coding Agents & Human Contributors  
> **Project:** WOLFRS (`wolfrs`)  
> **License:** `MIT OR Apache-2.0`  
> **Companion Documents:** [rules.md](./rules.md), [architecture.md](./architecture.md), [technical-decisions.md](./technical-decisions.md), [research.md](./research.md), [feature.md](./feature.md), [roadmap.md](./roadmap.md)

---

## Mandatory Engineering Rules

Every AI agent and automated coding workflow working on WOLFRS **MUST** read and follow [rules.md](./rules.md) before inspecting, planning, creating, modifying, refactoring, or reviewing implementation code.

### Specification Priority Order

1. [agents.md](./agents.md) defines agent responsibilities, workflows, and coordination.
2. [rules.md](./rules.md) defines mandatory coding and implementation standards.
3. [architecture.md](./architecture.md) defines the approved system architecture.
4. Individual specification documents under `analysis/` define subsystem behavior and contracts.
5. [roadmap.md](./roadmap.md) defines implementation order and project milestones.

### Conflict Resolution Protocol

If any two documents conflict:

- Do **not** silently choose one.
- Identify the exact conflict and affected documents.
- Explain its architectural, security, or compatibility impact.
- Record the proposed resolution in [technical-decisions.md](./technical-decisions.md).
- Update affected documents consistently only after the decision is approved.

Agents must **not** treat a documentation task as permission to modify implementation code unless explicitly instructed.

---

## 1. Project Identity & Vision

- **Project Name:** WOLFRS
- **Primary Executable:** `wolfrs` (optional opt-in alias `wolf` via `wolfrs self install-alias` only — never installed by default)
- **Language:** Rust (MSRV `1.89.0+`, Edition `2024`)
- **Primary Ecosystem:** Rust and `crates.io` (`MIT OR Apache-2.0`)
- **Primary Targets:** `x86_64-pc-windows-msvc`, `x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu`, `aarch64-apple-darwin`, `x86_64-apple-darwin`
- **Vision:** Build a high-performance, security-by-default, resource-efficient Rust package manager, dependency orchestrator, and unified developer toolchain inspired by Bun's cohesive developer experience, while maintaining strict Cargo ecosystem compatibility (`Cargo.toml`, `Cargo.lock` v3/v4, `.cargo/config.toml`, sparse registries). WOLFRS is **not** a thin CLI wrapper around `cargo`: it develops independent registry, download, content-addressed storage, security, and adaptive compilation (`WolfPilot`) infrastructure in staged phases.

---

## 2. Core Engineering Philosophy

1. **Performance without sacrificing correctness.** Dependency resolution and build fingerprints must be sound before optimizing latency.
2. **Security by default.** Untrusted archives, registry scopes, and compile-time code execution (`build.rs`, `proc-macro`) must be explicitly gated and confined.
3. **Low resource consumption.** Never spawn unbounded tasks or compiler processes; respect memory pressure (`WolfPilot`).
4. **Deterministic dependency management.** Reproducible lockfiles and build inputs across runs and machines.
5. **Cargo ecosystem compatibility.** Existing Rust workspaces must work cleanly without rewriting manifests.
6. **Excellent developer experience.** Actionable errors, clear progress, unified CLI.
7. **Modular and maintainable architecture.** Clean crate boundaries without speculative abstractions.
8. **Cross-platform reliability.** Windows, Linux, and macOS are first-class peers.
9. **Minimal unnecessary dependencies.** Every external crate requires justification and license/MSRV vetting.
10. **Measurable engineering improvements.** Every optimization claim requires reproducible benchmarks.

---

## 3. Repository Structure & Crate Responsibilities

```text
wolfrs/
├── Cargo.toml                  # Workspace manifest (MSRV 1.89+, Edition 2024)
├── Cargo.lock                  # Committed lockfile (v4)
├── rust-toolchain.toml         # Pinned stable toolchain + clippy/rustfmt components
├── deny.toml                   # cargo-deny license, advisory, and ban policy
├── README.md
├── LICENSE-MIT
├── LICENSE-APACHE
├── crates/
│   ├── wolfrs-cli/             # Binary entrypoint, clap CLI parser, command dispatch
│   ├── wolfrs-core/            # Shared domain IDs, WolfError taxonomy, exit codes, paths
│   ├── wolfrs-config/          # Hierarchical config precedence & credential providers
│   ├── wolfrs-manifest/        # Cargo.toml (toml_edit), workspaces, Cargo.lock (v3/v4)
│   ├── wolfrs-registry/        # RegistryBackend trait, sparse HTTP + ETag, Git (gix)
│   ├── wolfrs-resolver/        # Cargo v2/v3 MSRV-aware PubGrub solver & petgraph DAG
│   ├── wolfrs-download/        # Bounded HTTP/2 single-flight downloader + streaming hashes
│   ├── wolfrs-store/           # BLAKE3 CAS store, SQLite index, cap-std extract, File::lock
│   ├── wolfrs-security/        # Trust policies, RustSec/license audit, OS sandboxing
│   ├── wolfrs-build/           # Staged compiler orchestrator, WolfPilot, linkers, fmt/clippy/test
│   ├── wolfrs-cache/           # Build artifact cache (build-dir, fingerprints, sccache interop)
│   └── wolfrs-diagnostics/     # Human/JSON diagnostic rendering, doctor, analyze
├── tests/
│   ├── unit/
│   ├── integration/
│   ├── compatibility/
│   ├── security/
│   └── fixtures/
├── benches/
└── analysis/
    ├── agents.md
    ├── roadmap.md
    ├── feature.md
    └── research.md
```

### Crate Dependency Rules (Strict Acyclic DAG)
- `wolfrs-core` has **zero** internal `wolfrs-*` dependencies.
- `wolfrs-config` and `wolfrs-manifest` depend only on `wolfrs-core` (plus external vetted crates).
- `wolfrs-registry`, `wolfrs-download`, `wolfrs-store`, `wolfrs-security`, `wolfrs-cache`, `wolfrs-diagnostics` may depend on `wolfrs-core` / `wolfrs-config` / `wolfrs-manifest` as specified in `research.md`, **never** on `wolfrs-cli` or `wolfrs-build`.
- `wolfrs-resolver` depends on `wolfrs-core`, `wolfrs-manifest`, `wolfrs-registry` (trait boundary). **All `pubgrub` (`MPL-2.0`) types must remain private inside `wolfrs-resolver` and never leak into public APIs of other crates.**
- `wolfrs-build` coordinates `wolfrs-store`, `wolfrs-cache`, `wolfrs-security`, `wolfrs-resolver`, `wolfrs-diagnostics`.
- `wolfrs-cli` sits at the top and is the **only** crate that reads `std::env::args`, writes directly to stdout/stderr, or calls `std::process::exit`.

---

## 4. The 12 Mandatory Engineering Rules

Every agent working on WOLFRS **MUST** obey these rules without exception:

1. **Never introduce an unnecessary dependency.** Prefer `std` (e.g., `std::fs::File::lock` in Rust 1.89+ instead of unmaintained `fs2`) or existing workspace crates.
2. **Never use `unsafe` Rust without a documented justification and safety review.** Every `unsafe` block requires a `// SAFETY: ...` comment proving all invariants, plus Miri/unit tests covering it.
3. **Never use panic-based control flow in production library code.** No `.unwrap()`, `.expect()`, `panic!()`, `todo!()`, or `unimplemented!()` in library crates (`crates/wolfrs-*` except `#[cfg(test)]`).
4. **Never ignore errors.** Never discard `Result` values with `let _ = ...` unless explicitly documented why failure is benign (e.g., best-effort temp cleanup during unwind).
5. **Never claim a test passed without executing it.** Report exact command output, scope, and platform.
6. **Never claim performance improvements without benchmarks.** Use reproducible Criterion or end-to-end harnesses in `benches/` with before/after measurements.
7. **Never break existing functionality without documenting the migration.** Any CLI, config, or store-layout change requires compatibility notes and migration code/docs.
8. **Never silently change lockfile semantics.** `Cargo.lock` output must remain deterministic and 100% compatible with Cargo v3/v4 rules.
9. **Never weaken security to improve performance.** Authoritative SHA-256 verification, `cap-std` tar extraction guards, registry scope isolation, and trust policies are non-negotiable.
10. **Never modify unrelated files.** Keep commits and PRs tightly scoped to the assigned task.
11. **Never leave placeholder implementations disguised as completed features.** Incomplete paths must return explicit `WolfError::NotImplemented` or stay behind gated feature/roadmap phases.
12. **Never introduce speculative abstractions without a real use case.** Write clean concrete implementations first; extract traits only when multiple backends exist (e.g., `RegistryBackend`, `MaterializeBackend`, `SandboxBackend`).

---

## 5. Rust Coding, Dependency & Error-Handling Standards

### 5.1 Rust Best Practices
- Enable workspace-level lints in root `Cargo.toml`:
  - `unsafe_code = "deny"` (overridden only on vetted sandbox/OS-syscall modules with `#![allow(unsafe_code)]` + `// SAFETY:` comments).
  - `clippy::unwrap_used = "deny"`, `clippy::expect_used = "deny"`, `clippy::panic = "deny"` in non-test code.
  - `clippy::all = "warn"`, `clippy::pedantic` selectively audited.
- Keep functions small, cohesive, with shallow nesting and early returns.
- Preserve existing comments and docstrings unrelated to your changes.
- Add concise doc comments (`///`) on all `pub` structs, traits, enums, and functions.

### 5.2 Dependency Selection Rules
Before adding any crate to `Cargo.toml`, verify:
1. **License compatibility:** Must be `MIT`, `Apache-2.0`, `ISC`, `CC0-1.0`, or `Zlib` (`cargo deny check` enforced). *Special exception:* `pubgrub` (`MPL-2.0`) is isolated inside `wolfrs-resolver`; do not introduce new copyleft crates without maintainer approval.
2. **Maintenance & Security:** No unmaintained crates (e.g., `fs2` is banned), no `openssl-sys` C dependency (use `rustls`), and clean `cargo audit` status.
3. **Feature minimization:** Always set `default-features = false` on heavy crates (`tokio`, `reqwest`, `gix`, `flate2`) and enable only strictly needed features.
4. **MSRV:** Must compile cleanly on workspace MSRV (`1.89.0+`).

### 5.3 Error-Handling Standards
- Every library crate defines typed errors using `thiserror`.
- All crate errors convert cleanly into `wolfrs_core::WolfError` carrying:
  - Stable machine error code (e.g., `WOLF-RES-001`, `WOLF-SEC-004`).
  - Deterministic exit code (`0`=OK, `1`=General/Test/Audit, `2`=CLI/Config, `3`=Resolution, `4`=Network/Registry, `5`=Integrity/Security, `6`=Build/Link).
  - Actionable remediation hint for `wolfrs-diagnostics`.
- Never embed raw ANSI escape sequences inside error messages; let `wolfrs-diagnostics` handle terminal styling based on `--color` and TTY detection.

### 5.4 Async Programming Rules
- Async runtime is `tokio` (`wolfrs-cli` owns runtime creation; libraries expose `async fn`).
- **Never block async worker threads:** File extraction, tar parsing, SQLite queries, BLAKE3 bulk hashing, and `gix` operations must run inside `tokio::task::spawn_blocking` or a `WolfPilot`-bounded `rayon` pool.
- **Bounded concurrency everywhere:** Every network fan-out must be guarded by a `tokio::sync::Semaphore` or `StreamExt::buffer_unordered(limit)`.
- **Cancellation safety:** Downloads and extractions must clean up `.part` temp files via RAII drop guards when dropped/cancelled (Ctrl-C).
- **Single-flight coordination:** Concurrent requests for the same registry index key or crate archive must share one in-flight task.

---

## 6. Security & Performance Requirements

### 6.1 Security Invariants
- **Dual Hashing:** Authoritative registry/lockfile integrity **MUST** use SHA-256 (`sha2`). Internal CAS indexing and cache scrubbing **MUST** use `blake3`. Never skip SHA-256 verification on downloads.
- **Safe Extraction:** All `.crate` unpacking in `wolfrs-store` **MUST** route through `cap-std` confined directory handles, rejecting `..`, absolute paths, symlinks, hardlinks, device nodes, Windows reserved filenames, and decompression bombs.
- **Registry Scope Isolation:** Never fall back from a private/alternative registry to `crates.io` on lookup miss (prevents dependency confusion).
- **Build-Time Execution:** Never execute `build.rs`, `proc-macro`s, or external tools (`rustfmt`, `clippy`, `mold`) without checking `wolfrs-security` trust policy and resolving tool paths securely (never from `.`).
- **Secret Hygiene:** Redact `Authorization` headers, `CARGO_REGISTRY_TOKEN`, `WOLFRS_TOKEN`, and credential strings in all `tracing` logs, JSON outputs, error chains, and local telemetry.

### 6.2 Performance & Resource Rules
- **Adaptive Concurrency (`WolfPilot`):** Never hardcode unbounded thread pools or assume `num_cpus` maximizes build speed. Consult `WolfPilot` budgets and container cgroups (`memory.max`).
- **Zero-Telemetry-Egress:** Performance telemetry (`crate_profiles.sqlite`) is strictly local-only; zero outbound network packets for analytics.
- **OS-Aware I/O:** Use `clonefile` (macOS), `hardlink` (Linux/Windows with NTFS 1024-link fallback), and `copy` cross-device fallback; handle Windows Defender `ERROR_SHARING_VIOLATION` retries cleanly.

---

## 7. Testing, Benchmarking & CI Commands

All contributors and AI agents must run and verify the exact checks applicable to their changes before reporting completion:

```bash
# 1. Formatting check (mandatory)
cargo fmt --all --check

# 2. Strict workspace lint check (mandatory)
cargo clippy --workspace --all-targets -- -D warnings

# 3. Compilation check across workspace
cargo check --workspace --all-targets

# 4. Unit & integration tests via nextest (preferred) + doctests
cargo nextest run --workspace
cargo test --workspace --doc

# 5. Compatibility & security test suites
cargo nextest run --test '*compatibility*'
cargo nextest run --test '*security*'

# 6. Supply chain & license audit
cargo deny check
cargo audit

# 7. Undefined behavior check (mandatory if any unsafe code or FFI touched)
cargo +nightly miri nextest run -p wolfrs-store

# 8. Fuzz testing (when modifying tar extraction, manifest, or lockfile parsers)
cargo fuzz run fuzz_crate_extract -- -max_total_time=60

# 9. Reproducible benchmarks (mandatory before claiming performance gains)
cargo bench --workspace
```

*Note: On Windows, `cargo-fuzz` (`libFuzzer`) and `Miri` for Windows-specific OS APIs may require Linux/WSL CI runners; document exact runner platform when reporting.*

---

## 8. Git Workflow, Pull Requests & Forbidden Practices

### 8.1 Git & PR Standards
- **Conventional Commits:** `<type>(<crate>): <imperative summary>` (e.g., `feat(wolfrs-store): add cap-std symlink rejection`, `fix(wolfrs-download): honor Retry-After on HTTP 429`).
- **Branch Naming:** `feat/<topic>`, `fix/<topic>`, `sec/<topic>`, `perf/<topic>`, `docs/<topic>`.
- **PR Requirements:**
  - Links to `FEAT-*` ID or roadmap Phase in [roadmap.md](file:///c:/Users/Fluxenite/Documents/wolfrs/analysis/roadmap.md).
  - Exact test output from Section 7 commands.
  - Benchmark comparison table if performance-related.
  - Security impact note if touching registry, store, download, config, or build execution.

### 8.2 Forbidden Practices
- Adding `fs2`, `openssl`, or unvetted C-binding crates when pure-Rust or `std` alternatives exist.
- Writing `.unwrap()`/`.expect()` outside tests.
- Disabling `rustls` certificate verification (`danger_accept_invalid_certs(true)`).
- Bypassing `Cargo.lock` checksums or trust policies with hidden flags.
- Mixing `wolfrs-store` source blobs with `wolfrs-cache` compiled artifacts.
- Generating `Cargo.lock` outputs that fail `cargo check --locked`.
- Committing mock/stub functions labeled as complete features.

---

## 9. Definition of Done (DoD)

A task is **Done** only when **all** of the following hold:
1. Code implements the exact requirement in [feature.md](file:///c:/Users/Fluxenite/Documents/wolfrs/analysis/feature.md) and respects crate boundaries in Section 3.
2. Public APIs have docstrings; non-obvious invariants have `why` comments.
3. Unit, integration, and security/edge-case tests exist and **pass after the final edit**.
4. `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo deny check` pass with zero errors/warnings.
5. Cross-platform behavior (Windows, Linux, macOS path/locking/FS semantics) is verified or explicitly scoped to CI matrix verification.
6. Documentation (`README.md`, CLI help, or `analysis/` specs) is updated if behavior or architecture changed.

---

## 10. Agent Task Execution Protocol

When an AI coding agent receives a task in this repository, execute this protocol in order:

1. **Orient:** Read this `agents.md` and locate the relevant Phase in [roadmap.md](file:///c:/Users/Fluxenite/Documents/wolfrs/analysis/roadmap.md), Feature ID in [feature.md](file:///c:/Users/Fluxenite/Documents/wolfrs/analysis/feature.md), and research context in [research.md](file:///c:/Users/Fluxenite/Documents/wolfrs/analysis/research.md).
2. **Inspect Scope:** Search existing workspace crates before creating new modules or files. Do not duplicate helpers.
3. **Plan:** Identify exact crate(s), error variants, security boundaries, and test cases. Flag any ambiguity or architectural conflict before coding.
4. **Implement Incrementally:** Write clean, well-factored Rust adhering to Rules 1–12. Never leave placeholder stubs pretending to succeed.
5. **Test & Verify:** Execute the Section 7 checks after your **final** edit. If a benchmark is relevant, run `cargo bench` and report raw measured numbers.
6. **Report Honestly:** Summarize modified files, verified command outputs, edge cases tested, and any remaining platform/CI gates not run locally.
