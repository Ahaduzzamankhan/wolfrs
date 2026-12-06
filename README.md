# WOLFRS

> **Next-generation, security-first, Cargo-compatible Rust package manager, adaptive build orchestrator, and unified developer toolchain.**

[![CI](https://github.com/Ahaduzzamankhan/wolfrs/actions/workflows/ci.yml/badge.svg)](https://github.com/Ahaduzzamankhan/wolfrs/actions/workflows/ci.yml)
[![Release](https://github.com/Ahaduzzamankhan/wolfrs/actions/workflows/release.yml/badge.svg)](https://github.com/Ahaduzzamankhan/wolfrs/actions/workflows/release.yml)
[![Status: Phase 7 lockfile](https://img.shields.io/badge/status-phase%205%20download%20engine-blue)](#development-state)
[![License: FPSCL-1.0](https://img.shields.io/badge/license-FPSCL--1.0-orange)](LICENSE)
[![MSRV: 1.89.0+](https://img.shields.io/badge/MSRV-1.89.0%2B-orange)](#target-platforms--requirements)
[![Edition 2024](https://img.shields.io/badge/edition-2024-blue)](#target-platforms--requirements)
[![Rust](https://img.shields.io/badge/Rust-1.89.0-000000?logo=rust)](#target-platforms--requirements)
[![Cargo-compatible](https://img.shields.io/badge/cargo--compatible-yes-success)](#features)
[![Security-first](https://img.shields.io/badge/security-first-yes-brightgreen)](#features)
[![cargo-deny](https://img.shields.io/badge/supply--chain-cargo--deny-brightgreen)](#features)
[![cargo-audit](https://img.shields.io/badge/advisories-cargo--audit-brightgreen)](#features)
[![no unsafe](https://img.shields.io/badge/unsafe-forbidden-brightgreen)](#features)
[![Conventional Commits](https://img.shields.io/badge/Conventional%20Commits-1.0.0-yellow)](https://conventionalcommits.org)
[![PRs welcome](https://img.shields.io/badge/PRs-welcome-brightgreen)](CONTRIBUTING.md)

---

## What it does

WOLFRS (`wolfrs`) is a security-first, Cargo-compatible **Rust package manager and developer toolchain**. It reads and writes standard `Cargo.toml`, preserves comments, supports `Cargo.lock` v3/v4, `.cargo/config.toml`, `.wolfrs/config.toml`, sparse `crates.io`, and resolves dependencies with a Cargo-style `pubgrub` solver — all from one `wolfrs` binary (optional `wolf` alias).

It is **not** a thin wrapper around `cargo`: WOLFRS develops independent registry, resolver, downloader, content-addressed storage, security, and adaptive compilation (`WolfPilot`) infrastructure in staged phases.

---

## Features

- **Cargo compatibility** — `Cargo.toml`, `Cargo.lock` v3/v4, `.cargo/config.toml`, `.wolfrs/config.toml`, `sparse+https`, `Cargo` resolver v1/v2/v3.
- **Project scaffolding** — `wolfrs init`, `wolfrs new`, `--bin`/`--lib`, `--name`, `--edition 2021|2024`, `--vcs git|none`.
- **Hierarchical configuration** — `wolfrs config get|list|set|unset`, `--global`, `--show-origin`, `--format toml|json`, env + `--config`, automatic credential redaction.
- **Manifest engine** — typed `wolfrs-manifest`, comment-preserving `toml_edit`, workspace globs, `exclude`, `workspace.package`, `workspace.dependencies`, `workspace.lints`, feature validation.
- **Sparse registry** — `wolfrs info`, `wolfrs search`, `RegistryBackend`, `config.json`, `dl` expansion, `ETag`, `304`, offline cache, HTTPS.
- **Dependency resolver** — `wolfrs tree`, `wolfrs metadata`, `pubgrub`, `SemverRange`, `links`, optional re-feed, target `cfg`, `cargo metadata` schema subset.
- **Download engine** — `wolfrs-download`, single-flight, streaming dual SHA-256 + BLAKE3, `.part`, backoff, `Retry-After`, size bounds, cancellation tokens, custom CA roots, HTTP/2.
- **Content-addressed store** — `wolfrs-store` BLAKE3 CAS, verified archives, SQLite WAL index, `cap-std` confined `.crate` extraction, `File::lock` concurrency, refcount GC, scrubbing.
- **Security-first** — no `unsafe`, no `.unwrap()` in production, `cargo deny`, `cargo audit`, `rustls`, trust policies, secret redaction, scope isolation.
- **One CLI** — `wolfrs`, stable `WOLF-*` codes, human + NDJSON `--message-format=json`, `--offline`/`--locked`/`--frozen`, `NotImplemented` for not-yet-shipped commands (never fake success).

---

## Advantages over Cargo

- **Security by default** — HTTPS-only, no C TLS, `cargo deny`, `cargo audit`, trust policies, credential redaction, no `unsafe`, no panic-based library control flow. Cargo's audit/license tooling is largely external.
- **Dual-hash + single-flight** — authoritative SHA-256 *and* internal BLAKE3, one in-flight request per artifact, `.part`, retry-after. Cargo has no built-in single-flight + dual-hash layer.
- **Content-addressed store** — `wolfrs-store` BLAKE3 CAS, `cap-std` confined extraction, `File::lock` per-package locking, cross-project dedup, refcount GC and scrubbing. Cargo extracts per-home without CAS dedup.
- **Adaptive builds** — `WolfPilot` memory/CPU-aware admission with `fast`/`balanced`/`low-resource` profiles and local crate RSS profiles; `wolfrs analyze` (Phase 12) is still planned. Cargo uses static `-j`.
- **Unified toolchain** — `init`, `new`, `add`, `remove`, `fmt`, `clippy`, `doc`, `test`, `audit`, `doctor`, `analyze`, `self`, `wolfrs-*` in one binary. Cargo needs external `cargo-fmt`/`cargo-clippy`/`cargo-nextest`/`cargo-audit`/`cargo-deny`.
- **Lossless editing** — `toml_edit` comments/formatting preserved. 
- **Cargo v2/v3 resolver** — `pubgrub`, `links`, `cfg`, optional re-feed, `cargo metadata`.
- **NDJSON + stable codes** — `--message-format=json`, `WOLF-*`, remediation.
- **MSRV + editions** — `1.89`, `2024`, `FPSCL-1.0`, 5-platform CI + release.

*(Advantages describe design; not every item is complete yet — see **Development state**.)*

---

## Quickstart

```bash
wolfrs new my-app --bin --edition 2024 --vcs git
wolfrs init --lib --name my-lib --vcs none
wolfrs config set build.linker lld
wolfrs config get build.linker --show-origin
wolfrs info serde
wolfrs search serde --limit 5
wolfrs tree
wolfrs metadata --format-version 1
wolfrs --message-format json new my-app
```

---

## Architecture

```mermaid
flowchart TD
    CLI["wolfrs-cli"] --> Core["wolfrs-core"]
    CLI --> Config["wolfrs-config"]
    CLI --> Manifest["wolfrs-manifest"]
    CLI --> Registry["wolfrs-registry"]
    CLI --> Resolver["wolfrs-resolver"]
    CLI --> Download["wolfrs-download"]
    CLI --> Diag["wolfrs-diagnostics"]
    Registry --> Core
    Resolver --> Manifest
    Resolver --> Registry
    Resolver --> Core
    Download --> Core
    Manifest --> Core
    Config --> Core
```

### Workspace crates

| Crate | Responsibility |
| :--- | :--- |
| `wolfrs-core` | `WolfError`, `ErrorCode`, `PackageId`/`PackageName`/`SourceId`/`TargetTriple`, exit `0..6`, redaction |
| `wolfrs-config` | hierarchical Cargo-compatible config, `toml_edit`, security guard |
| `wolfrs-manifest` | `Cargo.toml`, `Cargo.lock` v3/v4, `toml_edit`, workspaces, scaffolding |
| `wolfrs-registry` | `RegistryBackend`, `SparseHttpRegistry`, `ETag`, offline |
| `wolfrs-resolver` | `pubgrub`, `SemverRange`, `Cargo v1/2/3`, `petgraph`, `tree`, `metadata` |
| `wolfrs-download` | single-flight, dual-hash, `.part`, `Retry-After`, cancellation, custom CA, HTTP/2, rustls |
| `wolfrs-store` | BLAKE3 CAS, SQLite WAL index, `cap-std` extraction, `File::lock`, GC, scrubbing |
| `wolfrs-security` | `TrustPolicy` preflight, manifest/archive/package facts, build allowlist |
| `wolfrs-build` | Cargo source replacement, store-to-vendor checksum tree, offline `cargo` delegation, exit mapping |
| `wolfrs-diagnostics` | human + NDJSON |
| `wolfrs-cli` | `clap`, `tokio`, dispatch, `NotImplemented` |

*(Planned later phases: `wolfrs-cache`, RustSec audit/sandboxing, `wolfrs-registry` publish, …)*

---

## Target platforms & requirements

- **Tier-1:** `x86_64-pc-windows-msvc`, `x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu`, `aarch64-apple-darwin`, `x86_64-apple-darwin`.
- **MSRV `1.89.0+`, Edition `2024`, `FPSCL-1.0`.**
- 5-platform CI + `release.yml`.

---

## Quality

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --all-targets
cargo test --workspace --doc
cargo bench -p wolfrs-download --bench download_bench
cargo deny check
cargo audit
```

See [`CONTRIBUTING.md`](./CONTRIBUTING.md), [`CODE_OF_CONDUCT.md`](./CODE_OF_CONDUCT.md), [`SECURITY.md`](./SECURITY.md), [`CHANGELOG.md`](./CHANGELOG.md), [`github.md`](./github.md).

---

## Documentation

- [`analysis/roadmap.md`](./analysis/roadmap.md), [`analysis/feature.md`](./analysis/feature.md), [`analysis/command-reference.md`](./analysis/command-reference.md), [`analysis/architecture.md`](./analysis/architecture.md), [`analysis/rules.md`](./analysis/rules.md), [`analysis/agents.md`](./analysis/agents.md).

---

## License

**FPSCL-1.0** (Fluxenite Public Source Commercial License) ([`LICENSE`](./LICENSE)). `pubgrub` is **MPL-2.0**, isolated inside `wolfrs-resolver`, its types not exposed.

---

## Development state

**WOLFRS is in active development and not a Cargo replacement yet.** It is currently **Phase 9** (`0.1.0-alpha`): Phases 0-9 implemented to their roadmap scope (workspace/CLI; manifest + hierarchical config; sparse registry; resolver; download engine; content-addressed store; deterministic `Cargo.lock` v3/v4 read/write with checksum cross-checks; `wolfrs add`, `wolfrs remove`, `wolfrs update` (incl. `--precise`, `--dry-run`), `wolfrs install --project` project hydration into the store, and OS-optimal materialization backends (clonefile on macOS, hardlink with NTFS-limit/cross-device fallback, copy). **Stage 1 build delegation** ships: `wolfrs build`, `check`, `run`, `test`, `bench`, `doc`, `fix`, `clean`, and `package` hydrate verified store packages into a per-workspace vendor tree, write a source-replacement config, evaluate the trust policy before Cargo executes anything, and invoke `cargo --offline` with `CARGO_NET_OFFLINE=true` (a lockfile + store path lets `--offline` builds skip the registry entirely). **Stage 2 `WolfPilot` scheduling** sizes the compiler pool from cgroup memory/CPU limits, host RAM and swap telemetry, and a deterministic `fast`/`balanced`/`low-resource` token controller that halves concurrency under critical pressure and ramps back one slot at a time; compilation is admitted through a `RUSTC_WRAPPER` slot pool that records per-crate peak RSS in a local SQLite profile database (`$WOLFRS_HOME/telemetry/crate_profiles.sqlite`, disabled by default under `CI=true` and opt-out with `telemetry.local=false` or `--no-wolfpilot`), and linkers (`rust-lld`, `mold`, `wild`) are resolved only from absolute `PATH` directories, never from `.`. `wolfrs init`, `wolfrs new`, `wolfrs config`, `wolfrs info`, `wolfrs search`, `wolfrs tree`, `wolfrs metadata`, `wolfrs-download`, `wolfrs-store`, `wolfrs-security`, `wolfrs-build` work; **`wolfrs install <crate>`, `wolfrs uninstall`, `wolfrs fmt`, `wolfrs clippy`, `wolfrs publish`, `wolfrs audit`, `wolfrs cache`, `wolfrs doctor`, and `wolfrs self` still return a structured `NotImplemented` error**. `Cargo.lock` is byte-stable and deterministic (packages/dependencies sorted, semver version ordering, crates.io source normalization, v3 `[metadata]` preserved) and round-trips through Cargo; full single-version-per-crate parity is not reached (this resolver unifies one version per crate name); `cargo metadata` remains a schema subset. The resolver's tree/metadata graph is differential-tested against Cargo on a local workspace, not the 25-crate public corpus. Extraction, archive-path and Retry-After fuzz targets exist; the roadmap's 10M-execution gate is not run in CI. This software is **not production-ready**; APIs and on-disk formats may change before `v1.0.0`.
