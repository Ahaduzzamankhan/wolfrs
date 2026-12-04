# WOLFRS

> **Next-generation, security-first, Cargo-compatible Rust package manager, adaptive build orchestrator, and unified developer toolchain.**

[![Status: Phase 3 Registry Integration](https://img.shields.io/badge/status-phase%203%20registry%20integration-blue)](#project-status)
[![License: Apache-2.0](https://img.shields.io/badge/license-Apache--2.0-green)](#license)
[![MSRV: 1.89.0+](https://img.shields.io/badge/MSRV-1.89.0%2B-orange)](#target-platforms--requirements)

---

## Project Status

**WOLFRS is currently in Phase 3 (Registry Integration).**  
The `wolfrs-core`, `wolfrs-diagnostics`, `wolfrs-cli`, `wolfrs-config`, `wolfrs-manifest`, and `wolfrs-registry` crates now implement the shared error/exit-code contract, human and NDJSON diagnostics, hierarchical Cargo-compatible configuration with credential redaction, typed `Cargo.toml` parsing with comment-preserving `toml_edit` mutation, workspace discovery and inheritance, `wolfrs init`/`wolfrs new`/`wolfrs config`, and a replaceable `RegistryBackend` with a Cargo-compatible sparse HTTP client (`SparseHttpRegistry`) providing `config.json`, prefix routing, strict index parsing, `ETag`/`Last-Modified` conditional caching, `304`, offline read-only mode, HTTPS enforcement, `dl` template expansion, and `wolfrs info`/`wolfrs search`. Commands that ship in later roadmap phases still parse cleanly and return a structured `WOLF-CLI-001` `NotImplemented` error; WOLFRS does not fake success. The complete engineering specifications, research report, roadmap, and mandatory agent/contributor rules live under [`analysis/`](./analysis/).

---

## Vision

**WOLFRS** (`wolfrs`) aims to bring the cohesive, fast developer experience of modern package managers like Bun to the Rust and `crates.io` ecosystem—without compromising Cargo compatibility, dependency resolution correctness, or supply-chain security.

Rather than acting as a thin CLI wrapper around `cargo`, WOLFRS is designed around independent, high-performance infrastructure:

1. **Cargo Ecosystem Compatibility:** Reads and writes standard `Cargo.toml` manifests, `Cargo.lock` (v3 & v4) text lockfiles, `.cargo/config.toml`, and sparse `crates.io` registry indices (`sparse+https://index.crates.io/`).
2. **Bounded HTTP/2 Single-Flight Downloading:** Multiplexes index/archive fetches over `reqwest` + `rustls`, deduplicates concurrent identical requests, streams dual SHA-256 + BLAKE3 hashes, and honors `ETag` / `If-None-Match` and `Retry-After`.
3. **Content-Addressed Global Package Store (`wolfrs-store`):** Deduplicates unpacked source blobs by BLAKE3 across projects, enforces strict `cap-std` tar extraction confinement (rejecting path traversals, symlinks, and decompression bombs), and materializes project views using `clonefile` (macOS), `hardlink` (Linux/Windows with NTFS 1024-link fallback), or `copy`.
4. **`WolfPilot` Adaptive Compilation Controller:** Monitors live RAM, swap pressure, container cgroups (`memory.max`), CPU load, and per-crate RSS via `sysinfo` to modulate GNU jobserver concurrency tokens across `fast`, `balanced`, and `low-resource` profiles.
5. **Security-by-Default Build Policies:** Distinguishes transport integrity (SHA-256) from compile-time execution risk (`build.rs` and `proc-macro` crates) via explicit trust policies (`Default`, `Trusted`, `Strict`, `Custom`), built-in RustSec/license auditing (`wolfrs audit`), and OS-level build sandboxing (`Landlock`/`seccomp-bpf`, `Seatbelt`, `AppContainer`/Job Objects).
6. **Unified Developer CLI:** Integrates package management, building, testing (`cargo test` / `cargo-nextest`), formatting (`rustfmt`), linting (`clippy`), documentation (`rustdoc`), auditing (`audit`), diagnostics (`doctor`), and build profiling (`analyze`) under one binary (`wolfrs`, with an optional opt-in `wolf` alias).

---

## Architecture Overview (12-Crate Workspace)

```mermaid
flowchart TD
    CLI["wolfrs-cli (CLI & Process Entry)"] --> Diag["wolfrs-diagnostics"]
    CLI --> Build["wolfrs-build (Orchestrator + WolfPilot)"]
    CLI --> Config["wolfrs-config"]
    CLI --> Manifest["wolfrs-manifest"]
    CLI --> Sec["wolfrs-security"]

    Build --> Resolver["wolfrs-resolver (PubGrub + petgraph)"]
    Build --> Store["wolfrs-store (BLAKE3 CAS + cap-std)"]
    Build --> Cache["wolfrs-cache (Artifact Cache)"]
    Build --> Sec
    Build --> Diag

    Resolver --> Registry["wolfrs-registry (Sparse HTTP / Git)"]
    Resolver --> Manifest
    Resolver --> Core["wolfrs-core"]

    Store --> Download["wolfrs-download (HTTP/2 Single-Flight)"]
    Store --> Sec
    Store --> Core

    Download --> Registry
    Download --> Config
    Download --> Core
```

### Workspace Crates (Planned)

| Crate | Responsibility |
| :--- | :--- |
| `wolfrs-core` | Shared domain types (`PackageId`, `SourceId`, digests), `WolfError`, exit codes (`0..6`) |
| `wolfrs-config` | Hierarchical Cargo-compatible configuration (`.wolfrs/config.toml`, `.cargo/config.toml`, env, CLI) |
| `wolfrs-manifest` | Lossless `Cargo.toml` editing (`toml_edit`), workspace discovery, `Cargo.lock` v3/v4 |
| `wolfrs-registry` | `RegistryBackend` trait, `crates.io` sparse HTTP + `ETag` cache, `gix` Git transport, publish API |
| `wolfrs-resolver` | Cargo v2/v3 MSRV-aware PubGrub solver (isolated `MPL-2.0` boundary) & `petgraph` DAG |
| `wolfrs-download` | Bounded HTTP/2 download pool, single-flight coordination, retries, range resume, dual-hashing |
| `wolfrs-store` | Global BLAKE3 CAS, SQLite WAL refcounts, `cap-std` extraction, `File::lock`, CoW/hardlink materializer |
| `wolfrs-security` | `TrustPolicy` engine, RustSec & SPDX license audit, OS build-time sandboxing |
| `wolfrs-build` | Staged compiler orchestrator, `WolfPilot`, linker selection (`rust-lld`/`mold`/`wild`), dev tools |
| `wolfrs-cache` | Separated `build-dir`, deterministic unit fingerprinting, local artifact cache, `sccache` interop |
| `wolfrs-diagnostics` | Human TTY & `--message-format=json` renderers, `doctor`, `analyze`, PubGrub conflict trees |
| `wolfrs-cli` | Binary entrypoint (`wolfrs`), `clap` CLI parser, shell completions, subcommand dispatch |

---

## Staged Compilation Strategy

WOLFRS orchestrates `rustc`—it never replaces it:

- **Stage 1 (MVP):** Hydrates verified dependencies from `wolfrs-store`, enforces trust policy gates, and delegates compilation offline to `cargo --offline`.
- **Stage 2 (Beta):** Adds `WolfPilot` adaptive GNU jobserver control, `RUSTC_WRAPPER` resource throttling, `build-dir` separation, and `sccache` interoperability.
- **Stage 3 (v1.0):** Introduces an opt-in (graduating to default after parity validation) native `rustc` `.rmeta`-pipelined unit DAG scheduler with deterministic `wolfrs-cache` and OS-sandboxed `build.rs` / `proc-macro` execution.

---

## Planned CLI Highlights

| Category | Planned Commands |
| :--- | :--- |
| **Project & Manifest** | `wolfrs init`, `wolfrs new`, `wolfrs add`, `wolfrs remove`, `wolfrs update`, `wolfrs metadata`, `wolfrs tree` |
| **Packages & Store** | `wolfrs install` (workspace hydration or binary), `wolfrs uninstall`, `wolfrs cache <info\|gc\|verify\|clean>` |
| **Registry** | `wolfrs search`, `wolfrs info`, `wolfrs package`, `wolfrs publish` |
| **Build & Tooling** | `wolfrs build`, `wolfrs check`, `wolfrs run`, `wolfrs test`, `wolfrs bench`, `wolfrs fmt`, `wolfrs clippy`, `wolfrs doc`, `wolfrs fix`, `wolfrs clean` |
| **Security & Diagnostics** | `wolfrs audit`, `wolfrs doctor`, `wolfrs analyze`, `wolfrs config`, `wolfrs self update` |

Full command contracts are documented in [`analysis/feature.md`](./analysis/feature.md) and [`analysis/command-reference.md`](./analysis/command-reference.md).

---

## Target Platforms & Requirements

- **Tier-1 Targets:** `x86_64-pc-windows-msvc`, `x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu`, `aarch64-apple-darwin`, `x86_64-apple-darwin`.
- **Self-Hosting MSRV:** Rust `1.89.0+` (Edition `2024`, utilizing native `std::fs::File::lock`). *Projects built by WOLFRS can target older `rustup` toolchains.*

---

## Roadmap Summary

| Milestone | Scope | Status |
| :--- | :--- | :--- |
| **M0 — Specification** | Research baseline, 12-crate architecture, feature/CLI specs, engineering rules | **Complete** (`analysis/`) |
| **M1 — MVP (`v0.1.0-alpha`)** | Phases 1–8: CLI, manifests, sparse registry, PubGrub v2/v3 resolver, downloader, CAS store, `Cargo.lock`, Stage 1 build | In progress (Phase 3 complete) |
| **M2 — Beta (`v0.5.0-beta`)** | Phases 9–12: `WolfPilot`, build cache foundation, RustSec `audit` + trust policies, `fmt`/`clippy`/`doc`/`doctor`/`analyze` | Planned |
| **M3 — Production (`v1.0.0`)** | Phases 13–14: 5-platform parity, OS build sandboxing, Stage 3 native `rustc` backend, `self update`, signed releases, benchmarks | Planned |
| **M4 — Future (`v1.x+`)** | Remote signed artifact cache, Sigstore/OIDC provenance, distributed execution workers | Research |

See [`analysis/roadmap.md`](./analysis/roadmap.md) for detailed phase tasks and gates.

---

## Documentation Index

| Document | Purpose |
| :--- | :--- |
| [`github.md`](./github.md) | GitHub repository rules, CI matrix, and release build pipeline |
| [`analysis/agents.md`](./analysis/agents.md) | AI coding agent instructions, coordination, and spec priority |
| [`analysis/rules.md`](./analysis/rules.md) | Mandatory Rust coding, security, async, and testing rules |
| [`analysis/architecture.md`](./analysis/architecture.md) | System architecture & crate layering |
| [`analysis/feature.md`](./analysis/feature.md) | Full 30-command CLI & 27-subsystem feature specification |
| [`analysis/roadmap.md`](./analysis/roadmap.md) | Phased development roadmap (Phases 0–14) & quality gates |
| [`analysis/research.md`](./analysis/research.md) | Source-backed technical research report & dependency evaluations |
| [`analysis/technical-decisions.md`](./analysis/technical-decisions.md) | Architectural Decision Records (`TD-001`–`TD-009`) |
| [`analysis/security-architecture.md`](./analysis/security-architecture.md) | Security layers, [threat-model.md](./analysis/threat-model.md), [trust-policy.md](./analysis/trust-policy.md), [sandboxing.md](./analysis/sandboxing.md) |
| [`analysis/open-questions.md`](./analysis/open-questions.md) | Active open engineering & licensing questions (`OQ-01`–`OQ-05`) |

---

## Contributing & Rules

All human contributors and AI agents **must** read [`analysis/rules.md`](./analysis/rules.md), [`analysis/agents.md`](./analysis/agents.md), and [`github.md`](./github.md) before modifying code or opening pull requests.

## License

Licensed under the **Apache License, Version 2.0** ([`LICENSE`](./LICENSE)). *(Note: `pubgrub` in `wolfrs-resolver` is `MPL-2.0` and strictly isolated under `TD-004` / `OQ-05`.)*
