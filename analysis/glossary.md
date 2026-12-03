# WOLFRS Glossary

> Status: Accepted (Reference)
> Scope: Canonical terminology used across all WOLFRS specifications
> Last reviewed: 2026-12-04

## Purpose

Ensures consistent naming and shared technical definitions across all documents in `analysis/`.

---

## Terms

- **BLAKE3:** SIMD-parallel 256-bit cryptographic hash used internally by `wolfrs-store` and `wolfrs-cache` for fast blob deduplication, corruption scrubbing, and unit fingerprinting (`TD-003`).
- **`build-dir` vs. `target-dir`:** Separated directories where `target-dir` holds final user deliverables (binaries, libs, docs) and `build-dir` holds high-churn intermediate compilation artifacts.
- **`build.rs`:** Rust package build script compiled and executed by Cargo/WOLFRS prior to building the crate itself, communicating via `cargo::` stdout directives.
- **CAS (Content-Addressed Storage):** Storage layout (`wolfrs-store`) indexing immutable files and archives by cryptographic digest rather than mutable project paths.
- **Jobserver:** GNU `make` concurrency protocol (POSIX pipe or Windows named semaphore via `CARGO_MAKEFLAGS`) coordinating parallel processes across Cargo, `rustc`, and C/C++ build scripts.
- **MSRV (Minimum Supported Rust Version):** Oldest `rustc` version a crate/project guarantees support for (`rust-version` in `Cargo.toml`). WOLFRS itself targets `1.89.0+`; user projects may target any `rustup` toolchain.
- **`proc-macro`:** Procedural macro crate compiled into a host dynamic library loaded directly by `rustc` during compilation (arbitrary compile-time code execution vector).
- **PubGrub:** Conflict-Driven Clause Learning (CDCL) dependency version solver algorithm used inside `wolfrs-resolver` (`pubgrub` crate, isolated under `TD-004`).
- **`.rmeta` Pipelining:** Compilation optimization where `rustc` emits type/trait metadata (`.rmeta`) early so downstream crates begin compiling before upstream machine code generation finishes.
- **RustSec (`advisory-db`):** Community-curated database of Rust crate vulnerabilities, unsoundness advisories, and unmaintained notices checked by `wolfrs audit`.
- **SHA-256:** Authoritative hash algorithm (`sha2`) mandated by `crates.io` sparse index `cksum` and `Cargo.lock` `checksum` fields (`TD-003`).
- **Single-Flight:** Coordination pattern deduplicating concurrent requests for the same key into one shared network fetch.
- **Sparse Registry:** Cargo HTTP registry protocol (`sparse+https://index.crates.io/`) fetching per-crate JSON index lines on demand with `ETag` / `If-None-Match` caching.
- **Trust Policy:** Explicit `wolfrs-security` rule mode (`Default`, `Trusted`, `Strict`, `Custom`) governing advisories, licenses, lockfiles, and build-time sandboxing.
- **WOLFRS (`wolfrs`):** The project name and primary CLI binary.
- **`WolfPilot`:** WOLFRS's adaptive resource and jobserver controller (`fast`, `balanced`, `low-resource` profiles) driven by live CPU, memory, swap, cgroup, and DAG critical-path telemetry.

---

## Related Documents

- [architecture.md](./architecture.md)
- [research.md](./research.md)
- [feature.md](./feature.md)
